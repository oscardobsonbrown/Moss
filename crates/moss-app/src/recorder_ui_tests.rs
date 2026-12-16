use super::*;
use crate::recorder::RecorderPhase;
use moss_audio::{CompletedRecording, ExtractedNotes, NoteSection};
use moss_core::recordings::{AudioSource, Recording, RecordingStatus, TranscriptSegment};

fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .iter()
        .find(|el| el.key.as_deref() == Some(key) && !el.exiting)
        .map(|el| el.target)
        .unwrap_or_else(|| panic!("missing element rect for {key}"))
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1. / 120.);
    }
}

#[test]
fn dropdown_record_persists_across_pages_and_sheet_never_reflows_or_pushes_pill() {
    let (mut s, path) = fixture();
    s.new_page(false, None);
    s.tabs[s.active].title.replace_text("Q4 Design Review");
    s.save_title();
    let page_a = s.tab().unwrap().page.id.clone();

    s.new_page(true, None);
    s.tabs[s.active].title.replace_text("Moss Roadmap");
    s.save_title();
    let page_b = s.tab().unwrap().page.id.clone();

    s.open_page(&page_a, false);

    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (1280., 820.),
        Env::default(),
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    rt.frame(0.02);

    assert!(rt.find("recorder-floating-pill").is_none());
    click(&mut rt, "page-actions");
    settle(&mut rt);
    assert!(rt.find("page-record").is_some());
    click(&mut rt, "page-record");
    settle(&mut rt);

    assert!(rt.find("recorder-floating-pill").is_some());
    assert!(rt.find("recorder-start-btn").is_some());
    assert!(rt.find("recorder-pill-owner-link").is_none());

    if let Some(sess) = &mut rt.state.recorder.session {
        sess.phase = RecorderPhase::Recording;
        sess.elapsed_ms = 14_000;
        sess.live_segments.push(TranscriptSegment {
            id: "seg-live-1".into(),
            recording_id: sess.recording_id.clone(),
            sort_order: 0,
            start_ms: 2_000,
            end_ms: 5_000,
            channel: 0,
            text: "Keep the transcript overlay on a separate layer.".into(),
        });
    }
    rt.invalidate();
    rt.frame(0.02);

    let doc_before = rect_of(&rt, &format!("document-{page_a}"));
    let pill_before = rect_of(&rt, "recorder-floating-pill");
    assert!(rt.find("recorder-pause-btn").is_some());
    assert!(rt.find("recorder-stop-btn").is_some());

    click(&mut rt, "recorder-transcript-btn");
    assert!(rt.find("transcript-overlay-sheet").is_some());
    let sheet_rect = rect_of(&rt, "transcript-overlay-sheet");
    let doc_after = rect_of(&rt, &format!("document-{page_a}"));
    let pill_after = rect_of(&rt, "recorder-floating-pill");

    assert!(
        (sheet_rect[1] - 40.0).abs() < 1.5,
        "sheet top: {:?}",
        sheet_rect
    );
    assert!(
        (sheet_rect[1] + sheet_rect[3] - 820.0).abs() < 1.5,
        "sheet bottom: {:?}",
        sheet_rect
    );
    assert!(
        (doc_before[0] - doc_after[0]).abs() < 0.5 && (doc_before[2] - doc_after[2]).abs() < 0.5,
        "document reflowed: before={doc_before:?} after={doc_after:?}"
    );
    assert!(
        (pill_before[0] - pill_after[0]).abs() < 0.5
            && (pill_before[2] - pill_after[2]).abs() < 0.5,
        "floating pill moved when sheet opened: before={pill_before:?} after={pill_after:?}"
    );

    rt.state.open_page(&page_b, false);
    rt.invalidate();
    rt.frame(0.02);
    assert!(rt.find("recorder-floating-pill").is_some());
    assert!(rt.find("recorder-pill-owner-link").is_some());

    click(&mut rt, "page-actions");
    settle(&mut rt);
    click(&mut rt, "page-record");
    settle(&mut rt);
    assert!(rt.state.recorder.conflict_open);
    assert!(rt.find("recorder-conflict-popup").is_some());
    assert_eq!(
        rt.state.recorder.session.as_ref().unwrap().owner_page_id,
        page_a
    );

    click(&mut rt, "recorder-conflict-jump");
    settle(&mut rt);
    assert_eq!(rt.state.tab().unwrap().page.id, page_a);
    assert!(!rt.state.recorder.conflict_open);

    // Dismiss session and verify /record slash command pulls up the recorder pill cleanly.
    rt.state.recorder_dismiss();
    rt.invalidate();
    rt.frame(0.02);
    assert!(rt.find("recorder-floating-pill").is_none());
    let matches = crate::block_commands::matches("record");
    assert_eq!(matches.first().map(|(k, _)| *k), Some(BlockKind::Audio));
    rt.state.apply_block_command(BlockKind::Audio);
    rt.invalidate();
    rt.frame(0.02);
    assert!(rt.find("recorder-floating-pill").is_some());

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn completed_recording_saves_audio_block_adaptive_notes_fts_and_quote() {
    let (mut s, path) = fixture();
    s.new_page(false, None);
    s.tabs[s.active].title.replace_text("Weekly Sync");
    s.save_title();
    let page_id = s.tab().unwrap().page.id.clone();
    let ws_id = s.workspace.id.clone();

    s.trigger_page_record();
    let rec_id = s.recorder.session.as_ref().unwrap().recording_id.clone();

    let seg_id = new_id();
    let created_first = now();
    let completed = CompletedRecording {
        recording: Recording {
            id: rec_id.clone(),
            page_id: page_id.clone(),
            workspace_id: ws_id.clone(),
            created_at: created_first.clone(),
            duration_ms: 24_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: true,
        },
        segments: vec![TranscriptSegment {
            id: seg_id.clone(),
            recording_id: rec_id.clone(),
            sort_order: 0,
            start_ms: 4_000,
            end_ms: 8_500,
            channel: 0,
            text: "Local audio search should find spoken phrases instantaneously.".into(),
        }],
        extracted: ExtractedNotes {
            sections: vec![NoteSection {
                heading: "Local audio search".into(),
                bullets: vec!["Spoken phrases are indexed in workspace search.".into()],
            }],
            action_items: vec!["Verify release packaging includes audio permissions.".into()],
            engine: "extractive_local".into(),
        },
        stt_engine: "whisper_turbo".into(),
    };

    s.apply_completed_recording(completed);
    assert_eq!(s.store.list_page_recordings(&page_id).unwrap().len(), 1);

    // Recording a second time on the same note appends into its single transcript, preserves
    // created_at and summary_applied, and keeps one Audio block.
    let seg2_id = new_id();
    let follow_up = CompletedRecording {
        recording: Recording {
            id: new_id(),
            page_id: page_id.clone(),
            workspace_id: ws_id.clone(),
            created_at: now(),
            duration_ms: 10_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: false,
        },
        segments: vec![TranscriptSegment {
            id: seg2_id,
            recording_id: String::new(),
            sort_order: 0,
            start_ms: 1_000,
            end_ms: 4_000,
            channel: 0,
            text: "Second pass appends cleanly into the single page transcript.".into(),
        }],
        extracted: ExtractedNotes::default(),
        stt_engine: "whisper_turbo".into(),
    };
    s.apply_completed_recording(follow_up);
    let recs_after = s.store.list_page_recordings(&page_id).unwrap();
    assert_eq!(recs_after.len(), 1);
    assert_eq!(recs_after[0].duration_ms, 34_000);
    assert_eq!(recs_after[0].created_at, created_first);
    assert!(recs_after[0].summary_applied);
    assert_eq!(s.store.get_recording_segments(&rec_id).unwrap().len(), 2);

    let saved_blocks = s.store.get_blocks(&page_id).unwrap();
    assert_eq!(
        saved_blocks
            .iter()
            .filter(|b| b.kind == BlockKind::Audio)
            .count(),
        1
    );
    let audio_block = saved_blocks
        .iter()
        .find(|b| b.kind == BlockKind::Audio)
        .expect("saved recording should insert a real BlockKind::Audio block");
    assert_eq!(
        audio_block.config["recording_id"].as_str(),
        Some(rec_id.as_str())
    );
    assert!(
        saved_blocks
            .iter()
            .any(|b| b.kind == BlockKind::Heading2 && b.text == "Local audio search")
    );
    assert!(saved_blocks.iter().any(|b| {
        b.kind == BlockKind::BulletedList
            && b.text == "Spoken phrases are indexed in workspace search."
    }));
    assert!(saved_blocks.iter().any(|b| {
        b.kind == BlockKind::Todo
            && b.text == "Verify release packaging includes audio permissions."
    }));

    let hits = s.store.search("instantaneously", Some(&ws_id), 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page_id, page_id);

    let audio_block_key = format!("audio-block-{}", audio_block.id);
    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (1280., 820.),
        Env::default(),
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    rt.frame(0.02);
    assert!(
        rt.find(&format!("saved-transcript-chip-{page_id}"))
            .is_none()
    );
    assert!(rt.find(&audio_block_key).is_some());
    click(&mut rt, &audio_block_key);
    assert!(rt.state.recorder.sheet.open);
    assert_eq!(
        rt.state.recorder.sheet.recording_id.as_deref(),
        Some(rec_id.as_str())
    );
    assert!(rt.find("transcript-overlay-sheet").is_some());

    rt.state.quote_transcript_segment(&seg_id);
    let blocks_after_quote = rt.state.store.get_blocks(&page_id).unwrap();
    assert!(blocks_after_quote.iter().any(|b| {
        b.kind == BlockKind::Quote
            && b.text.contains("spoken phrases instantaneously")
            && !b.text.contains("Speaker")
    }));

    // Delete the recording from the Transcript sheet top bar: removes DB rows, Audio block, and closes sheet
    // (while keeping any Quote block the user explicitly copied into the page).
    assert!(rt.find("transcript-sheet-delete").is_some());
    click(&mut rt, "transcript-sheet-delete");
    assert!(!rt.state.recorder.sheet.open);
    assert!(
        rt.state
            .store
            .list_page_recordings(&page_id)
            .unwrap()
            .is_empty()
    );
    assert!(
        rt.state
            .store
            .get_recording_segments(&rec_id)
            .unwrap()
            .is_empty()
    );
    assert!(
        !rt.state
            .store
            .get_blocks(&page_id)
            .unwrap()
            .iter()
            .any(|b| b.kind == BlockKind::Audio)
    );

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn transcript_input_and_settings_whisper_row_render_across_themes_and_scales() {
    for dark in [false, true] {
        for scale in [1., 2.] {
            let (mut s, path) = fixture();
            s.prefs.dark = Some(dark);
            s.new_page(false, None);
            let page_id = s.tab().unwrap().page.id.clone();
            let ws_id = s.workspace.id.clone();

            let rec = Recording {
                id: new_id(),
                page_id: page_id.clone(),
                workspace_id: ws_id.clone(),
                created_at: now(),
                duration_ms: 15_000,
                source: AudioSource::MicAndSystem,
                status: RecordingStatus::Saved,
                summary_applied: false,
            };
            let seg = TranscriptSegment {
                id: new_id(),
                recording_id: rec.id.clone(),
                sort_order: 0,
                start_ms: 1_000,
                end_ms: 3_500,
                channel: 0,
                text: "Verify input bounds at both scales.".into(),
            };
            s.store.save_recording(&rec, &[seg]).unwrap();
            s.open_transcript_sheet(&page_id, None);

            let mut rt = Runtime::with_text(
                s,
                ui::view,
                (1280., 820.),
                Env {
                    system_dark: dark,
                    scale,
                },
                rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
            );
            rt.frame(0.);
            rt.frame(0.02);

            let search_rect = rect_of(&rt, "transcript-search-input");
            assert!(
                (search_rect[3] - 32.0).abs() < 0.5,
                "search field height: {search_rect:?}"
            );

            rt.state.open_settings();
            rt.state
                .select_settings_section(crate::settings::SettingsSection::General);
            rt.invalidate();
            settle(&mut rt);

            assert!(rt.find("settings-whisper-download").is_some());

            drop(rt);
            std::fs::remove_dir_all(path).unwrap();
        }
    }
}

#[test]
fn recorder_preserves_rich_text_marks_and_handles_page_trash_and_rename() {
    let (mut s, path) = fixture();
    s.new_page(false, None);
    s.tabs[s.active].title.replace_text("Sprint Notes");
    s.save_title();
    let page_id = s.tab().unwrap().page.id.clone();
    let ws_id = s.workspace.id.clone();

    // Put a formatted (bold) block on the page.
    let mut rich_block = moss_core::Block::paragraph(&page_id, "Important bold text", 0);
    rich_block.config = serde_json::json!({
        "marks": [
            { "start": 0, "end": 9, "kind": "bold" }
        ]
    });
    s.store.save_blocks(&page_id, &[rich_block]).unwrap();
    s.open_page(&page_id, false);
    s.tabs[s.active].blocks = s
        .store
        .get_blocks(&page_id)
        .unwrap()
        .into_iter()
        .map(|b| {
            let edit = crate::rich_text::load(&b);
            crate::state::EditableBlock { block: b, edit }
        })
        .collect();
    assert!(!s.tabs[s.active].blocks[0].edit.marks().is_empty());

    s.trigger_page_record();
    // Renaming the owning page keeps the pill's owner title synchronized.
    s.tabs[s.active].title.replace_text("Renamed Sprint Notes");
    s.save_title();
    assert_eq!(
        s.recorder.session.as_ref().unwrap().owner_page_title,
        "Renamed Sprint Notes"
    );

    let rec_id = s.recorder.session.as_ref().unwrap().recording_id.clone();
    let seg_id = new_id();
    let completed = CompletedRecording {
        recording: Recording {
            id: rec_id.clone(),
            page_id: page_id.clone(),
            workspace_id: ws_id.clone(),
            created_at: now(),
            duration_ms: 8_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: false,
        },
        segments: vec![TranscriptSegment {
            id: seg_id.clone(),
            recording_id: rec_id.clone(),
            sort_order: 0,
            start_ms: 1_000,
            end_ms: 3_000,
            channel: 0,
            text: "Rich text marks must never be wiped.".into(),
        }],
        extracted: ExtractedNotes::default(),
        stt_engine: "whisper_turbo".into(),
    };
    s.apply_completed_recording(completed);
    // Verify the bold mark survived apply_completed_recording!
    assert!(
        !s.tabs[s.active].blocks[0].edit.marks().is_empty(),
        "bold mark on existing block must survive recording save"
    );

    s.open_transcript_sheet(&page_id, Some(&rec_id));
    s.quote_transcript_segment(&seg_id);
    assert!(
        !s.tabs[s.active].blocks[0].edit.marks().is_empty(),
        "bold mark on existing block must survive quoting a transcript line"
    );

    s.delete_current_sheet_recording();
    assert!(
        !s.tabs[s.active].blocks[0].edit.marks().is_empty(),
        "bold mark on existing block must survive deleting the transcript"
    );

    // Trashing the owning page must dismiss the session and close the sheet.
    s.recorder_dismiss();
    s.trigger_page_record();
    s.open_transcript_sheet(&page_id, None);
    assert!(s.recorder.session.is_some());
    assert!(s.recorder.sheet.open);
    assert!(s.trash_page_by_id(&page_id));
    assert!(s.recorder.session.is_none());
    assert!(!s.recorder.sheet.open);

    // A late-arriving recording completion for a trashed page must be discarded cleanly.
    let late = CompletedRecording {
        recording: Recording {
            id: new_id(),
            page_id: page_id.clone(),
            workspace_id: ws_id,
            created_at: now(),
            duration_ms: 5_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: false,
        },
        segments: vec![],
        extracted: ExtractedNotes::default(),
        stt_engine: "whisper_turbo".into(),
    };
    s.apply_completed_recording(late);
    assert!(s.store.list_page_recordings(&page_id).unwrap().is_empty());

    std::fs::remove_dir_all(path).unwrap();
}

fn rect_contains(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

#[test]
fn tab_indicator_dot_and_page_actions_pip_track_live_phases_only() {
    let (mut s, path) = fixture();
    s.new_page(false, None);
    let tab_a_idx = s.active;
    s.tabs[tab_a_idx].title.replace_text("Design Crit");
    s.save_title();
    s.tabs[tab_a_idx].page.icon = "🦊".into();
    let page_a = s.tabs[tab_a_idx].page.id.clone();

    s.new_page(false, None);
    let tab_b_idx = s.active;
    s.tabs[tab_b_idx].title.replace_text("Other Note");
    s.save_title();
    s.tabs[tab_b_idx].page.icon = "🌱".into();
    let page_b = s.tabs[tab_b_idx].page.id.clone();

    s.active = tab_a_idx;
    s.trigger_page_record();

    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (1280., 820.),
        Env::default(),
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    rt.frame(0.02);

    let tab_a_key = format!("tab-{tab_a_idx}");
    let tab_b_key = format!("tab-{tab_b_idx}");
    let cases = [
        (RecorderPhase::Ready, false, false, false),
        (RecorderPhase::Recording, true, false, true),
        (RecorderPhase::Paused, false, true, true),
        (RecorderPhase::Processing, false, false, false),
        (RecorderPhase::Done, false, false, false),
    ];

    let mut recording_tab_dot_fill = None;
    let mut paused_tab_dot_fill = None;
    let mut recording_pip_fill = None;
    let mut paused_pip_fill = None;

    for (phase, exp_rec, exp_paused, exp_live) in cases {
        rt.state.recorder.session.as_mut().unwrap().phase = phase;
        assert_eq!(
            rt.state.recorder.is_recording_on(&page_a),
            exp_rec,
            "is_recording_on({phase:?})"
        );
        assert_eq!(
            rt.state.recorder.is_paused_on(&page_a),
            exp_paused,
            "is_paused_on({phase:?})"
        );
        assert_eq!(
            rt.state.recorder.is_live_on(&page_a),
            exp_live,
            "is_live_on({phase:?})"
        );
        assert!(!rt.state.recorder.is_recording_on(&page_b));
        assert!(!rt.state.recorder.is_paused_on(&page_b));
        assert!(!rt.state.recorder.is_live_on(&page_b));

        rt.invalidate();
        rt.frame(0.02);

        let elements = rt.elements();
        let tab_a_rect = rect_of(&rt, &tab_a_key);
        let tab_b_rect = rect_of(&rt, &tab_b_key);
        let actions_rect = rect_of(&rt, "page-actions");

        let tab_a_has_icon = elements.iter().any(|e| {
            !e.exiting && e.text.as_deref() == Some("🦊") && rect_contains(tab_a_rect, e.target)
        });
        let tab_b_has_icon = elements.iter().any(|e| {
            !e.exiting && e.text.as_deref() == Some("🌱") && rect_contains(tab_b_rect, e.target)
        });
        let tab_a_dot = elements.iter().find(|e| {
            !e.exiting
                && (e.target[2] - 7.0).abs() < 0.2
                && (e.target[3] - 7.0).abs() < 0.2
                && (e.radius - 3.5).abs() < 0.2
                && rect_contains(tab_a_rect, e.target)
        });
        let actions_pip = elements.iter().find(|e| {
            !e.exiting
                && (e.target[2] - 6.0).abs() < 0.2
                && (e.target[3] - 6.0).abs() < 0.2
                && (e.radius - 3.0).abs() < 0.2
                && rect_contains(actions_rect, e.target)
        });

        assert!(
            tab_b_has_icon,
            "non-owner tab must keep its icon in {phase:?}"
        );
        if exp_live {
            assert!(
                !tab_a_has_icon,
                "owner tab icon should be replaced by live dot in {phase:?}"
            );
            let dot = tab_a_dot.unwrap_or_else(|| panic!("missing tab dot in {phase:?}"));
            let pip =
                actions_pip.unwrap_or_else(|| panic!("missing page-actions pip in {phase:?}"));
            if phase == RecorderPhase::Recording {
                recording_tab_dot_fill = Some(dot.fill);
                recording_pip_fill = Some(pip.fill);
            } else {
                paused_tab_dot_fill = Some(dot.fill);
                paused_pip_fill = Some(pip.fill);
            }
        } else {
            assert!(tab_a_has_icon, "owner tab must keep page icon in {phase:?}");
            assert!(
                tab_a_dot.is_none(),
                "owner tab must not render live dot in {phase:?}"
            );
            assert!(
                actions_pip.is_none(),
                "page-actions must not render live pip in {phase:?}"
            );
        }
    }

    assert_ne!(
        recording_tab_dot_fill, paused_tab_dot_fill,
        "recording and paused tab dot colors should differ"
    );
    assert_ne!(
        recording_pip_fill, paused_pip_fill,
        "recording and paused page-actions pip colors should differ"
    );

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn floating_pill_centers_with_comments_panel_and_stays_stationary_for_transcript_sheet() {
    let (mut s, path) = fixture();
    s.new_page(false, None);
    let page_id = s.tab().unwrap().page.id.clone();
    s.trigger_page_record();

    let win_w = 1280.0_f32;
    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (win_w, 820.),
        Env::default(),
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    settle(&mut rt);

    let sidebar_w = rt.state.sidebar_width(win_w);
    let pill_plain = rect_of(&rt, "recorder-floating-pill");
    let plain_center = pill_plain[0] + pill_plain[2] / 2.0;
    let expected_plain_center = (sidebar_w + win_w) / 2.0;
    assert!(
        (plain_center - expected_plain_center).abs() < 1.0,
        "baseline pill center {plain_center} != expected {expected_plain_center}"
    );

    // Open Comments panel: editor shrinks on the right, so the pill re-centers over the reduced editor.
    rt.state.open_comments(&page_id, None);
    rt.invalidate();
    settle(&mut rt);

    let comments_w = 300.0_f32.min(((win_w - sidebar_w) * 0.4).max(0.0));
    let pill_comments = rect_of(&rt, "recorder-floating-pill");
    let comments_center = pill_comments[0] + pill_comments[2] / 2.0;
    let expected_comments_center = (sidebar_w + (win_w - comments_w)) / 2.0;
    assert!(
        (comments_center - expected_comments_center).abs() < 1.0,
        "comments pill center {comments_center} != expected {expected_comments_center}"
    );
    assert!(
        comments_center < plain_center - 50.0,
        "pill should shift left when Comments panel opens: plain={plain_center}, comments={comments_center}"
    );

    // Now open the overlay Transcript sheet: floating pill must stay 100% stationary (0 px shift).
    rt.state.open_transcript_sheet(&page_id, None);
    rt.invalidate();
    settle(&mut rt);
    assert!(rt.find("transcript-overlay-sheet").is_some());

    let pill_with_sheet = rect_of(&rt, "recorder-floating-pill");
    assert!(
        (pill_with_sheet[0] - pill_comments[0]).abs() < 0.01
            && (pill_with_sheet[2] - pill_comments[2]).abs() < 0.01,
        "floating pill shifted when Transcript sheet opened: before={pill_comments:?} after={pill_with_sheet:?}"
    );

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn slash_record_from_record_peek_targets_peeked_record_page() {
    let (mut s, path) = fixture();
    s.new_page(true, None);
    let db_page_id = s.tab().unwrap().page.id.clone();
    let db = s.tab().unwrap().database.clone().unwrap();
    let record = s
        .store
        .create_record(&db.id, "Sprint Standup", &Default::default())
        .unwrap();

    s.open_database_record(&db.id, &record.id, "side");
    let peek = s.record_peek.as_mut().unwrap();
    let peek_page_id = peek.page.id.clone();
    let peek_block_id = peek.blocks[0].block.id.clone();
    assert_ne!(peek_page_id, db_page_id);
    peek.blocks[0].edit.focused = true;

    s.open_peek_block_commands(
        &peek_block_id,
        "peek-anchor",
        crate::block_commands::BlockCommandMode::Slash,
    );
    s.block_command_search.replace_text("record");
    s.submit_block_command();

    assert!(s.block_commands.is_none());
    let sess = s
        .recorder
        .session
        .as_ref()
        .expect("slash /record in Record Peek should open a recorder session");
    assert_eq!(sess.owner_page_id, peek_page_id);
    assert_ne!(sess.owner_page_id, db_page_id);
    assert_eq!(sess.owner_page_title, "Sprint Standup");

    drop(s);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn audio_block_cannot_be_duplicated_or_changed_to_another_kind() {
    let (mut s, path) = fixture();
    s.new_page(false, None);
    let page_id = s.tab().unwrap().page.id.clone();
    let ws_id = s.workspace.id.clone();

    s.trigger_page_record();
    let rec_id = s.recorder.session.as_ref().unwrap().recording_id.clone();
    s.apply_completed_recording(CompletedRecording {
        recording: Recording {
            id: rec_id.clone(),
            page_id: page_id.clone(),
            workspace_id: ws_id,
            created_at: now(),
            duration_ms: 12_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: false,
        },
        segments: vec![TranscriptSegment {
            id: new_id(),
            recording_id: rec_id,
            sort_order: 0,
            start_ms: 1_000,
            end_ms: 3_000,
            channel: 0,
            text: "Audio blocks are unique per note.".into(),
        }],
        extracted: ExtractedNotes::default(),
        stt_engine: "whisper_turbo".into(),
    });

    let audio_block_id = s
        .tab()
        .unwrap()
        .blocks
        .iter()
        .find(|b| b.block.kind == BlockKind::Audio)
        .expect("Audio block should exist")
        .block
        .id
        .clone();

    // Attempt to duplicate the Audio block via BlockCommandMode::Change.
    s.open_block_commands(
        &audio_block_id,
        "block-menu-0",
        crate::block_commands::BlockCommandMode::Change,
    );
    s.block_command_action(true);
    assert!(
        s.block_commands
            .as_ref()
            .and_then(|m| m.error.as_deref())
            .is_some(),
        "duplicating an Audio block must set menu.error"
    );
    assert_eq!(
        s.tab()
            .unwrap()
            .blocks
            .iter()
            .filter(|b| b.block.kind == BlockKind::Audio)
            .count(),
        1
    );
    assert_eq!(
        s.store
            .get_blocks(&page_id)
            .unwrap()
            .iter()
            .filter(|b| b.kind == BlockKind::Audio)
            .count(),
        1
    );

    // Attempt to change the Audio block into a Paragraph.
    s.open_block_commands(
        &audio_block_id,
        "block-menu-0",
        crate::block_commands::BlockCommandMode::Change,
    );
    s.apply_block_command(BlockKind::Paragraph);
    assert!(
        s.block_commands
            .as_ref()
            .and_then(|m| m.error.as_deref())
            .is_some(),
        "changing an Audio block to Paragraph must set menu.error"
    );
    assert_eq!(
        s.tab()
            .unwrap()
            .blocks
            .iter()
            .find(|b| b.block.id == audio_block_id)
            .unwrap()
            .block
            .kind,
        BlockKind::Audio
    );
    assert_eq!(
        s.store
            .get_blocks(&page_id)
            .unwrap()
            .iter()
            .find(|b| b.id == audio_block_id)
            .unwrap()
            .kind,
        BlockKind::Audio
    );

    drop(s);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn processing_pill_cancel_and_live_rerecord_continuity_in_transcript_sheet() {
    let (mut s, path) = fixture();
    s.new_page(false, None);
    let page_id = s.tab().unwrap().page.id.clone();
    let ws_id = s.workspace.id.clone();

    // Part 1: Processing pill exposes cancel (×) and clicking it cancels cleanly.
    s.trigger_page_record();
    s.recorder.session.as_mut().unwrap().phase = RecorderPhase::Processing;
    s.open_transcript_sheet(&page_id, None);
    assert!(s.recorder.sheet.open);
    assert!(s.recorder.sheet.recording_id.is_none());

    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (1280., 820.),
        Env::default(),
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    rt.frame(0.02);

    assert!(rt.find("recorder-dismiss-btn").is_some());
    click(&mut rt, "recorder-dismiss-btn");
    assert!(rt.state.recorder.session.is_none());
    assert!(rt.find("recorder-floating-pill").is_none());
    assert!(!rt.state.recorder.sheet.open);

    // Part 2: Starting a live re-recording on a page with an existing saved transcript keeps prior
    // saved turns visible in the open Transcript sheet alongside incoming live_segments with offset timestamps.
    let saved_rec_id = new_id();
    let prior_seg_id = new_id();
    rt.state.apply_completed_recording(CompletedRecording {
        recording: Recording {
            id: saved_rec_id.clone(),
            page_id: page_id.clone(),
            workspace_id: ws_id,
            created_at: now(),
            duration_ms: 20_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: false,
        },
        segments: vec![TranscriptSegment {
            id: prior_seg_id.clone(),
            recording_id: saved_rec_id.clone(),
            sort_order: 0,
            start_ms: 3_000,
            end_ms: 6_000,
            channel: 0,
            text: "Prior saved turn stays visible.".into(),
        }],
        extracted: ExtractedNotes::default(),
        stt_engine: "whisper_turbo".into(),
    });

    rt.state.trigger_page_record();
    let live_seg_id = new_id();
    if let Some(sess) = &mut rt.state.recorder.session {
        sess.phase = RecorderPhase::Recording;
        sess.elapsed_ms = 9_000;
        sess.live_segments.push(TranscriptSegment {
            id: live_seg_id.clone(),
            recording_id: sess.recording_id.clone(),
            sort_order: 0,
            start_ms: 4_000,
            end_ms: 6_500,
            channel: 0,
            text: "Incoming live turn continues timeline.".into(),
        });
        sess.live_partial = Some((0, 7_000, "Ongoing live caption".into()));
    }
    rt.state.open_transcript_sheet(&page_id, None);
    assert_eq!(rt.state.recorder.sheet.prior_duration_ms, 20_000);
    assert!(rt.state.recorder.sheet.recording_id.is_none());
    assert_eq!(rt.state.recorder.sheet.segments.len(), 1);

    rt.invalidate();
    rt.frame(0.02);

    assert!(rt.find(&format!("tx-seg-{prior_seg_id}")).is_some());
    assert!(rt.find(&format!("tx-seg-{live_seg_id}")).is_some());
    assert!(rt.find("tx-live-partial").is_some());

    let sheet_rect = rect_of(&rt, "transcript-overlay-sheet");
    let sheet_texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && rect_contains(sheet_rect, e.target))
        .filter_map(|e| e.text)
        .collect();
    assert!(
        sheet_texts.iter().any(|t| t == "00:03"),
        "expected prior turn timestamp 00:03 in {sheet_texts:?}"
    );
    assert!(
        sheet_texts.iter().any(|t| t == "00:24"),
        "expected offset live turn timestamp 00:24 in {sheet_texts:?}"
    );
    assert!(
        sheet_texts.iter().any(|t| t == "00:27"),
        "expected offset live partial timestamp 00:27 in {sheet_texts:?}"
    );

    // Quoting a live re-record segment preserves the offset timestamp.
    rt.state.quote_transcript_segment(&live_seg_id);
    let blocks = rt.state.store.get_blocks(&page_id).unwrap();
    assert!(blocks.iter().any(|b| {
        b.kind == BlockKind::Quote
            && b.text.contains("Incoming live turn continues timeline.")
            && b.text.contains("(00:24)")
    }));

    // Verify residual WAV cleanup in delete_recording_data_only removes files asynchronously.
    let rec_dir = path.join("attachments").join("recordings");
    std::fs::create_dir_all(&rec_dir).unwrap();
    let mic_wav = rec_dir.join(format!("{saved_rec_id}-mic.wav"));
    let sys_wav = rec_dir.join(format!("{saved_rec_id}-sys.wav"));
    std::fs::write(&mic_wav, b"stub").unwrap();
    std::fs::write(&sys_wav, b"stub").unwrap();
    rt.state.delete_recording_data_only(&page_id, &saved_rec_id);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while (mic_wav.exists() || sys_wav.exists()) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!mic_wav.exists() && !sys_wav.exists());

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
#[ignore = "renders visual review PNGs to /tmp/moss-recorder-review"]
fn render_recorder_sidebar_snapshots() {
    use rune::render::{Offscreen, Renderer, write_png};
    let out = std::path::Path::new("/tmp/moss-recorder-review");
    std::fs::create_dir_all(out).unwrap();
    let gpu = rune::render::Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT);

    for (name, dark) in [
        ("transcript-sidebar-dark", true),
        ("transcript-sidebar-light", false),
    ] {
        let (mut s, path) = fixture();
        s.prefs.dark = Some(dark);
        s.new_page(false, None);
        s.tabs[s.active].title.replace_text("Q4 Design Review");
        s.save_title();
        let page_id = s.tab().unwrap().page.id.clone();
        let ws_id = s.workspace.id.clone();

        s.trigger_page_record();
        let rec_id = s.recorder.session.as_ref().unwrap().recording_id.clone();

        let completed = CompletedRecording {
            recording: Recording {
                id: rec_id.clone(),
                page_id: page_id.clone(),
                workspace_id: ws_id.clone(),
                created_at: now(),
                duration_ms: 252_000,
                source: AudioSource::MicAndSystem,
                status: RecordingStatus::Saved,
                summary_applied: true,
            },
            segments: vec![
                TranscriptSegment {
                    id: new_id(),
                    recording_id: rec_id.clone(),
                    sort_order: 0,
                    start_ms: 2_000,
                    end_ms: 6_000,
                    channel: 1,
                    text: "We agreed to move the macOS v1 launch to next Tuesday so QA has an extra day.".into(),
                },
                TranscriptSegment {
                    id: new_id(),
                    recording_id: rec_id.clone(),
                    sort_order: 1,
                    start_ms: 9_000,
                    end_ms: 14_000,
                    channel: 0,
                    text: "Good call. Page open stayed at 0.02 ms across 100k pages in our release benchmark.".into(),
                },
                TranscriptSegment {
                    id: new_id(),
                    recording_id: rec_id.clone(),
                    sort_order: 2,
                    start_ms: 17_000,
                    end_ms: 22_000,
                    channel: 1,
                    text: "Let's keep saved recordings as ordinary blocks inside the page instead of a header chip.".into(),
                },
                TranscriptSegment {
                    id: new_id(),
                    recording_id: rec_id.clone(),
                    sort_order: 3,
                    start_ms: 25_000,
                    end_ms: 30_000,
                    channel: 0,
                    text: "I'll update the release notes and cut the signed DMG by Monday afternoon.".into(),
                },
            ],
            extracted: ExtractedNotes {
                sections: vec![
                    NoteSection {
                        heading: "Launch timeline".into(),
                        bullets: vec![
                            "Move macOS v1 launch to next Tuesday to give QA extra time.".into(),
                        ],
                    },
                    NoteSection {
                        heading: "Performance".into(),
                        bullets: vec![
                            "Page open stayed at 0.02 ms across 100k pages in the release benchmark.".into(),
                        ],
                    },
                    NoteSection {
                        heading: "Recording storage".into(),
                        bullets: vec![
                            "Keep saved recordings as ordinary blocks inside the page instead of a header chip.".into(),
                        ],
                    },
                ],
                action_items: vec![
                    "Update release notes".into(),
                    "Cut signed DMG by Monday afternoon".into(),
                ],
                engine: "foundation_models".into(),
            },
            stt_engine: "whisper_turbo".into(),
        };
        s.apply_completed_recording(completed);
        s.open_transcript_sheet(&page_id, Some(&rec_id));

        let mut rt = Runtime::with_text(
            s,
            ui::view,
            (1280., 800.),
            Env {
                system_dark: dark,
                scale: 2.,
            },
            rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
        );
        rt.frame(0.);
        settle(&mut rt);

        let target = Offscreen::new(&gpu.device, 2560, 1600);
        renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
        renderer.prepare(
            &gpu.device,
            &gpu.queue,
            &mut rt.text.atlas,
            &rt.instances,
            (2560, 1600),
        );
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        renderer.draw(&mut encoder, &target.view, rt.clear_color());
        target.copy(&mut encoder);
        gpu.queue.submit(Some(encoder.finish()));
        write_png(
            &out.join(format!("{name}.png")),
            2560,
            1600,
            &target.read(&gpu.device),
        )
        .unwrap();

        drop(rt);
        std::fs::remove_dir_all(path).unwrap();
    }
}
