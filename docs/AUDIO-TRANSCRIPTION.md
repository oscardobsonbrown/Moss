# Audio Transcription and Meeting Notes Specification

Status: implemented (D106).
Date: 2026-12-05.

## Purpose

Allow Moss users to record a meeting or discussion from any note, see a live transcript, and save the verbatim transcript and adaptive meeting notes directly to the note. Keep all audio capture, transcription, and note extraction 100% local to the user's Mac.

## Product interaction rules

### Entry point

- Keep the page top bar clean (no standalone Record icon next to `•••`).
- Place **Record** (with the `phosphor::MICROPHONE` icon and `⌘⇧R` shortcut hint) inside the `•••` Page actions menu ([page_settings.rs](../crates/moss-app/src/ui/page_settings.rs)), with a small 6 pt pip on `•••` only when the current page owns a live recording (red while recording, amber while paused).
- Also allow opening the recorder via the `/record` (or `/meeting`, `/transcript`, `/audio`) slash command ([block_commands.rs](../crates/moss-app/src/block_commands.rs)) or the `⌘⇧R` keyboard shortcut ([main.rs](../crates/moss-app/src/main.rs)).

### Persistent session recorder

- Triggering **Record** (via `••• → Record`, `/record`, or `⌘⇧R`) binds one session recorder to the active note and displays a floating bottom pill centered over the editor pane.
- At most one recording session is active per window.
- Leaving the note or switching tabs does not stop or hide the recorder. The pill stays active across the window until the user explicitly dismisses it.
- On the owning note, hide the page title inside the pill.
- On any other note, show the owning note title as plain clickable inline text inside the pill (not inside a nested pill or button) separated by a thin divider. Clicking the title returns to the owning note.
- Triggering **Record** on a different note while a session is active shows a conflict guard anchored to `•••` with two actions: jump to the owning note, or stop the active session and start on the current note.

### One transcript per note

- Each note owns at most one continuous transcript (no multi-session `#1/#2/#3` tabs).
- Recording again on a note that already has a transcript appends the new speech into the same transcript, continues timestamps smoothly, and updates the note's single `BlockKind::Audio` block in place.
- Deleting the transcript from the Transcript sheet Trash icon (or deleting the `Transcript` block on the page) removes the recording, transcript segments, search entries, and WAV files cleanly.

### Pill controls and lifecycle

1. **Ready state:** Idle level bars, a red **Record** button (always captures Mic + Mac system audio automatically), and a dismiss `×` button.
2. **Recording / Paused state:** Live (or paused) level bars, elapsed timer (`MM:SS` in Geist Mono), a plain **Transcript** button (no turn counter), a circular **Pause / Resume** icon button, and a circular red **Stop** icon button.
3. **Processing state (after Stop):** Clicking **Stop** runs final local transcription (Whisper Large v3 Turbo on Metal GPU when downloaded, or Apple SpeechAnalyzer fallback), echo deduplication, adaptive note extraction, and automatic save in one step.
4. **Done state:** Shows confirmation (`Saved`), **Transcript**, **Record** (to record another session on the note), and dismiss `×`.

### Full-height right-edge Transcript sheet

- Clicking **Transcript** opens a full-height right-edge sheet inside `shell::content` directly beneath the 40 pt window tab bar (`top: 40`, `right: 0`, `bottom: 0`, `width: 368`), clipped by `content` so zero shadow bleeds upward onto the tab bar.
- Opening or closing the sheet does not reflow page text and does not move or push the floating bottom recorder pill.
- Uses a 42 pt top utility bar aligned with `page-toolbar` with a top-left `×` close button, followed by a bold `Transcript` / `Live Transcript` heading and search input (no subtitle, no divider between heading and search).
- Pressing `Escape` closes the sheet.
- Each transcript turn shows its timestamp (`MM:SS`), spoken text, and a plain **Quote** button (no `+` prefix, no speaker labels) that inserts a quote block into the owning note.

### Saved state on the note

- After a recording completes and saves, Moss inserts a real `BlockKind::Audio` document block into the owning note showing the transcript title, duration, and line count. It behaves like an ordinary Moss block (draggable, reorderable, selectable, deletable) and clicking it opens the Transcript sheet to that recording.
- For substantive recordings (`≥ 25` words), adaptive topic sections (`Heading2` + `BulletedList`, guided by any notes already on the page) and explicit `Next Steps` to-dos are appended below the audio block. Short voice tests save only the `Transcript` block.

## Technical architecture

### 1. Crate boundary: `crates/moss-audio`

- **Zero startup and idle cost:** Load no audio devices or AI models at app launch or page open. Load Whisper Large v3 Turbo lazily only during post-Stop finalization and drop it immediately after saving (`0 MB` idle RAM).
- **Local Whisper Large v3 Turbo (`whisper_stt.rs`, `models.rs`):**
  - Uses `whisper-rs` (`whisper.cpp`) with Apple Silicon Metal GPU acceleration (`ggml-large-v3-turbo-q5_0.bin`, ~574 MB).
  - Managed on-demand in `Settings → General → Transcription` and stored in `<data_dir>/models/` (not bundled in `Moss.app`).
  - Falls back seamlessly to Apple's on-device `SpeechAnalyzer` when Whisper Turbo is not downloaded yet.
- **macOS native helper (`moss-audio-helper`):** Compiled from Swift during `crates/moss-audio/build.rs` against native macOS frameworks (`CoreAudio`, `AVFoundation`, `Speech`, `FoundationModels`):
  - **Dual-channel capture:** Channel 0 (microphone via `AVAudioEngine`) and Channel 1 (system audio via macOS 14.2+ `AudioHardwareCreateProcessTap` / `CATapDescription`) saved as progressive 16 kHz mono WAVs.
  - **Live preview STT:** Streams live captions via macOS 26+ `SpeechAnalyzer` + `SpeechTranscriber` during recording.
  - **Echo deduplication (`dedupe_mic_echo`):** Drops mic-channel duplicates when Mac speaker audio already captured the same phrase within ±1.5 s.
  - **Adaptive note extraction:** Uses Apple's on-device `FoundationModels` (`SystemLanguageModel.default` with `@Generable` `AdaptiveMeetingNotes`) with deterministic local fallback.

### 2. Storage, search, and `< 8.8 ms` budget (`crates/moss-core`)

- Opening a page runs zero recording queries (0.000 ms overhead). Full transcript segments load lazily only when the user opens the Transcript sheet.
- Temporary capture WAV files are deleted immediately after final transcription completes (or when a session is cancelled), and any leftover WAVs from an unexpected crash are swept off-thread on launch.
- Transcript text is indexed into `search_fts` under `key = 'transcript:' || segment.id` linked to `page_id`, with cascade cleanup when a page or recording is deleted.
- Recordings and transcript segments export and restore losslessly in `.moss` workspace archives ([archive.rs](../crates/moss-core/src/archive.rs)).

### 3. Packaging & permissions

`Info.plist` in [package-macos.sh](../scripts/package-macos.sh) includes:
- `NSMicrophoneUsageDescription`
- `NSSpeechRecognitionUsageDescription`
- `NSAudioCaptureUsageDescription`

Hardened-runtime signing uses [moss-entitlements.plist](../scripts/moss-entitlements.plist) with `com.apple.security.device.audio-input = true` for `Moss` and `moss-audio-helper`, targeting macOS 14.0+.
