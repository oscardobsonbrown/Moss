//! Mobile sync lifecycle controller for `moss-mobile-ffi`.
//!
//! Uses the exact same `moss-sync` crate and wire protocol as macOS desktop.

use moss_core::{Store, new_id};
use moss_sync::{
    HttpRelayTransport, SyncKey, SyncTransport, SyncWorker, configure_vault, enable_sync,
    install_schema, load_sync_state, set_capture_active,
};
use serde::Serialize;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const POLL_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Serialize)]
pub struct MobileSyncStatus {
    pub enabled: bool,
    pub syncing: bool,
    pub vault_id: Option<String>,
    pub relay_url: Option<String>,
    pub pairing_uri: Option<String>,
    pub last_server_seq: i64,
    pub pending_outbox: usize,
    pub last_error: Option<String>,
    pub last_sync_at: Option<String>,
    pub remote_commit_gen: u64,
}

#[derive(Default)]
pub struct MobileSync {
    worker: Option<SyncWorker>,
    enabled: bool,
    vault_id: Option<String>,
    relay_url: Option<String>,
    pairing_uri: Option<String>,
    remote_commit_gen: Arc<AtomicU64>,
}

impl MobileSync {
    pub fn start_if_configured(&mut self, data_dir: &Path, store: &Store) {
        if install_schema(store.connection()).is_err() {
            return;
        }
        let Ok(st) = load_sync_state(store.connection()) else {
            return;
        };
        if !st.enabled {
            let _ = set_capture_active(store.connection(), false);
            return;
        }
        let (Some(vault_id), Some(relay_url)) = (st.vault_id, st.relay_url) else {
            return;
        };
        let Ok(Some(key)) = load_key(data_dir) else {
            return;
        };
        let _ = set_capture_active(store.connection(), true);
        self.activate_worker(data_dir, &vault_id, &relay_url, key, None);
    }

    pub fn create_vault(
        &mut self,
        store: &mut Store,
        data_dir: &Path,
        relay_url: &str,
        custom_transport: Option<Arc<dyn SyncTransport>>,
    ) -> Result<MobileSyncStatus, String> {
        let relay_url = validate_relay_url(relay_url)?;
        let vault_id = new_id();
        let key = SyncKey::generate();
        save_key(data_dir, &key).map_err(|e| format!("Could not save sync key: {e}"))?;
        enable_sync(store, &vault_id, &relay_url, &key, true)
            .map_err(|e| format!("Could not enable sync: {e}"))?;
        self.activate_worker(data_dir, &vault_id, &relay_url, key, custom_transport);
        Ok(self.status())
    }

    pub fn pair_vault(
        &mut self,
        store: &mut Store,
        data_dir: &Path,
        pairing_uri: &str,
        custom_transport: Option<Arc<dyn SyncTransport>>,
    ) -> Result<MobileSyncStatus, String> {
        let (relay_url, vault_id, key) = SyncKey::parse_pairing_uri(pairing_uri)
            .map_err(|e| format!("Invalid pairing link: {e}"))?;
        let relay_url = validate_relay_url(&relay_url)?;
        save_key(data_dir, &key).map_err(|e| format!("Could not save sync key: {e}"))?;
        enable_sync(store, &vault_id, &relay_url, &key, false)
            .map_err(|e| format!("Could not enable sync: {e}"))?;
        self.activate_worker(data_dir, &vault_id, &relay_url, key, custom_transport);
        Ok(self.status())
    }

    pub fn wake_worker(&self) {
        if let Some(worker) = &self.worker {
            worker.wake();
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn disconnect(
        &mut self,
        store: &mut Store,
        data_dir: &Path,
    ) -> Result<MobileSyncStatus, String> {
        self.worker.take();
        self.enabled = false;
        self.vault_id = None;
        self.relay_url = None;
        self.pairing_uri = None;
        install_schema(store.connection()).map_err(|e| e.to_string())?;
        configure_vault(store.connection(), "", "", "", false).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(key_path(data_dir));
        Ok(self.status())
    }

    pub fn status(&self) -> MobileSyncStatus {
        let worker = self
            .worker
            .as_ref()
            .map(SyncWorker::status)
            .unwrap_or_default();
        MobileSyncStatus {
            enabled: self.enabled,
            syncing: worker.syncing,
            vault_id: self.vault_id.clone(),
            relay_url: self.relay_url.clone(),
            pairing_uri: self.pairing_uri.clone(),
            last_server_seq: worker.last_server_seq,
            pending_outbox: worker.pending_outbox,
            last_error: worker.last_error,
            last_sync_at: worker.last_sync_at,
            remote_commit_gen: self.remote_commit_gen.load(Ordering::Acquire),
        }
    }

    fn activate_worker(
        &mut self,
        data_dir: &Path,
        vault_id: &str,
        relay_url: &str,
        key: SyncKey,
        custom_transport: Option<Arc<dyn SyncTransport>>,
    ) {
        self.worker.take();
        let uri = key.pairing_uri(relay_url, vault_id);
        let bearer = key.relay_bearer_token(vault_id);
        let transport: Arc<dyn SyncTransport> = custom_transport
            .unwrap_or_else(|| Arc::new(HttpRelayTransport::new(relay_url, vault_id, bearer)));
        let commit_gen = Arc::clone(&self.remote_commit_gen);
        let db_path = data_dir.join("moss.sqlite");
        let worker = SyncWorker::spawn(db_path, key, transport, POLL_INTERVAL, move |_| {
            commit_gen.fetch_add(1, Ordering::Release);
        });
        worker.wake();

        self.worker = Some(worker);
        self.enabled = true;
        self.vault_id = Some(vault_id.to_owned());
        self.relay_url = Some(relay_url.to_owned());
        self.pairing_uri = Some(uri);
    }
}

fn validate_relay_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Relay URL cannot be empty.".into());
    }
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("Relay URL must start with https:// or http://.".into());
    }
    Ok(trimmed.to_owned())
}

fn key_path(data_dir: &Path) -> PathBuf {
    data_dir.join("sync").join("key")
}

fn save_key(data_dir: &Path, key: &SyncKey) -> io::Result<()> {
    let dir = data_dir.join("sync");
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let tmp = dir.join("key.tmp");
    let _ = fs::remove_file(&tmp);
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(key.to_recovery_string().as_bytes())?;
    f.sync_all()?;
    fs::rename(&tmp, key_path(data_dir))?;
    Ok(())
}

fn load_key(data_dir: &Path) -> io::Result<Option<SyncKey>> {
    let path = key_path(data_dir);
    match fs::read_to_string(&path) {
        Ok(raw) => SyncKey::from_recovery_string(&raw)
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
