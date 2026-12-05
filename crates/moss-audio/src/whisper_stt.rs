use moss_core::new_id;
use moss_core::recordings::{AudioSource, TranscriptSegment};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

/// Stream-read a 16 kHz PCM16 WAV directly into f32 samples in [-1.0, 1.0] in a single pass
/// (avoids holding raw file bytes and float samples in memory simultaneously).
pub fn read_wav_f32(path: &Path) -> Option<Vec<f32>> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut header = [0u8; 12];
    reader.read_exact(&mut header).ok()?;
    if &header[0..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return None;
    }

    let mut audio_format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut data_size = 0usize;
    let mut found_data = false;

    let mut chunk_hdr = [0u8; 8];
    while reader.read_exact(&mut chunk_hdr).is_ok() {
        let id = &chunk_hdr[0..4];
        let size = u32::from_le_bytes(chunk_hdr[4..8].try_into().ok()?) as usize;
        if id == b"fmt " && size >= 16 {
            let mut fmt = [0u8; 16];
            reader.read_exact(&mut fmt).ok()?;
            audio_format = u16::from_le_bytes([fmt[0], fmt[1]]);
            channels = u16::from_le_bytes([fmt[2], fmt[3]]);
            sample_rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
            bits_per_sample = u16::from_le_bytes([fmt[14], fmt[15]]);
            let skip = (size - 16) + (size % 2);
            if skip > 0 {
                reader.seek(SeekFrom::Current(skip as i64)).ok()?;
            }
        } else if id == b"data" {
            data_size = size;
            found_data = true;
            break;
        } else {
            let skip = size + (size % 2);
            reader.seek(SeekFrom::Current(skip as i64)).ok()?;
        }
    }

    if !found_data
        || audio_format != 1
        || bits_per_sample != 16
        || channels == 0
        || sample_rate != 16_000
    {
        return None;
    }

    let ch = channels as usize;
    let frame_bytes = 2 * ch;
    let expected_frames = data_size / frame_bytes;
    let mut out = Vec::with_capacity(expected_frames);
    let mut buf = vec![0u8; frame_bytes * 4096];
    let mut remaining = data_size;
    let mut carry = 0usize;

    while remaining > 0 {
        let space = buf.len() - carry;
        let to_read = remaining.min(space);
        let n = reader.read(&mut buf[carry..carry + to_read]).ok()?;
        if n == 0 {
            break;
        }
        remaining = remaining.saturating_sub(n);
        let total = carry + n;
        let valid = (total / frame_bytes) * frame_bytes;
        for frame in buf[..valid].chunks_exact(frame_bytes) {
            let mut sum = 0.0f32;
            for sample in frame.chunks_exact(2) {
                sum += i16::from_le_bytes([sample[0], sample[1]]) as f32 / 32768.0;
            }
            out.push(sum / ch as f32);
        }
        carry = total - valid;
        if carry > 0 {
            buf.copy_within(valid..total, 0);
        }
    }

    Some(out)
}

fn has_audible_signal(samples: &[f32]) -> bool {
    samples.len() >= 1600 && samples.iter().any(|s| s.abs() > 0.002)
}

fn is_hallucination_artifact(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    if (t.starts_with('[') && t.ends_with(']')) || (t.starts_with('(') && t.ends_with(')')) {
        return true;
    }
    let lower = t.to_lowercase();
    matches!(
        lower.as_str(),
        "blank_audio"
            | "[blank_audio]"
            | "music"
            | "silence"
            | "thank you."
            | "thanks for watching."
            | "thanks for watching!"
            | "you"
            | "."
            | "..."
    )
}

fn transcribe_samples(
    ctx: &WhisperContext,
    recording_id: &str,
    channel: u8,
    samples: &[f32],
) -> Result<Vec<TranscriptSegment>, String> {
    let mut state = ctx
        .create_state()
        .map_err(|e| format!("Could not initialize Whisper state: {e}"))?;

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(None);
    params.set_translate(false);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 6) as i32)
        .unwrap_or(4);
    params.set_n_threads(threads);

    state
        .full(params, samples)
        .map_err(|e| format!("Whisper transcription failed: {e}"))?;

    let mut segments = Vec::new();
    let count = state.full_n_segments();
    for i in 0..count {
        let Some(seg) = state.get_segment(i) else {
            continue;
        };
        let Ok(raw_text) = seg.to_str_lossy() else {
            continue;
        };
        let text = raw_text.trim().to_owned();
        if is_hallucination_artifact(&text) {
            continue;
        }
        let start_ms = seg.start_timestamp().max(0) as u64 * 10;
        let end_ms = (seg.end_timestamp().max(0) as u64 * 10).max(start_ms + 250);
        segments.push(TranscriptSegment {
            id: new_id(),
            recording_id: recording_id.to_owned(),
            sort_order: 0,
            start_ms,
            end_ms,
            channel,
            text,
        });
    }
    Ok(segments)
}

/// Transcribe saved 16 kHz mono channel WAVs using local Whisper Large v3 Turbo on Metal GPU.
/// Each WAV is stream-read at most once, and the model is loaded lazily and dropped on return.
pub fn transcribe_wavs_whisper(
    model_path: &Path,
    recording_id: &str,
    source: AudioSource,
    mic_wav: &Path,
    sys_wav: &Path,
) -> Result<Vec<TranscriptSegment>, String> {
    if !model_path.is_file() {
        return Err("Whisper Turbo model file is not installed.".into());
    }

    let mic_samples = mic_wav
        .is_file()
        .then(|| read_wav_f32(mic_wav))
        .flatten()
        .filter(|s| has_audible_signal(s));
    let sys_samples = if source == AudioSource::MicAndSystem && sys_wav.is_file() {
        read_wav_f32(sys_wav).filter(|s| has_audible_signal(s))
    } else {
        None
    };

    if mic_samples.is_none() && sys_samples.is_none() {
        return Ok(Vec::new());
    }

    let mut ctx_params = WhisperContextParameters::default();
    ctx_params.use_gpu(true);
    ctx_params.flash_attn(true);
    let path_str = model_path
        .to_str()
        .ok_or_else(|| "Model path is not valid UTF-8.".to_owned())?;
    let ctx = WhisperContext::new_with_params(path_str, ctx_params)
        .map_err(|e| format!("Could not load Whisper Turbo model: {e}"))?;

    let mut all = Vec::new();
    if let Some(samples) = mic_samples {
        all.extend(transcribe_samples(&ctx, recording_id, 0, &samples)?);
        drop(samples);
    }
    if let Some(samples) = sys_samples {
        all.extend(transcribe_samples(&ctx, recording_id, 1, &samples)?);
        drop(samples);
    }

    all.sort_by_key(|s| (s.start_ms, s.channel));
    for (idx, seg) in all.iter_mut().enumerate() {
        seg.sort_order = idx as i64;
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn build_wav(
        audio_format: u16,
        channels: u16,
        sample_rate: u32,
        bits_per_sample: u16,
        pcm_samples: &[i16],
    ) -> Vec<u8> {
        let data_bytes = (pcm_samples.len() * 2) as u32;
        let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
        let block_align = channels * (bits_per_sample / 8);
        let mut out = Vec::with_capacity(44 + data_bytes as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36u32 + data_bytes).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&audio_format.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits_per_sample.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_bytes.to_le_bytes());
        for &s in pcm_samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    fn write_temp_wav(name: &str, bytes: &[u8]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("moss-wav-test-{}-{name}", new_id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn filters_whisper_non_speech_artifacts() {
        assert!(is_hallucination_artifact("[BLANK_AUDIO]"));
        assert!(is_hallucination_artifact("(music)"));
        assert!(is_hallucination_artifact("   "));
        assert!(!is_hallucination_artifact("Let's ship on Tuesday."));
    }

    #[test]
    fn read_wav_f32_accepts_valid_16khz_mono_and_stereo_pcm16() {
        let mono_bytes = build_wav(1, 1, 16_000, 16, &[0, 16_384, -16_384]);
        let mono_path = write_temp_wav("mono.wav", &mono_bytes);
        let samples = read_wav_f32(&mono_path).expect("valid 16 kHz mono PCM16 WAV");
        assert_eq!(samples.len(), 3);
        assert!((samples[0] - 0.0).abs() < 1e-6);
        assert!((samples[1] - 0.5).abs() < 1e-4);
        assert!((samples[2] + 0.5).abs() < 1e-4);
        let _ = std::fs::remove_file(&mono_path);

        let stereo_bytes = build_wav(1, 2, 16_000, 16, &[16_384, 0, -16_384, -16_384]);
        let stereo_path = write_temp_wav("stereo.wav", &stereo_bytes);
        let stereo = read_wav_f32(&stereo_path).expect("valid 16 kHz stereo PCM16 WAV");
        assert_eq!(stereo.len(), 2);
        assert!((stereo[0] - 0.25).abs() < 1e-4);
        assert!((stereo[1] + 0.5).abs() < 1e-4);
        let _ = std::fs::remove_file(&stereo_path);
    }

    #[test]
    fn read_wav_f32_rejects_non_pcm_wrong_rate_and_truncated_headers() {
        // IEEE float format (3) instead of PCM (1).
        let float_wav = build_wav(3, 1, 16_000, 16, &[0, 100]);
        let float_path = write_temp_wav("float.wav", &float_wav);
        assert!(read_wav_f32(&float_path).is_none());
        let _ = std::fs::remove_file(&float_path);

        // Wrong sample rate (48 kHz instead of 16 kHz).
        let rate48_wav = build_wav(1, 1, 48_000, 16, &[0, 100]);
        let rate48_path = write_temp_wav("48k.wav", &rate48_wav);
        assert!(read_wav_f32(&rate48_path).is_none());
        let _ = std::fs::remove_file(&rate48_path);

        // Wrong bit depth (24-bit instead of 16-bit).
        let bit24_wav = build_wav(1, 1, 16_000, 24, &[0, 100]);
        let bit24_path = write_temp_wav("24bit.wav", &bit24_wav);
        assert!(read_wav_f32(&bit24_path).is_none());
        let _ = std::fs::remove_file(&bit24_path);

        // Truncated header (< 12 bytes and mid-fmt chunk).
        let trunc_short = write_temp_wav("trunc-short.wav", b"RIFF\x10\x00");
        assert!(read_wav_f32(&trunc_short).is_none());
        let _ = std::fs::remove_file(&trunc_short);

        let trunc_fmt = write_temp_wav("trunc-fmt.wav", &float_wav[..24]);
        assert!(read_wav_f32(&trunc_fmt).is_none());
        let _ = std::fs::remove_file(&trunc_fmt);

        // Non-WAV file (HTML error / random bytes).
        let not_wav = write_temp_wav("not.wav", b"<!DOCTYPE html>not a wav file");
        assert!(read_wav_f32(&not_wav).is_none());
        let _ = std::fs::remove_file(&not_wav);
    }
}
