//! Measures local SQLite page-open and block-save latency with sync triggers OFF vs ON.
//! Run with: `cargo run --release -p moss-sync --example sync_overhead_bench`

use moss_core::{Block, PageKind, Store, new_id};
use moss_sync::{SyncKey, enable_sync, install_schema, set_capture_active};
use std::time::Instant;

fn measure_us(mut f: impl FnMut(), iters: usize) -> (f64, f64) {
    let mut samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        f();
        samples.push(t0.elapsed().as_secs_f64() * 1_000_000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p50 = samples[iters / 2];
    let p99 = samples[(iters * 99) / 100];
    (p50, p99)
}

fn main() {
    let dir = std::env::temp_dir().join(format!("moss-sync-bench-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("workspace.sqlite3");

    let mut store = Store::open(&db_path).unwrap();
    let ws = store.create_workspace("Bench", "").unwrap();
    let page = store
        .create_page(&ws.id, None, "Perf Page", "", PageKind::Document)
        .unwrap();
    let mut blocks: Vec<Block> = (0..50)
        .map(|i| {
            Block::paragraph(
                &page.id,
                format!("Paragraph line number {i} with sample text"),
                i,
            )
        })
        .collect();
    store.save_blocks(&page.id, &blocks).unwrap();

    // Baseline: no sync schema installed.
    let (read_base_p50, read_base_p99) = measure_us(
        || {
            let _ = store.get_page(&page.id).unwrap();
            let _ = store.get_blocks(&page.id).unwrap();
        },
        500,
    );
    let mut tick = 0usize;
    let (write_base_p50, write_base_p99) = measure_us(
        || {
            tick += 1;
            blocks[10].text = format!("Edited line {tick}");
            store.save_blocks(&page.id, &blocks).unwrap();
        },
        200,
    );

    // Sync schema installed, capture OFF (local-only mode).
    install_schema(store.connection()).unwrap();
    set_capture_active(store.connection(), false).unwrap();
    let (read_off_p50, read_off_p99) = measure_us(
        || {
            let _ = store.get_page(&page.id).unwrap();
            let _ = store.get_blocks(&page.id).unwrap();
        },
        500,
    );
    let (write_off_p50, write_off_p99) = measure_us(
        || {
            tick += 1;
            blocks[10].text = format!("Edited line {tick}");
            store.save_blocks(&page.id, &blocks).unwrap();
        },
        200,
    );

    // Sync enabled, capture triggers ON.
    let key = SyncKey::generate();
    enable_sync(
        &mut store,
        "vault-bench",
        "https://relay.example",
        &key,
        false,
    )
    .unwrap();
    let (read_on_p50, read_on_p99) = measure_us(
        || {
            let _ = store.get_page(&page.id).unwrap();
            let _ = store.get_blocks(&page.id).unwrap();
        },
        500,
    );
    let (write_on_p50, write_on_p99) = measure_us(
        || {
            tick += 1;
            blocks[10].text = format!("Edited line {tick}");
            store.save_blocks(&page.id, &blocks).unwrap();
        },
        200,
    );

    println!("50-block page open (get_page + get_blocks) — warm SQLite WAL:");
    println!(
        "  Baseline (no sync tables):  p50 = {read_base_p50:7.1} us   p99 = {read_base_p99:7.1} us"
    );
    println!(
        "  Sync installed, OFF:        p50 = {read_off_p50:7.1} us   p99 = {read_off_p99:7.1} us"
    );
    println!(
        "  Sync enabled, triggers ON:  p50 = {read_on_p50:7.1} us   p99 = {read_on_p99:7.1} us"
    );
    println!("50-block page save (1 block edited):");
    println!(
        "  Baseline (no sync tables):  p50 = {write_base_p50:7.1} us   p99 = {write_base_p99:7.1} us"
    );
    println!(
        "  Sync installed, OFF:        p50 = {write_off_p50:7.1} us   p99 = {write_off_p99:7.1} us"
    );
    println!(
        "  Sync enabled, triggers ON:  p50 = {write_on_p50:7.1} us   p99 = {write_on_p99:7.1} us"
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
