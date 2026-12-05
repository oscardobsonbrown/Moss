use crate::state::{EditableBlock, State};
use moss_audio::{
    CompletedRecording, DownloadEvent, ExtractedNotes, LiveCaptureHandle, LiveEvent,
    WhisperDownloadHandle, finalize_recording, is_whisper_turbo_installed, remove_whisper_turbo,
};
use moss_core::recordings::{AudioSource, TranscriptSegment};
use moss_core::{Block, BlockKind, new_id, now};
use rune::{TextEdit, Tx, Waker};
use std::sync::{Arc, mpsc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecorderPhase {
    Ready,
    Recording,
    Paused,
    Processing,
    Done,
}

pub struct RecorderSession {
    pub recording_id: String,
    pub owner_page_id: String,
    pub owner_page_title: String,
    pub created_at: String,
    pub phase: RecorderPhase,
    pub source: AudioSource,
    pub elapsed_ms: u64,
    pub mic_level: f32,
    pub sys_level: f32,
    pub live_partial: Option<(u8, u64, String)>,
    pub live_segments: Vec<TranscriptSegment>,
    pub status_note: Option<String>,
    pub capture: Option<LiveCaptureHandle>,
    pub finalize_rx: Option<mpsc::Receiver<Result<CompletedRecording, String>>>,
}

pub struct TranscriptSheet {
    pub open: bool,
    pub page_id: Option<String>,
    pub recording_id: Option<String>,
    /// Saved transcript segments for `page_id` (loaded when opening the sheet, and also used as
    /// the prior saved transcript prefix while appending a live re-recording).
    pub segments: Vec<TranscriptSegment>,
    /// Total duration (ms) of prior saved recordings on `page_id` so live re-record timestamps
    /// continue smoothly after existing turns.
    pub prior_duration_ms: u64,
    pub search: TextEdit,
}

impl Default for TranscriptSheet {
    fn default() -> Self {
        Self {
            open: false,
            page_id: None,
            recording_id: None,
            segments: Vec::new(),
            prior_duration_ms: 0,
            search: TextEdit::new(""),
        }
    }
}

#[derive(Default)]
pub struct RecorderState {
    pub session: Option<RecorderSession>,
    pub sheet: TranscriptSheet,
    pub conflict_open: bool,
    pub error: Option<String>,
    pub model_download: Option<WhisperDownloadHandle>,
    model_remove_rx: Option<mpsc::Receiver<Result<(), String>>>,
    wake: Option<Waker>,
}

impl RecorderState {
    pub fn set_waker(&mut self, wake: Waker) {
        self.wake = Some(wake);
    }

    pub fn is_recording_on(&self, page_id: &str) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.owner_page_id == page_id && s.phase == RecorderPhase::Recording)
    }

    pub fn is_paused_on(&self, page_id: &str) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.owner_page_id == page_id && s.phase == RecorderPhase::Paused)
    }

    pub fn is_live_on(&self, page_id: &str) -> bool {
        self.is_recording_on(page_id) || self.is_paused_on(page_id)
    }
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

fn display_page_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "Untitled".to_owned()
    } else {
        trimmed.to_owned()
    }
}

impl State {
    pub fn sync_recorder_owner_title(&mut self, page_id: &str, title: &str) {
        if let Some(sess) = &mut self.recorder.session
            && sess.owner_page_id == page_id
        {
            sess.owner_page_title = display_page_title(title);
        }
    }

    /// Start downloading Whisper Large v3 Turbo (~574 MB) off-thread into `<data_dir>/models/`.
    pub fn start_whisper_download(&mut self) {
        if self.recorder.model_download.is_some() {
            return;
        }
        self.settings.whisper_error = None;
        self.settings.general_feedback = None;
        let wake_cb: Option<Arc<dyn Fn() + Send + Sync>> = self.recorder.wake.clone().map(|w| {
            let cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || w());
            cb
        });
        match WhisperDownloadHandle::start(&self.path, wake_cb) {
            Ok(handle) => {
                self.recorder.model_download = Some(handle);
                self.settings.whisper_downloading = true;
                self.settings.whisper_progress = Some(0);
            }
            Err(err) => {
                self.settings.whisper_downloading = false;
                self.settings.whisper_progress = None;
                self.settings.whisper_error = Some(err);
            }
        }
    }

    pub fn cancel_whisper_download(&mut self) {
        if let Some(handle) = self.recorder.model_download.take() {
            handle.cancel();
        }
        self.settings.whisper_downloading = false;
        self.settings.whisper_progress = None;
        self.settings.whisper_error = None;
        self.settings.whisper_installed = is_whisper_turbo_installed(&self.path);
        self.settings.general_feedback = Some("Whisper Turbo download cancelled.");
    }

    /// Delete the ~574 MB Whisper Turbo model file off-thread so the UI never hitches.
    pub fn remove_whisper_model(&mut self) {
        if self.recorder.model_download.is_some() {
            self.cancel_whisper_download();
        }
        if self.recorder.model_remove_rx.is_some() {
            return;
        }
        self.settings.whisper_installed = false;
        self.settings.whisper_error = None;
        self.settings.general_feedback = Some("Removing Whisper Turbo…");

        let path = self.path.clone();
        let wake = self.recorder.wake.clone();
        let (tx, rx) = mpsc::channel();
        self.recorder.model_remove_rx = Some(rx);
        std::thread::spawn(move || {
            let res = remove_whisper_turbo(&path);
            let _ = tx.send(res);
            if let Some(w) = wake {
                w();
            }
        });
    }

    /// Invoked from `•••` Page actions -> Record or `⌘⇧R`.
    pub fn trigger_page_record(&mut self) {
        let Some((page_id, page_title)) = self
            .tab()
            .map(|t| (t.page.id.clone(), display_page_title(&t.title.text)))
        else {
            return;
        };
        self.trigger_record_for_page(page_id, page_title);
    }

    /// Trigger or toggle the floating recorder for an explicit target page (used by `/record` in
    /// both normal pages and Record Peek, as well as `•••` Page actions).
    pub fn trigger_record_for_page(&mut self, page_id: String, page_title: String) {
        self.modal = None;
        self.recorder.error = None;
        self.recorder.conflict_open = false;

        if let Some(sess) = &self.recorder.session {
            if sess.owner_page_id == page_id {
                match sess.phase {
                    RecorderPhase::Ready | RecorderPhase::Done => {
                        self.recorder_dismiss();
                    }
                    RecorderPhase::Recording | RecorderPhase::Paused => {
                        self.open_transcript_sheet(&page_id, None);
                    }
                    RecorderPhase::Processing => {}
                }
            } else {
                self.recorder.conflict_open = true;
            }
            return;
        }

        self.open_recorder_session(page_id, display_page_title(&page_title));
    }

    fn open_recorder_session(&mut self, page_id: String, page_title: String) {
        self.recorder.conflict_open = false;
        self.recorder.error = None;
        self.recorder.session = Some(RecorderSession {
            recording_id: new_id(),
            owner_page_id: page_id,
            owner_page_title: page_title,
            created_at: now(),
            phase: RecorderPhase::Ready,
            source: AudioSource::MicAndSystem,
            elapsed_ms: 0,
            mic_level: 0.0,
            sys_level: 0.0,
            live_partial: None,
            live_segments: Vec::new(),
            status_note: None,
            capture: None,
            finalize_rx: None,
        });
    }

    pub fn recorder_jump_to_owner(&mut self) {
        self.recorder.conflict_open = false;
        let Some(owner_id) = self
            .recorder
            .session
            .as_ref()
            .map(|s| s.owner_page_id.clone())
        else {
            return;
        };
        self.open_page(&owner_id, false);
    }

    pub fn recorder_move_to_current(&mut self) {
        self.recorder.conflict_open = false;
        let Some((page_id, page_title)) = self
            .tab()
            .map(|t| (t.page.id.clone(), display_page_title(&t.title.text)))
        else {
            return;
        };
        self.recorder_dismiss();
        self.open_recorder_session(page_id, page_title);
    }

    pub fn recorder_start(&mut self) {
        let Some(sess) = &mut self.recorder.session else {
            return;
        };
        if !matches!(sess.phase, RecorderPhase::Ready | RecorderPhase::Done) {
            return;
        }
        sess.recording_id = new_id();
        sess.created_at = now();
        sess.elapsed_ms = 0;
        sess.mic_level = 0.0;
        sess.sys_level = 0.0;
        sess.live_partial = None;
        sess.live_segments.clear();
        sess.status_note = None;
        self.recorder.error = None;

        let recordings_dir = self.path.join("attachments").join("recordings");
        let wake_cb: Option<Arc<dyn Fn() + Send + Sync>> = self.recorder.wake.clone().map(|w| {
            let cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || w());
            cb
        });

        match LiveCaptureHandle::start(
            &recordings_dir,
            sess.recording_id.clone(),
            sess.source,
            wake_cb,
        ) {
            Ok(handle) => {
                sess.capture = Some(handle);
                sess.phase = RecorderPhase::Recording;
                let owner_id = sess.owner_page_id.clone();
                // If the Transcript sheet is already open on this note, switch it seamlessly into
                // live mode while keeping prior saved turns visible above incoming captions.
                if self.recorder.sheet.open
                    && self.recorder.sheet.page_id.as_deref() == Some(owner_id.as_str())
                {
                    self.open_transcript_sheet(&owner_id, None);
                }
            }
            Err(err) => {
                self.recorder.error = Some(err);
            }
        }
    }

    pub fn recorder_toggle_pause(&mut self) {
        let Some(sess) = &mut self.recorder.session else {
            return;
        };
        match sess.phase {
            RecorderPhase::Recording => {
                if let Some(cap) = &sess.capture {
                    cap.pause();
                }
                sess.phase = RecorderPhase::Paused;
                sess.mic_level = 0.0;
                sess.sys_level = 0.0;
            }
            RecorderPhase::Paused => {
                if let Some(cap) = &sess.capture {
                    cap.resume();
                }
                sess.phase = RecorderPhase::Recording;
            }
            _ => {}
        }
    }

    /// Stop recording, transcribe with Whisper Turbo (or Apple Speech fallback), extract adaptive notes, and auto-save.
    pub fn recorder_stop(&mut self) {
        let Some(sess) = &mut self.recorder.session else {
            return;
        };
        if !matches!(sess.phase, RecorderPhase::Recording | RecorderPhase::Paused) {
            return;
        }
        sess.phase = RecorderPhase::Processing;
        sess.mic_level = 0.0;
        sess.sys_level = 0.0;

        if let Some((channel, start_ms, text)) = sess.live_partial.take() {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                let end_ms = sess.elapsed_ms.max(start_ms + 500);
                sess.live_segments.push(TranscriptSegment {
                    id: new_id(),
                    recording_id: sess.recording_id.clone(),
                    sort_order: sess.live_segments.len() as i64,
                    start_ms,
                    end_ms,
                    channel,
                    text: trimmed.to_owned(),
                });
            }
        }

        let capture = sess.capture.take();
        let data_dir = self.path.clone();
        let recording_id = sess.recording_id.clone();
        let page_id = sess.owner_page_id.clone();
        let workspace_id = self.workspace.id.clone();
        let created_at = sess.created_at.clone();
        let elapsed_ms = sess.elapsed_ms;
        let source = sess.source;
        let live_segments = sess.live_segments.clone();

        let manual_notes = self.collect_page_manual_notes(&page_id);
        let wake = self.recorder.wake.clone();

        let (tx, rx) = mpsc::channel();
        if let Some(sess) = &mut self.recorder.session {
            sess.finalize_rx = Some(rx);
        }

        std::thread::spawn(move || {
            let mut segments = live_segments;
            let mut final_duration = elapsed_ms;
            let (mic_wav, sys_wav) = if let Some(cap) = capture {
                let mic = cap.mic_wav.clone();
                let sys = cap.sys_wav.clone();
                cap.stop();
                for ev in cap.rx.iter() {
                    match ev {
                        LiveEvent::Segment {
                            id,
                            channel,
                            start_ms,
                            end_ms,
                            text,
                        } => {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                segments.push(TranscriptSegment {
                                    id,
                                    recording_id: recording_id.clone(),
                                    sort_order: segments.len() as i64,
                                    start_ms,
                                    end_ms,
                                    channel,
                                    text: trimmed.to_owned(),
                                });
                            }
                        }
                        LiveEvent::Stopped { duration_ms } => {
                            if duration_ms > 0 {
                                final_duration = duration_ms;
                            }
                            break;
                        }
                        _ => {}
                    }
                }
                cap.wait_finish();
                (mic, sys)
            } else {
                (std::path::PathBuf::new(), std::path::PathBuf::new())
            };

            segments.sort_by_key(|s| (s.start_ms, s.sort_order));
            let completed = finalize_recording(
                &data_dir,
                recording_id,
                page_id,
                workspace_id,
                created_at,
                final_duration,
                source,
                &mic_wav,
                &sys_wav,
                segments,
                &manual_notes,
            );
            let _ = tx.send(Ok(completed));
            if let Some(w) = wake {
                w();
            }
        });
    }

    pub fn recorder_dismiss(&mut self) {
        self.recorder.conflict_open = false;
        self.recorder.error = None;
        if let Some(mut sess) = self.recorder.session.take()
            && let Some(cap) = sess.capture.take()
        {
            cap.kill();
        }
        if self.recorder.sheet.open && self.recorder.sheet.recording_id.is_none() {
            self.recorder.sheet.open = false;
        }
    }

    pub fn toggle_transcript_sheet(&mut self) {
        if self.recorder.sheet.open {
            self.close_transcript_sheet();
            return;
        }
        let target_page = self
            .recorder
            .session
            .as_ref()
            .map(|s| s.owner_page_id.clone())
            .or_else(|| self.tab().map(|t| t.page.id.clone()));
        if let Some(page_id) = target_page {
            self.open_transcript_sheet(&page_id, None);
        }
    }

    /// Load all saved segments for a page in chronological order, plus total saved duration.
    fn load_page_saved_transcript(
        &self,
        page_id: &str,
    ) -> (Option<String>, Vec<TranscriptSegment>, u64) {
        let recordings = self.store.list_page_recordings(page_id).unwrap_or_default();
        let chosen_id = recordings.first().map(|r| r.id.clone());
        let mut combined_segments = Vec::new();
        let mut offset_ms = 0u64;
        for rec in recordings.iter().rev() {
            if let Ok(segs) = self.store.get_recording_segments(&rec.id) {
                for mut seg in segs {
                    seg.start_ms = seg.start_ms.saturating_add(offset_ms);
                    seg.end_ms = seg.end_ms.saturating_add(offset_ms);
                    combined_segments.push(seg);
                }
            }
            offset_ms = offset_ms.saturating_add(rec.duration_ms);
        }
        (chosen_id, combined_segments, offset_ms)
    }

    pub fn open_transcript_sheet(&mut self, page_id: &str, recording_id: Option<&str>) {
        self.recorder.sheet.open = true;
        self.recorder.sheet.page_id = Some(page_id.to_owned());

        let live_active = self.recorder.session.as_ref().is_some_and(|s| {
            s.owner_page_id == page_id
                && matches!(
                    s.phase,
                    RecorderPhase::Recording | RecorderPhase::Paused | RecorderPhase::Processing
                )
        });

        let (latest_id, saved_segments, prior_duration_ms) =
            self.load_page_saved_transcript(page_id);
        self.recorder.sheet.segments = saved_segments;
        self.recorder.sheet.prior_duration_ms = prior_duration_ms;

        if live_active && recording_id.is_none() {
            self.recorder.sheet.recording_id = None;
        } else {
            self.recorder.sheet.recording_id = recording_id.map(str::to_owned).or(latest_id);
        }
    }

    pub fn close_transcript_sheet(&mut self) {
        self.recorder.sheet.open = false;
    }

    /// Delete the page's transcript completely (all recording rows, segments, FTS entries, and Audio block).
    pub fn delete_current_sheet_recording(&mut self) {
        let Some(page_id) = self.recorder.sheet.page_id.clone() else {
            return;
        };
        let rec_ids: Vec<String> = self
            .store
            .list_page_recordings(&page_id)
            .unwrap_or_default()
            .into_iter()
            .map(|r| r.id)
            .collect();
        for rec_id in &rec_ids {
            self.delete_recording_data_only(&page_id, rec_id);
        }
        self.remove_all_audio_blocks_on_page(&page_id);
        self.close_transcript_sheet();
        self.recorder.sheet.recording_id = None;
        self.recorder.sheet.segments.clear();
        self.recorder.sheet.prior_duration_ms = 0;
    }

    /// Clean up a recording's SQLite rows and refresh any open Transcript sheet for `page_id`.
    pub fn delete_recording_data_only(&mut self, page_id: &str, recording_id: &str) {
        if let Err(err) = self.store.delete_recording(recording_id) {
            self.recorder.error = Some(format!("Could not delete recording: {err}"));
            return;
        }
        let rec_dir = self.path.join("attachments").join("recordings");
        let rec_id = recording_id.to_owned();
        std::thread::spawn(move || {
            for suffix in ["mic.wav", "sys.wav"] {
                let _ = std::fs::remove_file(rec_dir.join(format!("{rec_id}-{suffix}")));
            }
        });

        if self.recorder.sheet.open && self.recorder.sheet.page_id.as_deref() == Some(page_id) {
            let remaining = self.store.list_page_recordings(page_id).unwrap_or_default();
            if remaining.is_empty() {
                self.close_transcript_sheet();
                self.recorder.sheet.recording_id = None;
                self.recorder.sheet.segments.clear();
                self.recorder.sheet.prior_duration_ms = 0;
            } else {
                self.open_transcript_sheet(page_id, None);
            }
        }
    }

    /// Flush any dirty open tab or record peek matching `page_id` before reading/writing its blocks.
    fn flush_page_editors(&mut self, page_id: &str) {
        if self
            .record_peek
            .as_ref()
            .is_some_and(|peek| peek.page.id == page_id && peek.dirty_blocks)
        {
            self.save_peek_blocks();
        }
        let dirty_tabs: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(i, tab)| (tab.page.id == page_id && tab.dirty_blocks).then_some(i))
            .collect();
        if !dirty_tabs.is_empty() {
            let prev_active = self.active;
            for idx in dirty_tabs {
                self.active = idx;
                self.save_blocks();
            }
            self.active = prev_active.min(self.tabs.len().saturating_sub(1));
        }
    }

    /// Reload saved blocks into any open tab or record peek for `page_id`, preserving rich-text marks.
    fn sync_page_blocks_in_views(
        &mut self,
        page_id: &str,
        blocks: &[Block],
        clear_choosing_type: bool,
    ) {
        for tab in &mut self.tabs {
            if tab.page.id == page_id {
                if clear_choosing_type {
                    tab.choosing_type = false;
                }
                tab.saved_blocks = blocks.to_vec();
                tab.blocks = blocks
                    .iter()
                    .cloned()
                    .map(|b| {
                        let edit = crate::rich_text::load(&b);
                        EditableBlock { block: b, edit }
                    })
                    .collect();
                tab.dirty_blocks = false;
            }
        }
        if let Some(peek) = &mut self.record_peek
            && peek.page.id == page_id
        {
            peek.saved_blocks = blocks.to_vec();
            peek.blocks = blocks
                .iter()
                .cloned()
                .map(|b| {
                    let edit = crate::rich_text::load(&b);
                    EditableBlock { block: b, edit }
                })
                .collect();
            peek.dirty_blocks = false;
        }
    }

    fn remove_all_audio_blocks_on_page(&mut self, page_id: &str) {
        self.flush_page_editors(page_id);
        let Ok(mut blocks) = self.store.get_blocks(page_id) else {
            return;
        };
        let before = blocks.len();
        blocks.retain(|b| b.kind != BlockKind::Audio);
        if blocks.len() == before {
            return;
        }
        if blocks.is_empty() {
            blocks.push(Block::paragraph(page_id, "", 0));
        }
        for (i, b) in blocks.iter_mut().enumerate() {
            b.sort_order = i as i64;
        }
        if self.store.save_blocks(page_id, &blocks).is_err() {
            return;
        }
        self.sync_page_blocks_in_views(page_id, &blocks, false);
    }

    pub fn quote_transcript_segment(&mut self, segment_id: &str) {
        let Some(page_id) = self.recorder.sheet.page_id.clone() else {
            return;
        };
        let prior_offset = self.recorder.sheet.prior_duration_ms;
        let seg = self
            .recorder
            .sheet
            .segments
            .iter()
            .find(|s| s.id == segment_id)
            .map(|s| (s.text.clone(), s.start_ms))
            .or_else(|| {
                self.recorder.session.as_ref().and_then(|sess| {
                    sess.live_segments
                        .iter()
                        .find(|x| x.id == segment_id)
                        .map(|s| (s.text.clone(), s.start_ms.saturating_add(prior_offset)))
                })
            });
        let Some((seg_text, start_ms)) = seg else {
            return;
        };
        let ts = format_duration_ms(start_ms);
        let quote_text = format!("“{seg_text}” ({ts})");
        self.append_blocks_to_page(&page_id, vec![(BlockKind::Quote, quote_text)]);
    }

    fn collect_page_manual_notes(&self, page_id: &str) -> Vec<String> {
        if let Some(peek) = &self.record_peek
            && peek.page.id == page_id
        {
            return peek
                .blocks
                .iter()
                .filter(|b| b.block.kind != BlockKind::Audio)
                .map(|b| b.edit.text.trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect();
        }
        if let Some(tab) = self.tabs.iter().find(|t| t.page.id == page_id) {
            return tab
                .blocks
                .iter()
                .filter(|b| b.block.kind != BlockKind::Audio)
                .map(|b| b.edit.text.trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect();
        }
        self.store
            .get_blocks(page_id)
            .unwrap_or_default()
            .into_iter()
            .filter(|b| b.kind != BlockKind::Audio)
            .map(|b| b.text.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect()
    }

    fn append_blocks_to_page(&mut self, page_id: &str, new_items: Vec<(BlockKind, String)>) {
        let blocks = new_items
            .into_iter()
            .map(|(kind, text)| {
                let mut block = Block::paragraph(page_id, text, 0);
                block.kind = kind;
                block
            })
            .collect();
        self.append_raw_blocks_to_page(page_id, blocks);
    }

    fn append_raw_blocks_to_page(&mut self, page_id: &str, new_blocks: Vec<Block>) {
        if new_blocks.is_empty() {
            return;
        }
        self.flush_page_editors(page_id);
        let Ok(mut blocks) = self.store.get_blocks(page_id) else {
            return;
        };
        while blocks
            .last()
            .is_some_and(|b| b.kind == BlockKind::Paragraph && b.text.trim().is_empty())
        {
            blocks.pop();
        }
        let mut next_order = blocks.len() as i64;
        for mut block in new_blocks {
            block.page_id = page_id.to_owned();
            block.sort_order = next_order;
            blocks.push(block);
            next_order += 1;
        }
        if let Err(err) = self.store.save_blocks(page_id, &blocks) {
            self.recorder.error = Some(format!("Could not save extracted notes: {err}"));
            return;
        }
        self.sync_page_blocks_in_views(page_id, &blocks, true);
    }

    pub(crate) fn apply_completed_recording(&mut self, mut completed: CompletedRecording) {
        let page_id = completed.recording.page_id.clone();

        // Guard against pages trashed or removed while post-Stop transcription ran in the background.
        let page_live = self
            .store
            .get_page(&page_id)
            .ok()
            .flatten()
            .is_some_and(|p| p.deleted_at.is_none());
        if !page_live {
            self.recorder_dismiss();
            return;
        }

        // Enforce one continuous transcript per note:
        // - 0 existing recordings: insert fresh recording + segments.
        // - 1 existing recording (common re-record case): append ONLY the delta segments via
        //   append_recording_segments so existing transcript & FTS5 rows are untouched.
        // - >1 legacy recordings: one-time consolidation into the oldest canonical recording.
        let existing = self
            .store
            .list_page_recordings(&page_id)
            .unwrap_or_default();
        let (canonical_id, total_segment_count) = if existing.len() == 1 {
            let primary_id = existing[0].id.clone();
            match self.store.append_recording_segments(
                &primary_id,
                completed.recording.duration_ms,
                completed.recording.summary_applied,
                &completed.segments,
            ) {
                Ok(updated) => {
                    completed.recording = updated;
                    let total = self
                        .store
                        .get_recording_segments(&primary_id)
                        .map(|segs| segs.len())
                        .unwrap_or(completed.segments.len());
                    (primary_id, total)
                }
                Err(err) => {
                    self.recorder.error = Some(format!("Could not save transcript: {err}"));
                    if let Some(sess) = &mut self.recorder.session {
                        sess.phase = RecorderPhase::Done;
                    }
                    return;
                }
            }
        } else {
            let canonical_id = if existing.len() > 1 {
                let primary = existing.last().unwrap();
                let primary_id = primary.id.clone();
                let primary_created_at = primary.created_at.clone();
                let prior_summary_applied = existing.iter().any(|r| r.summary_applied);
                let mut merged_segments = Vec::new();
                let mut prior_duration_ms = 0u64;
                for rec in existing.iter().rev() {
                    if let Ok(segs) = self.store.get_recording_segments(&rec.id) {
                        for mut seg in segs {
                            seg.recording_id = primary_id.clone();
                            seg.start_ms = seg.start_ms.saturating_add(prior_duration_ms);
                            seg.end_ms = seg.end_ms.saturating_add(prior_duration_ms);
                            merged_segments.push(seg);
                        }
                    }
                    prior_duration_ms = prior_duration_ms.saturating_add(rec.duration_ms);
                }
                for mut seg in completed.segments {
                    seg.recording_id = primary_id.clone();
                    seg.start_ms = seg.start_ms.saturating_add(prior_duration_ms);
                    seg.end_ms = seg.end_ms.saturating_add(prior_duration_ms);
                    merged_segments.push(seg);
                }
                for (idx, seg) in merged_segments.iter_mut().enumerate() {
                    seg.sort_order = idx as i64;
                }
                completed.recording.id = primary_id.clone();
                completed.recording.created_at = primary_created_at;
                completed.recording.summary_applied |= prior_summary_applied;
                completed.recording.duration_ms =
                    prior_duration_ms.saturating_add(completed.recording.duration_ms);
                completed.segments = merged_segments;

                for rec in &existing {
                    if rec.id != primary_id {
                        let _ = self.store.delete_recording(&rec.id);
                    }
                }
                primary_id
            } else {
                completed.recording.id.clone()
            };

            if let Err(err) = self
                .store
                .save_recording(&completed.recording, &completed.segments)
            {
                self.recorder.error = Some(format!("Could not save transcript: {err}"));
                if let Some(sess) = &mut self.recorder.session {
                    sess.phase = RecorderPhase::Done;
                }
                return;
            }
            (canonical_id, completed.segments.len())
        };

        let audio_config = serde_json::json!({
            "recording_id": canonical_id,
            "duration_ms": completed.recording.duration_ms,
            "source": completed.recording.source.as_str(),
            "segment_count": total_segment_count,
            "stt_engine": completed.stt_engine,
            "created_at": completed.recording.created_at,
        });

        // Update the page's single Audio block in-place if one already exists; otherwise insert one.
        let updated_existing = self.upsert_page_audio_block(&page_id, audio_config.clone());
        let mut new_blocks = Vec::new();
        if !updated_existing {
            let mut audio_block = Block::paragraph(&page_id, "Transcript", 0);
            audio_block.kind = BlockKind::Audio;
            audio_block.config = audio_config;
            new_blocks.push(audio_block);
        }

        for (kind, text) in build_extracted_blocks(&completed.extracted) {
            let mut b = Block::paragraph(&page_id, text, 0);
            b.kind = kind;
            new_blocks.push(b);
        }
        if !new_blocks.is_empty() {
            self.append_raw_blocks_to_page(&page_id, new_blocks);
        }

        if let Some(sess) = &mut self.recorder.session {
            sess.live_segments.clear();
            sess.phase = RecorderPhase::Done;
            sess.elapsed_ms = completed.recording.duration_ms;
        }
        if self.recorder.sheet.open && self.recorder.sheet.page_id.as_deref() == Some(&page_id) {
            self.open_transcript_sheet(&page_id, Some(&canonical_id));
        }
    }

    /// Update the single `BlockKind::Audio` block on `page_id` in-place (deduplicating any legacy
    /// extra audio blocks on that page). Returns `true` if an existing Audio block was updated.
    fn upsert_page_audio_block(&mut self, page_id: &str, config: serde_json::Value) -> bool {
        self.flush_page_editors(page_id);
        let Ok(mut blocks) = self.store.get_blocks(page_id) else {
            return false;
        };
        let Some(first_idx) = blocks.iter().position(|b| b.kind == BlockKind::Audio) else {
            return false;
        };
        blocks[first_idx].config = config;
        let keep_id = blocks[first_idx].id.clone();
        blocks.retain(|b| b.kind != BlockKind::Audio || b.id == keep_id);
        for (i, b) in blocks.iter_mut().enumerate() {
            b.sort_order = i as i64;
        }
        if self.store.save_blocks(page_id, &blocks).is_err() {
            return false;
        }
        self.sync_page_blocks_in_views(page_id, &blocks, false);
        true
    }
}

fn build_extracted_blocks(extracted: &ExtractedNotes) -> Vec<(BlockKind, String)> {
    let mut out = Vec::new();
    for section in &extracted.sections {
        if section.bullets.is_empty() {
            continue;
        }
        if !section.heading.trim().is_empty() {
            out.push((BlockKind::Heading2, section.heading.trim().to_owned()));
        }
        for bullet in &section.bullets {
            if !bullet.trim().is_empty() {
                out.push((BlockKind::BulletedList, bullet.trim().to_owned()));
            }
        }
    }
    if !extracted.action_items.is_empty() {
        out.push((BlockKind::Heading2, "Next Steps".into()));
        for item in &extracted.action_items {
            if !item.trim().is_empty() {
                out.push((BlockKind::Todo, item.trim().to_owned()));
            }
        }
    }
    out
}

fn quantized_eq_level(mic: f32, sys: f32) -> u8 {
    (mic.max(sys).clamp(0.0, 1.0) * 12.0).round() as u8
}

pub fn poll(s: &mut State, _time: f64, tx: &mut Tx) -> bool {
    let mut changed = false;

    // 1. Drain Whisper Turbo model download events.
    let mut dl_events = Vec::new();
    if let Some(dl) = &s.recorder.model_download {
        while let Ok(ev) = dl.rx.try_recv() {
            dl_events.push(ev);
        }
    }
    if !dl_events.is_empty() {
        changed = true;
        let mut clear_dl = false;
        for ev in dl_events {
            match ev {
                DownloadEvent::Progress { percent, .. } => {
                    s.settings.whisper_downloading = true;
                    s.settings.whisper_progress = Some(percent);
                }
                DownloadEvent::Done(_) => {
                    s.settings.whisper_downloading = false;
                    s.settings.whisper_progress = None;
                    s.settings.whisper_installed = true;
                    s.settings.whisper_error = None;
                    s.settings.general_feedback =
                        Some("Whisper Large v3 Turbo installed and ready.");
                    clear_dl = true;
                }
                DownloadEvent::Failed(err) => {
                    s.settings.whisper_downloading = false;
                    s.settings.whisper_progress = None;
                    s.settings.whisper_error = Some(err);
                    clear_dl = true;
                }
                DownloadEvent::Cancelled => {
                    s.settings.whisper_downloading = false;
                    s.settings.whisper_progress = None;
                    clear_dl = true;
                }
            }
        }
        if clear_dl {
            s.recorder.model_download = None;
        }
    }

    // 1b. Check completion of off-thread Whisper Turbo model deletion.
    let remove_done = s
        .recorder
        .model_remove_rx
        .as_ref()
        .and_then(|rx| rx.try_recv().ok());
    if let Some(res) = remove_done {
        changed = true;
        s.recorder.model_remove_rx = None;
        match res {
            Ok(()) => {
                s.settings.whisper_installed = false;
                s.settings.whisper_error = None;
                s.settings.general_feedback =
                    Some("Whisper Turbo removed. Built-in Apple Speech remains available.");
            }
            Err(err) => {
                s.settings.whisper_installed = is_whisper_turbo_installed(&s.path);
                s.settings.whisper_error = Some(err);
            }
        }
    }

    // 2. Drain live capture events while recording.
    let mut live_events = Vec::new();
    if let Some(sess) = &s.recorder.session
        && let Some(cap) = &sess.capture
    {
        while let Ok(ev) = cap.rx.try_recv() {
            live_events.push(ev);
        }
    }
    if !live_events.is_empty() {
        if let Some(sess) = &mut s.recorder.session {
            for ev in live_events {
                match ev {
                    LiveEvent::Level {
                        mic,
                        sys,
                        elapsed_ms,
                    } => {
                        if sess.phase == RecorderPhase::Recording {
                            let prev_sec = sess.elapsed_ms / 1000;
                            let next_sec = elapsed_ms / 1000;
                            let prev_bar = quantized_eq_level(sess.mic_level, sess.sys_level);
                            let next_bar = quantized_eq_level(mic, sys);
                            sess.mic_level = mic;
                            sess.sys_level = sys;
                            sess.elapsed_ms = elapsed_ms;
                            if next_sec != prev_sec || next_bar != prev_bar {
                                changed = true;
                            }
                        }
                    }
                    LiveEvent::Partial {
                        channel,
                        start_ms,
                        text,
                    } => {
                        sess.live_partial = Some((channel, start_ms, text));
                        changed = true;
                    }
                    LiveEvent::Segment {
                        id,
                        channel,
                        start_ms,
                        end_ms,
                        text,
                    } => {
                        sess.live_partial = None;
                        sess.live_segments.push(TranscriptSegment {
                            id,
                            recording_id: sess.recording_id.clone(),
                            sort_order: sess.live_segments.len() as i64,
                            start_ms,
                            end_ms,
                            channel,
                            text,
                        });
                        changed = true;
                    }
                    LiveEvent::Status(msg) => {
                        sess.status_note = Some(msg);
                        changed = true;
                    }
                    LiveEvent::Error(msg) => {
                        s.recorder.error = Some(msg);
                        // If capture failed immediately at startup, exit Recording cleanly so the
                        // user can retry or dismiss instead of being stuck in a dead Recording pill.
                        if sess.phase == RecorderPhase::Recording && sess.elapsed_ms == 0 {
                            sess.phase = RecorderPhase::Ready;
                            if let Some(cap) = sess.capture.take() {
                                cap.kill();
                            }
                        }
                        changed = true;
                    }
                    LiveEvent::Stopped { duration_ms } => {
                        if duration_ms > 0 {
                            sess.elapsed_ms = duration_ms;
                        }
                        changed = true;
                    }
                }
            }
        }
    }

    // 3. Check completion of post-Stop finalization + extraction worker.
    let finished = s
        .recorder
        .session
        .as_mut()
        .and_then(|sess| sess.finalize_rx.as_ref()?.try_recv().ok());
    if let Some(result) = finished {
        changed = true;
        if let Some(sess) = &mut s.recorder.session {
            sess.finalize_rx = None;
        }
        match result {
            Ok(completed) => s.apply_completed_recording(completed),
            Err(err) => {
                s.recorder.error = Some(err);
                if let Some(sess) = &mut s.recorder.session {
                    sess.phase = RecorderPhase::Done;
                }
            }
        }
    }

    if changed {
        tx.instant();
    }
    changed
}
