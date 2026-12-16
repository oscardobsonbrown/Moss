use crate::page_personalization::PageIconTab;
use crate::state::{Modal, State};
use moss_core::Workspace;
use rune::{TextEdit, Tx};
use std::path::{Path, PathBuf};

pub const DEFAULT_SYNC_RELAY_URL: &str = "https://moss-sync-relay.oscardobsonbrown.workers.dev";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    Preferences,
    Connections,
    Sync,
    General,
    ImportExport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsDropdown {
    Appearance,
    WeekStart,
    WorkspaceIcon,
}

pub struct SettingsState {
    pub section: SettingsSection,
    pub dropdown: Option<SettingsDropdown>,
    pub workspace_name: TextEdit,
    pub workspace_name_error: Option<String>,
    pub icon_search: TextEdit,
    pub icon_tab: PageIconTab,
    pub icon_loading: bool,
    pub icon_error: Option<String>,
    pub icon_generation: u64,
    pub icon_custom_icons: Vec<String>,
    pub agent_feedback: Option<&'static str>,
    pub general_feedback: Option<&'static str>,
    pub codex_preview: Option<Result<String, &'static str>>,
    pub json_preview: Option<Result<String, &'static str>>,
    pub data_path_display: Option<String>,
    pub whisper_installed: bool,
    pub whisper_downloading: bool,
    pub whisper_progress: Option<u8>,
    pub whisper_error: Option<String>,
    pub delete_workspace_open: bool,
    pub delete_workspace_confirm: TextEdit,
    pub delete_workspace_error: Option<String>,
    pub delete_workspace_counts: (u64, u64),
    pub create_workspace_name: TextEdit,
    pub create_workspace_icon: String,
    pub create_workspace_icon_open: bool,
    pub create_workspace_icon_search: TextEdit,
    pub create_workspace_icon_tab: PageIconTab,
    pub create_workspace_icon_loading: bool,
    pub create_workspace_icon_error: Option<String>,
    pub create_workspace_icon_generation: u64,
    pub create_workspace_icon_custom_icons: Vec<String>,
    pub create_workspace_error: Option<String>,
    pub sync_relay_url: TextEdit,
    pub sync_pairing_input: TextEdit,
    pub sync_error: Option<String>,
    pub sync_feedback: Option<&'static str>,
    pub sync_show_recovery_key: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            section: SettingsSection::Preferences,
            dropdown: None,
            workspace_name: TextEdit::new(""),
            workspace_name_error: None,
            icon_search: TextEdit::new(""),
            icon_tab: PageIconTab::Emoji,
            icon_loading: false,
            icon_error: None,
            icon_generation: 0,
            icon_custom_icons: Vec::new(),
            agent_feedback: None,
            general_feedback: None,
            codex_preview: None,
            json_preview: None,
            data_path_display: None,
            whisper_installed: false,
            whisper_downloading: false,
            whisper_progress: None,
            whisper_error: None,
            delete_workspace_open: false,
            delete_workspace_confirm: TextEdit::new(""),
            delete_workspace_error: None,
            delete_workspace_counts: (0, 0),
            create_workspace_name: TextEdit::new(""),
            create_workspace_icon: String::new(),
            create_workspace_icon_open: false,
            create_workspace_icon_search: TextEdit::new(""),
            create_workspace_icon_tab: PageIconTab::Emoji,
            create_workspace_icon_loading: false,
            create_workspace_icon_error: None,
            create_workspace_icon_generation: 0,
            create_workspace_icon_custom_icons: Vec::new(),
            create_workspace_error: None,
            sync_relay_url: TextEdit::new(DEFAULT_SYNC_RELAY_URL),
            sync_pairing_input: TextEdit::new(""),
            sync_error: None,
            sync_feedback: None,
            sync_show_recovery_key: false,
        }
    }
}

impl State {
    pub fn open_settings(&mut self) {
        self.settings.dropdown = None;
        self.settings.agent_feedback = None;
        self.settings.general_feedback = None;
        self.settings.sync_error = None;
        self.settings.sync_feedback = None;
        self.settings.sync_show_recovery_key = false;
        self.settings.workspace_name_error = None;
        self.settings.delete_workspace_open = false;
        self.settings.delete_workspace_confirm = TextEdit::new("");
        self.settings.delete_workspace_error = None;
        self.settings.workspace_name = TextEdit::new(&self.workspace.name);
        self.refresh_settings_cache();
        self.modal = Some(Modal::Settings);
    }

    pub fn close_settings(&mut self) {
        self.settings.dropdown = None;
        self.settings.agent_feedback = None;
        self.settings.general_feedback = None;
        self.settings.sync_error = None;
        self.settings.sync_feedback = None;
        self.settings.sync_show_recovery_key = false;
        self.settings.workspace_name_error = None;
        self.settings.delete_workspace_open = false;
        self.settings.delete_workspace_confirm = TextEdit::new("");
        self.settings.delete_workspace_error = None;
        self.settings.workspace_name.focused = false;
        self.settings.icon_search.focused = false;
        self.settings.delete_workspace_confirm.focused = false;
        self.settings.sync_relay_url.focused = false;
        self.settings.sync_pairing_input.focused = false;
        if self.modal == Some(Modal::Settings) {
            self.modal = None;
        }
    }

    pub fn select_settings_section(&mut self, section: SettingsSection) {
        self.settings.section = section;
        self.settings.dropdown = None;
        self.settings.agent_feedback = None;
        self.settings.general_feedback = None;
        self.settings.sync_error = None;
        self.settings.sync_feedback = None;
        self.settings.sync_show_recovery_key = false;
        self.settings.workspace_name_error = None;
        self.settings.delete_workspace_open = false;
        self.settings.delete_workspace_confirm = TextEdit::new("");
        self.settings.delete_workspace_error = None;
        self.settings.delete_workspace_confirm.focused = false;
        if section == SettingsSection::General {
            self.settings.workspace_name = TextEdit::new(&self.workspace.name);
            self.refresh_settings_cache();
        } else if section == SettingsSection::Connections {
            self.refresh_settings_cache();
        }
    }

    fn refresh_settings_cache(&mut self) {
        self.settings.codex_preview = Some(agent_setup_text(&self.path, true));
        self.settings.json_preview = Some(agent_setup_text(&self.path, false));
        self.settings.data_path_display = Some(
            std::path::absolute(&self.path)
                .unwrap_or_else(|_| self.path.clone())
                .display()
                .to_string(),
        );
        self.settings.whisper_installed = moss_audio::is_whisper_turbo_installed(&self.path);
    }

    pub fn toggle_settings_dropdown(&mut self, dropdown: SettingsDropdown) {
        if self.settings.dropdown == Some(dropdown) {
            self.settings.dropdown = None;
            self.settings.icon_search.focused = false;
            self.settings.icon_loading = false;
            self.settings.icon_error = None;
        } else {
            self.settings.dropdown = Some(dropdown);
            if dropdown == SettingsDropdown::WorkspaceIcon {
                self.settings.icon_search = TextEdit::new("");
                self.settings.icon_search.focused = true;
                self.settings.icon_tab = PageIconTab::Emoji;
                self.settings.icon_loading = false;
                self.settings.icon_error = None;
                self.settings.icon_generation = self.page_cover.next_generation();
                self.settings.icon_custom_icons = self.collect_custom_icon_assets();
            }
        }
    }

    pub fn dismiss_settings_dropdown(&mut self) {
        self.settings.dropdown = None;
        self.settings.icon_search.focused = false;
        self.settings.icon_loading = false;
        self.settings.icon_error = None;
    }

    pub fn set_settings_icon_tab(&mut self, tab: PageIconTab) {
        self.settings.icon_tab = tab;
        self.settings.icon_error = None;
        self.settings.icon_search.focused = tab == PageIconTab::Emoji;
    }

    pub fn set_create_workspace_icon_tab(&mut self, tab: PageIconTab) {
        self.settings.create_workspace_icon_tab = tab;
        self.settings.create_workspace_icon_error = None;
        self.settings.create_workspace_icon_search.focused = tab == PageIconTab::Emoji;
    }

    pub fn upload_workspace_icon(&mut self, create: bool, generation: u64, path: PathBuf) {
        let valid = if create {
            self.modal == Some(Modal::CreateWorkspace)
                && self.settings.create_workspace_icon_open
                && self.settings.create_workspace_icon_generation == generation
                && !self.settings.create_workspace_icon_loading
        } else {
            self.modal == Some(Modal::Settings)
                && self.settings.dropdown == Some(SettingsDropdown::WorkspaceIcon)
                && self.settings.icon_generation == generation
                && !self.settings.icon_loading
        };
        if !valid {
            return;
        }
        if let Err(error) = self.spawn_workspace_icon_upload(create, generation, path) {
            if create {
                self.settings.create_workspace_icon_error = Some(error);
            } else {
                self.settings.icon_error = Some(error);
            }
        } else if create {
            self.settings.create_workspace_icon_loading = true;
            self.settings.create_workspace_icon_error = None;
        } else {
            self.settings.icon_loading = true;
            self.settings.icon_error = None;
        }
    }

    pub fn save_workspace_name(&mut self) -> bool {
        let trimmed = self.settings.workspace_name.text.trim().to_owned();
        if trimmed.is_empty() {
            self.settings.workspace_name_error = Some("Workspace name cannot be empty.".into());
            return false;
        }
        if trimmed == self.workspace.name {
            self.settings.workspace_name_error = None;
            return true;
        }
        match self
            .store
            .update_workspace(&self.workspace.id, &trimmed, &self.workspace.icon)
        {
            Ok(updated) => {
                self.settings.workspace_name = TextEdit::new(&updated.name);
                self.settings.workspace_name_error = None;
                self.settings.general_feedback = Some("Workspace name saved.");
                self.apply_workspace_update(updated);
                true
            }
            Err(error) => {
                self.settings.workspace_name_error =
                    Some(format!("Could not save workspace name: {error}"));
                false
            }
        }
    }

    pub fn set_workspace_icon(&mut self, icon: &str) -> bool {
        match self
            .store
            .update_workspace(&self.workspace.id, &self.workspace.name, icon)
        {
            Ok(updated) => {
                self.dismiss_settings_dropdown();
                self.settings.general_feedback = Some("Workspace icon updated.");
                self.apply_workspace_update(updated);
                true
            }
            Err(error) => {
                self.error = Some(format!("Could not save workspace icon: {error}"));
                false
            }
        }
    }

    fn apply_workspace_update(&mut self, updated: Workspace) {
        let id = updated.id.clone();
        self.workspace = updated.clone();
        if let Ok(list) = self.store.list_workspaces() {
            self.workspaces = list;
        } else if let Some(entry) = self.workspaces.iter_mut().find(|w| w.id == id) {
            *entry = updated.clone();
        }
        if let Ok(handles) = self.handles.lock() {
            for (window_id, handle) in handles.iter() {
                if window_id == &id {
                    continue;
                }
                let updated = updated.clone();
                handle.update(move |s, _| {
                    if let Ok(list) = s.store.list_workspaces() {
                        s.workspaces = list;
                    } else if let Some(entry) = s.workspaces.iter_mut().find(|w| w.id == updated.id)
                    {
                        *entry = updated;
                    }
                });
            }
        }
    }

    pub fn copy_agent_setup(&mut self, tx: &mut Tx, codex: bool) {
        let feedback = match agent_setup_text(&self.path, codex) {
            Ok(text) => {
                tx.copy(text);
                "Copied to the clipboard."
            }
            Err(message) => message,
        };
        self.settings.agent_feedback = Some(feedback);
    }

    pub fn copy_workspace_id(&mut self, tx: &mut Tx) {
        tx.copy(self.workspace.id.clone());
        self.settings.general_feedback = Some("Workspace ID copied.");
    }

    pub fn copy_data_path(&mut self, tx: &mut Tx) {
        let path = std::path::absolute(&self.path)
            .unwrap_or_else(|_| self.path.clone())
            .display()
            .to_string();
        tx.copy(path);
        self.settings.general_feedback = Some("Data folder path copied.");
    }

    pub fn sync_create_vault(&mut self) -> bool {
        self.settings.sync_error = None;
        self.settings.sync_feedback = None;
        let url = self.settings.sync_relay_url.text.clone();
        let result = self
            .sync
            .lock()
            .map_err(|_| "Sync service unavailable.".to_owned())
            .and_then(|mut guard| guard.create_vault(&mut self.store, &self.path, &url, None));
        match result {
            Ok(_) => {
                self.settings.sync_feedback = Some("Encrypted sync enabled.");
                self.sync_last_local_changes = self.store.local_change_count();
                true
            }
            Err(error) => {
                self.settings.sync_error = Some(error);
                false
            }
        }
    }

    pub fn sync_pair_vault(&mut self) -> bool {
        self.settings.sync_error = None;
        self.settings.sync_feedback = None;
        let uri = self.settings.sync_pairing_input.text.clone();
        let result = self
            .sync
            .lock()
            .map_err(|_| "Sync service unavailable.".to_owned())
            .and_then(|mut guard| guard.pair_vault(&mut self.store, &self.path, &uri, None));
        match result {
            Ok(_) => {
                self.settings.sync_pairing_input = TextEdit::new("");
                self.settings.sync_feedback = Some("Device paired. Pulling workspace data.");
                self.sync_last_local_changes = self.store.local_change_count();
                true
            }
            Err(error) => {
                self.settings.sync_error = Some(error);
                false
            }
        }
    }

    pub fn sync_now(&mut self) {
        self.settings.sync_error = None;
        if let Ok(guard) = self.sync.lock() {
            guard.wake_worker();
            self.settings.sync_feedback = Some("Sync triggered.");
        }
    }

    pub fn sync_disconnect(&mut self) {
        self.settings.sync_error = None;
        self.settings.sync_feedback = None;
        let result = self
            .sync
            .lock()
            .map_err(|_| "Sync service unavailable.".to_owned())
            .and_then(|mut guard| guard.disconnect(&mut self.store, &self.path));
        match result {
            Ok(()) => {
                self.settings.sync_show_recovery_key = false;
                self.settings.sync_feedback =
                    Some("Sync disconnected. Local data remains on this Mac.");
            }
            Err(error) => {
                self.settings.sync_error = Some(error);
            }
        }
    }

    pub fn copy_sync_pairing_uri(&mut self, tx: &mut Tx) {
        if let Some(uri) = self.sync_snapshot().pairing_uri {
            tx.copy(uri);
            self.settings.sync_feedback = Some("Pairing link copied.");
        }
    }

    pub fn copy_sync_vault_id(&mut self, tx: &mut Tx) {
        if let Some(id) = self.sync_snapshot().vault_id {
            tx.copy(id);
            self.settings.sync_feedback = Some("Vault ID copied.");
        }
    }

    pub fn copy_sync_recovery_key(&mut self, tx: &mut Tx) {
        if let Some(key) = self.sync_snapshot().recovery_key {
            tx.copy(key);
            self.settings.sync_feedback = Some("Recovery key copied.");
        }
    }

    pub fn open_delete_workspace_confirm(&mut self) {
        if self.workspaces.len() <= 1 {
            return;
        }
        self.settings.dropdown = None;
        self.settings.icon_search.focused = false;
        self.settings.workspace_name.focused = false;
        self.settings.delete_workspace_counts = self
            .store
            .workspace_counts(&self.workspace.id)
            .unwrap_or((0, 0));
        self.settings.delete_workspace_confirm = TextEdit::new("");
        self.settings.delete_workspace_confirm.focused = true;
        self.settings.delete_workspace_error = None;
        self.settings.delete_workspace_open = true;
    }

    pub fn close_delete_workspace_confirm(&mut self) {
        self.settings.delete_workspace_open = false;
        self.settings.delete_workspace_confirm = TextEdit::new("");
        self.settings.delete_workspace_confirm.focused = false;
        self.settings.delete_workspace_error = None;
    }

    pub fn confirm_delete_workspace(&mut self, tx: &mut Tx) -> bool {
        if self.workspaces.len() <= 1 {
            self.settings.delete_workspace_error =
                Some("Create another workspace before deleting this one.".into());
            return false;
        }
        if self.archive_transfer.busy {
            self.settings.delete_workspace_error = Some(
                "Wait for the archive transfer to finish before deleting this workspace.".into(),
            );
            return false;
        }
        if self.recorder.session.is_some() {
            self.settings.delete_workspace_error =
                Some("Stop the active audio recording before deleting this workspace.".into());
            return false;
        }
        if self.settings.delete_workspace_confirm.text.trim() != self.workspace.name {
            self.settings.delete_workspace_error =
                Some("Type the exact workspace name to confirm.".into());
            return false;
        }
        let target_id = self.workspace.id.clone();
        let fallback_id = match self
            .workspaces
            .iter()
            .find(|w| w.id != target_id)
            .map(|w| w.id.clone())
        {
            Some(id) => id,
            None => {
                self.settings.delete_workspace_error =
                    Some("Create another workspace before deleting this one.".into());
                return false;
            }
        };
        if let Err(error) = self.store.delete_workspace(&target_id) {
            self.settings.delete_workspace_error =
                Some(format!("Could not delete workspace: {error}"));
            return false;
        }
        self.purge_workspace_preferences(&target_id, &fallback_id);
        if let Ok(list) = self.store.list_workspaces() {
            self.workspaces = list;
        }
        self.broadcast_workspaces();
        self.close_delete_workspace_confirm();
        self.close_settings();
        self.release_current_workspace_window(&target_id, &fallback_id, tx);
        true
    }
}

pub fn agent_setup_text(data: &Path, codex: bool) -> Result<String, &'static str> {
    let command = std::env::var_os("MOSS_MCP_ADAPTER")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .map(|path| path.with_file_name("moss-mcp"))
        })
        .filter(|path| path.is_file())
        .ok_or("The Moss MCP adapter is missing. Reinstall Moss or run cargo build -p moss-mcp in the development checkout.")?;
    let data = std::path::absolute(data).map_err(|_| "Could not find the Moss data folder.")?;
    let (Some(command), Some(data)) = (command.to_str(), data.to_str()) else {
        return Err("The app or data folder path is not valid UTF-8.");
    };
    if codex {
        let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
        Ok(format!(
            "codex mcp add moss --env {} -- {}",
            quote(&format!("MOSS_DATA_DIR={data}")),
            quote(command),
        ))
    } else {
        let settings = serde_json::json!({
            "mcpServers": { "moss": { "command": command, "env": { "MOSS_DATA_DIR": data } } }
        });
        Ok(format!("{settings:#}"))
    }
}

fn installed_bundle_version() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let bundle = exe.ancestors().nth(3)?;
    if bundle.extension().and_then(|ext| ext.to_str()) == Some("app")
        && exe == bundle.join("Contents/MacOS/Moss")
    {
        moss_updater::bundle::installed_version(bundle).map(moss_updater::version::format_version)
    } else {
        None
    }
}

pub fn app_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        installed_bundle_version()
            .or_else(|| option_env!("MOSS_VERSION").map(str::to_owned))
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned())
    })
}

pub fn version_string() -> String {
    format!(
        "Moss {}{}",
        app_version(),
        if cfg!(debug_assertions) {
            " · Local dev"
        } else {
            ""
        }
    )
}

#[cfg(test)]
mod version_tests {
    use super::{app_version, version_string};

    #[test]
    fn runtime_version_falls_back_outside_app_bundle() {
        assert!(!app_version().is_empty());
        assert!(version_string().starts_with(&format!("Moss {}", app_version())));
    }
}
