pub mod extract;
pub mod models;
pub mod session;
pub mod whisper_stt;

pub use extract::{
    ExtractedNotes, MIN_WORDS_FOR_NOTES, NoteSection, extract_deterministic, extract_notes,
};
pub use models::{
    DownloadEvent, WHISPER_TURBO_EXPECTED_BYTES, WHISPER_TURBO_FILENAME, WHISPER_TURBO_URL,
    WhisperDownloadHandle, is_whisper_turbo_installed, models_dir, remove_whisper_turbo,
    whisper_turbo_path,
};
pub use session::{
    CompletedRecording, LiveCaptureHandle, LiveEvent, cleanup_stale_wavs, dedupe_mic_echo,
    finalize_recording, locate_helper, transcribe_wavs_apple,
};
pub use whisper_stt::transcribe_wavs_whisper;
