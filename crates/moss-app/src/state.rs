use moss_core::*;
use rune::TextEdit;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Default)]
pub struct RectSlots {
    slots: std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, rune::Live<[f32; 4]>>>>,
}
impl RectSlots {
    pub fn slot(&self, key: &str) -> rune::Live<[f32; 4]> {
        let mut map = self.slots.borrow_mut();
        if let Some(live) = map.get(key) {
            return live.clone();
        }
        let live = rune::Live::new([0.; 4]);
        map.insert(key.to_owned(), live.clone());
        live
    }
    pub fn get(&self, key: &str) -> Option<[f32; 4]> {
        let rect = self.slots.borrow().get(key)?.get();
        (rect[2] > 0. && rect[3] > 0.).then_some(rect)
    }
}
pub struct EditableBlock {
    pub block: Block,
    pub edit: TextEdit,
}
pub struct Tab {
    pub page: Page,
    pub ancestors: Vec<BreadcrumbItem>,
    pub title: TextEdit,
    pub blocks: Vec<EditableBlock>,
    pub(crate) saved_blocks: Vec<Block>,
    pub block_rects: RectSlots,
    pub scroll: std::rc::Rc<std::cell::Cell<rune::ScrollPos>>,
    pub toolbar_backdrop: rune::Live<f32>,
    pub toolbar_over_cover: rune::Live<f32>,
    pub choosing_type: bool,
    pub child_pages: Option<PageChildren>,
    pub page_links: BTreeMap<String, Page>,
    pub child_page_cursor: Option<(PageCursor, bool)>,
    pub database: Option<Database>,
    pub record_context: Option<(Database, Record)>,
    pub records: Vec<Record>,
    pub table_window: Option<crate::table_window::TableWindow>,
    pub created_record_ids: Vec<String>,
    pub has_more_records: bool,
    pub gallery_previews: BTreeMap<String, String>,
    pub gallery_covers: BTreeMap<String, PageCover>,
    pub record_icons: BTreeMap<String, String>,
    pub record_has_content: BTreeMap<String, bool>,
    pub relation_titles: BTreeMap<String, String>,
    pub summary_values: BTreeMap<String, crate::table_summaries::SummaryValue>,
    pub summary_key: String,
    pub summary_epoch: u64,
    pub title_search: String,
    pub view: usize,
    pub offset: u64,
    pub(crate) paging_next: Option<RecordCursor>,
    pub(crate) paging_previous: Option<RecordCursor>,
    pub(crate) paging_request: Option<(RecordCursor, PageDirection)>,
    pub calendar_month: chrono::NaiveDate,
    pub timeline_start: chrono::NaiveDate,
    pub(crate) dirty_title: bool,
    pub(crate) dirty_blocks: bool,
    pub(crate) editor_history: crate::editor_undo::EditorHistory,
}
pub struct CellTarget {
    pub record_id: String,
    pub property_id: Option<String>,
    pub expected_value: Value,
    pub save_failed: bool,
    pub repeat_values: Option<BTreeMap<String, Value>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PeekMode {
    Side,
    Center,
}
pub struct RecordPeek {
    pub database: Database,
    pub record: Record,
    pub page: Page,
    pub title: TextEdit,
    pub blocks: Vec<EditableBlock>,
    pub(crate) saved_blocks: Vec<Block>,
    pub block_rects: RectSlots,
    pub page_links: BTreeMap<String, Page>,
    pub mode: PeekMode,
    pub dirty_title: bool,
    pub dirty_blocks: bool,
    pub(crate) editor_history: crate::editor_undo::EditorHistory,
}
pub struct NewItemDraft {
    pub record: Option<Record>,
    pub page: Option<Page>,
    pub blocks: Vec<Block>,
    pub created_link: Option<Block>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modal {
    Search,
    Settings,
    PageActions,
    Appearance,
    Trash,
    Workspace,
    CreateWorkspace,
    Views,
    BreadcrumbOverflow,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Preferences {
    pub dark: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic_updates: Option<bool>,
    #[serde(default)]
    pub mcp_enabled: bool,
    #[serde(default)]
    pub start_week_on_monday: bool,
    #[serde(default)]
    pub week_start: Option<u8>,
    pub workspace: String,
    pub tabs: BTreeMap<String, Vec<String>>,
    pub active: BTreeMap<String, usize>,
    #[serde(default)]
    pub expanded_pages: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub sidebar_widths: BTreeMap<String, f32>,
    #[serde(default)]
    pub collapsed_sidebars: BTreeMap<String, bool>,
    #[serde(default)]
    pub selected_views: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub calendar_positions: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub favorite_pages: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub sidebar_sections: BTreeMap<String, Vec<crate::sidebar_sections::SidebarSection>>,
    #[serde(default)]
    pub recent_pages: BTreeMap<String, Vec<String>>,
}
impl Preferences {
    pub fn week_start(&self) -> u8 {
        self.week_start
            .filter(|day| *day < 7)
            .unwrap_or(u8::from(self.start_week_on_monday))
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchPreviewProp {
    pub name: String,
    pub value: String,
    pub pill_color: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchPreview {
    pub page_id: String,
    pub title: String,
    pub icon: String,
    pub kind: PageKind,
    pub breadcrumb: String,
    pub workspace_name: String,
    pub edited_label: String,
    pub excerpt: String,
    pub props: Vec<SearchPreviewProp>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchHitMeta {
    pub path: String,
    pub bucket: &'static str,
    pub edited_label: String,
}

#[derive(Clone, Debug)]
pub struct SearchUiState {
    pub show_preview: bool,
    pub show_filters: bool,
    pub title_only: bool,
    pub kind_filter: Option<PageKind>,
    pub rev: u64,
    pub paths: std::collections::HashMap<String, String>,
    pub hit_meta: Vec<SearchHitMeta>,
    pub preview: Option<SearchPreview>,
}

impl Default for SearchUiState {
    fn default() -> Self {
        Self {
            show_preview: true,
            show_filters: false,
            title_only: false,
            kind_filter: None,
            rev: 0,
            paths: std::collections::HashMap::new(),
            hit_meta: Vec::new(),
            preview: None,
        }
    }
}

pub struct State {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub updates: crate::updater::Window,
    pub local_service: std::sync::Arc<std::sync::Mutex<Option<crate::local_service::LocalService>>>,
    pub sync: std::sync::Arc<std::sync::Mutex<crate::sync::DesktopSync>>,
    pub(crate) sync_last_local_changes: u64,
    pub(crate) sync_push_due_at: Option<f64>,
    pub(crate) sync_seen_remote_gen: u64,
    pub agent_presence: std::collections::HashMap<String, Vec<(String, String)>>,
    pub presence_open: Option<String>,
    pub comments: crate::comments::CommentsState,
    pub history: crate::history::HistoryState,
    pub recorder: crate::recorder::RecorderState,
    pub editor_selection: Option<crate::editor_selection::Selection>,
    pub editor_drag: Option<crate::editor_drag::BlockDrag>,
    pub editor_file_drop: Option<crate::editor_drag::FileDrop>,
    pub editor_column_resize: Option<crate::editor_drag::ColumnResize>,
    pub editor_drag_cancelled: bool,
    pub editor_drag_suppress_press: bool,
    pub page_appearance: crate::page_appearance::PageAppearance,
    pub page_cover: crate::page_covers::CoverState,
    pub archive_transfer: crate::archive_transfer::ArchiveTransfer,
    pub simple_table: crate::simple_table::SimpleTableState,
    pub graph_block: crate::graph_block::GraphBlockState,
    pub map_block: crate::map_block::MapBlockState,
    pub database_views: crate::database_views::DatabaseViews,
    pub summary_jobs: crate::table_summaries::SummaryJobs,
    pub table_window_jobs: crate::table_window::TableWindowJobs,
    pub live_quotes: crate::live_quotes::LiveQuotes,
    pub store: Store,
    pub path: PathBuf,
    pub workspaces: Vec<Workspace>,
    pub workspace: Workspace,
    pub pages: Vec<Page>,
    pub sidebar_tree: crate::sidebar_tree::SidebarTree,
    pub sidebar_reveal: crate::sidebar_reveal::SidebarReveal,
    pub focus_mode: crate::focus_mode::FocusMode,
    pub sidebar_keyboard_controls: bool,
    pub sidebar_sections: crate::sidebar_sections::SidebarSections,
    pub sidebar_section_menu: Option<crate::sidebar_section_menu::SidebarSectionMenu>,
    pub sidebar_section_name: TextEdit,
    pub sidebar_section_search: TextEdit,
    pub caret: crate::caret::CaretBlink,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub navigation_history: Vec<String>,
    pub navigation_position: usize,
    pub(crate) navigating_history: bool,
    pub prefs: Preferences,
    pub shared_preferences: std::sync::Arc<std::sync::Mutex<Preferences>>,
    pub(crate) prefs_dirty: bool,
    pub(crate) prefs_dirty_at: Option<f64>,
    pub modal: Option<Modal>,
    pub settings: crate::settings::SettingsState,
    pub search: TextEdit,
    pub all_workspaces: bool,
    pub search_new_tab: bool,
    pub search_selected: usize,
    pub search_ui: SearchUiState,
    pub page_actions_search: TextEdit,
    pub hits: Vec<SearchHit>,
    pub trash: Vec<Page>,
    pub filter: TextEdit,
    pub view_search: TextEdit,
    pub view_management: Option<crate::view_management::ViewEditor>,
    pub view_name_input: TextEdit,
    pub page_icon_picker: Option<crate::page_personalization::PageIconPicker>,
    pub page_icon_search: TextEdit,
    pub block_commands: Option<crate::block_commands::BlockCommands>,
    pub block_command_search: TextEdit,
    pub recent_page_icons: Vec<String>,
    #[cfg(test)]
    pub new_name: TextEdit,
    pub error: Option<String>,
    pub(crate) loading: bool,
    pub standby: bool,
    pub cell: TextEdit,
    pub editing_cell: Option<CellTarget>,
    pub selected_cell: Option<(String, Option<String>)>,
    pub record_peek: Option<RecordPeek>,
    pub new_item_drafts: BTreeMap<String, NewItemDraft>,
    pub pending_empty_items: Vec<String>,
    pub gallery_settings_open: bool,
    pub database_new_open: bool,
    pub database_property_editor: Option<crate::database_properties::PropertyEditor>,
    pub filter_builder: Option<crate::filter_builder::FilterBuilderState>,
    pub metadata_menu: Option<crate::database_properties::MetadataMenu>,
    pub metadata_drag: crate::database_properties::MetadataDrag,
    pub computed_change_count: u64,
    pub computed_refresh_deferred: bool,
    pub(crate) external_data_version: i64,
    pub(crate) external_refresh_pending: bool,
    pub(crate) external_check_at: f64,
    pub(crate) collaboration_live: bool,
    pub sidebar_page_menu: Option<crate::sidebar_page_menu::SidebarPageMenu>,
    pub sidebar_favorites: crate::sidebar_favorites::SidebarFavorites,
    pub sidebar_page_name: TextEdit,
    pub property_visibility: Option<crate::database_properties::PropertyVisibility>,
    pub undated_open: bool,
    pub undated_search: TextEdit,
    pub cell_picker: Option<crate::property_controls::CellPicker>,
    pub timeline_drag: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
    pub handles: std::sync::Arc<std::sync::Mutex<BTreeMap<String, rune::AppHandle<State>>>>,
    pub standby_handles: std::sync::Arc<std::sync::Mutex<Vec<rune::AppHandle<State>>>>,
}
impl State {
    pub fn data_path() -> PathBuf {
        std::env::var_os("MOSS_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let support = PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                    .join("Library/Application Support");
                support.join("Moss")
            })
    }
    pub fn open(
        path: PathBuf,
        workspace_id: Option<&str>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(&path)?;
        let mut store = Store::open(path.join("workspace.sqlite3"))?;
        store.set_history_actor(Some(moss_core::history::HistoryActor {
            id: "local-user".into(),
            name: "You".into(),
            kind: "person".into(),
        }))?;
        let external_data_version = store.external_data_version()?;
        if store.list_workspaces()?.is_empty() {
            if std::env::var_os("MOSS_DEMO").is_some_and(|value| value != "0") {
                store.seed_demo_workspaces()?;
            } else {
                let w = store.create_workspace("Personal", "◈")?;
                let page =
                    store.create_page(&w.id, None, "My workspace", "📖", PageKind::Document)?;
                let mut blocks = vec![
                    Block::paragraph(&page.id, "A place for your notes, plans, and ideas.", 0),
                    Block::paragraph(&page.id, "Make room for what matters", 1),
                    Block::paragraph(
                        &page.id,
                        "Start writing here. Add a page from the sidebar, or press / in an empty block to choose a block type.",
                        2,
                    ),
                    Block::paragraph(&page.id, "Everything you write stays on this Mac.", 3),
                ];
                blocks[1].kind = BlockKind::Heading2;
                store.save_blocks(&page.id, &blocks)?;
            }
        }
        let workspaces = store.list_workspaces()?;
        let prefs: Preferences = std::fs::read(path.join("preferences.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let id = workspace_id.unwrap_or(&prefs.workspace);
        let workspace = workspaces
            .iter()
            .find(|w| w.id == id)
            .unwrap_or(&workspaces[0])
            .clone();
        let pages = store.page_suggestions(&workspace.id, 30)?;
        let restore = prefs.tabs.get(&workspace.id).cloned().unwrap_or_default();
        let active = *prefs.active.get(&workspace.id).unwrap_or(&0);
        let mut s = Self {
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
            local_service: Default::default(),
            sync: Default::default(),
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
            workspace,
            pages,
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
            shared_preferences: std::sync::Arc::new(std::sync::Mutex::new(prefs.clone())),
            prefs_dirty: false,
            prefs_dirty_at: None,
            prefs,
            modal: None,
            settings: crate::settings::SettingsState::default(),
            search: TextEdit::new(""),
            all_workspaces: false,
            search_new_tab: false,
            search_selected: 0,
            search_ui: SearchUiState::default(),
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
            standby: false,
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
            handles: Default::default(),
            standby_handles: Default::default(),
        };
        s.refresh_sidebar_tree();
        s.refresh_sidebar_favorites();
        s.refresh_sidebar_sections();
        for id in restore {
            if s.store
                .get_page(&id)?
                .is_some_and(|p| p.workspace_id == s.workspace.id && p.deleted_at.is_none())
            {
                s.open_page(&id, true);
            }
        }
        if s.tabs.is_empty() {
            if let Some(id) = s.sidebar_tree.first_root().map(str::to_owned) {
                s.open_page(&id, true);
            }
        }
        if !s.tabs.is_empty() {
            s.active = active.min(s.tabs.len() - 1);
        }
        s.loading = false;
        if let Some(tab) = s.tab() {
            s.navigation_history.push(tab.page.id.clone());
        }
        s.computed_change_count = s.store.local_change_count();
        s.sync_last_local_changes = s.store.local_change_count();
        Ok(s)
    }
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }
    pub fn sidebar_width(&self, window_width: f32) -> f32 {
        let requested = self
            .prefs
            .sidebar_widths
            .get(&self.workspace.id)
            .copied()
            .filter(|w| w.is_finite())
            .unwrap_or(270.);
        requested.clamp(200., (window_width - 400.).clamp(200., 480.))
    }
    pub fn sidebar_collapsed(&self) -> bool {
        self.prefs
            .collapsed_sidebars
            .get(&self.workspace.id)
            .copied()
            .unwrap_or(false)
    }
    pub fn sidebar_compact(&self) -> bool {
        !self.focus_mode.enabled && self.sidebar_collapsed() && !self.sidebar_reveal.visible
    }
    pub fn toggle_sidebar(&mut self) {
        if self.focus_mode.enabled {
            self.set_focus_mode(false);
            if self.sidebar_collapsed() {
                self.prefs
                    .collapsed_sidebars
                    .insert(self.workspace.id.clone(), false);
                self.save_preferences();
            }
            return;
        }
        self.close_sidebar_reveal();
        let collapsed = !self.sidebar_collapsed();
        self.prefs
            .collapsed_sidebars
            .insert(self.workspace.id.clone(), collapsed);
        self.save_preferences();
    }
    pub fn set_sidebar_width(&mut self, width: f32, window_width: f32) {
        if width.is_finite() {
            self.prefs
                .sidebar_widths
                .insert(self.workspace.id.clone(), width);
            let width = self.sidebar_width(window_width).round();
            self.prefs
                .sidebar_widths
                .insert(self.workspace.id.clone(), width);
        }
    }
    fn sync_preferences_in_memory(&mut self) {
        let owner = self.shared_preferences.clone();
        let mut shared = owner.lock().unwrap();
        shared.workspace = self.workspace.id.clone();
        if let Some(collapsed) = self.prefs.collapsed_sidebars.get(&self.workspace.id) {
            shared
                .collapsed_sidebars
                .insert(self.workspace.id.clone(), *collapsed);
        }
        if let Some(width) = self.prefs.sidebar_widths.get(&self.workspace.id) {
            shared
                .sidebar_widths
                .insert(self.workspace.id.clone(), *width);
        }
        shared.tabs.insert(
            self.workspace.id.clone(),
            self.tabs.iter().map(|t| t.page.id.clone()).collect(),
        );
        shared.active.insert(self.workspace.id.clone(), self.active);
        let selected = shared
            .selected_views
            .entry(self.workspace.id.clone())
            .or_default();
        for tab in &self.tabs {
            if let Some(view) = tab.database.as_ref().and_then(|db| db.views.get(tab.view)) {
                selected.insert(tab.page.id.clone(), view.id.clone());
            }
        }
        let calendar = shared
            .calendar_positions
            .entry(self.workspace.id.clone())
            .or_default();
        for tab in &self.tabs {
            if let Some(view) = tab
                .database
                .as_ref()
                .and_then(|db| db.views.get(tab.view))
                .filter(|view| view.kind == ViewKind::Calendar)
            {
                calendar.insert(view.id.clone(), tab.calendar_month.to_string());
            }
        }
        self.prefs = shared.clone();
    }
    pub fn defer_save_preferences(&mut self) {
        if self.loading || self.standby {
            return;
        }
        self.sync_preferences_in_memory();
        self.prefs_dirty = true;
        self.prefs_dirty_at = None;
    }
    pub fn poll_preferences(&mut self, time: f64, tx: &mut rune::Tx) -> bool {
        if !self.prefs_dirty {
            return false;
        }
        match self.prefs_dirty_at {
            None => {
                self.prefs_dirty_at = Some(time);
                tx.wake_after(std::time::Duration::from_millis(250));
            }
            Some(started) if time - started < 0.25 => {
                tx.wake_after(std::time::Duration::from_millis(250));
            }
            Some(_) => self.save_preferences(),
        }
        false
    }
    pub fn save_preferences(&mut self) {
        if self.loading || self.standby {
            return;
        }
        self.sync_preferences_in_memory();
        self.prefs_dirty = false;
        self.prefs_dirty_at = None;
        let result = serde_json::to_vec(&self.prefs)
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
    }
    pub fn set_mcp_enabled(&mut self, enabled: bool) {
        if enabled {
            if self.local_service.lock().unwrap().is_none() {
                match crate::local_service::start(&self.path, self.handles.clone()) {
                    Ok(service) => *self.local_service.lock().unwrap() = Some(service),
                    Err(error) => {
                        self.error = Some(format!("Could not start local agent access: {error}"));
                        return;
                    }
                }
            }
        } else {
            let service = self.local_service.lock().unwrap().take();
            drop(service);
        }
        self.shared_preferences.lock().unwrap().mcp_enabled = enabled;
        self.prefs.mcp_enabled = enabled;
        if let Ok(handles) = self.handles.lock() {
            for handle in handles.values() {
                handle.update(move |s, _| s.prefs.mcp_enabled = enabled);
            }
        }
        self.save_preferences();
    }
    pub fn set_theme(&mut self, dark: Option<bool>) {
        self.shared_preferences.lock().unwrap().dark = dark;
        self.prefs.dark = dark;
        if let Ok(handles) = self.handles.lock() {
            for h in handles.values() {
                h.update(move |s, _| s.prefs.dark = dark);
            }
        }
        self.save_preferences();
    }
    pub fn set_week_start(&mut self, day: u8) {
        if day >= 7 {
            return;
        }
        self.shared_preferences.lock().unwrap().week_start = Some(day);
        self.prefs.week_start = Some(day);
        if let Ok(handles) = self.handles.lock() {
            for handle in handles.values() {
                handle.update(move |s, _| s.prefs.week_start = Some(day));
            }
        }
        self.save_preferences();
    }
    pub fn set_page_settings(&mut self, settings: PageSettings) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        match self.store.set_page_settings_if_unchanged(
            &self.workspace.id,
            &tab.page.id,
            tab.page.settings,
            settings,
        ) {
            Ok(page) => {
                self.tabs[self.active].page = page.clone();
                if let Some(p) = self.pages.iter_mut().find(|p| p.id == page.id) {
                    *p = page;
                }
            }
            Err(e) => self.error = Some(format!("Page settings are not saved: {e}")),
        }
    }
    pub(crate) fn record_navigation_deferred(&mut self, page: Option<&Page>, id: &str) {
        if self.loading {
            return;
        }
        self.record_sidebar_recent_deferred(page, id);
        if self.navigating_history {
            return;
        }
        if self
            .navigation_history
            .get(self.navigation_position)
            .is_some_and(|page| page == id)
        {
            return;
        }
        self.navigation_history
            .truncate(self.navigation_position.saturating_add(1));
        self.navigation_history.push(id.to_owned());
        self.navigation_position = self.navigation_history.len() - 1;
    }
    pub fn navigate_history(&mut self, forward: bool) {
        let target = if forward {
            self.navigation_position.checked_add(1)
        } else {
            self.navigation_position.checked_sub(1)
        };
        let Some(target) = target.filter(|i| *i < self.navigation_history.len()) else {
            return;
        };
        let id = self.navigation_history[target].clone();
        self.navigating_history = true;
        self.open_page(&id, false);
        self.navigating_history = false;
        if self.tab().is_some_and(|tab| tab.page.id == id) {
            if let Some((position, _)) = self
                .navigation_history
                .iter()
                .enumerate()
                .filter(|(_, page)| **page == id)
                .min_by_key(|(position, _)| position.abs_diff(target))
            {
                self.navigation_position = position;
            }
        }
    }
    pub fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() || !self.flush_current() {
            return;
        }
        let closed_page_id = self.tabs[i].page.id.clone();
        if !self.discard_draft_for_page(&closed_page_id) {
            return;
        }
        self.modal = None;
        self.tabs.remove(i);
        if i < self.active {
            self.active -= 1;
        } else {
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
        }
        if self.recorder.sheet.open
            && self.recorder.sheet.page_id.as_deref() == Some(closed_page_id.as_str())
            && self.tab().is_none_or(|t| t.page.id != closed_page_id)
        {
            self.close_transcript_sheet();
        }
        self.filter = TextEdit::new(
            self.tab()
                .map(|tab| tab.title_search.as_str())
                .unwrap_or(""),
        );
        self.save_preferences();
    }
    pub fn flush_current(&mut self) -> bool {
        self.metadata_menu = None;
        if !self.finish_page_cover() {
            return false;
        }
        if !self.finish_simple_table() {
            return false;
        }
        self.dismiss_block_commands();
        if self.block_commands.is_some() {
            return false;
        }
        self.dismiss_page_icon_picker();
        if self.page_icon_picker.is_some() {
            return false;
        }
        self.dismiss_cell_picker();
        if self.cell_picker.is_some() {
            return false;
        }
        self.database_new_open = false;
        self.gallery_settings_open = false;
        self.property_visibility = None;
        self.undated_open = false;
        self.undated_search = TextEdit::new("");
        self.selected_cell = None;
        if !self.finish_cell(false) || !self.close_peek() {
            return false;
        }
        let Some(tab) = self.tab() else {
            self.database_property_editor = None;
            self.filter_builder = None;
            self.sidebar_page_menu = None;
            return true;
        };
        let (title, blocks) = (tab.dirty_title, tab.dirty_blocks);
        if title {
            self.save_title();
        }
        if blocks {
            self.save_blocks();
        }
        let saved = self.tab().is_none_or(|t| !t.dirty_title && !t.dirty_blocks);
        if saved {
            self.database_property_editor = None;
            self.filter_builder = None;
            self.sidebar_page_menu = None;
        }
        saved
    }
    pub fn refresh_pages(&mut self) {
        match self.store.page_suggestions(&self.workspace.id, 30) {
            Ok(p) => self.pages = p,
            Err(e) => self.error = Some(e.to_string()),
        }
        self.refresh_sidebar_tree();
        self.refresh_sidebar_favorites();
        self.refresh_sidebar_sections();
    }
    pub fn save_title(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        tab.dirty_title = true;
        let result = if tab.page.kind == PageKind::Record {
            match self.store.get_record_by_page(&tab.page.id) {
                Ok(Some(record)) => self
                    .store
                    .rename_record(&record.id, &tab.title.text)
                    .map(Some),
                Ok(None) => {
                    self.error = Some("The linked record is missing.".into());
                    return;
                }
                Err(e) => Err(e),
            }
        } else {
            self.store
                .rename_page_if_unchanged(&tab.page.id, &tab.page.title, &tab.title.text)
                .map(|page| {
                    tab.page = page;
                    None
                })
        };
        let saved = match result {
            Ok(record) => {
                tab.dirty_title = false;
                if let Some(record) = &record {
                    tab.page.title = record.title.clone();
                    tab.page.updated_at = record.updated_at.clone();
                }
                record
            }
            Err(e) => {
                self.error = Some(format!("Title is not saved: {e}"));
                None
            }
        };
        if let Some(page) = self.pages.iter_mut().find(|p| p.id == tab.page.id) {
            *page = tab.page.clone();
        }
        self.sidebar_tree.update_page(&tab.page);
        let updated_page = (!tab.dirty_title).then(|| tab.page.clone());
        if let Some(page) = updated_page {
            self.sync_page_breadcrumb(&page);
            self.sidebar_favorites.update_page(&page);
            self.sidebar_sections.update_page(&page);
            self.update_child_page(&page);
            self.sync_recorder_owner_title(&page.id, &page.title);
        }
        if let Some(record) = saved {
            self.sync_record(&record);
        }
    }
    pub fn save_blocks(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        tab.dirty_blocks = true;
        let blocks: Vec<Block> = tab
            .blocks
            .iter_mut()
            .enumerate()
            .map(|(i, b)| {
                crate::rich_text::save(&mut b.block, &b.edit);
                b.block.sort_order = i as i64;
                b.block.clone()
            })
            .collect();
        let page_id = tab.page.id.clone();
        match self
            .store
            .save_editor_blocks_if_unchanged(&page_id, &tab.saved_blocks, &blocks)
        {
            Ok(blocks) => {
                crate::page_covers::sync_saved_image_assets(&mut tab.blocks, &blocks);
                tab.saved_blocks = blocks.clone();
                tab.dirty_blocks = false;
                self.sync_gallery_preview(&page_id, &blocks);
                self.sync_record_content(&page_id, &blocks);
                self.keep_draft_for_page(&page_id);
                if self
                    .comments
                    .threads
                    .get(&page_id)
                    .is_some_and(|threads| !threads.is_empty())
                {
                    self.load_comments(&page_id);
                }
            }
            Err(e) => {
                self.error = Some(format!(
                    "Changes are not saved. Keep this page open and try again: {e}"
                ))
            }
        }
    }
    #[cfg(test)]
    pub fn add_block(&mut self, after: usize) {
        self.add_block_in(after, false);
    }
    pub fn open_view_chooser(&mut self) {
        self.dismiss_cell_picker();
        if self.cell_picker.is_some() {
            return;
        }
        self.gallery_settings_open = false;
        self.property_visibility = None;
        self.undated_open = false;
        self.undated_search.focused = false;
        self.view_search = TextEdit::new("");
        self.view_search.focused = true;
        self.modal = Some(Modal::Views);
    }
    pub fn open_search(&mut self) {
        self.start_search(false);
    }
    pub fn open_new_tab_search(&mut self) {
        self.start_search(true);
    }
    fn start_search(&mut self, new_tab: bool) {
        self.dismiss_cell_picker();
        if self.cell_picker.is_some() {
            return;
        }
        self.gallery_settings_open = false;
        self.property_visibility = None;
        self.undated_open = false;
        self.undated_search.focused = false;
        self.search = TextEdit::new("");
        self.search.focused = true;
        self.all_workspaces = false;
        self.search_new_tab = new_tab;
        self.search_ui.title_only = false;
        self.search_ui.kind_filter = None;
        self.search_ui.preview = None;
        self.modal = Some(Modal::Search);
        self.run_search();
    }
    pub fn run_search(&mut self) {
        self.search_selected =
            usize::from(self.search_new_tab && !self.search.text.trim().is_empty());
        let query = self.search.text.trim().to_owned();
        if query.is_empty() {
            if self.all_workspaces {
                self.hits.clear();
                self.search_ui.paths.clear();
                self.search_ui.hit_meta.clear();
                self.search_ui.preview = None;
                self.search_ui.rev = self.search_ui.rev.wrapping_add(1);
                return;
            }
            let mut recent: Vec<&Page> = self
                .pages
                .iter()
                .filter(|p| self.search_ui.kind_filter.is_none_or(|kind| p.kind == kind))
                .collect();
            if recent.len() > 30 {
                recent.select_nth_unstable_by(30, |a, b| b.updated_at.cmp(&a.updated_at));
                recent.truncate(30);
            }
            recent.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
            self.hits = recent
                .into_iter()
                .map(|p| SearchHit {
                    page_id: p.id.clone(),
                    workspace_id: p.workspace_id.clone(),
                    title: p.title.clone(),
                    snippet: String::new(),
                    kind: p.kind,
                    icon: p.icon.clone(),
                    parent_id: p.parent_id.clone(),
                    updated_at: p.updated_at.clone(),
                })
                .collect();
        } else {
            match self.store.search(
                &query,
                if self.all_workspaces {
                    None
                } else {
                    Some(&self.workspace.id)
                },
                50,
            ) {
                Ok(mut h) => {
                    let needle = query.to_lowercase();
                    h.retain(|hit| {
                        let kind_ok = self
                            .search_ui
                            .kind_filter
                            .is_none_or(|kind| hit.kind == kind);
                        let title_ok = !self.search_ui.title_only
                            || hit.title.to_lowercase().contains(&needle);
                        kind_ok && title_ok
                    });
                    h.truncate(30);
                    self.hits = h;
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        self.rebuild_search_paths();
        self.refresh_search_preview();
        self.search_ui.rev = self.search_ui.rev.wrapping_add(1);
    }
    pub fn set_search_selected(&mut self, index: usize) {
        let count = self.hits.len() + usize::from(self.search_new_tab);
        if count == 0 {
            self.search_selected = 0;
            self.search_ui.preview = None;
            return;
        }
        let clamped = index.min(count - 1);
        if self.search_selected != clamped {
            self.search_selected = clamped;
            self.refresh_search_preview();
            self.search_ui.rev = self.search_ui.rev.wrapping_add(1);
        }
    }
    fn rebuild_search_paths(&mut self) {
        self.search_ui.paths.clear();
        self.search_ui.hit_meta.clear();
        self.search_ui.hit_meta.reserve(self.hits.len());
        let now = chrono::Local::now();
        let page_map: std::collections::HashMap<&str, &Page> =
            self.pages.iter().map(|p| (p.id.as_str(), p)).collect();
        let ws_map: std::collections::HashMap<&str, &str> = self
            .workspaces
            .iter()
            .map(|w| (w.id.as_str(), w.name.as_str()))
            .collect();
        for hit in &self.hits {
            let mut parts: Vec<String> = Vec::new();
            let mut parent = hit.parent_id.clone();
            let mut depth = 0;
            while let Some(pid) = parent {
                if depth >= 4 {
                    break;
                }
                depth += 1;
                if let Some(p) = page_map.get(pid.as_str()) {
                    let t = if p.title.trim().is_empty() {
                        "Untitled".to_owned()
                    } else {
                        p.title.clone()
                    };
                    parts.push(t);
                    parent = p.parent_id.clone();
                } else if let Ok(Some(p)) = self.store.get_page(&pid) {
                    let t = if p.title.trim().is_empty() {
                        "Untitled".to_owned()
                    } else {
                        p.title
                    };
                    parts.push(t);
                    parent = p.parent_id;
                } else {
                    break;
                }
            }
            parts.reverse();
            let path = if parts.is_empty() {
                ws_map
                    .get(hit.workspace_id.as_str())
                    .copied()
                    .unwrap_or("Workspace")
                    .to_owned()
            } else {
                parts.join(" / ")
            };
            let (bucket, edited_label) = format_timestamp_with_now(&hit.updated_at, now);
            self.search_ui
                .paths
                .insert(hit.page_id.clone(), path.clone());
            self.search_ui.hit_meta.push(SearchHitMeta {
                path,
                bucket,
                edited_label,
            });
        }
    }
    pub fn refresh_search_preview(&mut self) {
        if !self.search_ui.show_preview {
            return;
        }
        let offset = usize::from(self.search_new_tab);
        if self.search_selected < offset {
            self.search_ui.preview = None;
            return;
        }
        let Some(hit) = self.hits.get(self.search_selected - offset).cloned() else {
            self.search_ui.preview = None;
            return;
        };
        if self
            .search_ui
            .preview
            .as_ref()
            .is_some_and(|p| p.page_id == hit.page_id)
        {
            return;
        }
        let breadcrumb = self
            .search_ui
            .paths
            .get(&hit.page_id)
            .cloned()
            .unwrap_or_default();
        let workspace_name = self
            .workspaces
            .iter()
            .find(|w| w.id == hit.workspace_id)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| self.workspace.name.clone());
        let edited_label = format_relative_edited(&hit.updated_at);
        let mut props = Vec::new();
        let mut excerpt = String::new();

        match hit.kind {
            PageKind::Database => {
                if let Ok(Some(db)) = self.store.get_database_by_page(&hit.page_id) {
                    let view_names: Vec<&str> =
                        db.views.iter().take(4).map(|v| v.name.as_str()).collect();
                    let count = db.views.len();
                    let noun = if count == 1 { "view" } else { "views" };
                    excerpt = if view_names.is_empty() {
                        format!("{count} {noun}")
                    } else {
                        format!("{count} {noun} · {}", view_names.join(", "))
                    };
                }
            }
            PageKind::Record => {
                if let Ok(Some(record)) = self.store.get_record_by_page(&hit.page_id) {
                    if let Ok(Some(db)) = self.store.get_database(&record.database_id) {
                        for prop in db
                            .properties
                            .iter()
                            .filter(|p| p.kind != PropertyKind::Title)
                        {
                            if props.len() >= 3 {
                                break;
                            }
                            let Some(val) = record.values.get(&prop.id) else {
                                continue;
                            };
                            let (display, pill_color) = match prop.kind {
                                PropertyKind::Status | PropertyKind::Select => {
                                    let text = val.as_str().unwrap_or("").trim();
                                    if text.is_empty() {
                                        continue;
                                    }
                                    let color = moss_core::resolved_option_color(prop, text);
                                    (text.to_owned(), Some(color.to_owned()))
                                }
                                PropertyKind::Date => {
                                    let text = val
                                        .as_str()
                                        .or_else(|| val.get("start").and_then(|v| v.as_str()))
                                        .unwrap_or("")
                                        .trim();
                                    if text.is_empty() {
                                        continue;
                                    }
                                    (text.to_owned(), None)
                                }
                                PropertyKind::Number => match val {
                                    serde_json::Value::Number(n) => (n.to_string(), None),
                                    serde_json::Value::String(s) if !s.trim().is_empty() => {
                                        (s.trim().to_owned(), None)
                                    }
                                    _ => continue,
                                },
                                PropertyKind::Text | PropertyKind::Url | PropertyKind::Email => {
                                    let text = val.as_str().unwrap_or("").trim();
                                    if text.is_empty() {
                                        continue;
                                    }
                                    (text.chars().take(40).collect(), None)
                                }
                                _ => continue,
                            };
                            props.push(SearchPreviewProp {
                                name: prop.name.clone(),
                                value: display,
                                pill_color,
                            });
                        }
                    }
                }
                if let Ok(blocks) = self.store.get_blocks(&hit.page_id) {
                    excerpt = blocks_excerpt(&blocks);
                }
            }
            PageKind::Document => {
                if let Ok(blocks) = self.store.get_blocks(&hit.page_id) {
                    excerpt = blocks_excerpt(&blocks);
                }
            }
        }
        if excerpt.is_empty()
            && !hit.snippet.trim().is_empty()
            && hit.snippet.trim() != hit.title.trim()
        {
            excerpt = hit.snippet.trim().chars().take(200).collect();
        }
        self.search_ui.preview = Some(SearchPreview {
            page_id: hit.page_id,
            title: if hit.title.trim().is_empty() {
                "Untitled".into()
            } else {
                hit.title
            },
            icon: hit.icon,
            kind: hit.kind,
            breadcrumb,
            workspace_name,
            edited_label,
            excerpt,
            props,
        });
    }
    pub fn open_search_hit(&mut self, index: usize) {
        self.open_search_hit_in_tab(index, self.search_new_tab);
    }
    pub fn open_search_hit_in_tab(&mut self, index: usize, new_tab: bool) {
        let Some(hit) = self.hits.get(index).cloned() else {
            return;
        };
        if hit.workspace_id == self.workspace.id {
            self.open_page(&hit.page_id, new_tab);
            if self.modal == Some(Modal::Search) && self.error.is_some() {
                self.modal = None;
            }
        } else if let Some(handle) = self.acquire_workspace_window(&hit.workspace_id) {
            handle.update(move |s, tx| {
                tx.instant();
                s.open_page(&hit.page_id, new_tab);
            });
            handle.open();
            self.modal = None;
        } else {
            self.error = Some("The workspace window is not available.".into());
        }
    }
    pub fn execute_record_button(&mut self, database_id: &str, record_id: &str, property_id: &str) {
        match self
            .store
            .execute_button(database_id, record_id, property_id)
        {
            Ok(moss_core::ButtonOutcome::UpdatedRecord { .. }) => {
                self.error = None;
            }
            Ok(moss_core::ButtonOutcome::CreatedRecord { .. }) => {
                self.error = None;
                self.refresh_pages();
            }
            Ok(moss_core::ButtonOutcome::FetchQuote {
                database_id,
                record_id,
                ticker,
                price_property_id,
                updated_property_id,
            }) => {
                self.error = None;
                self.live_quotes
                    .request_targets(vec![moss_core::LiveQuoteTarget {
                        database_id,
                        record_id,
                        ticker,
                        price_property_id,
                        updated_property_id,
                    }]);
            }
            Err(e) => {
                self.error = Some(format!("Button action failed: {e}"));
            }
        }
    }
    pub fn open_trash(&mut self) {
        match self.store.list_trash(&self.workspace.id) {
            Ok(p) => {
                self.trash = p;
                self.modal = Some(Modal::Trash)
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub fn trash_page(&mut self) {
        let Some(t) = self.tab() else { return };
        let id = t.page.id.clone();
        self.trash_page_by_id(&id);
    }
    pub fn restore_page(&mut self, id: &str) {
        let parent_id = self
            .store
            .get_page(id)
            .ok()
            .flatten()
            .and_then(|p| p.parent_id);
        match self.store.restore_page(id) {
            Ok(()) => {
                if let Some(parent_id) = parent_id.as_deref() {
                    self.refresh_child_pages(parent_id);
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        self.refresh_pages();
        self.open_trash();
    }
    pub fn switch_workspace(&mut self, id: &str) {
        if !self.open_workspace_window(id) {
            self.error =
                Some("This workspace window is not available. Restart Moss to open it.".into());
        }
    }
}
pub fn display_value(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(display_value).collect::<Vec<_>>().join(", "),
        Value::Object(o)
            if o.get("latitude").is_some_and(Value::is_number)
                && o.get("longitude").is_some_and(Value::is_number) =>
        {
            o.get("name")
                .and_then(Value::as_str)
                .unwrap_or("Place")
                .to_owned()
        }
        _ => v.to_string(),
    }
}

pub fn blocks_excerpt(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        let trimmed = block.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(trimmed);
        if out.chars().count() >= 220 {
            break;
        }
    }
    if out.chars().count() > 220 {
        let mut s: String = out.chars().take(219).collect();
        s.push('…');
        s
    } else {
        out
    }
}

pub fn format_timestamp_with_now(
    updated_at: &str,
    now: chrono::DateTime<chrono::Local>,
) -> (&'static str, String) {
    let Ok(dt) = chrono::DateTime::parse_from_rfc3339(updated_at) else {
        return ("Older", String::new());
    };
    let local = dt.with_timezone(&chrono::Local);
    let delta = now.signed_duration_since(local);
    let days = (now.date_naive() - local.date_naive()).num_days();
    let bucket = if days <= 0 {
        "Today"
    } else if days <= 7 {
        "Past week"
    } else if days <= 30 {
        "Past 30 days"
    } else {
        "Older"
    };
    let edited = if delta.num_minutes() < 1 {
        "Edited just now".into()
    } else if delta.num_minutes() < 60 {
        format!("Edited {}m ago", delta.num_minutes())
    } else if delta.num_hours() < 24 && local.date_naive() == now.date_naive() {
        format!("Edited {}h ago", delta.num_hours())
    } else if delta.num_days() < 7 {
        format!("Edited {}d ago", delta.num_days().max(1))
    } else {
        format!("Edited {}", local.format("%-d %b"))
    };
    (bucket, edited)
}

pub fn format_relative_edited(updated_at: &str) -> String {
    format_timestamp_with_now(updated_at, chrono::Local::now()).1
}

impl Drop for State {
    fn drop(&mut self) {
        if self.prefs_dirty {
            self.save_preferences();
        }
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod search_mode_tests;
