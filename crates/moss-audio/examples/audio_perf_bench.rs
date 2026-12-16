//! Release-mode performance benchmark for Moss local Whisper Large v3 Turbo transcription,
//! Apple Speech fallback, and 100,000-page SQLite open latency.
//!
//! Run:
//!   cargo run --release -p moss-audio --example audio_perf_bench
//! Optional:
//!   MOSS_BENCH_WAV=/path/to/16khz-mono.wav cargo run --release -p moss-audio --example audio_perf_bench

use moss_audio::{
    extract_notes, is_whisper_turbo_installed, locate_helper, transcribe_wavs_apple,
    transcribe_wavs_whisper, whisper_turbo_path,
};
use moss_core::recordings::{AudioSource, Recording, RecordingStatus, TranscriptSegment};
use moss_core::{Block, Page, PageKind, Store, Workspace, new_id, now};
use rusqlite::{Connection, params};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn stats(mut samples: Vec<Duration>) -> (f64, f64, f64) {
    samples.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let p50 = ms(samples[samples.len() / 2]);
    let p95 = ms(samples[(samples.len() * 95 / 100).min(samples.len() - 1)]);
    let max = ms(*samples.last().unwrap());
    (p50, p95, max)
}

fn write_synth_wav(path: &PathBuf, seconds: usize) {
    let sample_rate = 16_000u32;
    let samples = sample_rate as usize * seconds;
    let data_bytes = (samples * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..samples {
        let t = i as f32 / sample_rate as f32;
        let v = (0.15 * (2.0 * std::f32::consts::PI * 220.0 * t).sin() * 32767.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, out).unwrap();
}

fn main() {
    let dir = std::env::temp_dir().join(format!("moss-audio-bench-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("bench.sqlite3");

    println!("=== Moss Whisper Turbo & Storage Release Benchmark ===");

    let ws_id = "ws-bench";
    let t_seed = Instant::now();
    {
        let store = Store::open(&db_path).unwrap();
        drop(store);
        let mut conn = Connection::open(&db_path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;")
            .unwrap();
        let ws = Workspace {
            id: ws_id.into(),
            name: "Bench".into(),
            icon: "📚".into(),
            created_at: now(),
        };
        conn.execute(
            "INSERT INTO workspaces(id,data) VALUES (?1,?2)",
            params![ws_id, serde_json::to_string(&ws).unwrap()],
        )
        .unwrap();

        let page_count = 100_000usize;
        let mut batch = 0;
        while batch < page_count {
            let end = (batch + 5_000).min(page_count);
            let tx = conn.transaction().unwrap();
            {
                let mut stmt = tx
                    .prepare_cached(
                        "INSERT INTO pages(id,workspace_id,parent_id,deleted_at,trash_root,data) VALUES (?1,?2,NULL,NULL,NULL,?3)",
                    )
                    .unwrap();
                for i in batch..end {
                    let pid = format!("page-{i:06}");
                    let p = Page {
                        id: pid.clone(),
                        workspace_id: ws_id.into(),
                        parent_id: None,
                        title: format!("Meeting Notes {i}"),
                        icon: String::new(),
                        cover: None,
                        kind: PageKind::Document,
                        created_at: "2026-01-01T00:00:00Z".into(),
                        sidebar_order: None,
                        updated_at: "2026-01-01T00:00:00Z".into(),
                        deleted_at: None,
                        settings: Default::default(),
                    };
                    stmt.execute(params![pid, ws_id, serde_json::to_string(&p).unwrap()])
                        .unwrap();
                }
            }
            tx.commit().unwrap();
            batch = end;
        }
    }
    println!(
        "Seeded 100,000 pages in {:.2}s",
        t_seed.elapsed().as_secs_f64()
    );

    let mut store = Store::open(&db_path).unwrap();

    let ordinary_page = "page-050000";
    let recorded_page = "page-050001";
    let ordinary_blocks: Vec<Block> = (0..12)
        .map(|i| Block::paragraph(ordinary_page, format!("Ordinary paragraph line {i}"), i))
        .collect();
    let recorded_blocks: Vec<Block> = (0..12)
        .map(|i| Block::paragraph(recorded_page, format!("Recorded page line {i}"), i))
        .collect();
    store.save_blocks(ordinary_page, &ordinary_blocks).unwrap();
    store.save_blocks(recorded_page, &recorded_blocks).unwrap();

    let rec_id = new_id();
    let rec = Recording {
        id: rec_id.clone(),
        page_id: recorded_page.into(),
        workspace_id: ws_id.into(),
        created_at: now(),
        duration_ms: 1_800_000,
        source: AudioSource::MicAndSystem,
        status: RecordingStatus::Saved,
        summary_applied: true,
    };
    let big_segments: Vec<TranscriptSegment> = (0..300)
        .map(|i| TranscriptSegment {
            id: format!("seg-{i:04}"),
            recording_id: rec_id.clone(),
            sort_order: i as i64,
            start_ms: (i as u64) * 6_000,
            end_ms: (i as u64) * 6_000 + 4_500,
            channel: (i % 2) as u8,
            text: format!(
                "Turn {i}: We reviewed the quarterly roadmap and confirmed latency benchmark targets for Moss."
            ),
        })
        .collect();

    let t_save = Instant::now();
    store.save_recording(&rec, &big_segments).unwrap();
    println!(
        "save_recording (300 segments + FTS5 index): {:.2} ms",
        t_save.elapsed().as_secs_f64() * 1000.0
    );

    let mut open_ordinary = Vec::new();
    let mut sheet_load = Vec::new();
    let mut fts_search = Vec::new();

    let _ = store.get_page(ordinary_page).unwrap();
    let _ = store.get_blocks(ordinary_page).unwrap();

    for _ in 0..50 {
        let t0 = Instant::now();
        let _ = store.get_page(ordinary_page).unwrap();
        let _ = store.get_blocks(ordinary_page).unwrap();
        open_ordinary.push(t0.elapsed());

        let t1 = Instant::now();
        let _ = store.get_recording_segments(&rec_id).unwrap();
        sheet_load.push(t1.elapsed());

        let t2 = Instant::now();
        let hits = store.search("benchmark", Some(ws_id), 20).unwrap();
        assert!(!hits.is_empty());
        fts_search.push(t2.elapsed());
    }

    let (p50, p95, max) = stats(open_ordinary);
    println!(
        "ordinary page open (100k pages, zero recording query):    p50={p50:.3} ms  p95={p95:.3} ms  max={max:.3} ms"
    );
    let (p50, p95, max) = stats(sheet_load);
    println!(
        "open transcript sheet (300 segments):                     p50={p50:.3} ms  p95={p95:.3} ms  max={max:.3} ms"
    );
    let (p50, p95, max) = stats(fts_search);
    println!(
        "FTS5 workspace search across transcripts:                 p50={p50:.3} ms  p95={p95:.3} ms  max={max:.3} ms"
    );

    let home = std::env::var("HOME").unwrap_or_default();
    let data_dir = PathBuf::from(&home).join("Library/Application Support/Moss");
    let bench_wav = std::env::var("MOSS_BENCH_WAV")
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .unwrap_or_else(|| {
            let synth = dir.join("synth-5s.wav");
            write_synth_wav(&synth, 5);
            synth
        });

    if is_whisper_turbo_installed(&data_dir) {
        let model_path = whisper_turbo_path(&data_dir);
        let t_w = Instant::now();
        match transcribe_wavs_whisper(
            &model_path,
            &rec_id,
            AudioSource::MicOnly,
            &bench_wav,
            &PathBuf::new(),
        ) {
            Ok(segs) => {
                println!(
                    "Whisper Large v3 Turbo Metal ({}): {:.1} ms ({} segments)",
                    bench_wav.file_name().unwrap_or_default().to_string_lossy(),
                    t_w.elapsed().as_secs_f64() * 1000.0,
                    segs.len()
                );
            }
            Err(e) => println!("Whisper Turbo error: {e}"),
        }
    }

    if let Some(helper) = locate_helper() {
        let t_stt = Instant::now();
        let segs = transcribe_wavs_apple(
            &helper,
            &rec_id,
            AudioSource::MicOnly,
            &bench_wav,
            &PathBuf::new(),
        )
        .unwrap_or_default();
        println!(
            "Apple SpeechAnalyzer fallback: {:.1} ms ({} segments)",
            t_stt.elapsed().as_secs_f64() * 1000.0,
            segs.len()
        );

        let t_ext = Instant::now();
        let extracted = extract_notes(
            Some(&helper),
            &["Verify transcription and extraction latency".into()],
            &segs,
        );
        println!(
            "Note extraction (engine={}): {:.1} ms ({} sections, {} actions)",
            extracted.engine,
            t_ext.elapsed().as_secs_f64() * 1000.0,
            extracted.sections.len(),
            extracted.action_items.len()
        );
    }

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
