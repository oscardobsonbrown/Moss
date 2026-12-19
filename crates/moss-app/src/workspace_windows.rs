use crate::state::{Modal, State};
use moss_core::{Block, Page, PageKind, Store, Workspace};
use rune::TextEdit;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// Standby windowless Rune slots registered at startup so newly created or
/// imported workspaces can open in separate windows without restarting Moss.
pub const STANDBY_WINDOW_SLOTS: usize = 8;

pub(crate) fn create_starter_page(store: &mut Store, workspace_id: &str) -> Result<Page, String> {
    let page = store
        .create_page(workspace_id, None, "", "", PageKind::Document)
        .map_err(|e| e.to_string())?;
    let block = Block::paragraph(&page.id, "", 0);
    store
        .save_blocks(&page.id, &[block])
        .map_err(|e| e.to_string())?;
    Ok(page)
}

impl State {
    pub fn open_standby(
        path: PathBuf,
        shared_preferences: Arc<Mutex<crate::state::Preferences>>,
        handles: Arc<Mutex<BTreeMap<String, rune::AppHandle<State>>>>,
        standby_handles: Arc<Mutex<Vec<rune::AppHandle<State>>>>,
        local_service: Arc<Mutex<Option<crate::local_service::LocalService>>>,
        sync: Arc<Mutex<crate::sync::DesktopSync>>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(&path)?;
        let mut store = Store::open(path.join("workspace.sqlite3"))?;
        store.set_history_actor(Some(moss_core::history::HistoryActor {
            id: "local-user".into(),
            name: "You".into(),
            kind: "person".into(),
        }))?;
        let external_data_version = store.external_data_version()?;
        let workspaces = store.list_workspaces()?;
        let prefs = shared_preferences.lock().unwrap().clone();
        Ok(Self {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            updates: Default::default(),
            editor_selection: None,
            editor_drag: None,
            editor_file_drop: None,
            editor_column_resize: None,
            editor_drag_cancelled: false,
            editor_drag_suppress_press: false,
            page_appearance: Default::default(),
            page_cover: Default::default(),
            archive_transfer: Default::default(),
            simple_table: Default::default(),
            graph_block: Default::default(),
            map_block: Default::default(),
            database_views: Default::default(),
            summary_jobs: Default::default(),
            table_window_jobs: Default::default(),
            live_quotes: Default::default(),
            local_service,
            sync,
            sync_last_local_changes: 0,
            sync_push_due_at: None,
            sync_seen_remote_gen: 0,
            agent_presence: Default::default(),
            presence_open: None,
            comments: Default::default(),
            history: Default::default(),
            recorder: Default::default(),
            store,
            path,
            workspaces,
            workspace: Workspace {
                id: String::new(),
                name: String::new(),
                icon: String::new(),
                created_at: String::new(),
            },
            pages: vec![],
            sidebar_tree: Default::default(),
            sidebar_reveal: Default::default(),
            focus_mode: Default::default(),
            sidebar_keyboard_controls: false,
            sidebar_sections: Default::default(),
            sidebar_section_menu: None,
            sidebar_section_name: TextEdit::new(""),
            sidebar_section_search: TextEdit::new(""),
            caret: Default::default(),
            tabs: vec![],
            active: 0,
            navigation_history: vec![],
            navigation_position: 0,
            navigating_history: false,
            shared_preferences,
            prefs_dirty: false,
            prefs_dirty_at: None,
            prefs,
            modal: None,
            settings: crate::settings::SettingsState::default(),
            search: TextEdit::new(""),
            all_workspaces: false,
            search_new_tab: false,
            search_selected: 0,
            search_ui: Default::default(),
            page_actions_search: TextEdit::new(""),
            hits: vec![],
            trash: vec![],
            filter: TextEdit::new(""),
            view_search: TextEdit::new(""),
            view_management: None,
            view_name_input: TextEdit::new(""),
            page_icon_picker: None,
            page_icon_search: TextEdit::new(""),
            block_commands: None,
            block_command_search: TextEdit::new(""),
            recent_page_icons: Vec::new(),
            #[cfg(test)]
            new_name: TextEdit::new(""),
            error: None,
            loading: true,
            standby: true,
            cell: TextEdit::new(""),
            editing_cell: None,
            selected_cell: None,
            record_peek: None,
            new_item_drafts: BTreeMap::new(),
            pending_empty_items: Vec::new(),
            gallery_settings_open: false,
            database_new_open: false,
            database_property_editor: None,
            filter_builder: None,
            metadata_menu: None,
            metadata_drag: Default::default(),
            computed_change_count: 0,
            computed_refresh_deferred: false,
            external_data_version,
            external_refresh_pending: false,
            external_check_at: 0.,
            collaboration_live: false,
            sidebar_page_menu: None,
            sidebar_favorites: Default::default(),
            sidebar_page_name: TextEdit::new(""),
            property_visibility: None,
            undated_open: false,
            undated_search: TextEdit::new(""),
            cell_picker: None,
            timeline_drag: None,
            handles,
            standby_handles,
        })
    }

    pub(crate) fn reset_workspace_runtime_state(&mut self) {
        self.recorder_dismiss();
        self.discard_all_drafts();
        self.modal = None;
        self.settings.dropdown = None;
        self.settings.delete_workspace_open = false;
        self.settings.delete_workspace_confirm = TextEdit::new("");
        self.settings.delete_workspace_error = None;
        self.settings.create_workspace_name = TextEdit::new("");
        self.settings.create_workspace_icon.clear();
        self.settings.create_workspace_icon_open = false;
        self.settings.create_workspace_icon_search = TextEdit::new("");
        self.settings.create_workspace_error = None;
        self.settings.general_feedback = None;
        self.settings.agent_feedback = None;
        self.settings.workspace_name_error = None;
        self.record_peek = None;
        self.tabs.clear();
        self.active = 0;
        self.navigation_history.clear();
        self.navigation_position = 0;
        self.navigating_history = false;
        self.pages.clear();
        self.sidebar_tree = Default::default();
        self.sidebar_favorites = Default::default();
        self.sidebar_sections = Default::default();
        self.sidebar_reveal = Default::default();
        self.sidebar_section_menu = None;
        self.sidebar_page_menu = None;
        self.page_icon_picker = None;
        self.block_commands = None;
        self.view_management = None;
        self.database_property_editor = None;
        self.filter_builder = None;
        self.metadata_menu = None;
        self.property_visibility = None;
        self.cell_picker = None;
        self.editing_cell = None;
        self.selected_cell = None;
        self.timeline_drag = None;
        self.gallery_settings_open = false;
        self.database_new_open = false;
        self.undated_open = false;
        self.editor_selection = None;
        self.editor_drag = None;
        self.editor_file_drop = None;
        self.editor_column_resize = None;
        self.comments = Default::default();
        self.history = Default::default();
        self.agent_presence.clear();
        self.presence_open = None;
        self.collaboration_live = false;
        self.hits.clear();
        self.trash.clear();
        self.error = None;
        self.summary_jobs = Default::default();
        self.table_window_jobs = Default::default();
    }

    pub fn bind_workspace(&mut self, workspace_id: &str) -> Result<(), String> {
        if !self.standby && !self.loading && !self.workspace.id.is_empty() {
            let _ = self.flush_current();
            self.save_preferences();
        }
        let workspaces = self.store.list_workspaces().map_err(|e| e.to_string())?;
        let workspace = workspaces
            .iter()
            .find(|w| w.id == workspace_id)
            .cloned()
            .ok_or_else(|| "Workspace does not exist.".to_owned())?;
        let prefs = self.shared_preferences.lock().unwrap().clone();
        self.reset_workspace_runtime_state();
        self.prefs = prefs;
        self.standby = false;
        self.loading = true;
        self.workspace = workspace;
        self.workspaces = workspaces;
        self.pages = self
            .store
            .page_suggestions(&self.workspace.id, 30)
            .map_err(|e| e.to_string())?;
        self.refresh_sidebar_tree();
        self.refresh_sidebar_favorites();
        self.refresh_sidebar_sections();
        let restore = self
            .prefs
            .tabs
            .get(&self.workspace.id)
            .cloned()
            .unwrap_or_default();
        let active = *self.prefs.active.get(&self.workspace.id).unwrap_or(&0);
        for id in restore {
            if self
                .store
                .get_page(&id)
                .ok()
                .flatten()
                .is_some_and(|p| p.workspace_id == self.workspace.id && p.deleted_at.is_none())
            {
                self.open_page(&id, true);
            }
        }
        if self.tabs.is_empty() {
            if let Some(id) = self.sidebar_tree.first_root().map(str::to_owned) {
                self.open_page(&id, true);
            }
        }
        if !self.tabs.is_empty() {
            self.active = active.min(self.tabs.len() - 1);
        }
        self.loading = false;
        if let Some(tab) = self.tab() {
            self.navigation_history.push(tab.page.id.clone());
        }
        self.computed_change_count = self.store.local_change_count();
        if let Ok(dv) = self.store.external_data_version() {
            self.external_data_version = dv;
        }
        self.save_preferences();
        Ok(())
    }

    pub fn unbind_to_standby(&mut self) {
        self.reset_workspace_runtime_state();
        self.standby = true;
        self.loading = true;
        self.prefs_dirty = false;
        self.prefs_dirty_at = None;
        self.workspace = Workspace {
            id: String::new(),
            name: String::new(),
            icon: String::new(),
            created_at: String::new(),
        };
    }

    pub fn broadcast_workspaces(&self) {
        let Ok(list) = self.store.list_workspaces() else {
            return;
        };
        let current_id = self.workspace.id.clone();
        if let Ok(handles) = self.handles.lock() {
            for (window_id, handle) in handles.iter() {
                if window_id == &current_id {
                    continue;
                }
                let list = list.clone();
                handle.update(move |s, _| {
                    if let Some(updated) = list.iter().find(|w| w.id == s.workspace.id) {
                        s.workspace = updated.clone();
                    }
                    s.workspaces = list;
                });
            }
        }
    }

    pub fn acquire_workspace_window(
        &mut self,
        workspace_id: &str,
    ) -> Option<rune::AppHandle<State>> {
        if let Ok(handles) = self.handles.lock() {
            if let Some(existing) = handles.get(workspace_id).cloned() {
                return Some(existing);
            }
        }
        let standby = self
            .standby_handles
            .lock()
            .ok()
            .and_then(|mut pool| pool.pop());
        if let Some(handle) = standby {
            let id = workspace_id.to_owned();
            if let Ok(mut handles) = self.handles.lock() {
                handles.insert(id.clone(), handle.clone());
            }
            handle.update(move |s, _| {
                let _ = s.bind_workspace(&id);
            });
            return Some(handle);
        }
        // Recycle an assigned window that is currently hidden so creating/importing
        // more than STANDBY_WINDOW_SLOTS workspaces never requires a restart.
        let recycled = self.handles.lock().ok().and_then(|mut handles| {
            let candidate = handles
                .iter()
                .find(|(id, handle)| id.as_str() != self.workspace.id && !handle.is_visible())
                .map(|(id, _)| id.clone())?;
            let handle = handles.remove(&candidate)?;
            handles.insert(workspace_id.to_owned(), handle.clone());
            Some(handle)
        });
        if let Some(handle) = recycled {
            let id = workspace_id.to_owned();
            handle.update(move |s, _| {
                let _ = s.bind_workspace(&id);
            });
            return Some(handle);
        }
        None
    }

    pub fn ensure_workspace_window(&mut self, workspace_id: &str) -> bool {
        if workspace_id == self.workspace.id {
            return true;
        }
        self.acquire_workspace_window(workspace_id).is_some()
    }

    pub fn open_workspace_window(&mut self, workspace_id: &str) -> bool {
        if workspace_id == self.workspace.id {
            self.modal = None;
            return true;
        }
        if let Some(handle) = self.acquire_workspace_window(workspace_id) {
            handle.open();
            self.modal = None;
            self.error = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn purge_workspace_preferences(
        &mut self,
        deleted_id: &str,
        next_workspace_id: &str,
    ) {
        let updated_prefs = {
            let mut shared = self.shared_preferences.lock().unwrap();
            shared.tabs.remove(deleted_id);
            shared.active.remove(deleted_id);
            shared.expanded_pages.remove(deleted_id);
            shared.sidebar_widths.remove(deleted_id);
            shared.collapsed_sidebars.remove(deleted_id);
            shared.selected_views.remove(deleted_id);
            shared.calendar_positions.remove(deleted_id);
            shared.favorite_pages.remove(deleted_id);
            shared.sidebar_sections.remove(deleted_id);
            shared.recent_pages.remove(deleted_id);
            if shared.workspace == deleted_id {
                shared.workspace = next_workspace_id.to_owned();
            }
            shared.clone()
        };
        self.prefs = updated_prefs.clone();
        let result = serde_json::to_vec(&updated_prefs)
            .map_err(|e| e.to_string())
            .and_then(|b| {
                std::fs::write(self.path.join("preferences.json.tmp"), b).map_err(|e| e.to_string())
            })
            .and_then(|_| {
                std::fs::rename(
                    self.path.join("preferences.json.tmp"),
                    self.path.join("preferences.json"),
                )
                .map_err(|e| e.to_string())
            });
        if let Err(e) = result {
            self.error = Some(format!("Could not save window settings: {e}"));
        }
        if let Ok(handles) = self.handles.lock() {
            for (window_id, handle) in handles.iter() {
                if window_id == deleted_id {
                    continue;
                }
                let prefs = updated_prefs.clone();
                handle.update(move |s, _| {
                    s.prefs = prefs;
                });
            }
        }
    }

    pub(crate) fn release_current_workspace_window(
        &mut self,
        deleted_id: &str,
        fallback_id: &str,
        tx: &mut rune::Tx,
    ) {
        let current_handle = self
            .handles
            .lock()
            .ok()
            .and_then(|mut handles| handles.remove(deleted_id));
        let fallback_handle = self
            .handles
            .lock()
            .ok()
            .and_then(|handles| handles.get(fallback_id).cloned());
        if let Some(fallback) = fallback_handle {
            self.unbind_to_standby();
            if let Some(handle) = current_handle {
                if let Ok(mut pool) = self.standby_handles.lock() {
                    pool.push(handle);
                }
            }
            fallback.open();
            tx.close_window();
            return;
        }
        self.unbind_to_standby();
        if let Err(error) = self.bind_workspace(fallback_id) {
            self.error = Some(error);
            return;
        }
        if let Some(handle) = current_handle {
            if let Ok(mut handles) = self.handles.lock() {
                handles.insert(fallback_id.to_owned(), handle);
            }
        }
    }

    pub fn open_create_workspace(&mut self) {
        self.settings.create_workspace_name = TextEdit::new("");
        self.settings.create_workspace_name.focused = true;
        self.settings.create_workspace_icon.clear();
        self.settings.create_workspace_icon_open = false;
        self.settings.create_workspace_icon_search = TextEdit::new("");
        self.settings.create_workspace_error = None;
        self.modal = Some(Modal::CreateWorkspace);
    }

    pub fn close_create_workspace(&mut self) {
        self.settings.create_workspace_icon_open = false;
        self.settings.create_workspace_name.focused = false;
        self.settings.create_workspace_icon_search.focused = false;
        self.settings.create_workspace_error = None;
        if self.modal == Some(Modal::CreateWorkspace) {
            self.modal = None;
        }
    }

    pub fn toggle_create_workspace_icon_picker(&mut self) {
        self.settings.create_workspace_icon_open = !self.settings.create_workspace_icon_open;
        if self.settings.create_workspace_icon_open {
            self.settings.create_workspace_icon_search = TextEdit::new("");
            self.settings.create_workspace_icon_search.focused = true;
            self.settings.create_workspace_icon_tab =
                crate::page_personalization::PageIconTab::Emoji;
            self.settings.create_workspace_icon_loading = false;
            self.settings.create_workspace_icon_error = None;
            self.settings.create_workspace_icon_generation = self.page_cover.next_generation();
            self.settings.create_workspace_icon_custom_icons = self.collect_custom_icon_assets();
            self.settings.create_workspace_name.focused = false;
        } else {
            self.settings.create_workspace_icon_search.focused = false;
            self.settings.create_workspace_icon_loading = false;
            self.settings.create_workspace_icon_error = None;
            self.settings.create_workspace_name.focused = true;
        }
    }

    pub fn set_create_workspace_icon(&mut self, icon: &str) {
        self.settings.create_workspace_icon = icon.to_owned();
        self.settings.create_workspace_icon_open = false;
        self.settings.create_workspace_icon_search.focused = false;
        self.settings.create_workspace_icon_loading = false;
        self.settings.create_workspace_icon_error = None;
        self.settings.create_workspace_name.focused = true;
    }

    pub fn submit_create_workspace(&mut self) -> bool {
        let trimmed = self.settings.create_workspace_name.text.trim().to_owned();
        if trimmed.is_empty() {
            self.settings.create_workspace_error = Some("Workspace name cannot be empty.".into());
            return false;
        }
        let icon = self.settings.create_workspace_icon.clone();
        let created = match self.store.create_workspace(&trimmed, &icon) {
            Ok(w) => w,
            Err(error) => {
                self.settings.create_workspace_error =
                    Some(format!("Could not create workspace: {error}"));
                return false;
            }
        };
        let _ = create_starter_page(&mut self.store, &created.id);
        if let Ok(list) = self.store.list_workspaces() {
            self.workspaces = list;
        }
        self.broadcast_workspaces();
        self.close_create_workspace();
        if !self.open_workspace_window(&created.id) {
            self.error = Some("Workspace created. Restart Moss to open it in a new window.".into());
        }
        true
    }
}
