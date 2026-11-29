use crate::{
    map_view::{MapSurface, MapTileLoader, MapViewport},
    state::State,
};
use moss_core::{
    BlockKind, Database, MapBounds, PlaceValue, PropertyKind, Store,
    map_block::{
        MAX_HEIGHT, MIN_HEIGHT, MapBlock, MapBlockCamera, MapBlockDatabaseData, MapBlockPin,
        MapBlockSource, pins_extent,
    },
    new_id,
};
use rune::{Drag, Phase, TextEdit, Tx};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

pub const HEIGHT_PRESETS: [(&str, u16); 4] = [("S", 220), ("M", 320), ("L", 420), ("XL", 520)];

pub fn height_preset_label(height: u16) -> String {
    for (label, px) in HEIGHT_PRESETS {
        if height.abs_diff(px) <= 8 {
            return label.into();
        }
    }
    format!("{height}px")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapBlockTarget {
    pub page_id: String,
    pub block_id: String,
    pub peek: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapSettingsTab {
    #[default]
    Data,
    Style,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapPopoverPage {
    #[default]
    Main,
    Source,
    PlaceProperty,
    Pins,
}

#[derive(Clone, Debug)]
pub struct MapBlockDrag {
    pub block_id: String,
    pub start: MapViewport,
    pub preview: MapViewport,
}

#[derive(Clone, Debug)]
pub struct MapBlockHeightDrag {
    pub target: MapBlockTarget,
    pub preview: u16,
}

struct MapDbQuery {
    block_id: String,
    database_id: String,
    view_id: Option<String>,
    place_property_id: Option<String>,
    bounds: MapBounds,
}

struct WorkRequest {
    key: String,
    workspace: String,
    search: String,
    include_candidates: bool,
    queries: Vec<MapDbQuery>,
    epoch: u64,
    generation: Arc<AtomicU64>,
    reply: mpsc::Sender<Response>,
    waker: Option<rune::Waker>,
}

struct Response {
    key: String,
    candidates: Option<Result<Vec<Database>, String>>,
    entries: BTreeMap<String, Result<MapBlockDatabaseData, String>>,
}

struct MapPollSnapshot {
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

pub struct MapBlockState {
    pub settings: Option<MapBlockTarget>,
    pub settings_anchor: String,
    pub settings_tab: MapSettingsTab,
    pub settings_page: MapPopoverPage,
    pub editing_title: Option<MapBlockTarget>,
    pub inline_title_input: TextEdit,
    pub title_input: TextEdit,
    pub source_input: TextEdit,
    pub source_search: String,
    pub pin_search_input: TextEdit,
    pub pin_label_input: TextEdit,
    pub pin_lat_input: TextEdit,
    pub pin_lon_input: TextEdit,
    pub pin_search_results: Vec<PlaceValue>,
    pub pin_search_loading: bool,
    pub pin_search_error: Option<String>,
    pub candidates: Vec<Database>,
    pub entries: BTreeMap<String, Result<MapBlockDatabaseData, String>>,
    pub viewports: BTreeMap<String, MapViewport>,
    pub bases: BTreeMap<String, MapViewport>,
    pub surfaces: BTreeMap<String, MapSurface>,
    pub tiles: BTreeMap<String, MapTileLoader>,
    pub drag: Option<MapBlockDrag>,
    pub height_drag: Option<MapBlockHeightDrag>,
    pub error: Option<String>,
    waker: Option<rune::Waker>,
    key: String,
    requested: String,
    local_rev: u64,
    candidates_loaded_for: Option<(String, u64, String)>,
    tile_keys: BTreeMap<String, String>,
    fitted_blocks: BTreeSet<String>,
    last_poll: Option<MapPollSnapshot>,
    receiver: Option<mpsc::Receiver<Response>>,
    pin_search_rx: Option<mpsc::Receiver<(u64, Result<Vec<PlaceValue>, String>)>>,
    pin_search_gen: u64,
    worker_tx: Option<mpsc::Sender<WorkRequest>>,
    worker_path: Option<PathBuf>,
    worker: Option<std::thread::JoinHandle<()>>,
    interrupt: Arc<Mutex<Option<moss_core::InterruptHandle>>>,
    generation: Arc<AtomicU64>,
    cancelled: bool,
}

impl Default for MapBlockState {
    fn default() -> Self {
        Self {
            settings: None,
            settings_anchor: String::new(),
            settings_tab: MapSettingsTab::Data,
            settings_page: MapPopoverPage::Main,
            editing_title: None,
            inline_title_input: TextEdit::new(""),
            title_input: TextEdit::new(""),
            source_input: TextEdit::new(""),
            source_search: String::new(),
            pin_search_input: TextEdit::new(""),
            pin_label_input: TextEdit::new(""),
            pin_lat_input: TextEdit::new(""),
            pin_lon_input: TextEdit::new(""),
            pin_search_results: Vec::new(),
            pin_search_loading: false,
            pin_search_error: None,
            candidates: Vec::new(),
            entries: BTreeMap::new(),
            viewports: BTreeMap::new(),
            bases: BTreeMap::new(),
            surfaces: BTreeMap::new(),
            tiles: BTreeMap::new(),
            drag: None,
            height_drag: None,
            error: None,
            waker: None,
            key: String::new(),
            requested: String::new(),
            local_rev: 0,
            candidates_loaded_for: None,
            tile_keys: BTreeMap::new(),
            fitted_blocks: BTreeSet::new(),
            last_poll: None,
            receiver: None,
            pin_search_rx: None,
            pin_search_gen: 0,
            worker_tx: None,
            worker_path: None,
            worker: None,
            interrupt: Default::default(),
            generation: Default::default(),
            cancelled: false,
        }
    }
}

impl MapBlockState {
    pub fn set_waker(&mut self, wake: rune::Waker) {
        self.waker = Some(wake);
    }

    #[cfg(test)]
    pub(crate) fn is_loading(&self) -> bool {
        self.receiver.is_some()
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
                            .map(|list| {
                                list.into_iter()
                                    .filter(|db| {
                                        db.properties.iter().any(|p| p.kind == PropertyKind::Place)
                                    })
                                    .collect()
                            })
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
                        .map_block_database_data(
                            &req.workspace,
                            &query.database_id,
                            query.view_id.as_deref(),
                            query.place_property_id.as_deref(),
                            query.bounds,
                            500,
                        )
                        .map_err(|e| e.to_string());
                    entries.insert(query.block_id.clone(), result);
                }
                if aborted || req.generation.load(Ordering::Relaxed) != req.epoch {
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
        });
        self.worker_tx = Some(req_tx);
        self.worker_path = Some(path);
        self.worker = Some(handle);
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

    pub fn viewport_for(&self, block_id: &str, width: f64, height: f64) -> MapViewport {
        let base = self
            .drag
            .as_ref()
            .filter(|d| d.block_id == block_id)
            .map(|d| d.preview)
            .or_else(|| self.viewports.get(block_id).copied())
            .or_else(|| self.bases.get(block_id).copied())
            .unwrap_or_default();
        MapViewport {
            width: width.max(100.),
            height: height.max(80.),
            ..base
        }
    }
}

impl Drop for MapBlockState {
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

struct ActiveMapBlock {
    block_id: String,
    map: MapBlock,
}

fn collect_active_maps(s: &State) -> (Vec<ActiveMapBlock>, bool) {
    let mut active = Vec::new();
    let mut has_unlinked = false;
    let mut scan = |blocks: &[crate::state::EditableBlock]| {
        for item in blocks {
            if item.block.kind != BlockKind::Map {
                continue;
            }
            let Ok(map) = MapBlock::read(&item.block) else {
                continue;
            };
            if map.source.is_none() {
                has_unlinked = true;
            }
            active.push(ActiveMapBlock {
                block_id: item.block.id.clone(),
                map,
            });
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
    (active, has_unlinked)
}

fn viewport_from_saved_camera(camera: MapBlockCamera, width: f64, height: f64) -> MapViewport {
    MapViewport {
        latitude: camera.latitude,
        longitude: camera.longitude,
        zoom: camera.zoom,
        width: width.max(100.),
        height: height.max(80.),
    }
}

pub fn poll(s: &mut State, _time: f64, tx: &mut Tx) -> bool {
    let mut changed = false;

    if let Some(rx) = &s.map_block.pin_search_rx {
        match rx.try_recv() {
            Ok((search_gen, result)) => {
                s.map_block.pin_search_rx = None;
                if search_gen == s.map_block.pin_search_gen {
                    s.map_block.pin_search_loading = false;
                    match result {
                        Ok(places) => {
                            s.map_block.pin_search_results = places;
                            s.map_block.pin_search_error = None;
                        }
                        Err(err) => {
                            s.map_block.pin_search_results.clear();
                            s.map_block.pin_search_error = Some(err);
                        }
                    }
                    changed = true;
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                s.map_block.pin_search_rx = None;
                s.map_block.pin_search_loading = false;
                s.map_block.pin_search_error =
                    Some("Place search stopped. Enter coordinates instead.".into());
                changed = true;
            }
            Err(mpsc::TryRecvError::Empty) => {
                tx.wake_after(Duration::from_millis(50));
            }
        }
    }

    let change_count = s.store.local_change_count();
    let settings_source_open =
        s.map_block.settings.is_some() && s.map_block.settings_page == MapPopoverPage::Source;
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

    // O(1) zero-allocation fast path when idle and no map canvases are active
    let no_live_canvases = s.map_block.drag.is_none()
        && s.map_block.surfaces.is_empty()
        && s.map_block.tiles.is_empty()
        && s.map_block.entries.is_empty();
    if s.map_block.receiver.is_none()
        && s.map_block.pin_search_rx.is_none()
        && no_live_canvases
        && let Some(snap) = &s.map_block.last_poll
        && snap.change_count == change_count
        && snap.local_rev == s.map_block.local_rev
        && snap.settings_source_open == settings_source_open
        && snap.workspace_id == s.workspace.id
        && snap.tab_page_id.as_deref() == tab_info.map(|t| t.0)
        && snap.tab_is_doc == tab_info.is_some_and(|t| t.1)
        && snap.tab_blocks_len == tab_info.map_or(0, |t| t.2)
        && snap.peek_page_id.as_deref() == peek_info.map(|p| p.0)
        && snap.peek_blocks_len == peek_info.map_or(0, |p| p.1)
        && snap.source_search == s.map_block.source_search
    {
        return changed;
    }

    let make_snapshot = |s: &State| {
        let tab = s.tabs.get(s.active);
        let peek = s.record_peek.as_ref();
        MapPollSnapshot {
            workspace_id: s.workspace.id.clone(),
            tab_page_id: tab.map(|t| t.page.id.clone()),
            tab_is_doc: tab.is_some_and(|t| t.database.is_none() && !t.choosing_type),
            tab_blocks_len: tab.map_or(0, |t| t.blocks.len()),
            peek_page_id: peek.map(|p| p.page.id.clone()),
            peek_blocks_len: peek.map_or(0, |p| p.blocks.len()),
            change_count,
            local_rev: s.map_block.local_rev,
            settings_source_open,
            source_search: s.map_block.source_search.clone(),
        }
    };

    let (active_maps, has_unlinked) = collect_active_maps(s);
    let source_picker_open = has_unlinked || settings_source_open;

    if active_maps.is_empty() && !source_picker_open {
        let snap = make_snapshot(s);
        let state = &mut s.map_block;
        if state.receiver.is_some()
            || !state.entries.is_empty()
            || !state.surfaces.is_empty()
            || !state.tiles.is_empty()
            || !state.key.is_empty()
        {
            state.cancel_worker();
            state.receiver = None;
            state.entries.clear();
            state.surfaces.clear();
            state.tiles.clear();
            state.tile_keys.clear();
            state.viewports.clear();
            state.bases.clear();
            state.fitted_blocks.clear();
            state.drag = None;
            state.key.clear();
            state.requested.clear();
        }
        state.last_poll = Some(snap);
        return changed;
    }

    let active_ids: BTreeSet<String> = active_maps.iter().map(|m| m.block_id.clone()).collect();
    let linked_ids: BTreeSet<String> = active_maps
        .iter()
        .filter(|m| m.map.source.is_some())
        .map(|m| m.block_id.clone())
        .collect();

    let workspace_id = s.workspace.id.clone();
    let dark_hint = s.prefs.dark.unwrap_or(false);
    let state = &mut s.map_block;
    state.surfaces.retain(|id, _| linked_ids.contains(id));
    state.tiles.retain(|id, _| linked_ids.contains(id));
    state.tile_keys.retain(|id, _| linked_ids.contains(id));
    state.viewports.retain(|id, _| active_ids.contains(id));
    state.bases.retain(|id, _| active_ids.contains(id));
    state.fitted_blocks.retain(|id| active_ids.contains(id));
    state.entries.retain(|id, _| linked_ids.contains(id));

    // Synchronize base cameras for standalone Pins and saved cameras
    let mut queries = Vec::new();
    for item in &active_maps {
        let h = f64::from(item.map.height).max(120.);
        let w = 640.0;
        if let Some(cam) = item.map.camera {
            state
                .bases
                .insert(item.block_id.clone(), viewport_from_saved_camera(cam, w, h));
        } else if let Some(MapBlockSource::Pins { pins }) = &item.map.source {
            let base = if let Some(bounds) = pins_extent(pins) {
                MapViewport {
                    width: w,
                    height: h,
                    ..MapViewport::default()
                }
                .fit_bounds(bounds, 44.)
            } else {
                MapViewport {
                    width: w,
                    height: h,
                    ..MapViewport::default()
                }
            };
            state.bases.insert(item.block_id.clone(), base);
        }

        if let Some(MapBlockSource::Database {
            database_id,
            view_id,
            place_property_id,
        }) = &item.map.source
        {
            let vp = state.viewport_for(&item.block_id, w, h);
            let bounds = if item.map.camera.is_none()
                && !state.fitted_blocks.contains(&item.block_id)
                && !state.viewports.contains_key(&item.block_id)
            {
                MapBounds {
                    south: -85.0,
                    west: -180.0,
                    north: 85.0,
                    east: 180.0,
                }
            } else {
                vp.bounds()
            };
            queries.push(MapDbQuery {
                block_id: item.block_id.clone(),
                database_id: database_id.clone(),
                view_id: view_id.clone(),
                place_property_id: place_property_id.clone(),
                bounds,
            });
        }
    }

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
        if let Some(pid) = &q.place_property_id {
            base_key.push_str(pid);
        }
        base_key.push(',');
        base_key.push_str(&format!(
            "{:.3},{:.3},{:.3},{:.3}",
            q.bounds.south, q.bounds.west, q.bounds.north, q.bounds.east
        ));
    }
    let key_parts = if need_candidates {
        format!("{base_key}:cand:{}", state.source_search)
    } else {
        base_key.clone()
    };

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
                    for (block_id, res) in &response.entries {
                        if let Ok(data) = res {
                            let item = active_maps.iter().find(|m| &m.block_id == block_id);
                            let h = item
                                .map(|m| f64::from(m.map.height).max(120.))
                                .unwrap_or(320.);
                            let w = 640.;
                            let has_saved = item.is_some_and(|m| m.map.camera.is_some());
                            if !has_saved {
                                let fitted = if let Some(extent) = data.extent {
                                    MapViewport {
                                        width: w,
                                        height: h,
                                        ..MapViewport::default()
                                    }
                                    .fit_bounds(extent, 44.)
                                } else {
                                    MapViewport::from_config(&data.view_config)
                                };
                                state.bases.insert(block_id.clone(), fitted);
                                state.fitted_blocks.insert(block_id.clone());
                            }
                        }
                    }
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
                state.error = Some("Map worker stopped. Try again.".into());
                changed = true;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    if state.receiver.is_none()
        && (!queries.is_empty() || need_candidates)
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

    // Drive native MapLibre surfaces or fallback raster tile loaders for each linked Map block
    for item in active_maps.iter().filter(|m| m.map.source.is_some()) {
        let Some(waker) = state.waker.clone() else {
            continue;
        };
        let card_h = f64::from(item.map.height).max(120.);
        let viewport = state.viewport_for(&item.block_id, 640., card_h);
        let tile_key = format!(
            "{:.4},{:.4},{:.2},{:.0},{:.0}",
            viewport.latitude, viewport.longitude, viewport.zoom, viewport.width, viewport.height
        );
        if crate::map_view::surface::use_maplibre() && !state.tiles.contains_key(&item.block_id) {
            if !state.surfaces.contains_key(&item.block_id) {
                if let Some(surface) =
                    MapSurface::start(viewport, s.path.clone(), dark_hint, 2.0, waker)
                {
                    state.surfaces.insert(item.block_id.clone(), surface);
                    state
                        .tile_keys
                        .insert(item.block_id.clone(), tile_key.clone());
                    changed = true;
                }
            }
            if let Some(surface) = state.surfaces.get(&item.block_id)
                && state.tile_keys.get(&item.block_id) != Some(&tile_key)
            {
                surface.set_viewport(viewport);
                state.tile_keys.insert(item.block_id.clone(), tile_key);
                changed = true;
            }
        } else {
            let loader = state
                .tiles
                .entry(item.block_id.clone())
                .or_insert_with(|| MapTileLoader::new(waker));
            if state.tile_keys.get(&item.block_id) != Some(&tile_key) {
                loader.request(viewport, s.path.clone());
                state.tile_keys.insert(item.block_id.clone(), tile_key);
                changed = true;
            }
            changed |= loader.poll();
        }
    }

    if state.receiver.is_some() {
        state.last_poll = None;
        tx.wake_after(Duration::from_millis(20));
    } else if state.surfaces.is_empty() && state.tiles.is_empty() && state.entries.is_empty() {
        let snap = make_snapshot(s);
        s.map_block.last_poll = Some(snap);
    } else {
        s.map_block.last_poll = None;
    }

    changed
}

impl State {
    pub(crate) fn map_block_ref(&self, target: &MapBlockTarget) -> Option<&moss_core::Block> {
        let (_, _, blocks, _) = self.editor_surface(target.peek)?;
        if self.editor_page_id(target.peek).as_deref() != Some(target.page_id.as_str()) {
            return None;
        }
        blocks
            .iter()
            .find(|b| b.block.id == target.block_id)
            .map(|b| &b.block)
    }

    fn map_block_mut(&mut self, target: &MapBlockTarget) -> Option<&mut moss_core::Block> {
        let blocks = self.editor_blocks_mut_for_page(&target.page_id, target.peek)?;
        blocks
            .iter_mut()
            .find(|b| b.block.id == target.block_id)
            .map(|b| &mut b.block)
    }

    pub fn prepare_new_map_block(&mut self) {
        self.map_block.settings = None;
        self.map_block.editing_title = None;
        self.map_block.source_search.clear();
        self.map_block.source_input = TextEdit::new("");
        self.map_block.pin_search_input = TextEdit::new("");
        self.map_block.pin_search_input.focused = true;
        self.map_block.pin_label_input = TextEdit::new("");
        self.map_block.pin_lat_input = TextEdit::new("");
        self.map_block.pin_lon_input = TextEdit::new("");
        self.map_block.pin_search_results.clear();
        self.map_block.pin_search_error = None;
        self.map_block.candidates_loaded_for = None;
        self.map_block.error = None;
        self.map_block.last_poll = None;
        self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
    }

    pub fn open_map_popover(
        &mut self,
        target: MapBlockTarget,
        anchor: String,
        page: MapPopoverPage,
    ) {
        let already_same = self.map_block.settings.as_ref() == Some(&target)
            && self.map_block.settings_page == page;
        if already_same {
            self.close_map_settings();
            return;
        }
        let current_title = self
            .map_block_ref(&target)
            .and_then(|b| MapBlock::read(b).ok())
            .and_then(|m| m.title)
            .unwrap_or_default();
        self.map_block.settings = Some(target);
        self.map_block.settings_anchor = anchor;
        self.map_block.settings_tab = MapSettingsTab::Data;
        self.map_block.settings_page = page;
        self.map_block.editing_title = None;
        self.map_block.title_input.replace_text(&current_title);
        self.map_block.source_input.replace_text("");
        self.map_block.source_search.clear();
        self.map_block.pin_search_input.replace_text("");
        self.map_block.pin_label_input.replace_text("");
        self.map_block.pin_lat_input.replace_text("");
        self.map_block.pin_lon_input.replace_text("");
        self.map_block.pin_search_results.clear();
        self.map_block.pin_search_error = None;
        self.map_block.error = None;
        self.map_block.last_poll = None;
        if page == MapPopoverPage::Source {
            self.map_block.candidates_loaded_for = None;
            self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
        }
    }

    pub fn close_map_settings(&mut self) {
        self.map_block.settings = None;
        self.map_block.settings_page = MapPopoverPage::Main;
        self.map_block.error = None;
        self.map_block.last_poll = None;
    }

    pub fn escape_map_settings(&mut self) -> bool {
        if self.map_block.editing_title.is_some() {
            self.cancel_map_title_edit();
            return true;
        }
        if self.map_block.settings.is_some() {
            if self.map_block.settings_page != MapPopoverPage::Main {
                self.map_block.settings_page = MapPopoverPage::Main;
                self.map_block.error = None;
                self.map_block.last_poll = None;
            } else {
                self.close_map_settings();
            }
            return true;
        }
        false
    }

    pub fn start_map_title_edit(&mut self, target: MapBlockTarget, _fallback_title: String) {
        let current = self
            .map_block_ref(&target)
            .and_then(|b| MapBlock::read(b).ok())
            .and_then(|m| m.title)
            .unwrap_or_default();
        self.map_block.editing_title = Some(target);
        self.map_block.inline_title_input = TextEdit::new(&current);
        self.map_block.inline_title_input.focused = true;
    }

    pub fn cancel_map_title_edit(&mut self) {
        self.map_block.editing_title = None;
        self.map_block.inline_title_input.focused = false;
    }

    pub fn finish_map_title_edit(&mut self) {
        let Some(target) = self.map_block.editing_title.take() else {
            return;
        };
        self.map_block.inline_title_input.focused = false;
        let text = self.map_block.inline_title_input.text.clone();
        self.map_set_title(target, &text);
    }

    fn edit_map_block(
        &mut self,
        target: &MapBlockTarget,
        mutate: impl FnOnce(&mut MapBlock) -> Result<(), String>,
    ) -> bool {
        let Some(block) = self.map_block_ref(target) else {
            self.map_block.error = Some("Map block is no longer open.".into());
            return false;
        };
        let mut map = match MapBlock::read(block) {
            Ok(map) => map,
            Err(err) => {
                self.map_block.error = Some(err);
                return false;
            }
        };
        if let Err(err) = mutate(&mut map) {
            self.map_block.error = Some(err);
            return false;
        }
        if let Err(err) = map.validate() {
            self.map_block.error = Some(err);
            return false;
        }
        let previous = block.config.clone();
        let Some(block_mut) = self.map_block_mut(target) else {
            return false;
        };
        if let Err(err) = map.write(block_mut) {
            self.map_block.error = Some(err);
            return false;
        }
        let saved_blocks: Vec<moss_core::Block> = self
            .editor_surface(target.peek)
            .map(|(_, _, blocks, _)| blocks.iter().map(|b| b.block.clone()).collect())
            .unwrap_or_default();
        if let Err(err) = self.store.save_blocks(&target.page_id, &saved_blocks) {
            if let Some(block_mut) = self.map_block_mut(target) {
                block_mut.config = previous;
            }
            self.map_block.error = Some(format!("Map changes were not saved: {err}"));
            return false;
        }
        self.map_block.error = None;
        self.map_block.last_poll = None;
        self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
        true
    }

    pub fn map_link_database(
        &mut self,
        target: MapBlockTarget,
        database_id: String,
        view_id: Option<String>,
    ) {
        let default_place = self
            .store
            .get_database(&database_id)
            .ok()
            .flatten()
            .and_then(|db| {
                let view_prop = view_id.as_deref().and_then(|vid| {
                    db.views
                        .iter()
                        .find(|v| v.id == vid)
                        .and_then(|v| v.config.get("map_property_id"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                });
                view_prop.or_else(|| {
                    db.properties
                        .iter()
                        .find(|p| p.kind == PropertyKind::Place)
                        .map(|p| p.id.clone())
                })
            });
        let block_id = target.block_id.clone();
        if self.edit_map_block(&target, |map| {
            map.source = Some(MapBlockSource::Database {
                database_id,
                view_id,
                place_property_id: default_place,
            });
            map.camera = None;
            Ok(())
        }) {
            self.map_block.viewports.remove(&block_id);
            self.map_block.fitted_blocks.remove(&block_id);
            self.map_block.settings_page = MapPopoverPage::Main;
        }
    }

    pub fn map_set_place_property(&mut self, target: MapBlockTarget, place_property_id: String) {
        let block_id = target.block_id.clone();
        if self.edit_map_block(&target, |map| {
            if let Some(MapBlockSource::Database {
                place_property_id: slot,
                ..
            }) = &mut map.source
            {
                *slot = Some(place_property_id);
                map.camera = None;
                Ok(())
            } else {
                Err("Map is not linked to a database.".into())
            }
        }) {
            self.map_block.viewports.remove(&block_id);
            self.map_block.fitted_blocks.remove(&block_id);
            self.map_block.settings_page = MapPopoverPage::Main;
        }
    }

    pub fn map_add_pin(&mut self, target: MapBlockTarget, label: String, place: PlaceValue) {
        if !place.valid() {
            self.map_block.pin_search_error = Some("Enter a valid place and coordinates.".into());
            return;
        }
        let clean_label = label.trim().to_owned();
        let pin = MapBlockPin {
            id: new_id(),
            label: clean_label,
            place: place.clone(),
        };
        let block_id = target.block_id.clone();
        let mut updated_extent: Option<(MapBounds, u16)> = None;
        if self.edit_map_block(&target, |map| {
            match &mut map.source {
                Some(MapBlockSource::Pins { pins }) => {
                    pins.push(pin);
                    if let Some(ext) = pins_extent(pins) {
                        updated_extent = Some((ext, map.height));
                    }
                }
                _ => {
                    let pins = vec![pin];
                    if let Some(ext) = pins_extent(&pins) {
                        updated_extent = Some((ext, map.height));
                    }
                    map.source = Some(MapBlockSource::Pins { pins });
                }
            }
            map.camera = None;
            Ok(())
        }) {
            self.map_block.pin_search_input.replace_text("");
            self.map_block.pin_label_input.replace_text("");
            self.map_block.pin_lat_input.replace_text("");
            self.map_block.pin_lon_input.replace_text("");
            self.map_block.pin_search_results.clear();
            self.map_block.pin_search_error = None;
            self.map_block.viewports.remove(&block_id);
            if let Some((extent, height)) = updated_extent {
                let base = MapViewport {
                    width: 640.,
                    height: f64::from(height).max(120.),
                    ..MapViewport::default()
                }
                .fit_bounds(extent, 44.);
                self.map_block.bases.insert(block_id, base);
            }
        }
    }

    pub fn map_add_pin_from_coords(&mut self, target: MapBlockTarget) {
        let lat = self.map_block.pin_lat_input.text.trim().parse::<f64>();
        let lon = self.map_block.pin_lon_input.text.trim().parse::<f64>();
        let (Ok(latitude), Ok(longitude)) = (lat, lon) else {
            self.map_block.pin_search_error =
                Some("Enter numeric latitude (-90 to 90) and longitude (-180 to 180).".into());
            return;
        };
        if !latitude.is_finite()
            || !(-90.0..=90.0).contains(&latitude)
            || !longitude.is_finite()
            || !(-180.0..=180.0).contains(&longitude)
        {
            self.map_block.pin_search_error =
                Some("Coordinates must be within -90..90 latitude and -180..180 longitude.".into());
            return;
        }
        let label = self.map_block.pin_label_input.text.trim().to_owned();
        let name = if label.is_empty() {
            format!("{latitude:.4}, {longitude:.4}")
        } else {
            label.clone()
        };
        self.map_add_pin(
            target,
            label,
            PlaceValue {
                name,
                latitude,
                longitude,
            },
        );
    }

    pub fn map_remove_pin(&mut self, target: MapBlockTarget, pin_id: &str) {
        let block_id = target.block_id.clone();
        if self.edit_map_block(&target, |map| {
            if let Some(MapBlockSource::Pins { pins }) = &mut map.source {
                pins.retain(|p| p.id != pin_id);
                Ok(())
            } else {
                Err("Map does not contain standalone pins.".into())
            }
        }) {
            self.map_block.viewports.remove(&block_id);
        }
    }

    pub fn map_start_place_search(&mut self) {
        let query = self.map_block.pin_search_input.text.trim().to_owned();
        if query.is_empty() {
            self.map_block.pin_search_results.clear();
            self.map_block.pin_search_error = None;
            self.map_block.pin_search_loading = false;
            return;
        }
        self.map_block.pin_search_gen = self.map_block.pin_search_gen.wrapping_add(1);
        let search_gen = self.map_block.pin_search_gen;
        self.map_block.pin_search_loading = true;
        self.map_block.pin_search_error = None;
        let (tx, rx) = mpsc::channel();
        self.map_block.pin_search_rx = Some(rx);
        let waker = self.map_block.waker.clone();
        std::thread::spawn(move || {
            let result = crate::map_view::search_photon(&query);
            let _ = tx.send((search_gen, result));
            if let Some(wake) = waker {
                wake();
            }
        });
    }

    pub fn open_map_source_page(&mut self) {
        self.map_block.settings_page = MapPopoverPage::Source;
        self.map_block.source_input.replace_text("");
        self.map_block.source_search.clear();
        self.map_block.candidates_loaded_for = None;
        self.map_block.last_poll = None;
        self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
    }

    pub fn map_focus_pin(&mut self, block_id: &str, place: &PlaceValue) {
        let current = self.map_block.viewport_for(block_id, 640., 260.);
        self.map_block.viewports.insert(
            block_id.to_owned(),
            MapViewport {
                latitude: place.latitude.clamp(-85.05112878, 85.05112878),
                longitude: place.longitude.clamp(-180., 180.),
                zoom: current.zoom.max(12.0),
                ..current
            },
        );
        self.map_block.last_poll = None;
        self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
    }

    pub fn map_set_title(&mut self, target: MapBlockTarget, title: &str) {
        let trimmed = title.trim().to_owned();
        self.edit_map_block(&target, |map| {
            map.title = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
            Ok(())
        });
    }

    pub fn map_toggle_show_title(&mut self, target: MapBlockTarget) {
        self.edit_map_block(&target, |map| {
            map.style.show_title = !map.style.show_title;
            Ok(())
        });
    }

    pub fn map_set_height(&mut self, target: MapBlockTarget, height: u16) {
        let clamped = height.clamp(MIN_HEIGHT, MAX_HEIGHT);
        self.edit_map_block(&target, |map| {
            map.height = clamped;
            Ok(())
        });
    }

    pub fn map_height_drag(
        &mut self,
        target: MapBlockTarget,
        base_height: u16,
        drag: &Drag,
        tx: &mut Tx,
    ) {
        let snapped = ((i32::from(base_height) + drag.dy.round() as i32)
            .clamp(i32::from(MIN_HEIGHT), i32::from(MAX_HEIGHT)) as u16
            + 5)
            / 10
            * 10;
        let preview = snapped.clamp(MIN_HEIGHT, MAX_HEIGHT);
        match drag.phase {
            Phase::Down | Phase::Move => {
                self.map_block.height_drag = Some(MapBlockHeightDrag { target, preview });
            }
            Phase::Up if drag.cancelled() => {
                self.map_block.height_drag = None;
            }
            Phase::Up => {
                self.map_block.height_drag = None;
                self.map_set_height(target, preview);
            }
        }
        tx.instant();
    }

    pub fn map_block_drag_start(&mut self, block_id: &str) {
        let start = self.map_block.viewport_for(block_id, 640., 260.);
        self.map_block.drag = Some(MapBlockDrag {
            block_id: block_id.into(),
            start,
            preview: start,
        });
    }

    pub fn map_block_drag_move(&mut self, block_id: &str, dx: f32, dy: f32) {
        if let Some(drag) = self
            .map_block
            .drag
            .as_mut()
            .filter(|d| d.block_id == block_id)
        {
            drag.preview = drag.start.pan(dx, dy);
        }
    }

    pub fn map_block_drag_end(&mut self, block_id: &str, dx: f32, dy: f32, cancelled: bool) {
        if self
            .map_block
            .drag
            .as_ref()
            .is_some_and(|d| d.block_id == block_id)
        {
            let drag = self.map_block.drag.take().unwrap();
            if !cancelled {
                self.map_block
                    .viewports
                    .insert(block_id.into(), drag.start.pan(dx, dy));
                self.map_block.last_poll = None;
                self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
            }
        }
    }

    pub fn map_block_zoom(&mut self, block_id: &str, delta: i8) {
        let viewport = self
            .map_block
            .viewport_for(block_id, 640., 260.)
            .zoomed(delta);
        self.map_block.viewports.insert(block_id.into(), viewport);
        self.map_block.last_poll = None;
        self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
    }

    pub fn map_block_magnify(&mut self, block_id: &str, event: &rune::MagnifyEvent) {
        if !event.delta.is_finite() || event.delta == 0. {
            return;
        }
        let current = self.map_block.viewport_for(block_id, 640., 260.);
        let zoom = (current.zoom + f64::from(event.delta) * 2.5).clamp(0., 18.);
        self.map_block
            .viewports
            .insert(block_id.into(), MapViewport { zoom, ..current });
        self.map_block.last_poll = None;
        self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
    }

    pub fn map_block_reset_camera(&mut self, block_id: &str) {
        self.map_block.drag = None;
        self.map_block.viewports.remove(block_id);
        self.map_block.last_poll = None;
        self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
    }

    pub fn map_block_save_camera(&mut self, target: MapBlockTarget) {
        let vp = self.map_block.viewport_for(&target.block_id, 640., 260.);
        self.edit_map_block(&target, |map| {
            map.camera = Some(MapBlockCamera {
                latitude: vp.latitude,
                longitude: vp.longitude,
                zoom: vp.zoom,
            });
            Ok(())
        });
    }

    pub fn map_block_clear_saved_camera(&mut self, target: MapBlockTarget) {
        let block_id = target.block_id.clone();
        if self.edit_map_block(&target, |map| {
            map.camera = None;
            Ok(())
        }) {
            self.map_block.viewports.remove(&block_id);
            self.map_block.fitted_blocks.remove(&block_id);
        }
    }

    pub fn map_retry(&mut self) {
        self.map_block.error = None;
        self.map_block.key.clear();
        self.map_block.requested.clear();
        self.map_block.candidates_loaded_for = None;
        self.map_block.last_poll = None;
        self.map_block.local_rev = self.map_block.local_rev.wrapping_add(1);
        for surface in self.map_block.surfaces.values() {
            surface.retry();
        }
    }
}
