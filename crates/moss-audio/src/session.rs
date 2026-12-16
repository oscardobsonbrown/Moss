use crate::extract::{ExtractedNotes, extract_notes};
use crate::models::{is_whisper_turbo_installed, whisper_turbo_path};
use crate::whisper_stt::transcribe_wavs_whisper;
use moss_core::new_id;
use moss_core::recordings::{AudioSource, Recording, RecordingStatus, TranscriptSegment};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver},
};
use std::time::{Duration, Instant};

const APPLE_STT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub enum LiveEvent {
    Level {
        mic: f32,
        sys: f32,
        elapsed_ms: u64,
    },
    Partial {
        channel: u8,
        start_ms: u64,
        text: String,
    },
    Segment {
        id: String,
        channel: u8,
        start_ms: u64,
        end_ms: u64,
        text: String,
    },
    Status(String),
    Error(String),
    Stopped {
        duration_ms: u64,
    },
}

#[derive(Clone, Debug)]
pub struct CompletedRecording {
    pub recording: Recording,
    pub segments: Vec<TranscriptSegment>,
    pub extracted: ExtractedNotes,
    /// Which local transcription engine produced the final transcript ("whisper_turbo", "apple_speech", or "live").
    pub stt_engine: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum HelperEvent {
    Level {
        mic: f32,
        sys: f32,
        elapsed_ms: u64,
    },
    Partial {
        channel: u8,
        start_ms: u64,
        text: String,
    },
    Segment {
        channel: u8,
        start_ms: u64,
        end_ms: u64,
        text: String,
    },
    Status {
        message: String,
    },
    Error {
        message: String,
    },
    Stopped {
        duration_ms: u64,
    },
}

#[derive(Serialize)]
struct HelperCmd<'a> {
    cmd: &'a str,
}

/// Locate the compiled `moss-audio-helper` macOS native binary.
pub fn locate_helper() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("MOSS_AUDIO_HELPER") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("moss-audio-helper");
        if sibling.is_file() {
            return Some(sibling);
        }
        if let Some(parent) = dir.parent() {
            let target_sibling = parent.join("moss-audio-helper");
            if target_sibling.is_file() {
                return Some(target_sibling);
            }
        }
    }
    if let Some(compiled) = option_env!("MOSS_AUDIO_HELPER_PATH") {
        let p = PathBuf::from(compiled);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Remove leftover temporary `.wav` files from interrupted recordings off-thread.
pub fn cleanup_stale_wavs(recordings_dir: PathBuf) {
    std::thread::spawn(move || {
        if let Ok(entries) = std::fs::read_dir(recordings_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("wav") {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    });
}

pub struct LiveCaptureHandle {
    pub recording_id: String,
    pub mic_wav: PathBuf,
    pub sys_wav: PathBuf,
    pub source: AudioSource,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
    pub rx: Receiver<LiveEvent>,
}

impl LiveCaptureHandle {
    pub fn start(
        recordings_dir: &Path,
        recording_id: String,
        source: AudioSource,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        let helper = locate_helper()
            .ok_or_else(|| "Audio capture helper is not available on this platform.".to_owned())?;
        std::fs::create_dir_all(recordings_dir)
            .map_err(|e| format!("Could not create recordings folder: {e}"))?;
        let mic_wav = recordings_dir.join(format!("{recording_id}-mic.wav"));
        let sys_wav = recordings_dir.join(format!("{recording_id}-sys.wav"));

        let source_arg = match source {
            AudioSource::MicAndSystem => "both",
            AudioSource::MicOnly => "mic",
        };
        let mut child = Command::new(&helper)
            .arg("record")
            .arg("--source")
            .arg(source_arg)
            .arg("--mic-wav")
            .arg(&mic_wav)
            .arg("--sys-wav")
            .arg(&sys_wav)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not launch audio helper: {e}"))?;

        let stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Audio helper stdout unavailable.".to_owned())?;
        let (tx, rx) = mpsc::channel();

        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(ev) = serde_json::from_str::<HelperEvent>(trimmed) else {
                    continue;
                };
                let mapped = match ev {
                    HelperEvent::Level {
                        mic,
                        sys,
                        elapsed_ms,
                    } => LiveEvent::Level {
                        mic,
                        sys,
                        elapsed_ms,
                    },
                    HelperEvent::Partial {
                        channel,
                        start_ms,
                        text,
                    } => LiveEvent::Partial {
                        channel,
                        start_ms,
                        text,
                    },
                    HelperEvent::Segment {
                        channel,
                        start_ms,
                        end_ms,
                        text,
                    } => LiveEvent::Segment {
                        id: new_id(),
                        channel,
                        start_ms,
                        end_ms,
                        text,
                    },
                    HelperEvent::Status { message } => LiveEvent::Status(message),
                    HelperEvent::Error { message } => LiveEvent::Error(message),
                    HelperEvent::Stopped { duration_ms } => LiveEvent::Stopped { duration_ms },
                };
                if tx.send(mapped).is_err() {
                    break;
                }
                if let Some(w) = &wake {
                    w();
                }
            }
        });

        Ok(Self {
            recording_id,
            mic_wav,
            sys_wav,
            source,
            stdin: Arc::new(Mutex::new(stdin)),
            child: Arc::new(Mutex::new(Some(child))),
            rx,
        })
    }

    fn send_cmd(&self, cmd: &str) {
        if let Ok(mut guard) = self.stdin.lock()
            && let Some(stdin) = guard.as_mut()
            && let Ok(json) = serde_json::to_string(&HelperCmd { cmd })
        {
            let _ = writeln!(stdin, "{json}");
            let _ = stdin.flush();
        }
    }

    pub fn pause(&self) {
        self.send_cmd("pause");
    }

    pub fn resume(&self) {
        self.send_cmd("resume");
    }

    pub fn stop(&self) {
        self.send_cmd("stop");
        if let Ok(mut guard) = self.stdin.lock() {
            *guard = None;
        }
    }

    pub fn wait_finish(&self) {
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.wait();
        }
    }

    /// Non-blocking termination: sends SIGKILL immediately, then reaps the child
    /// and deletes temp WAV files on a detached background thread.
    pub fn kill(&self) {
        if let Ok(mut guard) = self.stdin.lock() {
            *guard = None;
        }
        let mut child = self.child.lock().ok().and_then(|mut g| g.take());
        if let Some(c) = child.as_mut() {
            let _ = c.kill();
        }
        let mic = self.mic_wav.clone();
        let sys = self.sys_wav.clone();
        let _ = std::thread::Builder::new()
            .name("moss-audio-kill".into())
            .spawn(move || {
                if let Some(mut c) = child {
                    let _ = c.wait();
                }
                let _ = std::fs::remove_file(mic);
                let _ = std::fs::remove_file(sys);
            });
    }
}

impl Drop for LiveCaptureHandle {
    fn drop(&mut self) {
        // Only reap & delete WAVs if the child was not already waited on cleanly by finalize_recording.
        if self.child.lock().ok().is_some_and(|g| g.is_some()) {
            self.kill();
        }
    }
}

#[derive(Deserialize)]
struct HelperTranscribeOutput {
    #[serde(default)]
    segments: Vec<HelperTranscribeSegment>,
}

#[derive(Deserialize)]
struct HelperTranscribeSegment {
    channel: u8,
    start_ms: u64,
    end_ms: u64,
    text: String,
}

/// Built-in Apple SpeechAnalyzer fallback when Whisper Turbo is not downloaded yet.
pub fn transcribe_wavs_apple(
    helper: &Path,
    recording_id: &str,
    source: AudioSource,
    mic_wav: &Path,
    sys_wav: &Path,
) -> Option<Vec<TranscriptSegment>> {
    if !helper.is_file() {
        return None;
    }
    let has_mic = mic_wav.is_file();
    let has_sys = source == AudioSource::MicAndSystem && sys_wav.is_file();
    if !has_mic && !has_sys {
        return None;
    }
    let mut cmd = Command::new(helper);
    cmd.arg("transcribe");
    if has_mic {
        cmd.arg("--mic-wav").arg(mic_wav);
    }
    if has_sys {
        cmd.arg("--sys-wav").arg(sys_wav);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });

    let deadline = Instant::now() + APPLE_STT_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let out_bytes = reader.join().ok()?;
    let parsed: HelperTranscribeOutput = serde_json::from_slice(&out_bytes).ok()?;
    let segments: Vec<TranscriptSegment> = parsed
        .segments
        .into_iter()
        .enumerate()
        .filter_map(|(idx, seg)| {
            let text = seg.text.trim().to_owned();
            if text.is_empty() {
                return None;
            }
            Some(TranscriptSegment {
                id: new_id(),
                recording_id: recording_id.to_owned(),
                sort_order: idx as i64,
                start_ms: seg.start_ms,
                end_ms: seg.end_ms.max(seg.start_ms + 250),
                channel: seg.channel,
                text,
            })
        })
        .collect();
    if segments.is_empty() {
        None
    } else {
        Some(segments)
    }
}

/// Remove speakerphone echo duplicates on Channel 0 (mic) when Channel 1 (Mac speakers)
/// already captured the same spoken words within ±1.5 seconds.
pub fn dedupe_mic_echo(segments: &mut Vec<TranscriptSegment>) {
    let sys_turns: Vec<(u64, u64, HashSet<String>)> = segments
        .iter()
        .filter(|s| s.channel == 1)
        .map(|s| (s.start_ms, s.end_ms, normalized_words(&s.text)))
        .filter(|(_, _, words)| !words.is_empty())
        .collect();
    if sys_turns.is_empty() {
        return;
    }
    segments.retain(|seg| {
        if seg.channel != 0 {
            return true;
        }
        let mic_words = normalized_words(&seg.text);
        if mic_words.is_empty() {
            return true;
        }
        for (s_start, s_end, sys_words) in &sys_turns {
            let overlaps = seg.end_ms.saturating_add(1500) >= *s_start
                && seg.start_ms <= s_end.saturating_add(1500);
            if !overlaps {
                continue;
            }
            let shared = mic_words.intersection(sys_words).count();
            let overlap_ratio = shared as f32 / mic_words.len() as f32;
            if overlap_ratio >= 0.60 {
                return false;
            }
        }
        true
    });
    for (idx, seg) in segments.iter_mut().enumerate() {
        seg.sort_order = idx as i64;
    }
}

fn normalized_words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.len() >= 2)
        .collect()
}

/// Post-Stop background pipeline:
/// 1. Transcribes temporary WAVs with local Whisper Large v3 Turbo (Metal GPU) when installed,
///    falling back to built-in Apple SpeechAnalyzer or live segments.
/// 2. Deletes temporary WAV files immediately after transcription (zero leaked disk space).
/// 3. Removes speakerphone echo duplicates between Mac speakers and mic.
/// 4. Runs adaptive local note extraction (Apple FoundationModels -> deterministic fallback).
#[allow(clippy::too_many_arguments)]
pub fn finalize_recording(
    data_dir: &Path,
    recording_id: String,
    page_id: String,
    workspace_id: String,
    created_at: String,
    duration_ms: u64,
    source: AudioSource,
    mic_wav: &Path,
    sys_wav: &Path,
    mut segments: Vec<TranscriptSegment>,
    manual_notes: &[String],
) -> CompletedRecording {
    let helper = locate_helper();
    let mut stt_engine = "live".to_owned();

    if is_whisper_turbo_installed(data_dir) {
        let model_path = whisper_turbo_path(data_dir);
        if let Ok(whisper_segs) =
            transcribe_wavs_whisper(&model_path, &recording_id, source, mic_wav, sys_wav)
            && !whisper_segs.is_empty()
        {
            segments = whisper_segs;
            stt_engine = "whisper_turbo".to_owned();
        }
    }

    if stt_engine == "live"
        && let Some(helper_path) = helper.as_deref()
        && let Some(apple_segs) =
            transcribe_wavs_apple(helper_path, &recording_id, source, mic_wav, sys_wav)
    {
        segments = apple_segs;
        stt_engine = "apple_speech".to_owned();
    }

    // Delete temporary WAV capture files immediately now that transcription is complete.
    if mic_wav.is_file() {
        let _ = std::fs::remove_file(mic_wav);
    }
    if sys_wav.is_file() {
        let _ = std::fs::remove_file(sys_wav);
    }

    if source == AudioSource::MicAndSystem {
        dedupe_mic_echo(&mut segments);
    }

    for (idx, seg) in segments.iter_mut().enumerate() {
        seg.sort_order = idx as i64;
    }

    let extracted = extract_notes(helper.as_deref(), manual_notes, &segments);
    let summary_applied = !extracted.sections.is_empty() || !extracted.action_items.is_empty();

    let recording = Recording {
        id: recording_id,
        page_id,
        workspace_id,
        created_at,
        duration_ms,
        source,
        status: RecordingStatus::Saved,
        summary_applied,
    };

    CompletedRecording {
        recording,
        segments,
        extracted,
        stt_engine,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedupe_mic_echo_removes_speakerphone_duplicate_and_keeps_short_words() {
        let mut segs = vec![
            TranscriptSegment {
                id: "s-sys".into(),
                recording_id: "r1".into(),
                sort_order: 0,
                start_ms: 2_000,
                end_ms: 5_000,
                channel: 1,
                text: "Let's move the launch to next Tuesday.".into(),
            },
            TranscriptSegment {
                id: "s-echo".into(),
                recording_id: "r1".into(),
                sort_order: 1,
                start_ms: 2_100,
                end_ms: 5_050,
                channel: 0,
                text: "Let's move the launch to Tuesday".into(),
            },
            TranscriptSegment {
                id: "s-short".into(),
                recording_id: "r1".into(),
                sort_order: 2,
                start_ms: 10_000,
                end_ms: 10_500,
                channel: 0,
                text: "K".into(),
            },
            TranscriptSegment {
                id: "s-real-mic".into(),
                recording_id: "r1".into(),
                sort_order: 3,
                start_ms: 6_000,
                end_ms: 8_500,
                channel: 0,
                text: "Sounds good, I will update the release notes.".into(),
            },
        ];

        dedupe_mic_echo(&mut segs);
        assert_eq!(segs.len(), 3);
        assert_eq!(segs[0].id, "s-sys");
        assert_eq!(segs[1].id, "s-short");
        assert_eq!(segs[2].id, "s-real-mic");
    }

    #[cfg(unix)]
    #[test]
    fn kill_is_non_blocking_and_reaps_temp_wavs_off_thread() {
        let dir = std::env::temp_dir().join(format!("moss-audio-kill-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mic_wav = dir.join("rec-mic.wav");
        let sys_wav = dir.join("rec-sys.wav");
        std::fs::write(&mic_wav, b"RIFF").unwrap();
        std::fs::write(&sys_wav, b"RIFF").unwrap();

        let child = Command::new("/bin/sleep")
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sleep");
        let (_tx, rx) = mpsc::channel();
        let handle = LiveCaptureHandle {
            recording_id: "rec-test".into(),
            mic_wav: mic_wav.clone(),
            sys_wav: sys_wav.clone(),
            source: AudioSource::MicAndSystem,
            stdin: Arc::new(Mutex::new(None)),
            child: Arc::new(Mutex::new(Some(child))),
            rx,
        };

        let start = Instant::now();
        handle.kill();
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(50),
            "kill() blocked caller for {elapsed:?}"
        );

        let deadline = Instant::now() + Duration::from_secs(2);
        while (mic_wav.exists() || sys_wav.exists()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!mic_wav.exists(), "mic_wav was not deleted off-thread");
        assert!(!sys_wav.exists(), "sys_wav was not deleted off-thread");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
