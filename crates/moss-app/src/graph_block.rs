use crate::state::State;
use moss_core::{
    BlockKind, Database, PropertyKind, Store, ViewKind,
    chart::{Aggregate, ChartProjection, ChartType, DateBucket},
    graph::{
        GraphBlock, GraphCardStyle, GraphPalette, GraphSource, MAX_HEIGHT, MIN_HEIGHT,
        default_chart_for_database, default_chart_for_simple_table, simple_table_columns,
    },
    simple_table::SimpleTable,
};
use rune::{Drag, Phase, TextEdit, Tx};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

pub const HEIGHT_PRESETS: [(&str, u16); 4] = [("S", 180), ("M", 280), ("L", 380), ("XL", 480)];

pub fn height_preset_label(height: u16) -> String {
    for (label, px) in HEIGHT_PRESETS {
        if height.abs_diff(px) <= 8 {
            return label.into();
        }
    }
    format!("{height}px")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphBlockTarget {
    pub page_id: String,
    pub block_id: String,
    pub peek: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphSettingsTab {
    #[default]
    Data,
    Style,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphPopoverPage {
    #[default]
    Main,
    Source,
    Category,
    DateBucket,
    Measure,
    Series,
}

#[derive(Clone, Debug)]
pub struct GraphHeightDrag {
    pub target: GraphBlockTarget,
    pub preview: u16,
}

#[derive(Clone)]
pub struct GraphDbData {
    pub database: Database,
    pub view_name: Option<String>,
    pub projection: ChartProjection,
}

struct GraphQuery {
    block_id: String,
    database_id: String,
    view_id: Option<String>,
    config: moss_core::chart::ChartConfig,
}

struct WorkRequest {
    key: String,
    workspace: String,
    search: String,
    include_candidates: bool,
    queries: Vec<GraphQuery>,
    epoch: u64,
    generation: Arc<AtomicU64>,
    reply: mpsc::Sender<Response>,
    waker: Option<rune::Waker>,
}

struct Response {
    key: String,
    candidates: Option<Result<Vec<Database>, String>>,
    entries: BTreeMap<String, Result<GraphDbData, String>>,
}

struct GraphPollSnapshot {
    workspace_id: String,
    tab_page_id: Option<String>,
    tab_is_doc: bool,
    tab_blocks_len: usize,
    peek_page_id: Option<String>,
    peek_blocks_len: usize,
    change_count: u64,
    local_rev: u64,
    settings_source_open: bool,
    source_search: String,
}

pub struct GraphBlockState {
    pub settings: Option<GraphBlockTarget>,
    pub settings_anchor: String,
    pub settings_tab: GraphSettingsTab,
    pub settings_page: GraphPopoverPage,
    pub editing_title: Option<GraphBlockTarget>,
    pub inline_title_input: TextEdit,
    pub title_input: TextEdit,
    pub source_input: TextEdit,
    pub source_search: String,
    pub candidates: Vec<Database>,
    pub entries: BTreeMap<String, Result<GraphDbData, String>>,
    pub height_drag: Option<GraphHeightDrag>,
    pub error: Option<String>,
    waker: Option<rune::Waker>,
    key: String,
    requested: String,
    local_rev: u64,
    candidates_loaded_for: Option<(String, u64, String)>,
    last_poll: Option<GraphPollSnapshot>,
    receiver: Option<mpsc::Receiver<Response>>,
    worker_tx: Option<mpsc::Sender<WorkRequest>>,
    worker_path: Option<PathBuf>,
    worker: Option<std::thread::JoinHandle<()>>,
    interrupt: Arc<Mutex<Option<moss_core::InterruptHandle>>>,
    generation: Arc<AtomicU64>,
    cancelled: bool,
}

impl Default for GraphBlockState {
    fn default() -> Self {
        Self {
            settings: None,
            settings_anchor: String::new(),
            settings_tab: GraphSettingsTab::Data,
            settings_page: GraphPopoverPage::Main,
            editing_title: None,
            inline_title_input: TextEdit::new(""),
            title_input: TextEdit::new(""),
            source_input: TextEdit::new(""),
            source_search: String::new(),
            candidates: Vec::new(),
            entries: BTreeMap::new(),
            height_drag: None,
            error: None,
            waker: None,
            key: String::new(),
            requested: String::new(),
            local_rev: 0,
            candidates_loaded_for: None,
            last_poll: None,
            receiver: None,
            worker_tx: None,
            worker_path: None,
            worker: None,
            interrupt: Default::default(),
            generation: Default::default(),
            cancelled: false,
        }
    }
}

impl GraphBlockState {
    pub fn set_waker(&mut self, wake: rune::Waker) {
        self.waker = Some(wake);
    }

    #[cfg(test)]
    pub(crate) fn is_loading(&self) -> bool {
        self.receiver.is_some()
    }

    #[cfg(test)]
    pub(crate) fn force_reload_for_bench(&mut self) {
        self.key.clear();
        self.requested.clear();
        self.last_poll = None;
        self.entries.clear();
        self.local_rev = self.local_rev.wrapping_add(1);
    }

    fn cancel_worker(&mut self) {
        if self.receiver.is_some() && !self.cancelled {
            self.cancelled = true;
            self.generation.fetch_add(1, Ordering::Relaxed);
            if let Ok(handle) = self.interrupt.lock()
                && let Some(handle) = handle.as_ref()
            {
                handle.interrupt();
            }
        }
    }

    fn ensure_worker(&mut self, path: PathBuf) {
        if self.worker_tx.is_some() && self.worker_path.as_deref() == Some(path.as_path()) {
            return;
        }
        self.worker_tx = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Ok(mut handle) = self.interrupt.lock() {
            *handle = None;
        }
        let (req_tx, req_rx) = mpsc::channel::<WorkRequest>();
        let worker_path = path.clone();
        let interrupt = self.interrupt.clone();
        let handle = std::thread::spawn(move || {
            let mut cached_store: Option<Store> = None;
            while let Ok(req) = req_rx.recv() {
                if req.generation.load(Ordering::Relaxed) != req.epoch {
                    continue;
                }
                if cached_store.is_none() {
                    match Store::open_read_only(&worker_path) {
                        Ok(store) => {
                            if let Ok(mut h) = interrupt.lock() {
                                *h = Some(store.interrupt_handle());
                            }
                            cached_store = Some(store);
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            let entries = req
                                .queries
                                .iter()
                                .map(|q| (q.block_id.clone(), Err(msg.clone())))
                                .collect();
                            let _ = req.reply.send(Response {
                                key: req.key,
                                candidates: req.include_candidates.then(|| Err(msg)),
                                entries,
                            });
                            if let Some(waker) = &req.waker {
                                waker();
                            }
                            continue;
                        }
                    }
                }
                let store = cached_store.as_ref().unwrap();
                let candidates = if req.include_candidates {
                    if req.generation.load(Ordering::Relaxed) != req.epoch {
                        continue;
                    }
                    Some(
                        store
                            .search_relation_databases(&req.workspace, &req.search, 200)
                            .map_err(|e| e.to_string()),
                    )
                } else {
                    None
                };
                let mut entries = BTreeMap::new();
                let mut aborted = false;
                for query in &req.queries {
                    if req.generation.load(Ordering::Relaxed) != req.epoch {
                        aborted = true;
                        break;
                    }
                    let result = store
                        .graph_database_projection(
                            &req.workspace,
                            &query.database_id,
                            query.view_id.as_deref(),
                            &query.config,
                        )
                        .map(|loaded| GraphDbData {
                            database: loaded.database,
                            view_name: loaded.view_name,
                            projection: loaded.projection,
                        })
                        .map_err(|e| e.to_string());
                    entries.insert(query.block_id.clone(), result);
                }
                if aborted {
                    continue;
                }
                let _ = req.reply.send(Response {
                    key: req.key,
                    candidates,
                    entries,
                });
                if let Some(waker) = &req.waker {
                    waker();
                }
            }
            if let Ok(mut h) = interrupt.lock() {
                *h = None;
            }
        });
        self.worker = Some(handle);
        self.worker_tx = Some(req_tx);
        self.worker_path = Some(path);
    }

    fn send_to_worker(&mut self, path: PathBuf, req: WorkRequest) {
        self.ensure_worker(path.clone());
        if let Some(tx) = &self.worker_tx
            && let Err(mpsc::SendError(retry_req)) = tx.send(req)
        {
            self.worker_tx = None;
            self.ensure_worker(path);
            if let Some(tx) = &self.worker_tx {
                let _ = tx.send(retry_req);
            }
        }
    }
}

impl Drop for GraphBlockState {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        if let Ok(handle) = self.interrupt.lock()
            && let Some(handle) = handle.as_ref()
        {
            handle.interrupt();
        }
        self.worker_tx = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn collect_queries(s: &State) -> (Vec<GraphQuery>, bool) {
    let mut queries = Vec::new();
    let mut has_unlinked = false;
    let mut scan = |blocks: &[crate::state::EditableBlock]| {
        for item in blocks {
            if item.block.kind != BlockKind::Graph {
                continue;
            }
            let Ok(graph) = GraphBlock::read(&item.block) else {
                continue;
            };
            match graph.source {
                None => has_unlinked = true,
                Some(GraphSource::Database {
                    database_id,
                    view_id,
                }) => {
                    queries.push(GraphQuery {
                        block_id: item.block.id.clone(),
                        database_id,
                        view_id,
                        config: graph.chart,
                    });
                }
                Some(GraphSource::SimpleTable { .. }) => {}
            }
        }
    };
    if let Some(tab) = s.tab()
        && tab.database.is_none()
        && !tab.choosing_type
    {
        scan(&tab.blocks);
    }
    if let Some(peek) = s.record_peek.as_ref() {
        scan(&peek.blocks);
    }
    (queries, has_unlinked)
}

pub fn poll(s: &mut State, _time: f64, tx: &mut Tx) -> bool {
    let change_count = s.store.local_change_count();
    let settings_source_open =
        s.graph_block.settings.is_some() && s.graph_block.settings_page == GraphPopoverPage::Source;
    let tab_info = s.tabs.get(s.active).map(|tab| {
        (
            tab.page.id.as_str(),
            tab.database.is_none() && !tab.choosing_type,
            tab.blocks.len(),
        )
    });
    let peek_info = s
        .record_peek
        .as_ref()
        .map(|peek| (peek.page.id.as_str(), peek.blocks.len()));

    // O(1) zero-allocation idle fast path (covers both Graph and non-Graph pages)
    if s.graph_block.receiver.is_none()
        && let Some(snap) = &s.graph_block.last_poll
        && snap.change_count == change_count
        && snap.local_rev == s.graph_block.local_rev
        && snap.settings_source_open == settings_source_open
        && snap.workspace_id == s.workspace.id
        && snap.tab_page_id.as_deref() == tab_info.map(|t| t.0)
        && snap.tab_is_doc == tab_info.is_some_and(|t| t.1)
        && snap.tab_blocks_len == tab_info.map_or(0, |t| t.2)
        && snap.peek_page_id.as_deref() == peek_info.map(|p| p.0)
        && snap.peek_blocks_len == peek_info.map_or(0, |p| p.1)
        && snap.source_search == s.graph_block.source_search
    {
        return false;
    }

    let make_snapshot = |s: &State| {
        let tab = s.tabs.get(s.active);
        let peek = s.record_peek.as_ref();
        GraphPollSnapshot {
            workspace_id: s.workspace.id.clone(),
            tab_page_id: tab.map(|t| t.page.id.clone()),
            tab_is_doc: tab.is_some_and(|t| t.database.is_none() && !t.choosing_type),
            tab_blocks_len: tab.map_or(0, |t| t.blocks.len()),
            peek_page_id: peek.map(|p| p.page.id.clone()),
            peek_blocks_len: peek.map_or(0, |p| p.blocks.len()),
            change_count,
            local_rev: s.graph_block.local_rev,
            settings_source_open,
            source_search: s.graph_block.source_search.clone(),
        }
    };

    let (queries, has_unlinked) = collect_queries(s);
    let source_picker_open = has_unlinked || settings_source_open;

    if queries.is_empty() && !source_picker_open {
        let snap = make_snapshot(s);
        let state = &mut s.graph_block;
        if state.receiver.is_some() || !state.entries.is_empty() || !state.key.is_empty() {
            state.cancel_worker();
            state.receiver = None;
            state.entries.clear();
            state.key.clear();
            state.requested.clear();
        }
        state.last_poll = Some(snap);
        return false;
    }

    let workspace_id = s.workspace.id.clone();
    let snap = make_snapshot(s);
    let state = &mut s.graph_block;
    let candidates_up_to_date = state.candidates_loaded_for.as_ref().is_some_and(|cf| {
        cf.0 == workspace_id && cf.1 == change_count && cf.2 == state.source_search
    });
    let need_candidates = source_picker_open && !candidates_up_to_date;

    let mut base_key = String::new();
    base_key.push_str(&workspace_id);
    base_key.push(':');
    base_key.push_str(&change_count.to_string());
    base_key.push(':');
    base_key.push_str(&state.local_rev.to_string());
    for q in &queries {
        base_key.push('|');
        base_key.push_str(&q.block_id);
        base_key.push(',');
        base_key.push_str(&q.database_id);
        base_key.push(',');
        if let Some(vid) = &q.view_id {
            base_key.push_str(vid);
        }
        base_key.push(',');
        base_key.push_str(&serde_json::to_string(&q.config).unwrap_or_default());
    }
    let key_parts = if need_candidates {
        format!("{base_key}:cand:{}", state.source_search)
    } else {
        base_key.clone()
    };

    let mut changed = false;

    if state.receiver.is_some() && state.requested != key_parts {
        state.cancel_worker();
        state.receiver = None;
    }

    if let Some(receiver) = &state.receiver {
        match receiver.try_recv() {
            Ok(response) => {
                state.receiver = None;
                if !state.cancelled && response.key == state.requested {
                    state.key = base_key.clone();
                    state.entries = response.entries;
                    if let Some(candidates) = response.candidates {
                        match candidates {
                            Ok(list) => {
                                state.candidates = list;
                                state.candidates_loaded_for = Some((
                                    workspace_id.clone(),
                                    change_count,
                                    state.source_search.clone(),
                                ));
                                state.error = None;
                            }
                            Err(err) => {
                                state.candidates.clear();
                                state.error = Some(format!("Database search failed: {err}"));
                            }
                        }
                    }
                    changed = true;
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                state.receiver = None;
                state.error = Some("Graph worker stopped. Try again.".into());
                changed = true;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    if state.receiver.is_none()
        && (state.key != base_key || need_candidates)
        && state.requested != key_parts
    {
        let path = s.path.join("workspace.sqlite3");
        let (reply, receiver) = mpsc::channel();
        let generation = state.generation.clone();
        let epoch = generation.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        state.cancelled = false;
        let req = WorkRequest {
            key: key_parts.clone(),
            workspace: workspace_id,
            search: state.source_search.clone(),
            include_candidates: need_candidates,
            queries,
            epoch,
            generation,
            reply,
            waker: state.waker.clone(),
        };
        state.send_to_worker(path, req);
        state.requested = key_parts;
        state.receiver = Some(receiver);
        changed = true;
    }

    if state.receiver.is_some() {
        state.last_poll = None;
        tx.wake_after(Duration::from_millis(20));
    } else {
        state.last_poll = Some(snap);
    }

    changed
}

impl State {
    pub(crate) fn graph_block_ref(&self, target: &GraphBlockTarget) -> Option<&moss_core::Block> {
        let (_, _, blocks, _) = self.editor_surface(target.peek)?;
        if self.editor_page_id(target.peek).as_deref() != Some(target.page_id.as_str()) {
            return None;
        }
        blocks
            .iter()
            .find(|b| b.block.id == target.block_id)
            .map(|b| &b.block)
    }

    fn graph_block_mut(&mut self, target: &GraphBlockTarget) -> Option<&mut moss_core::Block> {
        let blocks = self.editor_blocks_mut_for_page(&target.page_id, target.peek)?;
        blocks
            .iter_mut()
            .find(|b| b.block.id == target.block_id)
            .map(|b| &mut b.block)
    }

    pub fn prepare_new_graph_block(&mut self) {
        self.graph_block.settings = None;
        self.graph_block.editing_title = None;
        self.graph_block.source_search.clear();
        self.graph_block.source_input = TextEdit::new("");
        self.graph_block.source_input.focused = true;
        self.graph_block.candidates_loaded_for = None;
        self.graph_block.error = None;
        self.graph_block.local_rev = self.graph_block.local_rev.wrapping_add(1);
    }

    pub fn open_graph_popover(
        &mut self,
        target: GraphBlockTarget,
        anchor: String,
        page: GraphPopoverPage,
    ) {
        let already_same = self.graph_block.settings.as_ref() == Some(&target)
            && self.graph_block.settings_page == page;
        if already_same {
            self.close_graph_settings();
            return;
        }
        let current_title = self
            .graph_block_ref(&target)
            .and_then(|b| GraphBlock::read(b).ok())
            .and_then(|g| g.title)
            .unwrap_or_default();
        self.graph_block.title_input = TextEdit::new(&current_title);
        self.graph_block.settings = Some(target);
        self.graph_block.settings_anchor = anchor;
        self.graph_block.settings_tab = GraphSettingsTab::Data;
        self.graph_block.settings_page = page;
        self.graph_block.error = None;
        if page == GraphPopoverPage::Source {
            self.graph_block.source_input.focused = true;
            self.graph_block.candidates_loaded_for = None;
            self.graph_block.local_rev = self.graph_block.local_rev.wrapping_add(1);
        }
    }

    pub fn graph_popover_navigate(&mut self, page: GraphPopoverPage) {
        self.graph_block.settings_page = page;
        self.graph_block.error = None;
        if page == GraphPopoverPage::Source {
            self.graph_block.source_input.focused = true;
            self.graph_block.candidates_loaded_for = None;
            self.graph_block.local_rev = self.graph_block.local_rev.wrapping_add(1);
        } else {
            self.graph_block.source_input.focused = false;
        }
    }

    pub fn escape_graph_settings(&mut self) -> bool {
        if self.graph_block.editing_title.is_some() {
            self.cancel_graph_title_edit();
            return true;
        }
        if self.graph_block.settings.is_some() {
            if self.graph_block.settings_page != GraphPopoverPage::Main {
                self.graph_popover_navigate(GraphPopoverPage::Main);
            } else {
                self.close_graph_settings();
            }
            return true;
        }
        false
    }

    pub fn close_graph_settings(&mut self) {
        self.graph_block.settings = None;
        self.graph_block.settings_page = GraphPopoverPage::Main;
        self.graph_block.title_input.focused = false;
        self.graph_block.source_input.focused = false;
        self.graph_block.error = None;
    }

    pub fn start_graph_title_edit(&mut self, target: GraphBlockTarget, current_display: String) {
        let saved = self
            .graph_block_ref(&target)
            .and_then(|b| GraphBlock::read(b).ok())
            .and_then(|g| g.title)
            .unwrap_or(current_display);
        let len = saved.len();
        let mut edit = TextEdit::new(&saved);
        edit.focused = true;
        edit.set_selection(0, len);
        self.graph_block.inline_title_input = edit;
        self.graph_block.editing_title = Some(target);
    }

    pub fn finish_graph_title_edit(&mut self) {
        let Some(target) = self.graph_block.editing_title.take() else {
            return;
        };
        let raw = self.graph_block.inline_title_input.text.trim().to_owned();
        self.graph_block.inline_title_input.focused = false;
        let title = (!raw.is_empty()).then_some(raw);
        let synced = title.clone().unwrap_or_default();
        if self.edit_graph(&target, |graph| {
            graph.title = title;
            Ok(())
        }) {
            self.graph_block.title_input.replace_text(&synced);
        }
    }

    pub fn cancel_graph_title_edit(&mut self) {
        self.graph_block.editing_title = None;
        self.graph_block.inline_title_input.focused = false;
    }

    pub fn graph_retry(&mut self) {
        let state = &mut self.graph_block;
        state.key.clear();
        state.requested.clear();
        state.candidates_loaded_for = None;
        state.local_rev = state.local_rev.wrapping_add(1);
        state.error = None;
    }

    fn edit_graph(
        &mut self,
        target: &GraphBlockTarget,
        edit: impl FnOnce(&mut GraphBlock) -> Result<(), String>,
    ) -> bool {
        let result = self
            .graph_block_mut(target)
            .ok_or_else(|| "Graph block is no longer available.".to_owned())
            .and_then(|block| {
                let mut graph = GraphBlock::read(block)?;
                edit(&mut graph)?;
                graph.write(block)
            });
        if let Err(error) = result {
            self.graph_block.error = Some(error);
            return false;
        }
        self.save_editor_blocks(target.peek);
        if self.editor_blocks_dirty(target.peek) {
            self.graph_block.error = Some("Graph changes are not saved. Try again.".into());
            return false;
        }
        self.graph_block.error = None;
        self.graph_block.local_rev = self.graph_block.local_rev.wrapping_add(1);
        true
    }

    pub fn graph_select_database(
        &mut self,
        target: GraphBlockTarget,
        database_id: String,
        view_id: Option<String>,
    ) {
        let db = match self.store.get_database(&database_id) {
            Ok(Some(db)) => db,
            Ok(None) => {
                self.graph_block.error = Some("Database is unavailable.".into());
                return;
            }
            Err(error) => {
                self.graph_block.error = Some(error.to_string());
                return;
            }
        };
        let valid_page = self
            .store
            .get_page(&db.page_id)
            .ok()
            .flatten()
            .is_some_and(|p| {
                p.workspace_id == self.workspace.id
                    && p.deleted_at.is_none()
                    && p.kind == moss_core::PageKind::Database
            });
        if !valid_page {
            self.graph_block.error = Some("Database is unavailable in this workspace.".into());
            return;
        }
        let selected_view = view_id.as_deref().and_then(|vid| {
            db.views
                .iter()
                .find(|v| v.id == vid && v.kind != ViewKind::Dashboard)
        });
        if view_id.is_some() && selected_view.is_none() {
            self.graph_block.error = Some("Database view is unavailable.".into());
            return;
        }
        let default_chart = default_chart_for_database(&db, selected_view);
        if self.edit_graph(&target, |graph| {
            graph.source = Some(GraphSource::Database {
                database_id,
                view_id,
            });
            graph.chart = default_chart;
            Ok(())
        }) {
            self.graph_block.source_input.focused = false;
            if self.graph_block.settings.as_ref() == Some(&target) {
                self.graph_block.settings_page = GraphPopoverPage::Main;
            }
        }
    }

    pub fn graph_select_simple_table(&mut self, target: GraphBlockTarget, table_block_id: String) {
        let table = self
            .editor_surface(target.peek)
            .filter(|(page_id, _, _, _)| *page_id == target.page_id)
            .and_then(|(_, _, blocks, _)| {
                blocks
                    .iter()
                    .find(|b| {
                        b.block.id == table_block_id && b.block.kind == BlockKind::SimpleTable
                    })
                    .and_then(|b| SimpleTable::read(&b.block).ok())
            });
        let Some(table) = table else {
            self.graph_block.error = Some("Table is no longer available on this page.".into());
            return;
        };
        let default_chart = default_chart_for_simple_table(&table);
        if self.edit_graph(&target, |graph| {
            graph.source = Some(GraphSource::SimpleTable {
                block_id: table_block_id,
            });
            graph.chart = default_chart;
            Ok(())
        }) {
            self.graph_block.source_input.focused = false;
            if self.graph_block.settings.as_ref() == Some(&target) {
                self.graph_block.settings_page = GraphPopoverPage::Main;
            }
        }
    }

    pub fn graph_set_kind(&mut self, target: GraphBlockTarget, kind: ChartType) {
        let fallback_cat = self.graph_default_category(&target);
        self.edit_graph(&target, |graph| {
            graph.chart.kind = kind;
            if kind != ChartType::Number && graph.chart.category_property_id.is_none() {
                graph.chart.category_property_id = fallback_cat;
            }
            Ok(())
        });
    }

    fn graph_default_category(&self, target: &GraphBlockTarget) -> Option<String> {
        let block = self.graph_block_ref(target)?;
        let graph = GraphBlock::read(block).ok()?;
        match graph.source? {
            GraphSource::Database { database_id, .. } => {
                let db = self
                    .graph_block
                    .entries
                    .get(&target.block_id)
                    .and_then(|r| r.as_ref().ok())
                    .map(|d| d.database.clone())
                    .or_else(|| self.store.get_database(&database_id).ok().flatten())?;
                default_chart_for_database(&db, None).category_property_id
            }
            GraphSource::SimpleTable { block_id } => {
                let (_, _, blocks, _) = self.editor_surface(target.peek)?;
                let tbl_block = blocks
                    .iter()
                    .find(|b| b.block.id == block_id && b.block.kind == BlockKind::SimpleTable)?;
                let tbl = SimpleTable::read(&tbl_block.block).ok()?;
                default_chart_for_simple_table(&tbl).category_property_id
            }
        }
    }

    fn graph_default_numeric(&self, target: &GraphBlockTarget) -> Option<String> {
        let block = self.graph_block_ref(target)?;
        let graph = GraphBlock::read(block).ok()?;
        match graph.source? {
            GraphSource::Database { database_id, .. } => {
                let db = self
                    .graph_block
                    .entries
                    .get(&target.block_id)
                    .and_then(|r| r.as_ref().ok())
                    .map(|d| d.database.clone())
                    .or_else(|| self.store.get_database(&database_id).ok().flatten())?;
                db.properties
                    .iter()
                    .find(|p| {
                        matches!(
                            p.kind,
                            PropertyKind::Number | PropertyKind::Formula | PropertyKind::Rollup
                        )
                    })
                    .map(|p| p.id.clone())
            }
            GraphSource::SimpleTable { block_id } => {
                let (_, _, blocks, _) = self.editor_surface(target.peek)?;
                let tbl_block = blocks
                    .iter()
                    .find(|b| b.block.id == block_id && b.block.kind == BlockKind::SimpleTable)?;
                let tbl = SimpleTable::read(&tbl_block.block).ok()?;
                let cols = simple_table_columns(&tbl);
                cols.iter()
                    .find(|c| c.numeric)
                    .or_else(|| cols.get(1))
                    .or_else(|| cols.first())
                    .map(|c| c.id.clone())
            }
        }
    }

    pub fn graph_set_category(&mut self, target: GraphBlockTarget, category_id: String) {
        if self.edit_graph(&target, |graph| {
            graph.chart.category_property_id = Some(category_id);
            Ok(())
        }) {
            self.graph_block.settings_page = GraphPopoverPage::Main;
        }
    }

    pub fn graph_set_series(&mut self, target: GraphBlockTarget, series_id: Option<String>) {
        if self.edit_graph(&target, |graph| {
            graph.chart.series_property_id = series_id;
            Ok(())
        }) {
            self.graph_block.settings_page = GraphPopoverPage::Main;
        }
    }

    pub fn graph_set_bucket(&mut self, target: GraphBlockTarget, bucket: DateBucket) {
        if self.edit_graph(&target, |graph| {
            graph.chart.date_bucket = bucket;
            Ok(())
        }) {
            self.graph_block.settings_page = GraphPopoverPage::Main;
        }
    }

    pub fn graph_toggle_cumulative(&mut self, target: GraphBlockTarget) {
        self.edit_graph(&target, |graph| {
            graph.chart.cumulative = !graph.chart.cumulative;
            Ok(())
        });
    }

    pub fn graph_set_calculation(&mut self, target: GraphBlockTarget, aggregation: Aggregate) {
        let fallback_num = (aggregation != Aggregate::Count)
            .then(|| self.graph_default_numeric(&target))
            .flatten();
        if self.edit_graph(&target, |graph| {
            graph.chart.aggregation = aggregation;
            if aggregation == Aggregate::Count {
                graph.chart.value_property_id = None;
            } else if graph.chart.value_property_id.is_none() {
                graph.chart.value_property_id = fallback_num;
            }
            Ok(())
        }) && aggregation == Aggregate::Count
        {
            self.graph_block.settings_page = GraphPopoverPage::Main;
        }
    }

    pub fn graph_set_value_property(&mut self, target: GraphBlockTarget, value_id: String) {
        if self.edit_graph(&target, |graph| {
            if graph.chart.aggregation == Aggregate::Count {
                graph.chart.aggregation = Aggregate::Sum;
            }
            graph.chart.value_property_id = Some(value_id);
            Ok(())
        }) {
            self.graph_block.settings_page = GraphPopoverPage::Main;
        }
    }

    pub fn graph_apply_title(&mut self, target: GraphBlockTarget) {
        let raw = self.graph_block.title_input.text.trim().to_owned();
        let title = (!raw.is_empty()).then_some(raw);
        self.edit_graph(&target, |graph| {
            graph.title = title;
            Ok(())
        });
    }

    pub fn graph_set_card_style(&mut self, target: GraphBlockTarget, card: GraphCardStyle) {
        self.edit_graph(&target, |graph| {
            graph.style.card = card;
            Ok(())
        });
    }

    pub fn graph_set_palette(&mut self, target: GraphBlockTarget, palette: GraphPalette) {
        self.edit_graph(&target, |graph| {
            graph.style.palette = palette;
            Ok(())
        });
    }

    pub fn graph_toggle_show_title(&mut self, target: GraphBlockTarget) {
        self.edit_graph(&target, |graph| {
            graph.style.show_title = !graph.style.show_title;
            Ok(())
        });
    }

    pub fn graph_toggle_show_legend(&mut self, target: GraphBlockTarget) {
        self.edit_graph(&target, |graph| {
            graph.style.show_legend = !graph.style.show_legend;
            Ok(())
        });
    }

    pub fn graph_toggle_show_values(&mut self, target: GraphBlockTarget) {
        self.edit_graph(&target, |graph| {
            graph.style.show_values = !graph.style.show_values;
            Ok(())
        });
    }

    pub fn graph_set_height(&mut self, target: GraphBlockTarget, height: u16) {
        let clamped = height.clamp(MIN_HEIGHT, MAX_HEIGHT);
        self.edit_graph(&target, |graph| {
            graph.height = clamped;
            Ok(())
        });
    }

    pub fn graph_height_drag(
        &mut self,
        target: GraphBlockTarget,
        base_height: u16,
        drag: &Drag,
        tx: &mut Tx,
    ) {
        let raw = (f32::from(base_height) + drag.dy)
            .round()
            .clamp(f32::from(MIN_HEIGHT), f32::from(MAX_HEIGHT)) as u16;
        let snapped = HEIGHT_PRESETS
            .iter()
            .find(|(_, px)| raw.abs_diff(*px) <= 10)
            .map(|(_, px)| *px)
            .unwrap_or(raw);
        if drag.cancelled() {
            self.graph_block.height_drag = None;
        } else if drag.phase == Phase::Up {
            self.graph_block.height_drag = None;
            if snapped != base_height {
                self.graph_set_height(target, snapped);
            }
        } else {
            self.graph_block.height_drag = Some(GraphHeightDrag {
                target,
                preview: snapped,
            });
        }
        tx.instant();
    }
}
