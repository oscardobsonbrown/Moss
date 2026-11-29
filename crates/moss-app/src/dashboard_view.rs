use crate::state::State;
use moss_core::{
    Database, FilterExpr, Record, Store, ViewKind,
    dashboard::{DashboardConfig, DashboardWidget},
};
use rune::Tx;
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

#[derive(Clone)]
pub struct WidgetData {
    pub database: Database,
    pub view: moss_core::DatabaseView,
    pub records: Vec<Record>,
    pub has_more: bool,
    pub chart: Option<moss_core::chart::ChartProjection>,
    pub map: Option<moss_core::MapPoints>,
    pub map_base: Option<crate::map_view::MapViewport>,
}
struct Response {
    key: String,
    candidates: Result<Vec<Database>, String>,
    widgets: BTreeMap<String, Result<WidgetData, String>>,
}
#[derive(Clone, Debug)]
pub struct MapDrag {
    pub widget_id: String,
    pub start: crate::map_view::MapViewport,
    pub preview: crate::map_view::MapViewport,
}
#[derive(Clone, Debug)]
pub struct WidgetDrag {
    pub widget_id: String,
    pub moved: bool,
    pub origin: [f32; 2],
    pub delta: [f32; 2],
    pub point: [f32; 2],
    /// Widget ID to insert before (`None` = append at end of grid).
    pub before: Option<String>,
    /// Visual indicator anchor: `(widget_id, after_trailing_edge)`.
    pub indicator: Option<(String, bool)>,
}
#[derive(Clone, Debug)]
pub struct HeightDrag {
    pub widget_id: String,
    pub preview: u16,
}
pub struct DashboardState {
    pub editing: bool,
    pub adding: bool,
    pub candidates: Vec<Database>,
    pub widgets: BTreeMap<String, Result<WidgetData, String>>,
    pub error: Option<String>,
    pub filtering: bool,
    pub chart_drilldown: Option<(String, usize)>,
    pub chart_settings: Option<String>,
    pub chart_settings_source: Option<Database>,
    pub widget_menu: Option<String>,
    pub widget_rects: BTreeMap<String, [f32; 4]>,
    pub widget_drag: Option<WidgetDrag>,
    pub height_drag: Option<HeightDrag>,
    pub container_width: f32,
    pub filter_widget: Option<String>,
    pub filter_property: Option<(String, moss_core::PropertyKind)>,
    pub filter_show_all_fields: bool,
    pub filter_input: rune::TextEdit,
    pub source_input: rune::TextEdit,
    pub source_search: String,
    pub map_viewports: BTreeMap<String, crate::map_view::MapViewport>,
    pub map_drag: Option<MapDrag>,
    map_bases: BTreeMap<String, crate::map_view::MapViewport>,
    pub map_tiles: BTreeMap<String, crate::map_view::MapTileLoader>,
    pub map_surfaces: BTreeMap<String, crate::map_view::MapSurface>,
    tile_keys: BTreeMap<String, String>,
    waker: Option<rune::Waker>,
    context: String,
    data_signature: String,
    key: String,
    requested: String,
    receiver: Option<mpsc::Receiver<Response>>,
    worker: Option<std::thread::JoinHandle<()>>,
    interrupt: Arc<Mutex<Option<moss_core::InterruptHandle>>>,
    generation: Arc<AtomicU64>,
    cancelled: bool,
}
impl Default for DashboardState {
    fn default() -> Self {
        Self {
            editing: false,
            adding: false,
            candidates: Vec::new(),
            widgets: BTreeMap::new(),
            error: None,
            filtering: false,
            chart_drilldown: None,
            chart_settings: None,
            chart_settings_source: None,
            widget_menu: None,
            widget_rects: BTreeMap::new(),
            widget_drag: None,
            height_drag: None,
            container_width: 1080.,
            filter_widget: None,
            filter_property: None,
            filter_show_all_fields: false,
            filter_input: rune::TextEdit::new(""),
            source_input: rune::TextEdit::new(""),
            source_search: String::new(),
            map_viewports: BTreeMap::new(),
            map_drag: None,
            map_bases: BTreeMap::new(),
            map_tiles: BTreeMap::new(),
            map_surfaces: BTreeMap::new(),
            tile_keys: BTreeMap::new(),
            waker: None,
            context: String::new(),
            data_signature: String::new(),
            key: String::new(),
            requested: String::new(),
            receiver: None,
            worker: None,
            interrupt: Default::default(),
            generation: Default::default(),
            cancelled: false,
        }
    }
}
impl DashboardState {
    pub fn set_waker(&mut self, wake: rune::Waker) {
        self.waker = Some(wake);
    }
    fn cancel_worker(&mut self) {
        if self.receiver.is_some() && !self.cancelled {
            self.cancelled = true;
            self.generation.fetch_add(1, Ordering::Relaxed);
            if let Ok(handle) = self.interrupt.lock() {
                if let Some(handle) = handle.as_ref() {
                    handle.interrupt();
                }
            }
        }
    }
}
impl Drop for DashboardState {
    fn drop(&mut self) {
        if let Ok(handle) = self.interrupt.lock() {
            if let Some(handle) = handle.as_ref() {
                handle.interrupt();
            }
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl State {
    pub(crate) fn dashboard_target(&self) -> Option<(String, String, DashboardConfig)> {
        let tab = self.tab()?;
        let db = tab.database.as_ref()?;
        let view = db.views.get(tab.view)?;
        if view.kind != ViewKind::Dashboard {
            return None;
        }
        Some((
            db.id.clone(),
            view.id.clone(),
            DashboardConfig::read(&view.config).ok()?,
        ))
    }
    pub fn dashboard_save(&mut self, next: DashboardConfig) -> bool {
        let Some((db_id, view_id, old)) = self.dashboard_target() else {
            return false;
        };
        match self.store.save_dashboard(&db_id, &view_id, &old, &next) {
            Ok(db) => {
                self.tabs[self.active].database = Some(db);
                self.database_views.dashboard.error = None;
                true
            }
            Err(error) => {
                self.database_views.dashboard.error = Some(error.to_string());
                false
            }
        }
    }
    pub fn dashboard_retry(&mut self) {
        let state = &mut self.database_views.dashboard;
        state.requested.clear();
        state.key.clear();
        state.error = None;
    }
    pub fn dashboard_map_drag_start(&mut self, id: &str) {
        let state = &mut self.database_views.dashboard;
        let start = state
            .map_viewports
            .get(id)
            .copied()
            .or_else(|| state.map_bases.get(id).copied())
            .unwrap_or_default();
        state.map_drag = Some(MapDrag {
            widget_id: id.into(),
            start,
            preview: start,
        });
    }
    pub fn dashboard_map_drag_move(&mut self, id: &str, dx: f32, dy: f32) {
        if let Some(drag) = self
            .database_views
            .dashboard
            .map_drag
            .as_mut()
            .filter(|drag| drag.widget_id == id)
        {
            drag.preview = drag.start.pan(dx, dy);
        }
    }
    pub fn dashboard_map_drag_end(&mut self, id: &str, dx: f32, dy: f32, cancelled: bool) {
        let state = &mut self.database_views.dashboard;
        if state
            .map_drag
            .as_ref()
            .is_some_and(|drag| drag.widget_id == id)
        {
            let drag = state.map_drag.take().unwrap();
            if !cancelled {
                state
                    .map_viewports
                    .insert(id.into(), drag.start.pan(dx, dy));
            }
        }
    }
    pub fn dashboard_map_zoom(&mut self, id: &str, delta: i8) {
        let state = &mut self.database_views.dashboard;
        let viewport = state
            .map_viewports
            .get(id)
            .copied()
            .or_else(|| state.map_bases.get(id).copied())
            .unwrap_or_default()
            .zoomed(delta);
        state.map_viewports.insert(id.to_owned(), viewport);
    }
    #[cfg(test)]
    pub fn dashboard_open_filter(&mut self, widget_id: Option<String>) {
        let already_same = self.database_views.dashboard.filtering
            && self.database_views.dashboard.filter_widget == widget_id;
        if already_same {
            self.database_views.dashboard.filtering = false;
            return;
        }
        let default_prop = best_default_filter_property(
            &self.database_views.dashboard.widgets,
            widget_id.as_deref(),
        );
        let d = &mut self.database_views.dashboard;
        d.filtering = true;
        d.adding = false;
        d.widget_menu = None;
        d.filter_widget = widget_id;
        d.filter_property = default_prop;
        d.filter_show_all_fields = false;
        d.filter_input.replace_text("");
        d.error = None;
    }
    pub fn dashboard_apply_filter(&mut self) {
        let text = self
            .database_views
            .dashboard
            .filter_input
            .text
            .trim()
            .to_owned();
        if text.is_empty() {
            return;
        }
        if self.dashboard_apply_filter_inner(&text, true) {
            self.database_views.dashboard.filter_input.replace_text("");
        }
    }
    #[cfg(test)]
    pub fn dashboard_apply_filter_value(&mut self, raw: &str) {
        self.dashboard_apply_filter_inner(raw, true);
    }
    pub fn dashboard_toggle_filter_value(&mut self, raw: &str) {
        self.dashboard_apply_filter_inner(raw, false);
    }
    fn dashboard_apply_filter_inner(&mut self, raw: &str, close_on_save: bool) -> bool {
        let Some((name, kind)) = self.database_views.dashboard.filter_property.clone() else {
            return false;
        };
        let text = raw.trim();
        let value = if kind == moss_core::PropertyKind::Number {
            match text.parse::<f64>() {
                Ok(v) if v.is_finite() => serde_json::json!(v),
                _ => {
                    self.database_views.dashboard.error = Some("Enter a valid number.".into());
                    return false;
                }
            }
        } else if kind == moss_core::PropertyKind::Checkbox {
            match text.to_ascii_lowercase().as_str() {
                "true" => serde_json::json!(true),
                "false" => serde_json::json!(false),
                _ => {
                    self.database_views.dashboard.error = Some("Enter true or false.".into());
                    return false;
                }
            }
        } else if kind == moss_core::PropertyKind::Date {
            if chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_err() {
                self.database_views.dashboard.error = Some("Enter a date as YYYY-MM-DD.".into());
                return false;
            }
            serde_json::json!(text)
        } else {
            serde_json::json!(text)
        };
        let op = if kind == moss_core::PropertyKind::MultiSelect {
            moss_core::FilterOp::Contains
        } else {
            moss_core::FilterOp::Eq
        };
        let single_choice = matches!(
            kind,
            moss_core::PropertyKind::Select
                | moss_core::PropertyKind::Status
                | moss_core::PropertyKind::Checkbox
        );
        let Some((_, _, mut config)) = self.dashboard_target() else {
            return false;
        };
        if let Some(widget_id) = self.database_views.dashboard.filter_widget.clone() {
            let Some(data) = self
                .database_views
                .dashboard
                .widgets
                .get(&widget_id)
                .and_then(|v| v.as_ref().ok())
            else {
                return false;
            };
            let mut matches = data
                .database
                .properties
                .iter()
                .filter(|p| p.name == name && p.kind == kind);
            let Some(property) = matches.next() else {
                return false;
            };
            if matches.next().is_some() {
                self.database_views.dashboard.error = Some("Property name is ambiguous.".into());
                return false;
            }
            let new_rule = moss_core::FilterRule {
                property_id: property.id.clone(),
                op,
                value,
            };
            let Some(widget) = config.widgets.iter_mut().find(|w| w.id == widget_id) else {
                return false;
            };
            let mut query = widget.query.clone().unwrap_or_default();
            let mut rules = flatten_and_rules(query.filter.take());
            if let Some(pos) = rules.iter().position(|r| {
                r.property_id == new_rule.property_id
                    && r.op == new_rule.op
                    && r.value == new_rule.value
            }) {
                rules.remove(pos);
            } else {
                if single_choice {
                    rules.retain(|r| r.property_id != new_rule.property_id);
                }
                rules.push(new_rule);
            }
            query.filter = fold_and_rules(rules);
            widget.query = if query.filter.is_none() && query.sorts.is_empty() {
                None
            } else {
                Some(query)
            };
        } else if let Some(pos) = config.global_filters.iter().position(|f| {
            f.property_name == name && f.property_kind == kind && f.op == op && f.value == value
        }) {
            config.global_filters.remove(pos);
        } else {
            if single_choice {
                config
                    .global_filters
                    .retain(|f| !(f.property_name == name && f.property_kind == kind));
            }
            config
                .global_filters
                .push(moss_core::dashboard::DashboardFilter {
                    property_name: name,
                    property_kind: kind,
                    op,
                    value,
                });
        }
        if self.dashboard_save(config) {
            if close_on_save {
                self.database_views.dashboard.filtering = false;
            }
            return true;
        }
        false
    }
    pub fn dashboard_remove_filter(&mut self, index: usize) {
        if let Some((_, _, mut config)) = self.dashboard_target() {
            if index < config.global_filters.len() {
                config.global_filters.remove(index);
                self.dashboard_save(config);
            }
        }
    }
    pub fn dashboard_clear_filters(&mut self) {
        if let Some(widget_id) = self.database_views.dashboard.filter_widget.clone() {
            self.dashboard_reset_widget_query(&widget_id);
            return;
        }
        if let Some((_, _, mut config)) = self.dashboard_target() {
            if !config.global_filters.is_empty() {
                config.global_filters.clear();
                self.dashboard_save(config);
            }
        }
    }
    pub fn dashboard_reset_widget_query(&mut self, id: &str) {
        if let Some((_, _, mut config)) = self.dashboard_target() {
            if let Some(widget) = config.widgets.iter_mut().find(|w| w.id == id) {
                widget.query = None;
                self.dashboard_save(config);
            }
        }
    }
    pub fn dashboard_add_widget(&mut self, database_id: String, view_id: String) {
        let Some((_, _, mut config)) = self.dashboard_target() else {
            return;
        };
        config.widgets.push(DashboardWidget {
            id: moss_core::new_id(),
            database_id,
            view_id,
            width: 2,
            height: 300,
            query: None,
            layout: serde_json::Value::Null,
            extra: Default::default(),
        });
        if self.dashboard_save(config) {
            self.database_views.dashboard.adding = false;
        }
    }
    pub fn dashboard_add_figure(&mut self, database_id: String, view_id: String) {
        let Some((_, _, mut config)) = self.dashboard_target() else {
            return;
        };
        let chart = moss_core::chart::ChartConfig {
            kind: moss_core::chart::ChartType::Number,
            ..Default::default()
        };
        config.widgets.push(DashboardWidget {
            id: moss_core::new_id(),
            database_id,
            view_id,
            width: 2,
            height: 300,
            query: None,
            layout: serde_json::json!({"chart": chart}),
            extra: Default::default(),
        });
        if self.dashboard_save(config) {
            self.database_views.dashboard.adding = false;
        }
    }
    pub fn dashboard_toggle_chart_settings(&mut self, id: &str) {
        if self.database_views.dashboard.chart_settings.as_deref() == Some(id) {
            self.database_views.dashboard.chart_settings = None;
            self.database_views.dashboard.chart_settings_source = None;
            return;
        }
        let Some((_, _, config)) = self.dashboard_target() else {
            return;
        };
        let Some(widget) = config.widgets.iter().find(|w| w.id == id) else {
            return;
        };
        match self.store.get_database(&widget.database_id) {
            Ok(Some(db))
                if self
                    .store
                    .get_page(&db.page_id)
                    .ok()
                    .flatten()
                    .is_some_and(|page| {
                        page.workspace_id == self.workspace.id && page.deleted_at.is_none()
                    })
                    && db.views.iter().any(|view| {
                        view.id == widget.view_id && view.kind != ViewKind::Dashboard
                    }) =>
            {
                self.database_views.dashboard.chart_settings = Some(id.to_owned());
                self.database_views.dashboard.chart_settings_source = Some(db);
            }
            Ok(_) => {
                self.database_views.dashboard.error = Some("Widget database is unavailable.".into())
            }
            Err(error) => self.database_views.dashboard.error = Some(error.to_string()),
        }
    }
    fn dashboard_edit_chart(
        &mut self,
        id: &str,
        edit: impl FnOnce(&Database, &mut moss_core::chart::ChartConfig),
    ) {
        let Some((_, _, mut config)) = self.dashboard_target() else {
            return;
        };
        let Some(widget) = config.widgets.iter_mut().find(|w| w.id == id) else {
            return;
        };
        let Ok(Some(db)) = self.store.get_database(&widget.database_id) else {
            return;
        };
        let source = db.views.iter().find(|v| v.id == widget.view_id);
        let chart_source = if widget.layout.get("chart").is_some() {
            &widget.layout
        } else if let Some(view) = source {
            &view.config
        } else {
            return;
        };
        let Ok(mut chart) = crate::chart_view::config(chart_source) else {
            return;
        };
        edit(&db, &mut chart);
        if !widget.layout.is_object() {
            widget.layout = serde_json::json!({});
        }
        widget.layout["chart"] = serde_json::json!(chart);
        self.dashboard_save(config);
    }
    pub fn dashboard_chart_kind(&mut self, id: &str, kind: moss_core::chart::ChartType) {
        self.dashboard_edit_chart(id, |db, chart| {
            chart.kind = kind;
            if kind != moss_core::chart::ChartType::Number && chart.category_property_id.is_none() {
                chart.category_property_id = db
                    .properties
                    .iter()
                    .find(|p| {
                        matches!(
                            p.kind,
                            moss_core::PropertyKind::Status
                                | moss_core::PropertyKind::Select
                                | moss_core::PropertyKind::Date
                        )
                    })
                    .or_else(|| {
                        db.properties
                            .iter()
                            .find(|p| p.kind == moss_core::PropertyKind::Title)
                    })
                    .map(|p| p.id.clone());
            }
        });
    }
    pub fn dashboard_chart_category(&mut self, id: &str, property: String) {
        self.dashboard_edit_chart(id, |_, chart| chart.category_property_id = Some(property));
    }
    pub fn dashboard_chart_bucket(&mut self, id: &str, bucket: moss_core::chart::DateBucket) {
        self.dashboard_edit_chart(id, |_, chart| chart.date_bucket = bucket);
    }
    pub fn dashboard_chart_aggregate(
        &mut self,
        id: &str,
        aggregation: moss_core::chart::Aggregate,
        property: Option<String>,
    ) {
        self.dashboard_edit_chart(id, |_, chart| {
            chart.aggregation = aggregation;
            chart.value_property_id = property;
        });
    }
    pub fn dashboard_remove_widget(&mut self, id: &str) {
        if let Some((_, _, mut c)) = self.dashboard_target() {
            c.widgets.retain(|w| w.id != id);
            self.dashboard_save(c);
        }
    }
    pub fn dashboard_duplicate_widget(&mut self, id: &str) {
        if let Some((_, _, mut c)) = self.dashboard_target() {
            if let Some(i) = c.widgets.iter().position(|w| w.id == id) {
                let mut w = c.widgets[i].clone();
                w.id = moss_core::new_id();
                c.widgets.insert(i + 1, w);
                self.dashboard_save(c);
            }
        }
    }
    pub fn dashboard_reorder_widget(&mut self, id: &str, before: &str) {
        if id == before {
            return;
        }
        if let Some((_, _, mut config)) = self.dashboard_target() {
            if let Some(index) = config.widgets.iter().position(|w| w.id == id) {
                let widget = config.widgets.remove(index);
                let target = config
                    .widgets
                    .iter()
                    .position(|w| w.id == before)
                    .unwrap_or(config.widgets.len());
                config.widgets.insert(target, widget);
                self.dashboard_save(config);
            }
        }
    }
    #[cfg(test)]
    pub fn dashboard_resize_width(&mut self, id: &str, delta: i8) {
        if let Some((_, _, mut config)) = self.dashboard_target() {
            if let Some(widget) = config.widgets.iter_mut().find(|w| w.id == id) {
                widget.width = (widget.width as i8 + delta).clamp(1, 4) as u8;
                self.dashboard_save(config);
            }
        }
    }
    pub fn dashboard_set_width(&mut self, id: &str, width: u8) {
        if let Some((_, _, mut config)) = self.dashboard_target() {
            if let Some(widget) = config.widgets.iter_mut().find(|w| w.id == id) {
                let next = width.clamp(1, 4);
                if widget.width != next {
                    widget.width = next;
                    self.dashboard_save(config);
                }
            }
        }
    }
    pub fn dashboard_set_height(&mut self, id: &str, height: u16) {
        if let Some((_, _, mut c)) = self.dashboard_target() {
            if let Some(w) = c.widgets.iter_mut().find(|w| w.id == id) {
                let next = height.clamp(120, 1200);
                if w.height != next {
                    w.height = next;
                    self.dashboard_save(c);
                }
            }
        }
    }
    #[cfg(test)]
    pub fn dashboard_resize_widget(&mut self, id: &str, delta: i16) {
        if let Some((_, _, mut c)) = self.dashboard_target() {
            if let Some(w) = c.widgets.iter_mut().find(|w| w.id == id) {
                w.height = (w.height as i16 + delta).clamp(120, 1200) as u16;
                self.dashboard_save(c);
            }
        }
    }
    pub fn dashboard_widget_drag(
        &mut self,
        widget_id: &str,
        ordered_ids: &[String],
        drag: &rune::Drag,
        tx: &mut Tx,
    ) {
        if drag.cancelled() {
            self.database_views.dashboard.widget_drag = None;
            tx.instant();
            return;
        }
        if drag.phase == rune::Phase::Down {
            let point = drag.window_point();
            let rect = self
                .database_views
                .dashboard
                .widget_rects
                .get(widget_id)
                .copied();
            let origin = rect
                .map(|r| [r[0], r[1]])
                .unwrap_or([point[0] - drag.x, point[1] - drag.y]);
            self.database_views.dashboard.widget_menu = None;
            self.database_views.dashboard.widget_drag = Some(WidgetDrag {
                widget_id: widget_id.to_owned(),
                moved: false,
                origin,
                delta: [0., 0.],
                point,
                before: None,
                indicator: None,
            });
            tx.live_only();
            return;
        }
        let point = drag.window_point();
        let (before, indicator) = compute_widget_drop(
            &self.database_views.dashboard.widget_rects,
            ordered_ids,
            widget_id,
            point,
        );
        let Some(active) = &mut self.database_views.dashboard.widget_drag else {
            return;
        };
        if active.widget_id != widget_id {
            return;
        }
        active.moved |= drag.dx.hypot(drag.dy) >= 5.;
        active.delta = [drag.dx, drag.dy];
        active.point = point;
        active.before = before;
        active.indicator = indicator;

        if drag.phase == rune::Phase::Up {
            let active = self.database_views.dashboard.widget_drag.take().unwrap();
            if active.moved && active.indicator.is_some() {
                let target_before = active.before.as_deref().unwrap_or("");
                self.dashboard_reorder_widget(&active.widget_id, target_before);
            }
            tx.instant();
            return;
        }
        tx.instant();
    }
    pub fn dashboard_height_drag(
        &mut self,
        widget_id: &str,
        start_height: u16,
        drag: &rune::Drag,
        tx: &mut Tx,
    ) {
        if drag.cancelled() {
            self.database_views.dashboard.height_drag = None;
            tx.instant();
            return;
        }
        let raw = (start_height as i32 + drag.dy.round() as i32).clamp(120, 1200) as u16;
        let snapped = snap_height_preset(raw);
        if drag.phase == rune::Phase::Up {
            self.database_views.dashboard.height_drag = None;
            if drag.dy.abs() >= 4. && snapped != start_height {
                self.dashboard_set_height(widget_id, snapped);
            }
            tx.instant();
            return;
        }
        self.database_views.dashboard.height_drag = Some(HeightDrag {
            widget_id: widget_id.to_owned(),
            preview: snapped,
        });
        tx.instant();
    }
}

pub const HEIGHT_PRESETS: [(&str, u16); 4] = [("sm", 128), ("md", 240), ("lg", 320), ("xl", 440)];

pub fn flatten_and_rules(expr: Option<FilterExpr>) -> Vec<moss_core::FilterRule> {
    let mut out = Vec::new();
    fn walk(expr: FilterExpr, out: &mut Vec<moss_core::FilterRule>) {
        match expr {
            FilterExpr::Rule(r) => out.push(r),
            FilterExpr::All(items) => {
                for item in items {
                    walk(item, out);
                }
            }
            FilterExpr::Any(_) => {}
        }
    }
    if let Some(expr) = expr {
        walk(expr, &mut out);
    }
    out
}

fn fold_and_rules(mut rules: Vec<moss_core::FilterRule>) -> Option<FilterExpr> {
    match rules.len() {
        0 => None,
        1 => Some(FilterExpr::Rule(rules.remove(0))),
        _ => Some(FilterExpr::All(
            rules.into_iter().map(FilterExpr::Rule).collect(),
        )),
    }
}

pub fn filter_property_priority(kind: moss_core::PropertyKind) -> u8 {
    match kind {
        moss_core::PropertyKind::MultiSelect => 0,
        moss_core::PropertyKind::Select => 1,
        moss_core::PropertyKind::Status => 2,
        moss_core::PropertyKind::Checkbox => 3,
        moss_core::PropertyKind::Date => 4,
        moss_core::PropertyKind::Number => 5,
        moss_core::PropertyKind::Title | moss_core::PropertyKind::Text => 6,
        _ => 7,
    }
}

pub fn best_default_filter_property(
    widgets: &BTreeMap<String, Result<WidgetData, String>>,
    widget_id: Option<&str>,
) -> Option<(String, moss_core::PropertyKind)> {
    let mut counts: BTreeMap<(String, u8), (moss_core::PropertyKind, usize)> = BTreeMap::new();
    for (id, data) in widgets
        .iter()
        .filter_map(|(id, v)| v.as_ref().ok().map(|d| (id, d)))
    {
        if widget_id.is_some_and(|selected| selected != id) {
            continue;
        }
        let mut seen_in_widget = std::collections::HashSet::new();
        for prop in &data.database.properties {
            let prio = filter_property_priority(prop.kind);
            if prio >= 7 || !seen_in_widget.insert((prop.name.clone(), prio)) {
                continue;
            }
            counts
                .entry((prop.name.clone(), prio))
                .and_modify(|e| e.1 += 1)
                .or_insert((prop.kind, 1));
        }
    }
    counts
        .into_iter()
        .min_by(|((na, pa), (_, ca)), ((nb, pb), (_, cb))| {
            let cat_a = usize::from(*pa > 2);
            let cat_b = usize::from(*pb > 2);
            cat_a
                .cmp(&cat_b)
                .then_with(|| cb.cmp(ca))
                .then_with(|| pa.cmp(pb))
                .then_with(|| na.cmp(nb))
        })
        .map(|((name, _), (kind, _))| (name, kind))
}

pub fn height_preset_label(height: u16) -> &'static str {
    HEIGHT_PRESETS
        .iter()
        .min_by_key(|(_, h)| h.abs_diff(height))
        .map(|(label, _)| *label)
        .unwrap_or("lg")
}

fn snap_height_preset(height: u16) -> u16 {
    HEIGHT_PRESETS
        .iter()
        .min_by_key(|(_, h)| h.abs_diff(height))
        .map(|(_, h)| *h)
        .unwrap_or(320)
}

/// Compute both the logical `before` widget ID for `dashboard_reorder_widget` and the visual
/// drop bar anchor `(anchor_widget_id, trailing_edge)` from live drawn widget rects.
fn compute_widget_drop(
    rects: &BTreeMap<String, [f32; 4]>,
    ordered_ids: &[String],
    source_id: &str,
    point: [f32; 2],
) -> (Option<String>, Option<(String, bool)>) {
    let entries: Vec<(&String, [f32; 4])> = ordered_ids
        .iter()
        .filter_map(|id| rects.get(id).copied().map(|r| (id, r)))
        .collect();
    if entries.is_empty() {
        return (None, None);
    }

    // 1. Direct hit test against any widget rect (including a small vertical/horizontal gutter tolerance)
    let mut best_idx: Option<usize> = None;
    let mut best_dist = f32::INFINITY;
    for (idx, (_, r)) in entries.iter().enumerate() {
        let dx = if point[0] < r[0] {
            r[0] - point[0]
        } else if point[0] > r[0] + r[2] {
            point[0] - (r[0] + r[2])
        } else {
            0.
        };
        let dy = if point[1] < r[1] {
            r[1] - point[1]
        } else if point[1] > r[1] + r[3] {
            point[1] - (r[1] + r[3])
        } else {
            0.
        };
        // Prioritize row alignment strongly so dragging horizontally stays on the hovered row
        let dist = dy * 3.0 + dx;
        if dist < best_dist {
            best_dist = dist;
            best_idx = Some(idx);
        }
    }
    let Some(idx) = best_idx else {
        return (None, None);
    };
    let (hit_id, hit_rect) = entries[idx];
    if hit_id == source_id {
        return (None, None);
    }
    let after = point[0] >= hit_rect[0] + hit_rect[2] * 0.5;
    if !after {
        // Drop before hit_id — suppress no-op if source is already immediately before hit_id
        let source_pos = ordered_ids.iter().position(|id| id == source_id);
        let hit_pos = ordered_ids.iter().position(|id| id == hit_id);
        if let (Some(sp), Some(hp)) = (source_pos, hit_pos) {
            if sp + 1 == hp {
                return (None, None);
            }
        }
        (Some(hit_id.clone()), Some((hit_id.clone(), false)))
    } else {
        // Drop after hit_id -> insert before the next widget in ordered_ids (excluding source)
        let source_pos = ordered_ids.iter().position(|id| id == source_id);
        let hit_pos = ordered_ids.iter().position(|id| id == hit_id);
        if let (Some(sp), Some(hp)) = (source_pos, hit_pos) {
            if hp + 1 == sp {
                return (None, None);
            }
        }
        let next = ordered_ids
            .iter()
            .skip(hit_pos.map_or(ordered_ids.len(), |p| p + 1))
            .find(|id| id.as_str() != source_id)
            .cloned();
        (next, Some((hit_id.clone(), true)))
    }
}
fn load(
    store: &Store,
    workspace: &str,
    search: &str,
    config: &DashboardConfig,
    viewports: &BTreeMap<String, crate::map_view::MapViewport>,
    bases: &BTreeMap<String, crate::map_view::MapViewport>,
    cancelled: &dyn Fn() -> bool,
) -> (
    Result<Vec<Database>, String>,
    BTreeMap<String, Result<WidgetData, String>>,
) {
    if cancelled() {
        return (Err("Dashboard request cancelled".into()), BTreeMap::new());
    }
    let candidates = store
        .search_relation_databases(workspace, search, 200)
        .map_err(|e| e.to_string());
    let widgets = config
        .widgets
        .iter()
        .map(|widget| {
            let value = (|| -> Result<WidgetData, String> {
                if cancelled() {
                    return Err("Dashboard request cancelled".into());
                }
                let db = store
                    .get_database(&widget.database_id)
                    .map_err(|e| e.to_string())?
                    .ok_or("Database missing")?;
                let page = store
                    .get_page(&db.page_id)
                    .map_err(|e| e.to_string())?
                    .ok_or("Database page missing")?;
                if page.workspace_id != workspace
                    || page.deleted_at.is_some()
                    || page.kind != moss_core::PageKind::Database
                {
                    return Err("Database is unavailable".into());
                }
                let view = db
                    .views
                    .iter()
                    .find(|v| v.id == widget.view_id && v.kind != ViewKind::Dashboard)
                    .cloned()
                    .ok_or("View missing")?;
                let mut query = view.query.clone();
                if let Some(extra) = widget.query.as_ref().and_then(|q| q.filter.clone()) {
                    query.filter = Some(match query.filter.take() {
                        Some(saved) => FilterExpr::All(vec![saved, extra]),
                        None => extra,
                    });
                }
                if let Some(override_query) = &widget.query {
                    if !override_query.sorts.is_empty() {
                        query.sorts = override_query.sorts.clone();
                    }
                }
                if let Some(extra) = config.filter_for(&db) {
                    query.filter = Some(match query.filter.take() {
                        Some(saved) => FilterExpr::All(vec![saved, extra]),
                        None => extra,
                    });
                }
                let chart = if view.kind == ViewKind::Chart || widget.layout.get("chart").is_some()
                {
                    let chart_config =
                        crate::chart_view::config(if widget.layout.get("chart").is_some() {
                            &widget.layout
                        } else {
                            &view.config
                        })?;
                    let mut extras = Vec::new();
                    if let Some(filter) = config.filter_for(&db) {
                        extras.push(filter);
                    }
                    if let Some(filter) = widget.query.as_ref().and_then(|q| q.filter.clone()) {
                        extras.push(filter);
                    }
                    let extra = (!extras.is_empty()).then_some(FilterExpr::All(extras));
                    Some(
                        store
                            .chart_projection(&db.id, &view.id, &chart_config, extra.as_ref(), "")
                            .map_err(|e| e.to_string())?,
                    )
                } else {
                    None
                };
                let map_base = (view.kind == ViewKind::Map && chart.is_none()).then(|| {
                    crate::map_view::MapViewport::from_config(&view.config)
                        .with_config(&widget.layout)
                });
                let map = if view.kind == ViewKind::Map && chart.is_none() {
                    let place = widget
                        .layout
                        .get("map_place_property")
                        .or_else(|| view.config.get("map_place_property"))
                        .and_then(|v| v.as_str())
                        .or_else(|| {
                            db.properties
                                .iter()
                                .find(|p| p.kind == moss_core::PropertyKind::Place)
                                .map(|p| p.id.as_str())
                        })
                        .ok_or("Choose a Place property in the Map view")?;
                    let base = map_base.expect("Map source has a viewport");
                    let viewport = if bases.get(&widget.id) == Some(&base) {
                        viewports.get(&widget.id).copied().unwrap_or(base)
                    } else {
                        base
                    };
                    let viewport = crate::map_view::MapViewport {
                        width: (170. * f64::from(widget.width) - 20.).max(100.),
                        height: (f64::from(widget.height) - 80.).max(40.),
                        ..viewport
                    };
                    Some(
                        store
                            .map_points(&db.id, &query, "", place, viewport.bounds(), 500)
                            .map_err(|e| e.to_string())?,
                    )
                } else {
                    None
                };
                query.offset = 0;
                query.limit = 101;
                let mut records = if chart.is_some() || map.is_some() {
                    Vec::new()
                } else {
                    store
                        .query_records(&db.id, &query)
                        .map_err(|e| e.to_string())?
                };
                let has_more = records.len() > 100;
                records.truncate(100);
                Ok(WidgetData {
                    database: db,
                    view,
                    records,
                    has_more,
                    chart,
                    map,
                    map_base,
                })
            })();
            (widget.id.clone(), value)
        })
        .collect();
    (candidates, widgets)
}
pub fn poll(s: &mut State, _time: f64, tx: &mut Tx) -> bool {
    let Some((db, view, config)) = s.dashboard_target() else {
        let state = &mut s.database_views.dashboard;
        state.context.clear();
        state.data_signature.clear();
        state.key.clear();
        state.requested.clear();
        state.cancel_worker();
        state.map_tiles.clear();
        state.map_surfaces.clear();
        state.tile_keys.clear();
        return false;
    };
    let change_count = s.store.local_change_count();
    let state = &mut s.database_views.dashboard;
    let context = format!("{db}:{view}");
    let mut changed = false;
    if state.context != context {
        state.cancel_worker();
        state.key.clear();
        state.requested.clear();
        state.context = context;
        state.data_signature.clear();
        state.editing = false;
        state.adding = false;
        state.filtering = false;
        state.widget_menu = None;
        state.widget_drag = None;
        state.height_drag = None;
        state.widget_rects.clear();
        state.chart_settings = None;
        state.chart_settings_source = None;
        state.filter_widget = None;
        state.filter_property = None;
        state.chart_drilldown = None;
        state.source_search.clear();
        state.source_input.replace_text("");
        state.filter_input.replace_text("");
        state.error = None;
        state.widgets.clear();
        state.candidates.clear();
        state.map_tiles.clear();
        state.map_surfaces.clear();
        state.tile_keys.clear();
        state.map_viewports.clear();
        state.map_drag = None;
        state.map_bases.clear();
        changed = true;
    }
    let key = format!(
        "{}:{}:{}:{}:{:?}:{}",
        db,
        view,
        change_count,
        serde_json::to_string(&config).unwrap_or_default(),
        state.map_viewports,
        state.source_search
    );
    let data_signature = format!(
        "{}:{}:{}:{}:{}",
        db,
        view,
        change_count,
        serde_json::to_string(&config).unwrap_or_default(),
        state.source_search
    );
    if state.receiver.is_some() && state.requested != key {
        state.cancel_worker();
    }
    if let Some(receiver) = &state.receiver {
        match receiver.try_recv() {
            Ok(response) => {
                if !state.cancelled && response.key == key {
                    state.key = response.key;
                    state.data_signature = data_signature.clone();
                    match response.candidates {
                        Ok(candidates) => {
                            state.candidates = candidates;
                            state.error = None;
                        }
                        Err(error) => {
                            state.candidates.clear();
                            state.error = Some(format!("Database search failed: {error}"));
                        }
                    }
                    for (id, result) in &response.widgets {
                        if let Ok(data) = result {
                            if let Some(base) = data.map_base {
                                if state.map_bases.get(id) != Some(&base) {
                                    state.map_viewports.remove(id);
                                }
                                state.map_bases.insert(id.clone(), base);
                            }
                        }
                    }
                    state.widgets = response.widgets;
                    changed = true;
                }
                state.receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                state.error = Some("Dashboard loading failed.".into());
                state.receiver = None;
                changed = true;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if state.receiver.is_none() {
            if let Some(worker) = state.worker.take() {
                let _ = worker.join();
            }
            if let Ok(mut handle) = state.interrupt.lock() {
                *handle = None;
            }
        }
    }
    if state.map_drag.is_none()
        && state.receiver.is_none()
        && state.key != key
        && state.requested != key
    {
        let path = s.path.join("workspace.sqlite3");
        let workspace = s.workspace.id.clone();
        let requested = key.clone();
        let viewports = state.map_viewports.clone();
        let bases = state.map_bases.clone();
        let request_config = config.clone();
        let search = state.source_search.clone();
        let (sender, receiver) = mpsc::channel();
        let interrupt = state.interrupt.clone();
        let generation = state.generation.clone();
        let epoch = generation.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        state.cancelled = false;
        state.worker = Some(std::thread::spawn(move || {
            let (candidates, widgets) = match Store::open_read_only(path) {
                Ok(store) => {
                    if let Ok(mut handle) = interrupt.lock() {
                        *handle = Some(store.interrupt_handle());
                    }
                    load(
                        &store,
                        &workspace,
                        &search,
                        &request_config,
                        &viewports,
                        &bases,
                        &|| generation.load(Ordering::Relaxed) != epoch,
                    )
                }
                Err(e) => (
                    Err(e.to_string()),
                    BTreeMap::from([("".into(), Err(e.to_string()))]),
                ),
            };
            let _ = sender.send(Response {
                key: requested,
                candidates,
                widgets,
            });
        }));
        state.requested = key;
        if state.data_signature != data_signature {
            state.widgets.clear();
            state.candidates.clear();
        }
        state.receiver = Some(receiver);
        changed = true;
    }
    let map_ids: std::collections::BTreeSet<_> = config
        .widgets
        .iter()
        .filter(|widget| {
            state
                .widgets
                .get(&widget.id)
                .and_then(|v| v.as_ref().ok())
                .is_some_and(|v| v.map.is_some())
        })
        .map(|w| w.id.clone())
        .collect();
    let retained_ids: std::collections::BTreeSet<_> =
        config.widgets.iter().map(|w| w.id.clone()).collect();
    let dark_hint = s.prefs.dark.unwrap_or(false);
    state.map_tiles.retain(|id, _| retained_ids.contains(id));
    state.map_surfaces.retain(|id, _| retained_ids.contains(id));
    state.tile_keys.retain(|id, _| retained_ids.contains(id));
    state.map_bases.retain(|id, _| retained_ids.contains(id));
    state
        .map_viewports
        .retain(|id, _| retained_ids.contains(id));
    for widget in config.widgets.iter().filter(|w| map_ids.contains(&w.id)) {
        let Some(waker) = state.waker.clone() else {
            continue;
        };
        let viewport = crate::map_view::MapViewport {
            width: (170. * f64::from(widget.width) - 20.).max(100.),
            height: (f64::from(widget.height) - 80.).max(40.),
            ..state
                .map_drag
                .as_ref()
                .filter(|drag| drag.widget_id == widget.id)
                .map(|drag| drag.preview)
                .or_else(|| state.map_viewports.get(&widget.id).copied())
                .or_else(|| state.map_bases.get(&widget.id).copied())
                .unwrap_or_default()
        };
        let tile_key = format!("{:?}", viewport);
        if crate::map_view::surface::use_maplibre() && !state.map_tiles.contains_key(&widget.id) {
            if !state.map_surfaces.contains_key(&widget.id) {
                if let Some(surface) = crate::map_view::MapSurface::start(
                    viewport,
                    s.path.clone(),
                    dark_hint,
                    2.0,
                    waker,
                ) {
                    state.map_surfaces.insert(widget.id.clone(), surface);
                    state.tile_keys.insert(widget.id.clone(), tile_key.clone());
                    changed = true;
                }
            }
            if let Some(surface) = state.map_surfaces.get(&widget.id) {
                if state.tile_keys.get(&widget.id) != Some(&tile_key) {
                    surface.set_viewport(viewport);
                    state.tile_keys.insert(widget.id.clone(), tile_key);
                    changed = true;
                }
            }
        } else {
            let loader = state
                .map_tiles
                .entry(widget.id.clone())
                .or_insert_with(|| crate::map_view::MapTileLoader::new(waker));
            if state.tile_keys.get(&widget.id) != Some(&tile_key) {
                loader.request(viewport, s.path.clone());
                state.tile_keys.insert(widget.id.clone(), tile_key);
                changed = true;
            }
            changed |= loader.poll();
        }
    }
    if state.receiver.is_some() {
        tx.wake_after(Duration::from_millis(30));
    }
    changed
}

#[cfg(test)]
#[path = "dashboard_view_tests.rs"]
mod tests;
