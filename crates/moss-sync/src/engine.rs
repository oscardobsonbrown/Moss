//! High-level sync cycle orchestrator and background worker thread.
//!
//! Each `sync_once` cycle:
//! 1. Harvests local `sync_journal` entries into `sync_outbox`.
//! 2. Compresses, encrypts, and pushes outbox batches to the transport.
//! 3. Pulls remote encrypted batches since `last_server_seq`, decrypts, and applies idempotently.
//! 4. Syncs content-addressed `cover-assets/` blobs lazily out-of-band.

use crate::apply::{ApplyStats, apply_remote_ops};
use crate::crypto::{CryptoError, SyncKey};
use crate::journal::{DEFAULT_HARVEST_LIMIT, harvest_journal, seed_existing_store};
use crate::ops::SyncEnvelope;
use crate::schema::{configure_vault, install_schema, load_sync_state};
use crate::transport::{EncryptedBatch, SyncTransport, TransportError};
use moss_core::{Store, new_id, now};
use rusqlite::params;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::Duration;

const MAX_OPS_PER_PUSH_BATCH: usize = 500;
const MAX_PULL_BATCHES_PER_PAGE: usize = 50;
const MAX_DECOMPRESSED_BATCH_BYTES: usize = 32 * 1024 * 1024;
const MAX_DECOMPRESSED_BLOB_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),
    #[error("transport error: {0}")]
    Transport(#[from] TransportError),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("sync is not configured or enabled")]
    NotConfigured,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncCycleReport {
    pub harvested: usize,
    pub pushed_ops: usize,
    pub pushed_batches: usize,
    pub pulled_batches: usize,
    pub apply: ApplyStats,
    pub blobs_uploaded: usize,
    pub blobs_downloaded: usize,
    pub latest_server_seq: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncWorkerStatus {
    pub running: bool,
    pub syncing: bool,
    pub last_server_seq: i64,
    pub pending_outbox: usize,
    pub last_error: Option<String>,
    pub last_sync_at: Option<String>,
}

/// Enable sync on `store` for a newly created or paired vault.
/// If `seed_existing` is true, existing local rows are queued into `sync_outbox`.
pub fn enable_sync(
    store: &mut Store,
    vault_id: &str,
    relay_url: &str,
    key: &SyncKey,
    seed_existing: bool,
) -> Result<usize, SyncError> {
    install_schema(store.connection())?;
    configure_vault(
        store.connection(),
        vault_id,
        relay_url,
        &key.fingerprint(),
        true,
    )?;
    if seed_existing {
        Ok(seed_existing_store(store.connection_mut())?)
    } else {
        Ok(0)
    }
}

/// Run one full harvest -> push -> pull -> blob-sync cycle against `transport`.
pub fn sync_once(
    store: &mut Store,
    key: &SyncKey,
    transport: &dyn SyncTransport,
) -> Result<SyncCycleReport, SyncError> {
    install_schema(store.connection())?;
    let state = load_sync_state(store.connection())?;
    let Some(vault_id) = state.vault_id.clone().filter(|v| !v.is_empty()) else {
        return Err(SyncError::NotConfigured);
    };
    if !state.enabled {
        return Err(SyncError::NotConfigured);
    }

    let mut report = SyncCycleReport {
        latest_server_seq: state.last_server_seq,
        ..Default::default()
    };

    // 1. Drain local sync_journal into sync_outbox (loop until empty).
    loop {
        let n = harvest_journal(store.connection_mut(), DEFAULT_HARVEST_LIMIT)?;
        report.harvested += n;
        if n == 0 {
            break;
        }
    }

    // 2. Push pending outbox ops in compressed, encrypted batches.
    loop {
        let pending = read_outbox_batch(store, MAX_OPS_PER_PUSH_BATCH)?;
        if pending.is_empty() {
            break;
        }
        let max_local_seq = pending.last().unwrap().0;
        let envelopes: Vec<SyncEnvelope> = pending.into_iter().map(|(_, env)| env).collect();
        let op_count = envelopes.len();
        let batch_id = new_id();
        let plaintext = serde_json::to_vec(&envelopes)?;
        let ciphertext = key.seal(&vault_id, "batch", &batch_id, &plaintext)?;
        let ack = transport.push_batch(&EncryptedBatch {
            batch_id,
            device_id: state.device_id.clone(),
            ciphertext,
        })?;
        store.connection().execute(
            "DELETE FROM sync_outbox WHERE local_seq <= ?1",
            [max_local_seq],
        )?;
        report.pushed_ops += op_count;
        report.pushed_batches += 1;
        report.latest_server_seq = report.latest_server_seq.max(ack.server_seq);
    }

    // 3. Pull remote encrypted batches since last_server_seq and apply idempotently.
    let mut cursor = state.last_server_seq;
    loop {
        let page = transport.pull_batches(cursor, MAX_PULL_BATCHES_PER_PAGE)?;
        report.latest_server_seq = report.latest_server_seq.max(page.latest_seq);
        if page.batches.is_empty() {
            break;
        }
        for remote in &page.batches {
            if remote.device_id != state.device_id {
                let plaintext = key.open(
                    &vault_id,
                    "batch",
                    &remote.batch_id,
                    &remote.ciphertext,
                    MAX_DECOMPRESSED_BATCH_BYTES,
                )?;
                let envelopes: Vec<SyncEnvelope> = serde_json::from_slice(&plaintext)?;
                let stats = apply_remote_ops(store, &envelopes)?;
                report.apply.applied += stats.applied;
                report.apply.skipped_stale += stats.skipped_stale;
                report.apply.skipped_self += stats.skipped_self;
                report.apply.conflicts_recorded += stats.conflicts_recorded;
                report.apply.missing_blobs_queued += stats.missing_blobs_queued;
            }
            cursor = cursor.max(remote.server_seq);
            report.pulled_batches += 1;
        }
        store.connection().execute(
            "UPDATE sync_state SET last_server_seq = ?1 WHERE id = 1",
            [cursor],
        )?;
        if !page.has_more {
            break;
        }
    }

    // 4. Sync content-addressed cover-assets blobs out-of-band.
    let (uploaded, downloaded) = sync_blobs(store, &vault_id, key, transport)?;
    report.blobs_uploaded = uploaded;
    report.blobs_downloaded = downloaded;

    Ok(report)
}

fn read_outbox_batch(store: &Store, limit: usize) -> Result<Vec<(i64, SyncEnvelope)>, SyncError> {
    let mut stmt = store.connection().prepare_cached(
        "SELECT local_seq, payload FROM sync_outbox ORDER BY local_seq ASC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit as i64], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (seq, payload) = row?;
        let env: SyncEnvelope = serde_json::from_slice(&payload)?;
        out.push((seq, env));
    }
    Ok(out)
}

fn sync_blobs(
    store: &Store,
    vault_id: &str,
    key: &SyncKey,
    transport: &dyn SyncTransport,
) -> Result<(usize, usize), SyncError> {
    let mut uploaded = 0usize;
    let mut downloaded = 0usize;

    // Upload local_only blobs that are missing on the relay.
    let local_digests: Vec<String> = {
        let mut stmt = store
            .connection()
            .prepare_cached("SELECT digest FROM sync_blobs WHERE state = 'local_only' LIMIT 64")?;
        stmt.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    if !local_digests.is_empty() {
        let missing_on_relay = transport.missing_blobs(&local_digests)?;
        let missing_set: std::collections::HashSet<&str> =
            missing_on_relay.iter().map(String::as_str).collect();
        for digest in &local_digests {
            if missing_set.contains(digest.as_str()) {
                match store.read_cover_image(digest) {
                    Ok(bytes) => {
                        let sealed = key.seal(vault_id, "blob", digest, &bytes)?;
                        transport.upload_blob(digest, &sealed)?;
                        store.connection().execute(
                            "UPDATE sync_blobs SET state = 'synced', size_bytes = ?1, updated_at = ?2 WHERE digest = ?3",
                            params![bytes.len() as i64, now(), digest],
                        )?;
                        uploaded += 1;
                    }
                    Err(_) => {
                        store.connection().execute(
                            "UPDATE sync_blobs SET state = 'error', updated_at = ?1 WHERE digest = ?2",
                            params![now(), digest],
                        )?;
                    }
                }
            } else {
                // Already exists on relay (deduplicated).
                store.connection().execute(
                    "UPDATE sync_blobs SET state = 'synced', updated_at = ?1 WHERE digest = ?2",
                    params![now(), digest],
                )?;
            }
        }
    }

    // Download missing blobs referenced by remote ops.
    let missing_local: Vec<String> = {
        let mut stmt = store
            .connection()
            .prepare_cached("SELECT digest FROM sync_blobs WHERE state = 'missing' LIMIT 64")?;
        stmt.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for digest in missing_local {
        if let Some(sealed) = transport.download_blob(&digest)? {
            let bytes = key.open(
                vault_id,
                "blob",
                &digest,
                &sealed,
                MAX_DECOMPRESSED_BLOB_BYTES,
            )?;
            let saved_digest = store.save_cover_asset_bytes(&bytes)?;
            if saved_digest == digest {
                store.connection().execute(
                    "UPDATE sync_blobs SET state = 'synced', size_bytes = ?1, updated_at = ?2 WHERE digest = ?3",
                    params![bytes.len() as i64, now(), digest],
                )?;
                downloaded += 1;
            }
        }
    }

    Ok((uploaded, downloaded))
}

/// Background sync worker thread using a dedicated SQLite WAL connection.
/// Never blocks the UI thread and wakes callers when remote ops commit.
pub struct SyncWorker {
    stop: Arc<AtomicBool>,
    wake_tx: mpsc::Sender<()>,
    status: Arc<Mutex<SyncWorkerStatus>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl SyncWorker {
    pub fn spawn<F>(
        db_path: PathBuf,
        key: SyncKey,
        transport: Arc<dyn SyncTransport>,
        poll_interval: Duration,
        on_remote_commit: F,
    ) -> Self
    where
        F: Fn(&SyncCycleReport) + Send + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let (wake_tx, wake_rx) = mpsc::channel::<()>();
        let status = Arc::new(Mutex::new(SyncWorkerStatus {
            running: true,
            ..Default::default()
        }));

        let stop_bg = Arc::clone(&stop);
        let status_bg = Arc::clone(&status);

        let handle = thread::Builder::new()
            .name("moss-sync-worker".into())
            .spawn(move || {
                let mut backoff = Duration::from_secs(1);
                let mut store = match Store::open(&db_path) {
                    Ok(s) => {
                        let _ = s.connection().busy_timeout(Duration::from_millis(2000));
                        s
                    }
                    Err(err) => {
                        let mut st = status_bg.lock().unwrap();
                        st.running = false;
                        st.last_error = Some(err.to_string());
                        return;
                    }
                };

                while !stop_bg.load(Ordering::Acquire) {
                    {
                        let mut st = status_bg.lock().unwrap();
                        st.syncing = true;
                    }
                    match sync_once(&mut store, &key, transport.as_ref()) {
                        Ok(report) => {
                            backoff = Duration::from_secs(1);
                            let pending: usize = store
                                .connection()
                                .query_row("SELECT COUNT(*) FROM sync_outbox", [], |r| {
                                    r.get::<_, i64>(0)
                                })
                                .unwrap_or(0)
                                .max(0) as usize;
                            {
                                let mut st = status_bg.lock().unwrap();
                                st.syncing = false;
                                st.last_server_seq = report.latest_server_seq;
                                st.pending_outbox = pending;
                                st.last_error = None;
                                st.last_sync_at = Some(now());
                            }
                            if report.apply.applied > 0 || report.blobs_downloaded > 0 {
                                on_remote_commit(&report);
                            }
                            let _ = wake_rx.recv_timeout(poll_interval);
                        }
                        Err(err) => {
                            {
                                let mut st = status_bg.lock().unwrap();
                                st.syncing = false;
                                st.last_error = Some(err.to_string());
                            }
                            let _ = wake_rx.recv_timeout(backoff);
                            backoff = (backoff * 2).min(Duration::from_secs(60));
                        }
                    }
                    // Drain any queued wake bursts.
                    while wake_rx.try_recv().is_ok() {}
                }
                status_bg.lock().unwrap().running = false;
            })
            .expect("failed to spawn moss-sync-worker");

        Self {
            stop,
            wake_tx,
            status,
            handle: Some(handle),
        }
    }

    /// Nudge the worker to sync immediately (e.g. after a local save or WebSocket ping).
    pub fn wake(&self) {
        let _ = self.wake_tx.send(());
    }

    /// Snapshot current worker status for UI badges.
    pub fn status(&self) -> SyncWorkerStatus {
        self.status.lock().unwrap().clone()
    }
}

impl Drop for SyncWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.wake_tx.send(());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
