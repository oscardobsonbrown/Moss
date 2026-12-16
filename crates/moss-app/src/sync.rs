//! Desktop local-first sync controller, owner-only key storage, QR pairing code,
//! and background worker lifecycle shared across all Moss workspace windows.

use crate::state::State;
use moss_core::{Store, new_id};
use moss_sync::{
    HttpRelayTransport, SyncKey, SyncTransport, SyncWorker, SyncWorkerStatus, configure_vault,
    enable_sync, install_schema, load_sync_state, set_capture_active,
};
use qrcode::{Color as QrColor, QrCode};
use rune::{Tx, Waker};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const POLL_INTERVAL: Duration = Duration::from_secs(3);
const LOCAL_WRITE_DEBOUNCE_SECS: f64 = 0.4;

unsafe extern "C" {
    fn geteuid() -> u32;
}

fn current_uid() -> u32 {
    unsafe { geteuid() }
}

/// Precomputed horizontal dark-module runs for crisp 1×/2× QR rendering in Rune.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QrMatrix {
    pub size: usize,
    /// `(row, col_start, run_len)` for dark modules.
    pub runs: Vec<(usize, usize, usize)>,
}

impl QrMatrix {
    pub fn encode(data: &str) -> Option<Self> {
        let code = QrCode::new(data.as_bytes()).ok()?;
        let size = code.width();
        let mut runs = Vec::new();
        for y in 0..size {
            let mut x = 0;
            while x < size {
                if code[(x, y)] == QrColor::Dark {
                    let start = x;
                    while x < size && code[(x, y)] == QrColor::Dark {
                        x += 1;
                    }
                    runs.push((y, start, x - start));
                } else {
                    x += 1;
                }
            }
        }
        Some(Self { size, runs })
    }
}

#[derive(Clone, Debug, Default)]
pub struct SyncSnapshot {
    pub enabled: bool,
    pub vault_id: Option<String>,
    pub relay_url: Option<String>,
    pub pairing_uri: Option<String>,
    pub recovery_key: Option<String>,
    pub qr: Option<QrMatrix>,
    pub worker: SyncWorkerStatus,
}

#[derive(Default)]
pub struct DesktopSync {
    worker: Option<SyncWorker>,
    enabled: bool,
    vault_id: Option<String>,
    relay_url: Option<String>,
    pairing_uri: Option<String>,
    recovery_key: Option<String>,
    qr: Option<QrMatrix>,
    wakers: Arc<Mutex<Vec<Waker>>>,
    remote_commit_gen: Arc<AtomicU64>,
}

impl DesktopSync {
    pub fn register_waker(&mut self, waker: Waker) {
        self.wakers.lock().unwrap().push(waker);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn remote_commit_generation(&self) -> u64 {
        self.remote_commit_gen.load(Ordering::Acquire)
    }

    pub fn snapshot(&self) -> SyncSnapshot {
        SyncSnapshot {
            enabled: self.enabled,
            vault_id: self.vault_id.clone(),
            relay_url: self.relay_url.clone(),
            pairing_uri: self.pairing_uri.clone(),
            recovery_key: self.recovery_key.clone(),
            qr: self.qr.clone(),
            worker: self
                .worker
                .as_ref()
                .map(SyncWorker::status)
                .unwrap_or_default(),
        }
    }

    pub fn wake_worker(&self) {
        if let Some(worker) = &self.worker {
            worker.wake();
        }
    }

    /// Initialize sync schema and resume background worker if already paired.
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
        let Ok(Some(key)) = load_sync_key(data_dir) else {
            return;
        };
        let _ = set_capture_active(store.connection(), true);
        self.activate_worker(data_dir, &vault_id, &relay_url, key, None);
    }

    /// Create a brand-new encrypted vault on `relay_url`, seed existing local data, and start syncing.
    pub fn create_vault(
        &mut self,
        store: &mut Store,
        data_dir: &Path,
        relay_url: &str,
        custom_transport: Option<Arc<dyn SyncTransport>>,
    ) -> Result<SyncSnapshot, String> {
        let relay_url = validate_relay_url(relay_url)?;
        let vault_id = new_id();
        let key = SyncKey::generate();
        save_sync_key(data_dir, &key).map_err(|e| format!("Could not store sync key: {e}"))?;
        enable_sync(store, &vault_id, &relay_url, &key, true)
            .map_err(|e| format!("Could not enable sync: {e}"))?;
        self.activate_worker(data_dir, &vault_id, &relay_url, key, custom_transport);
        Ok(self.snapshot())
    }

    /// Pair this Mac with an existing vault using a `moss-sync://v1?...` URI.
    pub fn pair_vault(
        &mut self,
        store: &mut Store,
        data_dir: &Path,
        pairing_uri: &str,
        custom_transport: Option<Arc<dyn SyncTransport>>,
    ) -> Result<SyncSnapshot, String> {
        let (relay_url, vault_id, key) = SyncKey::parse_pairing_uri(pairing_uri)
            .map_err(|e| format!("Invalid pairing link: {e}"))?;
        let relay_url = validate_relay_url(&relay_url)?;
        save_sync_key(data_dir, &key).map_err(|e| format!("Could not store sync key: {e}"))?;
        enable_sync(store, &vault_id, &relay_url, &key, false)
            .map_err(|e| format!("Could not configure sync: {e}"))?;
        self.activate_worker(data_dir, &vault_id, &relay_url, key, custom_transport);
        Ok(self.snapshot())
    }

    /// Stop background sync, turn off capture triggers, and remove the local key file.
    pub fn disconnect(&mut self, store: &mut Store, data_dir: &Path) -> Result<(), String> {
        self.worker.take();
        self.enabled = false;
        self.vault_id = None;
        self.relay_url = None;
        self.pairing_uri = None;
        self.recovery_key = None;
        self.qr = None;
        install_schema(store.connection()).map_err(|e| e.to_string())?;
        configure_vault(store.connection(), "", "", "", false).map_err(|e| e.to_string())?;
        let _ = remove_sync_key(data_dir);
        Ok(())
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
        let qr = QrMatrix::encode(&uri);
        let recovery = key.to_recovery_string();
        let bearer = key.relay_bearer_token(vault_id);
        let transport: Arc<dyn SyncTransport> = custom_transport
            .unwrap_or_else(|| Arc::new(HttpRelayTransport::new(relay_url, vault_id, bearer)));

        let wakers = Arc::clone(&self.wakers);
        let commit_gen = Arc::clone(&self.remote_commit_gen);
        let db_path = data_dir.join("workspace.sqlite3");

        let worker = SyncWorker::spawn(db_path, key, transport, POLL_INTERVAL, move |_| {
            commit_gen.fetch_add(1, Ordering::Release);
            if let Ok(list) = wakers.lock() {
                for wake in list.iter() {
                    wake();
                }
            }
        });
        worker.wake();

        self.worker = Some(worker);
        self.enabled = true;
        self.vault_id = Some(vault_id.to_owned());
        self.relay_url = Some(relay_url.to_owned());
        self.pairing_uri = Some(uri);
        self.recovery_key = Some(recovery);
        self.qr = qr;
    }
}

fn validate_relay_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Enter your Cloudflare relay URL.".into());
    }
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("Relay URL must start with https:// or http://.".into());
    }
    Ok(trimmed.to_owned())
}

fn sync_key_path(data_dir: &Path) -> PathBuf {
    data_dir.join("sync").join("key")
}

fn save_sync_key(data_dir: &Path, key: &SyncKey) -> io::Result<()> {
    let dir = data_dir.join("sync");
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(&dir)?;
    if !meta.file_type().is_dir()
        || meta.uid() != current_uid()
        || meta.permissions().mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Moss sync directory must be owned by you and private",
        ));
    }
    let tmp = dir.join("key.tmp");
    let _ = fs::remove_file(&tmp);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(key.to_recovery_string().as_bytes())?;
    file.sync_all()?;
    fs::rename(&tmp, sync_key_path(data_dir))?;
    Ok(())
}

fn load_sync_key(data_dir: &Path) -> io::Result<Option<SyncKey>> {
    let path = sync_key_path(data_dir);
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !meta.file_type().is_file()
        || meta.uid() != current_uid()
        || meta.permissions().mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Moss sync key must be an owner-only file",
        ));
    }
    let raw = fs::read_to_string(&path)?;
    let key = SyncKey::from_recovery_string(&raw)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    Ok(Some(key))
}

fn remove_sync_key(data_dir: &Path) -> io::Result<()> {
    match fs::remove_file(sync_key_path(data_dir)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Per-frame poll hook: debounces local-write nudges and flags incoming remote sync commits.
pub fn poll(s: &mut State, time: f64, tx: &mut Tx) -> bool {
    let (enabled, remote_gen) = match s.sync.lock() {
        Ok(guard) => (guard.is_enabled(), guard.remote_commit_generation()),
        Err(_) => return false,
    };
    if !enabled {
        return false;
    }

    // Wake background sync worker shortly after local SQLite writes.
    let local_changes = s.store.local_change_count();
    if local_changes != s.sync_last_local_changes {
        s.sync_last_local_changes = local_changes;
        s.sync_push_due_at = Some(time + LOCAL_WRITE_DEBOUNCE_SECS);
        tx.wake_after(Duration::from_millis(420));
    }
    if let Some(due) = s.sync_push_due_at {
        if time >= due {
            s.sync_push_due_at = None;
            if let Ok(guard) = s.sync.lock() {
                guard.wake_worker();
            }
        } else {
            tx.wake_after(Duration::from_secs_f64((due - time).max(0.05)));
        }
    }

    // Detect incoming remote commits from the background worker.
    if remote_gen != s.sync_seen_remote_gen {
        s.sync_seen_remote_gen = remote_gen;
        s.external_refresh_pending = true;
        s.external_check_at = 0.0;
        return true;
    }
    false
}

impl State {
    pub fn sync_enabled(&self) -> bool {
        self.sync
            .lock()
            .map(|guard| guard.is_enabled())
            .unwrap_or(false)
    }

    pub fn sync_snapshot(&self) -> SyncSnapshot {
        self.sync
            .lock()
            .map(|guard| guard.snapshot())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SettingsSection;
    use moss_core::PageKind;
    use moss_sync::InMemoryTransport;
    use rune::{Env, Runtime};
    use std::time::Instant;

    #[test]
    fn qr_matrix_and_key_file_permissions_work() {
        let dir = std::env::temp_dir().join(format!("moss-sync-key-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        let key = SyncKey::generate();
        save_sync_key(&dir, &key).unwrap();
        let meta = fs::symlink_metadata(sync_key_path(&dir)).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        let loaded = load_sync_key(&dir).unwrap().unwrap();
        assert_eq!(loaded, key);

        let uri = key.pairing_uri("https://moss-sync.example.workers.dev", "vault-123");
        let qr = QrMatrix::encode(&uri).expect("QR must encode pairing URI");
        assert!(qr.size >= 21);
        assert!(!qr.runs.is_empty());

        remove_sync_key(&dir).unwrap();
        assert!(load_sync_key(&dir).unwrap().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn desktop_sync_settings_ui_enables_pairs_syncs_and_disconnects() {
        let root = std::env::temp_dir().join(format!("moss-desktop-sync-{}", new_id()));
        let dir_a = root.join("mac-a");
        let dir_b = root.join("mac-b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();

        let relay = Arc::new(InMemoryTransport::new());
        let mut a = State::open(dir_a.clone(), None).unwrap();
        let mut b = State::open(dir_b.clone(), None).unwrap();

        // Create a page on Mac A BEFORE enabling sync, then create vault.
        let created = a
            .store
            .create_page(
                &a.workspace.id,
                None,
                "Synced Note",
                "🌿",
                PageKind::Document,
            )
            .unwrap();
        let snap_a = a
            .sync
            .lock()
            .unwrap()
            .create_vault(
                &mut a.store,
                &dir_a,
                "https://moss-sync.example.workers.dev",
                Some(relay.clone()),
            )
            .unwrap();
        assert!(snap_a.enabled);
        let pairing_uri = snap_a.pairing_uri.clone().expect("pairing URI present");
        assert!(snap_a.qr.is_some());

        // Pair Mac B using the pairing URI and wait for background SyncWorker to converge.
        b.sync
            .lock()
            .unwrap()
            .pair_vault(&mut b.store, &dir_b, &pairing_uri, Some(relay.clone()))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if b.store
                .get_page(&created.id)
                .unwrap()
                .is_some_and(|p| p.title == "Synced Note")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Mac B did not receive synced page"
            );
            std::thread::sleep(Duration::from_millis(25));
        }

        // Verify Settings -> Sync renders cleanly in Rune with QR code & controls.
        a.open_settings();
        a.select_settings_section(SettingsSection::Sync);
        let mut rt = Runtime::with_text(
            a,
            crate::ui::view,
            (1200., 800.),
            Env::new(false, 1.),
            rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
        );
        rt.frame(0.);
        assert!(rt.find("settings-page-sync").is_some());
        assert!(rt.find("settings-sync-qr").is_some());
        assert!(rt.find("settings-sync-copy-uri").is_some());

        // Clicking Disconnect in the UI removes the key and renders the setup form.
        let (dx, dy) = rt
            .find("settings-sync-disconnect")
            .expect("disconnect button present");
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(0.1);
        assert!(!rt.state.sync_enabled());
        assert!(rt.find("settings-sync-relay-url").is_some());

        // Clean up workers before removing temp dirs.
        b.sync_disconnect();
        drop(rt);
        drop(b);
        let _ = fs::remove_dir_all(&root);
    }
}
