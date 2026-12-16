use moss_core::new_id;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
};
use std::time::Duration;

pub const WHISPER_TURBO_FILENAME: &str = "ggml-large-v3-turbo-q5_0.bin";
pub const WHISPER_TURBO_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin";
pub const WHISPER_TURBO_EXPECTED_BYTES: u64 = 574_041_195;

#[derive(Clone, Debug)]
pub enum DownloadEvent {
    Progress {
        downloaded: u64,
        total: u64,
        percent: u8,
    },
    Done(PathBuf),
    Failed(String),
    Cancelled,
}

pub fn models_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models")
}

pub fn whisper_turbo_path(data_dir: &Path) -> PathBuf {
    models_dir(data_dir).join(WHISPER_TURBO_FILENAME)
}

/// Valid 4-byte GGML model magic headers (little-endian uint32 and ASCII variants).
/// `ggml-large-v3-turbo-q5_0.bin` begins with `0x67676d6c` LE (`b"lmgg"`).
pub fn is_valid_ggml_magic(magic: [u8; 4]) -> bool {
    matches!(
        &magic,
        b"lmgg" | b"ggml" | b"tjgg" | b"ggjt" | b"fmgg" | b"ggmf"
    )
}

/// Verify the first 4 bytes of `path` match a known GGML magic header.
pub fn has_valid_ggml_header(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    if file.read_exact(&mut magic).is_err() {
        return false;
    }
    is_valid_ggml_magic(magic)
}

fn validate_downloaded_model(path: &Path) -> Result<(), String> {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("Downloaded model file was incomplete. Please try again.".into());
    }
    if !has_valid_ggml_header(path) {
        return Err(
            "Downloaded model file had an invalid GGML header (corrupted or unexpected server response). Please try again."
                .into(),
        );
    }
    if size != WHISPER_TURBO_EXPECTED_BYTES {
        return Err("Downloaded model file was incomplete. Please try again.".into());
    }
    Ok(())
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Resolve `curl` from `PATH` if available, falling back to `/usr/bin/curl`.
fn resolve_curl_binary() -> PathBuf {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("curl");
            if is_executable_file(&candidate) {
                return candidate;
            }
        }
    }
    PathBuf::from("/usr/bin/curl")
}

pub fn is_whisper_turbo_installed(data_dir: &Path) -> bool {
    let path = whisper_turbo_path(data_dir);
    std::fs::metadata(&path)
        .map(|m| m.is_file() && m.len() == WHISPER_TURBO_EXPECTED_BYTES)
        .unwrap_or(false)
        && has_valid_ggml_header(&path)
}

pub fn remove_whisper_turbo(data_dir: &Path) -> Result<(), String> {
    let path = whisper_turbo_path(data_dir);
    if path.exists() {
        std::fs::remove_file(&path)
            .map_err(|e| format!("Could not remove Whisper Turbo model: {e}"))?;
    }
    // Remove any leftover partial files from interrupted downloads.
    if let Ok(entries) = std::fs::read_dir(models_dir(data_dir)) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("part")
                || p.extension().and_then(|e| e.to_str()) == Some("err")
            {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    Ok(())
}

pub struct WhisperDownloadHandle {
    pub rx: Receiver<DownloadEvent>,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl WhisperDownloadHandle {
    pub fn start(
        data_dir: &Path,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        let dir = models_dir(data_dir);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Could not create models folder: {e}"))?;
        let dest = whisper_turbo_path(data_dir);
        // Unique per-attempt paths prevent a cancelled worker from deleting a restarted download.
        let attempt = new_id();
        let tmp = dir.join(format!("{WHISPER_TURBO_FILENAME}.{attempt}.part"));
        let err_path = dir.join(format!("{WHISPER_TURBO_FILENAME}.{attempt}.err"));
        let err_file = File::create(&err_path)
            .map_err(|e| format!("Could not create download log file: {e}"))?;

        let curl_bin = resolve_curl_binary();
        let child = Command::new(&curl_bin)
            .arg("-fL")
            .arg("--connect-timeout")
            .arg("20")
            .arg("--speed-time")
            .arg("30")
            .arg("--speed-limit")
            .arg("1024")
            .arg("--retry")
            .arg("2")
            .arg("--silent")
            .arg("--show-error")
            .arg("--output")
            .arg(&tmp)
            .arg(WHISPER_TURBO_URL)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(err_file))
            .spawn()
            .map_err(|e| {
                let _ = std::fs::remove_file(&err_path);
                format!("Could not start model download: {e}")
            })?;

        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let child_slot = Arc::new(Mutex::new(Some(child)));

        let cancelled_bg = cancelled.clone();
        let child_bg = child_slot.clone();
        std::thread::spawn(move || {
            let mut last_pct: u8 = 255;
            loop {
                if cancelled_bg.load(Ordering::Relaxed) {
                    if let Ok(mut guard) = child_bg.lock()
                        && let Some(mut c) = guard.take()
                    {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                    let _ = std::fs::remove_file(&tmp);
                    let _ = std::fs::remove_file(&err_path);
                    let _ = tx.send(DownloadEvent::Cancelled);
                    if let Some(w) = &wake {
                        w();
                    }
                    return;
                }

                let finished = {
                    let mut guard = match child_bg.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    match guard.as_mut() {
                        Some(c) => match c.try_wait() {
                            Ok(Some(status)) => {
                                guard.take();
                                Some(Ok(status))
                            }
                            Ok(None) => None,
                            Err(e) => {
                                guard.take();
                                Some(Err(format!("Download failed: {e}")))
                            }
                        },
                        None => {
                            drop(guard);
                            let _ = std::fs::remove_file(&tmp);
                            let _ = std::fs::remove_file(&err_path);
                            if cancelled_bg.load(Ordering::Relaxed) {
                                let _ = tx.send(DownloadEvent::Cancelled);
                                if let Some(w) = &wake {
                                    w();
                                }
                            }
                            return;
                        }
                    }
                };

                if let Some(res) = finished {
                    let err_text = std::fs::read_to_string(&err_path).unwrap_or_default();
                    let _ = std::fs::remove_file(&err_path);
                    match res {
                        Ok(status) if status.success() => {
                            if let Err(msg) = validate_downloaded_model(&tmp) {
                                let _ = std::fs::remove_file(&tmp);
                                let _ = tx.send(DownloadEvent::Failed(msg));
                            } else if let Err(e) = std::fs::rename(&tmp, &dest) {
                                let _ = std::fs::remove_file(&tmp);
                                let _ = tx.send(DownloadEvent::Failed(format!(
                                    "Could not save downloaded model: {e}"
                                )));
                            } else {
                                let _ = tx.send(DownloadEvent::Done(dest));
                            }
                        }
                        Ok(_) => {
                            let _ = std::fs::remove_file(&tmp);
                            let msg = err_text.trim();
                            let _ = tx.send(DownloadEvent::Failed(if msg.is_empty() {
                                "Could not download Whisper Turbo model.".into()
                            } else {
                                format!("Download failed: {msg}")
                            }));
                        }
                        Err(msg) => {
                            let _ = std::fs::remove_file(&tmp);
                            let _ = tx.send(DownloadEvent::Failed(msg));
                        }
                    }
                    if let Some(w) = &wake {
                        w();
                    }
                    return;
                }

                let downloaded = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
                let pct =
                    ((downloaded.saturating_mul(100)) / WHISPER_TURBO_EXPECTED_BYTES).min(99) as u8;
                if pct != last_pct {
                    last_pct = pct;
                    let _ = tx.send(DownloadEvent::Progress {
                        downloaded,
                        total: WHISPER_TURBO_EXPECTED_BYTES,
                        percent: pct,
                    });
                    if let Some(w) = &wake {
                        w();
                    }
                }
                std::thread::sleep(Duration::from_millis(180));
            }
        });

        Ok(Self {
            rx,
            cancelled,
            child: child_slot,
        })
    }

    /// Non-blocking cancel: terminates curl and reaps the child off the UI thread.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut c) = guard.take()
        {
            let _ = c.kill();
            std::thread::spawn(move || {
                let _ = c.wait();
            });
        }
    }
}

impl Drop for WhisperDownloadHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ggml_magic_accepts_known_headers_and_rejects_html_or_garbage() {
        // Real ggml-large-v3-turbo-q5_0.bin starts with 0x67676d6c little-endian ("lmgg").
        assert!(is_valid_ggml_magic(0x6767_6d6cu32.to_le_bytes()));
        assert!(is_valid_ggml_magic(*b"lmgg"));
        assert!(is_valid_ggml_magic(*b"ggml"));
        assert!(is_valid_ggml_magic(*b"ggjt"));
        assert!(is_valid_ggml_magic(*b"tjgg"));
        assert!(is_valid_ggml_magic(*b"ggmf"));
        assert!(is_valid_ggml_magic(*b"fmgg"));

        assert!(!is_valid_ggml_magic(*b"<!DO"));
        assert!(!is_valid_ggml_magic(*b"<htm"));
        assert!(!is_valid_ggml_magic(*b"HTTP"));
        assert!(!is_valid_ggml_magic(*b"{\"er"));
        assert!(!is_valid_ggml_magic([0, 0, 0, 0]));
    }

    #[test]
    fn has_valid_ggml_header_checks_file_bytes_and_truncation() {
        let dir = std::env::temp_dir().join(format!("moss-ggml-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();

        let valid = dir.join("valid.bin");
        std::fs::write(&valid, b"lmgg\x9a\xca\x00\x00").unwrap();
        assert!(has_valid_ggml_header(&valid));

        let html = dir.join("error.html");
        std::fs::write(
            &html,
            b"<!DOCTYPE html><html><body>502 Bad Gateway</body></html>",
        )
        .unwrap();
        assert!(!has_valid_ggml_header(&html));
        let err = validate_downloaded_model(&html).unwrap_err();
        assert!(
            err.contains("GGML header"),
            "expected clear GGML header error, got: {err}"
        );

        let truncated = dir.join("short.bin");
        std::fs::write(&truncated, b"lm").unwrap();
        assert!(!has_valid_ggml_header(&truncated));

        let incomplete_valid = dir.join("incomplete.bin");
        std::fs::write(&incomplete_valid, b"lmgg\x00\x00\x00\x00").unwrap();
        let err = validate_downloaded_model(&incomplete_valid).unwrap_err();
        assert!(
            err.contains("incomplete"),
            "expected incomplete size error, got: {err}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_curl_binary_finds_executable_curl() {
        let curl = resolve_curl_binary();
        assert!(
            curl.ends_with("curl"),
            "expected curl path, got {}",
            curl.display()
        );
        assert!(
            is_executable_file(&curl),
            "resolved curl is not executable: {}",
            curl.display()
        );
    }
}
