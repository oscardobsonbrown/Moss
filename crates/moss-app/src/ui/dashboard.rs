use super::theme::{Theme, button};
use crate::{
    dashboard_view::WidgetData,
    state::{State, Tab},
};
use moss_core::{
    Database, ViewKind,
    chart::{Aggregate, ChartType, DateBucket},
    dashboard::{DashboardConfig, DashboardWidget},
};
use rune::*;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

struct CachedDashboardConfig {
    db_id: String,
    view_id: String,
    raw_dashboard: serde_json::Value,
    parsed: Rc<DashboardConfig>,
    filter_count: usize,
}

thread_local! {
    static DASHBOARD_CONFIG_CACHE: RefCell<Option<CachedDashboardConfig>> =
        const { RefCell::new(None) };
}

fn cached_dashboard_entry(
    db_id: &str,
    view_id: &str,
    config: &serde_json::Value,
) -> Result<(Rc<DashboardConfig>, usize), String> {
    let raw = config.get("dashboard").unwrap_or(&serde_json::Value::Null);
    DASHBOARD_CONFIG_CACHE.with(|cell| {
        if let Some(entry) = cell.borrow().as_ref()
            && entry.db_id == db_id
            && entry.view_id == view_id
            && entry.raw_dashboard == *raw
        {
            return Ok((Rc::clone(&entry.parsed), entry.filter_count));
        }
        let parsed = DashboardConfig::read(config)?;
        let filter_count = parsed.global_filter_count();
        let rc = Rc::new(parsed);
        *cell.borrow_mut() = Some(CachedDashboardConfig {
            db_id: db_id.to_owned(),
            view_id: view_id.to_owned(),
            raw_dashboard: raw.clone(),
            parsed: Rc::clone(&rc),
            filter_count,
        });
        Ok((rc, filter_count))
    })
}

fn hash_json(v: &serde_json::Value, h: &mut impl Hasher) {
    match v {
        serde_json::Value::Null => 0u8.hash(h),
        serde_json::Value::Bool(b) => {
            1u8.hash(h);
            b.hash(h);
        }
        serde_json::Value::Number(n) => {
            2u8.hash(h);
            if let Some(i) = n.as_i64() {
                0u8.hash(h);
                i.hash(h);
            } else if let Some(u) = n.as_u64() {
                1u8.hash(h);
                u.hash(h);
            } else if let Some(f) = n.as_f64() {
                2u8.hash(h);
                f.to_bits().hash(h);
            }
        }
        serde_json::Value::String(s) => {
            3u8.hash(h);
            s.hash(h);
        }
        serde_json::Value::Array(arr) => {
            4u8.hash(h);
            arr.len().hash(h);
            for item in arr {
                hash_json(item, h);
            }
        }
        serde_json::Value::Object(map) => {
            5u8.hash(h);
            map.len().hash(h);
            for (k, val) in map {
                k.hash(h);
                hash_json(val, h);
            }
        }
    }
}

fn hash_filter_expr(expr: &moss_core::FilterExpr, h: &mut impl Hasher) {
    match expr {
        moss_core::FilterExpr::Rule(r) => {
            0u8.hash(h);
            r.property_id.hash(h);
            std::mem::discriminant(&r.op).hash(h);
            hash_json(&r.value, h);
        }
        moss_core::FilterExpr::All(items) => {
            1u8.hash(h);
            items.len().hash(h);
            for item in items {
                hash_filter_expr(item, h);
            }
        }
        moss_core::FilterExpr::Any(items) => {
            2u8.hash(h);
            items.len().hash(h);
            for item in items {
                hash_filter_expr(item, h);
            }
        }
    }
}

fn hash_widget_data(
    data: Option<&Result<WidgetData, String>>,
    week_start: u8,
    h: &mut impl Hasher,
) {
    match data {
        None => 0u8.hash(h),
        Some(Err(err)) => {
            1u8.hash(h);
            err.hash(h);
        }
        Some(Ok(d)) => {
            2u8.hash(h);
            d.database.id.hash(h);
            d.database.page_id.hash(h);
            d.database.name.hash(h);
            d.database.properties.len().hash(h);
            for p in &d.database.properties {
                p.id.hash(h);
                p.name.hash(h);
                std::mem::discriminant(&p.kind).hash(h);
            }
            d.view.id.hash(h);
            d.view.name.hash(h);
            std::mem::discriminant(&d.view.kind).hash(h);
            d.has_more.hash(h);
            if let Some(chart) = &d.chart {
                1u8.hash(h);
                std::mem::discriminant(&chart.config.kind).hash(h);
                std::mem::discriminant(&chart.config.aggregation).hash(h);
                std::mem::discriminant(&chart.config.date_bucket).hash(h);
                chart.config.category_property_id.hash(h);
                chart.config.value_property_id.hash(h);
                chart.config.series_property_id.hash(h);
                chart.config.cumulative.hash(h);
                chart.total.hash(h);
                if let Some(fmt) = &chart.value_format {
                    true.hash(h);
                    std::mem::discriminant(&fmt.format).hash(h);
                    fmt.currency_symbol.hash(h);
                    fmt.decimals.hash(h);
                } else {
                    false.hash(h);
                }
                chart.points.len().hash(h);
                for p in &chart.points {
                    p.category.hash(h);
                    p.series.hash(h);
                    p.value.map(f64::to_bits).hash(h);
                    p.count.hash(h);
                }
            } else {
                0u8.hash(h);
                week_start.hash(h);
                for p in &d.database.properties {
                    hash_json(&p.config, h);
                }
                hash_json(&d.view.config, h);
                d.view.query.group_by.hash(h);
                if let Some(v) = d.database.views.iter().find(|v| v.id == d.view.id) {
                    hash_json(&v.config, h);
                }
                d.records.len().hash(h);
                for r in &d.records {
                    r.id.hash(h);
                    r.title.hash(h);
                    r.updated_at.hash(h);
                    r.values.len().hash(h);
                    for (k, val) in &r.values {
                        k.hash(h);
                        hash_json(val, h);
                    }
                }
            }
        }
    }
}

fn widget_card_version(
    s: &State,
    widget: &DashboardWidget,
    widgets: &[DashboardWidget],
    t: Theme,
    container_width: f32,
) -> u64 {
    let cols = if container_width < 620. { 2u8 } else { 4u8 };
    let gap = 12.;
    let span = widget.width.clamp(1, cols);
    let col_w = ((container_width - gap * f32::from(cols - 1)) / f32::from(cols)).max(150.);
    let card_w = (col_w * f32::from(span) + gap * f32::from(span.saturating_sub(1))).floor();
    let id = &widget.id;
    let dstate = &s.database_views.dashboard;
    let display_height = dstate
        .height_drag
        .as_ref()
        .filter(|h| h.widget_id == *id)
        .map(|h| h.preview)
        .unwrap_or(widget.height);
    let resizing = dstate
        .height_drag
        .as_ref()
        .is_some_and(|h| h.widget_id == *id);
    let editing = dstate.editing;
    let menu_open = dstate.widget_menu.as_deref() == Some(id.as_str());
    let settings_open = dstate.chart_settings.as_deref() == Some(id.as_str());
    let lifted = dstate
        .widget_drag
        .as_ref()
        .is_some_and(|drag| drag.widget_id == *id && drag.moved);
    let drop_indicator = dstate
        .widget_drag
        .as_ref()
        .filter(|drag| drag.moved)
        .and_then(|drag| drag.indicator.as_ref())
        .filter(|(anchor, _)| anchor == id)
        .map(|(_, trailing)| *trailing);

    let mut h = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut h);
    card_w.to_bits().hash(&mut h);
    display_height.hash(&mut h);
    widget.height.hash(&mut h);
    resizing.hash(&mut h);
    editing.hash(&mut h);
    menu_open.hash(&mut h);
    settings_open.hash(&mut h);
    lifted.hash(&mut h);
    drop_indicator.hash(&mut h);
    if editing {
        widgets.len().hash(&mut h);
        for w in widgets {
            w.id.hash(&mut h);
        }
    }
    t.dark.hash(&mut h);
    t.family.hash(&mut h);
    t.text_scale.to_bits().hash(&mut h);
    t.scale.to_bits().hash(&mut h);
    t.bg.r.to_bits().hash(&mut h);
    widget
        .layout
        .get("title")
        .and_then(serde_json::Value::as_str)
        .hash(&mut h);
    if let Some(filter) = widget.query.as_ref().and_then(|q| q.filter.as_ref()) {
        true.hash(&mut h);
        hash_filter_expr(filter, &mut h);
    } else {
        false.hash(&mut h);
    }
    hash_widget_data(dstate.widgets.get(id), s.prefs.week_start(), &mut h);
    h.finish()
}

#[cfg(test)]
pub fn view(s: &State, tab: &Tab, db: &Database, t: Theme) -> El {
    view_with_width(s, tab, db, t, 1080.)
}

pub fn view_with_width(s: &State, tab: &Tab, db: &Database, t: Theme, container_width: f32) -> El {
    let Some(view) = db.views.get(tab.view) else {
        return col();
    };
    let state = &s.database_views.dashboard;
    let change_count = s.store.local_change_count();
    let owned_config;
    let config: &DashboardConfig = match &state.cached_config {
        Some((cdb, cview, cc, cfg))
            if cdb == &db.id && cview == &view.id && *cc == change_count =>
        {
            cfg
        }
        _ => match cached_dashboard_entry(&db.id, &view.id, &view.config) {
            Ok((rc, _)) => {
                owned_config = rc;
                &owned_config
            }
            Err(_) => {
                return col().child(t.label("Dashboard settings could not be read.", t.error));
            }
        },
    };
    let fast_readonly = !state.editing
        && !state.adding
        && !state.filtering
        && state.error.is_none()
        && config.global_filters.is_empty()
        && state.widget_drag.is_none()
        && state.height_drag.is_none()
        && state.widget_menu.is_none()
        && state.chart_settings.is_none()
        && state.data_generation > 0
        && !config.widgets.is_empty()
        && !config.widgets.iter().any(|w| {
            state
                .widgets
                .get(&w.id)
                .and_then(|r| r.as_ref().ok())
                .is_some_and(|d| d.map.is_some())
        });
    if fast_readonly {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        db.id.hash(&mut h);
        view.id.hash(&mut h);
        change_count.hash(&mut h);
        state.data_generation.hash(&mut h);
        state.widgets.len().hash(&mut h);
        config.widgets.len().hash(&mut h);
        container_width.to_bits().hash(&mut h);
        t.dark.hash(&mut h);
        t.family.hash(&mut h);
        t.text_scale.to_bits().hash(&mut h);
        t.scale.to_bits().hash(&mut h);
        t.bg.r.to_bits().hash(&mut h);
        s.prefs.week_start().hash(&mut h);
        for w in &config.widgets {
            w.width.hash(&mut h);
            w.height.hash(&mut h);
        }
        let fast_ver = h.finish();
        return rune::memo("dashboard", fast_ver, || {
            let mut grid = row()
                .key("dashboard-widgets")
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .items_start()
                .gap(12.);
            for widget in &config.widgets {
                grid = grid.child(widget_card(
                    s,
                    widget,
                    &config.widgets,
                    t,
                    container_width,
                    false,
                    true,
                ));
            }
            col().w_full().pb(32.).gap(12.).child(grid)
        });
    }
    let mut body = col().key("dashboard").w_full().pb(32.).gap(12.);
    if state.editing {
        let edit_bar = row()
            .key("dashboard-edit-bar")
            .w_full()
            .min_h(36.)
            .px(12.)
            .py(4.)
            .gap(8.)
            .center_y()
            .radius(8.)
            .fill(t.sidebar)
            .border(1., t.line)
            .instant_changes()
            .child(rune::icon(&super::phosphor::DOTS_SIX_VERTICAL, 14.).color(t.muted))
            .child(
                t.sized_label(
                    "Editing layout · Drag any card to reorder, or click … for options",
                    13.,
                    t.muted,
                )
                .grow(1.)
                .min_w(0.)
                .truncate(),
            )
            .child(
                row()
                    .key("dashboard-add")
                    .h(26.)
                    .px(9.)
                    .gap(5.)
                    .center_y()
                    .radius(5.)
                    .border(1., t.line)
                    .fill(if state.adding {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(t.hover)
                    .press(t.selected)
                    .role("button")
                    .label("Add widget")
                    .focusable(true)
                    .instant_changes()
                    .child(rune::icon(&super::phosphor::PLUS, 13.).color(t.text))
                    .child(t.sized_label("Add widget", 12.5, t.text))
                    .on_press(|s: &mut State| {
                        let d = &mut s.database_views.dashboard;
                        d.adding = !d.adding;
                        d.widget_menu = None;
                    }),
            )
            .child(
                row()
                    .key("dashboard-global-filter")
                    .h(26.)
                    .px(9.)
                    .gap(5.)
                    .center_y()
                    .radius(5.)
                    .border(1., t.line)
                    .fill(if state.filtering && state.filter_widget.is_none() {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(t.hover)
                    .press(t.selected)
                    .role("button")
                    .label("Filter widgets")
                    .focusable(true)
                    .child(rune::icon(&super::phosphor::FUNNEL_SIMPLE, 13.).color(t.text))
                    .child(t.sized_label("Filter", 12.5, t.text))
                    .on_press(|s: &mut State| {
                        s.open_filter_builder(Some("db-filter-builder".into()));
                    }),
            )
            .child(
                row()
                    .key("dashboard-edit")
                    .h(26.)
                    .px(11.)
                    .center_y()
                    .radius(5.)
                    .fill(t.blue)
                    .hover(t.blue.alpha(0.88))
                    .role("button")
                    .label("Done")
                    .focusable(true)
                    .child(
                        rune::text("Done")
                            .font(TextStyle::new(12.5 * t.text_scale, 500.).family(t.family))
                            .color(Color::WHITE),
                    )
                    .on_press(|s: &mut State| {
                        let d = &mut s.database_views.dashboard;
                        d.editing = false;
                        d.adding = false;
                        d.widget_menu = None;
                        d.chart_settings = None;
                        d.chart_settings_source = None;
                    }),
            );
        body = body.child(edit_bar);
    }
    if let Some(error) = &state.error {
        body = body.child(row().gap(6.).child(t.label(error, t.error)).child(
            button("dashboard-retry", "Retry", t).on_press(|s: &mut State| s.dashboard_retry()),
        ));
    }
    if !config.global_filters.is_empty() {
        let mut pills = row().w_full().flex_wrap().center_y().gap(6.);
        for (index, filter) in config.global_filters.iter().enumerate() {
            let val_text = format_filter_val(&filter.value);
            let prop_name = filter.property_name.clone();
            let prop_kind = filter.property_kind;
            pills = pills.child(
                row()
                    .h(26.)
                    .pl(8.)
                    .pr(4.)
                    .gap(5.)
                    .center_y()
                    .radius(999.)
                    .fill(t.blue.alpha(if t.dark { 0.16 } else { 0.10 }))
                    .border(1., t.blue.alpha(0.45))
                    .child(
                        row()
                            .gap(4.)
                            .center_y()
                            .role("button")
                            .label(format!("Edit filter {}: {val_text}", filter.property_name))
                            .focusable(true)
                            .child(rune::icon(&super::phosphor::FUNNEL_SIMPLE, 11.).color(t.blue))
                            .child(t.sized_label(
                                format!("{}:", filter.property_name),
                                12.,
                                t.muted,
                            ))
                            .child(
                                rune::text(val_text)
                                    .font(TextStyle::new(12. * t.text_scale, 500.).family(t.family))
                                    .color(t.text),
                            )
                            .on_press(move |s: &mut State| {
                                let d = &mut s.database_views.dashboard;
                                d.filtering = true;
                                d.adding = false;
                                d.filter_widget = None;
                                d.filter_property = Some((prop_name.clone(), prop_kind));
                            }),
                    )
                    .child(
                        row()
                            .key(format!("dashboard-filter-remove-{index}"))
                            .size(18., 18.)
                            .center()
                            .radius(9.)
                            .hover(t.hover)
                            .role("button")
                            .label("Remove filter")
                            .focusable(true)
                            .child(rune::icon(&super::phosphor::X, 11.).color(t.muted))
                            .on_press(move |s: &mut State| s.dashboard_remove_filter(index)),
                    ),
            );
        }
        if !state.editing {
            pills = pills.child(
                row()
                    .key("dashboard-global-filter")
                    .h(26.)
                    .px(9.)
                    .gap(4.)
                    .center_y()
                    .radius(999.)
                    .border(1., t.line)
                    .hover(t.hover)
                    .role("button")
                    .label("Filter widgets")
                    .focusable(true)
                    .child(rune::icon(&super::phosphor::PLUS, 11.).color(t.muted))
                    .child(t.sized_label("Filter", 12., t.muted))
                    .on_press(|s: &mut State| {
                        s.open_filter_builder(Some("db-filter-builder".into()));
                    }),
            );
        }
        pills = pills.child(
            row()
                .key("dashboard-filter-clear-all")
                .h(26.)
                .px(8.)
                .center_y()
                .radius(999.)
                .hover(t.hover)
                .role("button")
                .label("Clear all filters")
                .focusable(true)
                .child(t.sized_label("Clear all", 12., t.muted))
                .on_press(|s: &mut State| {
                    s.database_views.dashboard.filter_widget = None;
                    s.dashboard_clear_filters();
                }),
        );
        body = body.child(pills);
    }
    if state.filtering {
        body = body.child(filter_panel(s, &config, t));
    }
    if state.adding {
        let mut sources = col()
            .key("dashboard-sources")
            .w_full()
            .max_h(280.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .gap(2.)
            .padding(8.)
            .border(1., t.line)
            .radius(6.);
        sources = sources.child(
            super::inputs::field(
                &state.source_input,
                "dashboard-source-search",
                "Search databases",
                t,
            )
            .on_edit(|s: &mut State| &mut s.database_views.dashboard.source_input)
            .on_submit(|s: &mut State, tx| {
                s.database_views.dashboard.source_search =
                    s.database_views.dashboard.source_input.text.clone();
                tx.instant();
            }),
        );
        sources = sources.child(
            button("dashboard-source-search-submit", "Search", t).on_press(|s: &mut State| {
                s.database_views.dashboard.source_search =
                    s.database_views.dashboard.source_input.text.clone();
            }),
        );
        for source in &state.candidates {
            sources = sources.child(t.label(&source.name, t.muted));
            for saved in source
                .views
                .iter()
                .filter(|v| v.kind != ViewKind::Dashboard)
            {
                let db_id = source.id.clone();
                let view_id = saved.id.clone();
                let chart_db = db_id.clone();
                let chart_view = view_id.clone();
                sources = sources.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(6.)
                        .child(
                            button(
                                format!("dashboard-source-{view_id}"),
                                format!("{} · {}", saved.name, saved.kind.label()),
                                t,
                            )
                            .on_press(move |s: &mut State| {
                                s.dashboard_add_widget(db_id.clone(), view_id.clone())
                            }),
                        )
                        .child(
                            button(format!("dashboard-figure-{chart_view}"), "Add figure", t)
                                .on_press(move |s: &mut State| {
                                    s.dashboard_add_figure(chart_db.clone(), chart_view.clone())
                                }),
                        ),
                );
            }
        }
        body = body.child(sources);
    }
    if state.editing {
        if let Some(panel) = chart_settings_panel(s, &config, t) {
            body = body.child(panel);
        }
    }
    if config.widgets.is_empty() && !state.adding {
        body = body.child(
            col()
                .w_full()
                .padding(24.)
                .gap(6.)
                .border(1., t.line)
                .radius(8.)
                .child(t.label("Build your dashboard", t.text))
                .child(t.label(
                    "Add a database view or a figure to see your data here.",
                    t.muted,
                )),
        );
    }
    let has_map_widget = config.widgets.iter().any(|w| {
        state
            .widgets
            .get(&w.id)
            .and_then(|r| r.as_ref().ok())
            .is_some_and(|d| d.map.is_some())
    });
    let grid = if !has_map_widget {
        let mut grid_hasher = std::collections::hash_map::DefaultHasher::new();
        container_width.to_bits().hash(&mut grid_hasher);
        state.editing.hash(&mut grid_hasher);
        t.dark.hash(&mut grid_hasher);
        t.family.hash(&mut grid_hasher);
        t.text_scale.to_bits().hash(&mut grid_hasher);
        t.scale.to_bits().hash(&mut grid_hasher);
        t.bg.r.to_bits().hash(&mut grid_hasher);
        config.widgets.len().hash(&mut grid_hasher);
        let card_versions: Vec<u64> = config
            .widgets
            .iter()
            .map(|w| {
                let v = widget_card_version(s, w, &config.widgets, t, container_width);
                v.hash(&mut grid_hasher);
                v
            })
            .collect();
        let grid_version = grid_hasher.finish();
        rune::memo("dashboard-widgets", grid_version, || {
            let mut grid = row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .items_start()
                .gap(12.)
                .on_drawn_layout_tx(|s: &mut State, r, tx| {
                    if r[2] > 100. {
                        s.database_views.dashboard.container_width = r[2];
                    }
                    tx.live_only();
                });
            for (widget, card_ver) in config.widgets.iter().zip(card_versions) {
                grid = grid.child(rune::memo(
                    format!("dashboard-widget-slot-{}", widget.id),
                    card_ver,
                    || widget_card(s, widget, &config.widgets, t, container_width, false, false),
                ));
            }
            grid
        })
    } else {
        let mut grid = row()
            .key("dashboard-widgets")
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .items_start()
            .gap(12.)
            .on_drawn_layout_tx(|s: &mut State, r, tx| {
                if r[2] > 100. {
                    s.database_views.dashboard.container_width = r[2];
                }
                tx.live_only();
            });
        for widget in &config.widgets {
            let is_map = state
                .widgets
                .get(&widget.id)
                .and_then(|r| r.as_ref().ok())
                .is_some_and(|d| d.map.is_some());
            if is_map {
                grid = grid.child(widget_card(
                    s,
                    widget,
                    &config.widgets,
                    t,
                    container_width,
                    false,
                    true,
                ));
            } else {
                let card_ver = widget_card_version(s, widget, &config.widgets, t, container_width);
                grid = grid.child(rune::memo(
                    format!("dashboard-widget-slot-{}", widget.id),
                    card_ver,
                    || widget_card(s, widget, &config.widgets, t, container_width, false, false),
                ));
            }
        }
        grid
    };
    body.child(grid)
}

pub fn drag_preview(s: &State, t: Theme) -> Option<El> {
    let drag = s
        .database_views
        .dashboard
        .widget_drag
        .as_ref()
        .filter(|d| d.moved)?;
    let tab = s.tab()?;
    let db = tab.database.as_ref()?;
    let view = db.views.get(tab.view)?;
    if view.kind != ViewKind::Dashboard {
        return None;
    }
    let (config, _) = cached_dashboard_entry(&db.id, &view.id, &view.config).ok()?;
    let widget = config.widgets.iter().find(|w| w.id == drag.widget_id)?;
    let t = Theme {
        family: crate::fonts::family(tab.page.settings.font),
        text_scale: crate::fonts::scale(tab.page.settings),
        ..t
    };
    let width = s.database_views.dashboard.container_width.max(320.);
    Some(
        widget_card(s, widget, &config.widgets, t, width, true, false)
            .key("dashboard-drag-preview")
            .absolute(
                drag.origin[0] + drag.delta[0],
                drag.origin[1] + drag.delta[1],
            )
            .opacity(0.92)
            .inert()
            .raise(),
    )
}

fn widget_card(
    s: &State,
    widget: &DashboardWidget,
    widgets: &[DashboardWidget],
    t: Theme,
    container_width: f32,
    floating: bool,
    with_slot_key: bool,
) -> El {
    let cols = if container_width < 620. { 2u8 } else { 4u8 };
    let gap = 12.;
    let span = widget.width.clamp(1, cols);
    let col_w = ((container_width - gap * f32::from(cols - 1)) / f32::from(cols)).max(150.);
    let card_w = (col_w * f32::from(span) + gap * f32::from(span.saturating_sub(1))).floor();
    let id = widget.id.clone();
    let display_height = if !floating {
        s.database_views
            .dashboard
            .height_drag
            .as_ref()
            .filter(|h| h.widget_id == id)
            .map(|h| h.preview)
            .unwrap_or(widget.height)
    } else {
        widget.height
    };
    let resizing = !floating
        && s.database_views
            .dashboard
            .height_drag
            .as_ref()
            .is_some_and(|h| h.widget_id == id);
    let data = s.database_views.dashboard.widgets.get(&id);
    let custom_title = widget
        .layout
        .get("title")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let title = custom_title
        .or_else(|| {
            data.and_then(|v| v.as_ref().ok()).map(|d| {
                if let Some(chart) = &d.chart {
                    let measure = match chart.config.aggregation {
                        Aggregate::Count => "Count".to_owned(),
                        aggregation => {
                            let label = match aggregation {
                                Aggregate::Sum => "Sum",
                                Aggregate::Average => "Average",
                                Aggregate::Min => "Min",
                                Aggregate::Max => "Max",
                                Aggregate::Count => unreachable!(),
                            };
                            let property = d
                                .database
                                .properties
                                .iter()
                                .find(|p| Some(&p.id) == chart.config.value_property_id.as_ref())
                                .map(|p| p.name.as_str())
                                .unwrap_or("value");
                            format!("{label} {property}")
                        }
                    };
                    let category = d
                        .database
                        .properties
                        .iter()
                        .find(|p| Some(&p.id) == chart.config.category_property_id.as_ref());
                    if chart.config.kind != ChartType::Number {
                        if let Some(category) = category {
                            return format!(
                                "{} · {} by {}",
                                d.database.name, measure, category.name
                            );
                        }
                    }
                    format!("{} · {}", d.database.name, measure)
                } else {
                    format!("{} · {}", d.database.name, d.view.name)
                }
            })
        })
        .unwrap_or_else(|| "Widget".into());
    let is_kpi = matches!(
        data,
        Some(Ok(d)) if d.chart.as_ref().is_some_and(|c| c.config.kind == ChartType::Number)
    );
    let editing = s.database_views.dashboard.editing;
    let menu_open = !floating && s.database_views.dashboard.widget_menu.as_deref() == Some(&id);
    let settings_open =
        !floating && s.database_views.dashboard.chart_settings.as_deref() == Some(&id);
    let lifted = !floating
        && s.database_views
            .dashboard
            .widget_drag
            .as_ref()
            .is_some_and(|drag| drag.widget_id == id && drag.moved);
    let drop_indicator = if !floating {
        s.database_views
            .dashboard
            .widget_drag
            .as_ref()
            .filter(|drag| drag.moved)
            .and_then(|drag| drag.indicator.as_ref())
            .filter(|(anchor, _)| anchor == &id)
            .map(|(_, trailing)| *trailing)
    } else {
        None
    };

    let mut header = row().w_full().h(24.).center_y().gap(6.);
    if editing {
        header = header.child(
            rune::icon(&super::phosphor::DOTS_SIX_VERTICAL, 13.).color(if floating {
                t.blue
            } else {
                t.muted
            }),
        );
    }
    header = header.child(
        rune::text(title)
            .font(TextStyle::new(13.5 * t.text_scale, 500.).family(t.family))
            .color(if is_kpi { t.muted } else { t.text })
            .grow(1.)
            .min_w(0.)
            .truncate(),
    );
    if !floating {
        let local_rules = crate::database_properties::flatten_view_filter_rules(
            widget.query.as_ref().and_then(|q| q.filter.as_ref()),
        );
        if !local_rules.is_empty() {
            let summary = if let Some(Ok(d)) = data {
                local_rules
                    .iter()
                    .map(|r| {
                        let pname = d
                            .database
                            .properties
                            .iter()
                            .find(|p| p.id == r.property_id)
                            .map(|p| p.name.as_str())
                            .unwrap_or("Filter");
                        format!("{pname}: {}", format_filter_val(&r.value))
                    })
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                format!("{} active", local_rules.len())
            };
            let badge_label = if local_rules.len() == 1 {
                format_filter_val(&local_rules[0].value)
            } else {
                format!("{} filters", local_rules.len())
            };
            let open_id = id.clone();
            let clear_id = id.clone();
            header = header.child(
                row()
                    .key(format!("dashboard-widget-filter-badge-{id}"))
                    .h(20.)
                    .pl(6.)
                    .pr(3.)
                    .gap(3.)
                    .center_y()
                    .radius(999.)
                    .fill(t.blue.alpha(if t.dark { 0.18 } else { 0.12 }))
                    .border(1., t.blue.alpha(0.45))
                    .help(summary)
                    .child(
                        row()
                            .gap(3.)
                            .center_y()
                            .role("button")
                            .label("Edit widget filter")
                            .focusable(true)
                            .child(rune::icon(&super::phosphor::FUNNEL_SIMPLE, 10.).color(t.blue))
                            .child(
                                t.sized_label(badge_label, 11., t.blue)
                                    .max_w(72.)
                                    .truncate(),
                            )
                            .on_press(move |s: &mut State| {
                                let anchor = format!("dashboard-widget-filter-badge-{open_id}");
                                s.open_dashboard_widget_filter_builder(
                                    open_id.clone(),
                                    Some(anchor),
                                );
                            }),
                    )
                    .child(
                        row()
                            .key(format!("dashboard-widget-filter-clear-{id}"))
                            .size(14., 14.)
                            .center()
                            .radius(7.)
                            .hover(t.hover)
                            .role("button")
                            .label("Clear widget filter")
                            .focusable(true)
                            .child(rune::icon(&super::phosphor::X, 9.).color(t.blue))
                            .on_press(move |s: &mut State| {
                                s.dashboard_reset_widget_query(&clear_id);
                            }),
                    ),
            );
        }
    }
    if editing && !floating {
        let menu_id = id.clone();
        header = header.child(
            row()
                .key(format!("dashboard-widget-menu-{id}"))
                .size(24., 24.)
                .center()
                .radius(5.)
                .fill(if menu_open || settings_open {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover(t.hover)
                .press(t.selected)
                .role("button")
                .label("Widget options")
                .help("Widget options")
                .focusable(true)
                .child(
                    rune::icon(&super::phosphor::DOTS_THREE, 15.).color(if menu_open {
                        t.text
                    } else {
                        t.muted
                    }),
                )
                .on_press_tx(move |s: &mut State, tx| {
                    let d = &mut s.database_views.dashboard;
                    d.widget_menu = if d.widget_menu.as_deref() == Some(menu_id.as_str()) {
                        None
                    } else {
                        Some(menu_id.clone())
                    };
                    tx.instant();
                }),
        );
    } else if !editing && !floating {
        if let Some(Ok(data)) = data {
            let page = data.database.page_id.clone();
            header = header.child(
                row()
                    .key(format!("dashboard-open-source-{id}"))
                    .size(24., 24.)
                    .center()
                    .radius(5.)
                    .hover(t.hover)
                    .press(t.selected)
                    .group_opacity(0., 1.)
                    .role("button")
                    .label("Open source")
                    .help("Open source")
                    .focusable(true)
                    .child(rune::icon(&super::phosphor::ARROW_UP_RIGHT, 14.).color(t.muted))
                    .on_press(move |s: &mut State| s.open_page(&page, true)),
            );
        }
    }
    let card_border = if floating || resizing || (editing && (menu_open || settings_open)) {
        t.blue
    } else if drop_indicator.is_some() {
        t.blue.alpha(0.65)
    } else if editing {
        t.blue.alpha(0.32)
    } else {
        t.line
    };
    let card_fill = if floating {
        t.bg
    } else if drop_indicator.is_some() {
        t.blue.alpha(0.06)
    } else {
        t.sidebar.alpha(0.35)
    };
    let is_chart_card = data
        .and_then(|res| res.as_ref().ok())
        .is_some_and(|d| d.chart.is_some());
    let mut card = col()
        .key(if floating {
            format!("dashboard-widget-float-{id}")
        } else {
            format!("dashboard-widget-{id}")
        })
        .hover_group()
        .instant_changes()
        .w(card_w)
        .min_w(0.)
        .h(display_height as f32)
        .padding(14.)
        .gap(4.)
        .fill(card_fill)
        .border(if floating { 1.5 } else { 1. }, card_border)
        .radius(8.);
    card = if is_chart_card {
        card.clip_rounded(8.)
    } else {
        card.scroll(ScrollSpec {
            stick_bottom: false,
        })
    };
    card = card.child(header);
    if floating {
        card = card.shadow(14., 36., Color::BLACK.alpha(0.34));
    }
    card = match data {
        None => card.child(t.label("Loading…", t.muted)),
        Some(Err(error)) => card.child(t.label(error, t.error)).child(
            button(format!("dashboard-widget-retry-{id}"), "Retry", t)
                .on_press(|s: &mut State| s.dashboard_retry()),
        ),
        Some(Ok(data)) => {
            if let Some(chart) = &data.chart {
                let chart_w = (card_w - 28.).max(100.);
                let chart_h = (display_height as f32 - 56.).max(72.);
                card.child(col().w_full().grow(1.).min_h(0.).child(
                    super::chart::projection_scoped_sized(
                        chart,
                        t,
                        chart_w,
                        chart_h,
                        &format!(
                            "dashboard-chart-{}{}",
                            if floating { "float-" } else { "" },
                            id
                        ),
                    ),
                ))
            } else if let Some(map) = &data.map {
                let viewport = crate::map_view::MapViewport {
                    width: (card_w - 28.).max(100.) as f64,
                    height: (widget.height as f64 - 80.).max(40.),
                    ..s.database_views
                        .dashboard
                        .map_drag
                        .as_ref()
                        .filter(|drag| drag.widget_id == id)
                        .map(|drag| drag.preview)
                        .or_else(|| s.database_views.dashboard.map_viewports.get(&id).copied())
                        .or(data.map_base)
                        .unwrap_or_default()
                };
                let mode = data
                    .view
                    .config
                    .get("open_mode")
                    .and_then(|v| v.as_str())
                    .unwrap_or("center");
                let pan_id = id.clone();
                let zoom_in = id.clone();
                let zoom_out = id.clone();
                let reset_id = id.clone();
                let controls = super::map_controls::navigation(
                    format!("dashboard-map-navigation-{id}"),
                    super::map::zoom_button(
                        format!("dashboard-map-in-{id}"),
                        "Zoom in",
                        &super::phosphor::PLUS,
                        t,
                    )
                    .on_press(move |s: &mut State| s.dashboard_map_zoom(&zoom_in, 1)),
                    super::map::zoom_button(
                        format!("dashboard-map-out-{id}"),
                        "Zoom out",
                        &super::phosphor::MINUS,
                        t,
                    )
                    .on_press(move |s: &mut State| s.dashboard_map_zoom(&zoom_out, -1)),
                    super::map::zoom_button(
                        format!("dashboard-map-reset-{id}"),
                        "Reset to saved source view",
                        &super::phosphor::CORNERS_OUT,
                        t,
                    )
                    .on_press(move |s: &mut State| {
                        let d = &mut s.database_views.dashboard;
                        d.map_drag = None;
                        d.map_viewports.remove(&reset_id);
                    }),
                    t,
                );
                let loader = s.database_views.dashboard.map_tiles.get(&id);
                let surface = s.database_views.dashboard.map_surfaces.get(&id);
                if let Some(surface) = surface {
                    surface.sync_from_view(viewport, t.dark, t.scale);
                }
                if loader.is_none() && surface.is_none() {
                    card = card.child(t.label("Map tiles loading", t.muted));
                }
                let map_error = loader
                    .and_then(|loader| loader.error.clone())
                    .or_else(|| surface.and_then(|surface| surface.error()));
                if let Some(error) = map_error.as_deref() {
                    card = card.child(
                        t.label(format!("Map tiles unavailable: {error}"), t.muted)
                            .key(format!("dashboard-map-error-{id}"))
                            .w_full()
                            .min_w(0.)
                            .truncate()
                            .help(error),
                    );
                }
                card.child(
                    super::map::canvas(
                        &map.points,
                        loader.map(|loader| loader.tiles.as_slice()).unwrap_or(&[]),
                        surface.map(|surface| surface.native_surface()),
                        viewport,
                        t,
                        &data.database.id,
                        mode,
                        &format!("dashboard-map-{id}"),
                    )
                    .child(controls)
                    .cursor(
                        if s.database_views
                            .dashboard
                            .map_drag
                            .as_ref()
                            .is_some_and(|drag| drag.widget_id == id)
                        {
                            Cursor::Grabbing
                        } else {
                            Cursor::Grab
                        },
                    )
                    .on_drag(move |s: &mut State, drag, tx| {
                        if drag.phase == Phase::Down {
                            s.dashboard_map_drag_start(&pan_id);
                        } else if drag.cancelled() || drag.phase == Phase::Up {
                            s.dashboard_map_drag_end(&pan_id, drag.dx, drag.dy, drag.cancelled());
                        } else {
                            s.dashboard_map_drag_move(&pan_id, drag.dx, drag.dy);
                        }
                        tx.instant();
                    }),
                )
            } else {
                card.child(render_records(data, &id, s.prefs.week_start(), t))
            }
        }
    };
    if editing && !floating {
        let target = id.clone();
        let base_height = widget.height;
        card = card.child(
            row()
                .key(format!("dashboard-height-{id}"))
                .pin(Some(14.), None, Some(14.), Some(2.))
                .h(8.)
                .center()
                .cursor(Cursor::ResizeRow)
                .hover_group()
                .role("button")
                .label("Resize height")
                .help("Drag to resize height")
                .child(
                    el().w(40.)
                        .h(3.)
                        .radius(2.)
                        .fill(if resizing { t.blue } else { t.line })
                        .group_opacity(if resizing { 1. } else { 0.45 }, 1.),
                )
                .on_drag(move |s: &mut State, drag, tx| {
                    s.dashboard_height_drag(&target, base_height, drag, tx);
                }),
        );
        if resizing {
            card = card.child(
                row()
                    .key(format!("dashboard-height-badge-{id}"))
                    .pin(None, None, Some(14.), Some(12.))
                    .px(7.)
                    .h(20.)
                    .center()
                    .radius(999.)
                    .fill(t.blue)
                    .child(
                        rune::text(crate::dashboard_view::height_preset_label(display_height))
                            .font(TextStyle::new(11. * t.text_scale, 600.).family(t.family))
                            .color(Color::WHITE),
                    ),
            );
        }
        let drag_id = id.clone();
        let ordered_ids: Vec<String> = widgets.iter().map(|w| w.id.clone()).collect();
        let ctx_id = id.clone();
        card = card
            .cursor(if lifted {
                Cursor::Grabbing
            } else {
                Cursor::Grab
            })
            .on_drag(move |s: &mut State, drag, tx| {
                s.dashboard_widget_drag(&drag_id, &ordered_ids, drag, tx);
            })
            .on_secondary_press(move |s: &mut State, _, tx| {
                s.database_views.dashboard.widget_menu = Some(ctx_id.clone());
                tx.instant();
            });
    }
    if floating {
        return card;
    }
    if lifted {
        card = card.opacity(0.22);
    }
    let drawn_id = id.clone();
    let mut slot = row()
        .w(card_w)
        .min_w(0.)
        .h(display_height as f32)
        .on_drawn_layout_tx(move |s: &mut State, r, tx| {
            s.database_views
                .dashboard
                .widget_rects
                .insert(drawn_id.clone(), r);
            tx.live_only();
        })
        .child(card);
    if with_slot_key {
        slot = slot.key(format!("dashboard-widget-slot-{id}"));
    }
    if let Some(trailing) = drop_indicator {
        let bar = el()
            .key(format!("dashboard-drop-{id}"))
            .w(3.)
            .radius(2.)
            .fill(t.blue)
            .raise();
        slot = slot.child(if trailing {
            bar.pin(None, Some(0.), Some(-7.), Some(0.))
        } else {
            bar.pin(Some(-7.), Some(0.), None, Some(0.))
        });
    }
    slot
}

fn format_filter_val(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(true) => "Checked".into(),
        serde_json::Value::Bool(false) => "Unchecked".into(),
        other => other.to_string(),
    }
}

fn filter_panel(s: &State, config: &DashboardConfig, t: Theme) -> El {
    let state = &s.database_views.dashboard;
    let scoped_widget = state
        .filter_widget
        .as_deref()
        .and_then(|wid| config.widgets.iter().find(|w| w.id == wid));
    let scope_title = match scoped_widget {
        Some(w) => {
            let wname = w
                .layout
                .get("title")
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    state
                        .widgets
                        .get(&w.id)
                        .and_then(|r| r.as_ref().ok())
                        .map(|d| d.database.name.clone())
                })
                .unwrap_or_else(|| "Widget".into());
            format!("Filter · {wname}")
        }
        None => "Filter all widgets".into(),
    };

    // Collect available filterable fields with widget coverage counts and database names.
    struct FieldMeta {
        id: String,
        name: String,
        kind: moss_core::PropertyKind,
        widget_count: usize,
        db_names: Vec<String>,
    }
    let total_widgets = state
        .widgets
        .iter()
        .filter(|(id, r)| {
            r.is_ok()
                && state
                    .filter_widget
                    .as_ref()
                    .is_none_or(|selected| selected == *id)
        })
        .count();

    let mut fields_map: std::collections::BTreeMap<(String, u8), FieldMeta> =
        std::collections::BTreeMap::new();
    for (id, data) in state
        .widgets
        .iter()
        .filter_map(|(id, v)| v.as_ref().ok().map(|d| (id, d)))
    {
        if state
            .filter_widget
            .as_ref()
            .is_some_and(|selected| selected != id)
        {
            continue;
        }
        let mut seen_in_widget = std::collections::HashSet::new();
        for prop in &data.database.properties {
            let prio = crate::dashboard_view::filter_property_priority(prop.kind);
            if prio >= 7 || !seen_in_widget.insert((prop.name.clone(), prio)) {
                continue;
            }
            let entry = fields_map
                .entry((prop.name.clone(), prio))
                .or_insert_with(|| FieldMeta {
                    id: prop.id.clone(),
                    name: prop.name.clone(),
                    kind: prop.kind,
                    widget_count: 0,
                    db_names: Vec::new(),
                });
            entry.widget_count += 1;
            if !entry.db_names.contains(&data.database.name) {
                entry.db_names.push(data.database.name.clone());
            }
        }
    }
    let mut fields: Vec<FieldMeta> = fields_map.into_values().collect();
    fields.sort_by(|a, b| {
        let pa = crate::dashboard_view::filter_property_priority(a.kind);
        let pb = crate::dashboard_view::filter_property_priority(b.kind);
        let cat_a = usize::from(pa > 2);
        let cat_b = usize::from(pb > 2);
        cat_a
            .cmp(&cat_b)
            .then_with(|| b.widget_count.cmp(&a.widget_count))
            .then_with(|| pa.cmp(&pb))
            .then_with(|| a.name.cmp(&b.name))
    });

    let active_selection = state
        .filter_property
        .clone()
        .filter(|(n, k)| fields.iter().any(|f| f.name == *n && f.kind == *k))
        .or_else(|| fields.first().map(|f| (f.name.clone(), f.kind)));

    // Helper: check if a given (prop_name, prop_kind, optional value) is currently active in scope.
    let scoped_rules = scoped_widget
        .map(|w| {
            crate::dashboard_view::flatten_and_rules(
                w.query.as_ref().and_then(|q| q.filter.clone()),
            )
        })
        .unwrap_or_default();
    let scoped_db = scoped_widget
        .and_then(|w| state.widgets.get(&w.id))
        .and_then(|r| r.as_ref().ok())
        .map(|d| &d.database);

    let has_any_active = if scoped_widget.is_some() {
        !scoped_rules.is_empty()
    } else {
        !config.global_filters.is_empty()
    };

    let field_is_active = |fname: &str, fkind: moss_core::PropertyKind| -> bool {
        if let Some(db) = scoped_db {
            scoped_rules.iter().any(|r| {
                db.properties
                    .iter()
                    .any(|p| p.id == r.property_id && p.name == fname && p.kind == fkind)
            })
        } else {
            config
                .global_filters
                .iter()
                .any(|f| f.property_name == fname && f.property_kind == fkind)
        }
    };

    let value_is_active =
        |fname: &str, fkind: moss_core::PropertyKind, val: &serde_json::Value| -> bool {
            if let Some(db) = scoped_db {
                scoped_rules.iter().any(|r| {
                    r.value == *val
                        && db
                            .properties
                            .iter()
                            .any(|p| p.id == r.property_id && p.name == fname && p.kind == fkind)
                })
            } else {
                config.global_filters.iter().any(|f| {
                    f.property_name == fname && f.property_kind == fkind && f.value == *val
                })
            }
        };

    // Header row
    let mut header = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(rune::icon(&super::phosphor::FUNNEL_SIMPLE, 14.).color(t.blue))
        .child(
            rune::text(scope_title)
                .font(TextStyle::new(13. * t.text_scale, 600.).family(t.family))
                .color(t.text)
                .truncate(),
        );
    if scoped_widget.is_some() {
        header = header.child(
            row()
                .key("dashboard-filter-scope-all")
                .h(22.)
                .px(8.)
                .center_y()
                .radius(999.)
                .border(1., t.line)
                .hover(t.hover)
                .role("button")
                .label("Switch to all widgets")
                .focusable(true)
                .child(t.sized_label("All widgets", 11.5, t.muted))
                .on_press(|s: &mut State| {
                    s.database_views.dashboard.filter_widget = None;
                    s.database_views.dashboard.filter_property =
                        crate::dashboard_view::best_default_filter_property(
                            &s.database_views.dashboard.widgets,
                            None,
                        );
                }),
        );
    }
    header = header.child(el().grow(1.));
    if has_any_active {
        header = header.child(
            row()
                .key("dashboard-filter-panel-clear")
                .h(24.)
                .px(8.)
                .center_y()
                .radius(5.)
                .hover(t.hover)
                .role("button")
                .label("Clear filters")
                .focusable(true)
                .child(t.sized_label("Clear all", 12., t.muted))
                .on_press(|s: &mut State| s.dashboard_clear_filters()),
        );
    }
    header = header.child(
        row()
            .key("dashboard-filter-close")
            .size(24., 24.)
            .center()
            .radius(5.)
            .hover(t.hover)
            .role("button")
            .label("Close filter")
            .focusable(true)
            .child(rune::icon(&super::phosphor::X, 14.).color(t.muted))
            .on_press(|s: &mut State| {
                s.database_views.dashboard.filtering = false;
            }),
    );

    // Row 1: Horizontal smart property pills
    let visible_limit = if state.filter_show_all_fields {
        fields.len()
    } else {
        6.min(fields.len())
    };
    let mut field_pills = row().w_full().flex_wrap().center_y().gap(5.);
    for field in fields.iter().take(visible_limit) {
        let selected = active_selection
            .as_ref()
            .is_some_and(|(n, k)| n == &field.name && *k == field.kind);
        let active = field_is_active(&field.name, field.kind);
        let name = field.name.clone();
        let kind = field.kind;
        let mut pill = row()
            .key(format!("dashboard-filter-property-{}", field.id))
            .h(26.)
            .px(9.)
            .gap(5.)
            .center_y()
            .radius(6.)
            .fill(if selected {
                t.blue.alpha(if t.dark { 0.18 } else { 0.12 })
            } else {
                Color::TRANSPARENT
            })
            .border(1., if selected { t.blue } else { t.line })
            .hover(if selected {
                t.blue.alpha(if t.dark { 0.22 } else { 0.15 })
            } else {
                t.hover
            })
            .role("tab")
            .focus_selected(selected)
            .label(&field.name)
            .focusable(true)
            .child(super::property_icons::view(
                field.kind,
                if selected { t.blue } else { t.muted },
            ))
            .child(
                rune::text(&field.name)
                    .font(
                        TextStyle::new(12.5 * t.text_scale, if selected { 500. } else { 400. })
                            .family(t.family),
                    )
                    .color(if selected { t.text } else { t.muted }),
            );
        if scoped_widget.is_none() && total_widgets > 1 {
            pill = pill.child(t.sized_label(format!("{}", field.widget_count), 11., t.faint));
        }
        if active {
            pill = pill.child(el().size(6., 6.).radius(3.).fill(t.blue));
        }
        field_pills = field_pills.child(pill.on_press_tx(move |s: &mut State, tx| {
            s.database_views.dashboard.filter_property = Some((name.clone(), kind));
            s.database_views.dashboard.filter_input.replace_text("");
            s.database_views.dashboard.error = None;
            tx.instant();
        }));
    }
    if fields.len() > 6 {
        let showing_all = state.filter_show_all_fields;
        field_pills = field_pills.child(
            row()
                .key("dashboard-filter-more-fields")
                .h(26.)
                .px(8.)
                .center_y()
                .radius(6.)
                .hover(t.hover)
                .role("button")
                .label(if showing_all {
                    "Fewer fields"
                } else {
                    "More fields"
                })
                .focusable(true)
                .child(t.sized_label(
                    if showing_all {
                        "Less".to_owned()
                    } else {
                        format!("+{} more", fields.len() - 6)
                    },
                    12.,
                    t.muted,
                ))
                .on_press_tx(|s: &mut State, tx| {
                    s.database_views.dashboard.filter_show_all_fields =
                        !s.database_views.dashboard.filter_show_all_fields;
                    tx.instant();
                }),
        );
    }

    let mut pane = col()
        .key("dashboard-filter-panel")
        .w_full()
        .gap(10.)
        .padding(12.)
        .fill(t.sidebar)
        .border(1., t.line)
        .radius(8.)
        .child(header)
        .child(field_pills);

    // Row 2: Value picker tailored to the active field's kind
    if let Some((name, kind)) = active_selection {
        let meta = fields.iter().find(|f| f.name == name && f.kind == kind);
        match kind {
            moss_core::PropertyKind::Select
            | moss_core::PropertyKind::MultiSelect
            | moss_core::PropertyKind::Status => {
                // Collect unique option (name, resolved color) across matching widget schemas
                let mut options: Vec<(String, String)> = Vec::new();
                for (id, data) in state
                    .widgets
                    .iter()
                    .filter_map(|(id, v)| v.as_ref().ok().map(|d| (id, d)))
                {
                    if state
                        .filter_widget
                        .as_ref()
                        .is_some_and(|selected| selected != id)
                    {
                        continue;
                    }
                    for prop in data
                        .database
                        .properties
                        .iter()
                        .filter(|p| p.name == name && p.kind == kind)
                    {
                        if let Some(entries) = prop
                            .config
                            .get("options")
                            .and_then(serde_json::Value::as_array)
                        {
                            for entry in entries {
                                if let Some(opt_name) = moss_core::option_name(entry) {
                                    if !options.iter().any(|(existing, _)| existing == opt_name) {
                                        let color_name =
                                            moss_core::resolved_option_color(prop, opt_name)
                                                .to_owned();
                                        options.push((opt_name.to_owned(), color_name));
                                    }
                                }
                            }
                        }
                    }
                }
                if !options.is_empty() {
                    let mut chips = row().w_full().flex_wrap().center_y().gap(6.);
                    for (idx, (opt_name, color_name)) in options.into_iter().enumerate() {
                        let is_active = value_is_active(&name, kind, &serde_json::json!(&opt_name));
                        let pick = opt_name.clone();
                        let prop_name = name.clone();
                        let dot_color = super::property_value::option_tag_dot(&color_name, t.dark);
                        let chip_bg = if is_active {
                            t.blue.alpha(if t.dark { 0.20 } else { 0.12 })
                        } else {
                            t.bg
                        };
                        chips = chips.child(
                            row()
                                .key(format!("dashboard-filter-option-{idx}"))
                                .h(28.)
                                .px(9.)
                                .gap(6.)
                                .center_y()
                                .radius(999.)
                                .fill(chip_bg)
                                .border(1., if is_active { t.blue } else { t.line })
                                .hover(if is_active {
                                    t.blue.alpha(if t.dark { 0.26 } else { 0.16 })
                                } else {
                                    t.hover
                                })
                                .role("checkbox")
                                .checked(is_active)
                                .label(&opt_name)
                                .focusable(true)
                                .child(if is_active {
                                    rune::icon(&super::phosphor::CHECK, 12.).color(t.blue)
                                } else {
                                    el().size(7., 7.).radius(3.5).fill(dot_color)
                                })
                                .child(
                                    rune::text(&opt_name)
                                        .font(
                                            TextStyle::new(
                                                12.5 * t.text_scale,
                                                if is_active { 500. } else { 400. },
                                            )
                                            .family(t.family),
                                        )
                                        .color(t.text),
                                )
                                .on_press_tx(move |s: &mut State, tx| {
                                    s.database_views.dashboard.filter_property =
                                        Some((prop_name.clone(), kind));
                                    s.dashboard_toggle_filter_value(&pick);
                                    tx.instant();
                                }),
                        );
                    }
                    pane = pane.child(chips);
                } else {
                    pane = pane.child(t.sized_label(
                        "No options defined for this property.",
                        12.,
                        t.muted,
                    ));
                }
            }
            moss_core::PropertyKind::Checkbox => {
                let checked_on = value_is_active(&name, kind, &serde_json::json!(true));
                let unchecked_on = value_is_active(&name, kind, &serde_json::json!(false));
                let n1 = name.clone();
                let n2 = name.clone();
                pane =
                    pane.child(
                        row()
                            .gap(6.)
                            .center_y()
                            .child(
                                row()
                                    .key("dashboard-filter-checkbox-true")
                                    .h(28.)
                                    .px(10.)
                                    .gap(6.)
                                    .center_y()
                                    .radius(999.)
                                    .fill(if checked_on {
                                        t.blue.alpha(if t.dark { 0.20 } else { 0.12 })
                                    } else {
                                        t.bg
                                    })
                                    .border(1., if checked_on { t.blue } else { t.line })
                                    .hover(t.hover)
                                    .role("checkbox")
                                    .checked(checked_on)
                                    .label("Checked")
                                    .focusable(true)
                                    .child(
                                        rune::icon(&super::phosphor::CHECK, 12.)
                                            .color(if checked_on { t.blue } else { t.muted }),
                                    )
                                    .child(t.sized_label("Checked", 12.5, t.text))
                                    .on_press_tx(move |s: &mut State, tx| {
                                        s.database_views.dashboard.filter_property =
                                            Some((n1.clone(), kind));
                                        s.dashboard_toggle_filter_value("true");
                                        tx.instant();
                                    }),
                            )
                            .child(
                                row()
                                    .key("dashboard-filter-checkbox-false")
                                    .h(28.)
                                    .px(10.)
                                    .gap(6.)
                                    .center_y()
                                    .radius(999.)
                                    .fill(if unchecked_on {
                                        t.blue.alpha(if t.dark { 0.20 } else { 0.12 })
                                    } else {
                                        t.bg
                                    })
                                    .border(1., if unchecked_on { t.blue } else { t.line })
                                    .hover(t.hover)
                                    .role("checkbox")
                                    .checked(unchecked_on)
                                    .label("Unchecked")
                                    .focusable(true)
                                    .child(t.sized_label("Unchecked", 12.5, t.text))
                                    .on_press_tx(move |s: &mut State, tx| {
                                        s.database_views.dashboard.filter_property =
                                            Some((n2.clone(), kind));
                                        s.dashboard_toggle_filter_value("false");
                                        tx.instant();
                                    }),
                            ),
                    );
            }
            _ => {
                let placeholder = match kind {
                    moss_core::PropertyKind::Date => "YYYY-MM-DD",
                    moss_core::PropertyKind::Number => "Enter a number…",
                    _ => "Enter exact value…",
                };
                let n_submit = name.clone();
                let n_apply = name.clone();
                pane = pane.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.)
                        .child(
                            super::inputs::field(
                                &state.filter_input,
                                "dashboard-filter-value",
                                placeholder,
                                t,
                            )
                            .w(240.)
                            .on_edit(|s: &mut State| &mut s.database_views.dashboard.filter_input)
                            .on_submit(move |s: &mut State, tx| {
                                s.database_views.dashboard.filter_property =
                                    Some((n_submit.clone(), kind));
                                s.dashboard_apply_filter();
                                tx.instant();
                            }),
                        )
                        .child(
                            row()
                                .key("dashboard-filter-apply")
                                .h(28.)
                                .px(12.)
                                .center_y()
                                .radius(6.)
                                .fill(t.blue)
                                .hover(t.blue.alpha(0.88))
                                .role("button")
                                .label("Apply filter")
                                .focusable(true)
                                .child(
                                    rune::text("Apply")
                                        .font(
                                            TextStyle::new(12.5 * t.text_scale, 500.)
                                                .family(t.family),
                                        )
                                        .color(Color::WHITE),
                                )
                                .on_press_tx(move |s: &mut State, tx| {
                                    s.database_views.dashboard.filter_property =
                                        Some((n_apply.clone(), kind));
                                    s.dashboard_apply_filter();
                                    tx.instant();
                                }),
                        ),
                );
            }
        }

        // Row 3: Clear scope explanation so users immediately understand which cards respond
        let scope_hint = if scoped_widget.is_some() {
            "Applies only to this widget — source database views stay unchanged.".to_owned()
        } else if let Some(m) = meta {
            let dbs = m.db_names.join(", ");
            format!(
                "Applies to {} of {} widgets ({dbs})",
                m.widget_count, total_widgets
            )
        } else {
            String::new()
        };
        if !scope_hint.is_empty() {
            pane = pane.child(t.sized_label(scope_hint, 11.5, t.muted));
        }
    }

    pane
}

fn chart_settings_panel(s: &State, config: &DashboardConfig, t: Theme) -> Option<El> {
    let id = s.database_views.dashboard.chart_settings.as_ref()?.clone();
    let database = s.database_views.dashboard.chart_settings_source.as_ref()?;
    let widget = config.widgets.iter().find(|w| w.id == id)?;
    let source = database.views.iter().find(|v| v.id == widget.view_id);
    let configured =
        widget.layout.get("chart").is_some() || source.is_some_and(|v| v.kind == ViewKind::Chart);
    let chart_value = if widget.layout.get("chart").is_some() {
        &widget.layout
    } else if let Some(view) = source {
        &view.config
    } else {
        &widget.layout
    };
    let chart = crate::chart_view::config(chart_value).ok()?;
    let widget_name = widget
        .layout
        .get("title")
        .and_then(serde_json::Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(&database.name);

    let mut panel = col()
        .key("dashboard-chart-settings-panel")
        .w_full()
        .padding(12.)
        .gap(8.)
        .fill(t.sidebar)
        .border(1., t.line)
        .radius(8.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(
                    rune::text(format!("Chart settings · {widget_name}"))
                        .font(TextStyle::new(13.5 * t.text_scale, 600.).family(t.family))
                        .color(t.text)
                        .grow(1.)
                        .truncate(),
                )
                .child(
                    row()
                        .key("dashboard-chart-settings-close")
                        .size(24., 24.)
                        .center()
                        .radius(5.)
                        .hover(t.hover)
                        .role("button")
                        .label("Close chart settings")
                        .focusable(true)
                        .child(rune::icon(&super::phosphor::X, 14.).color(t.muted))
                        .on_press(|s: &mut State| {
                            s.database_views.dashboard.chart_settings = None;
                            s.database_views.dashboard.chart_settings_source = None;
                        }),
                ),
        );

    let mut types = row().w_full().flex_wrap().gap(4.);
    for (kind, label, key) in [
        (ChartType::Number, "Number", "number"),
        (ChartType::VerticalBar, "Bar", "bar"),
        (ChartType::HorizontalBar, "Horizontal", "horizontal"),
        (ChartType::Line, "Line", "line"),
        (ChartType::Donut, "Donut", "donut"),
    ] {
        let chart_id = id.clone();
        let selected = configured && chart.kind == kind;
        types = types.child(
            button(format!("dashboard-chart-type-{id}-{key}"), label, t)
                .role("radio")
                .checked(selected)
                .border(1., if selected { t.blue } else { t.line })
                .fill(if selected {
                    t.blue.alpha(0.14)
                } else {
                    Color::TRANSPARENT
                })
                .on_press_tx(move |s: &mut State, tx| {
                    s.dashboard_chart_kind(&chart_id, kind);
                    tx.instant();
                }),
        );
    }
    panel = panel
        .child(t.sized_label("Display", 12., t.muted))
        .child(types);

    if configured && chart.kind != ChartType::Number {
        let mut categories = row().w_full().flex_wrap().gap(4.);
        for property in database.properties.iter().filter(|p| {
            matches!(
                p.kind,
                moss_core::PropertyKind::Title
                    | moss_core::PropertyKind::Text
                    | moss_core::PropertyKind::Number
                    | moss_core::PropertyKind::Select
                    | moss_core::PropertyKind::MultiSelect
                    | moss_core::PropertyKind::Status
                    | moss_core::PropertyKind::Date
                    | moss_core::PropertyKind::Checkbox
                    | moss_core::PropertyKind::Url
                    | moss_core::PropertyKind::Email
                    | moss_core::PropertyKind::Phone
            )
        }) {
            let chart_id = id.clone();
            let property_id = property.id.clone();
            let selected = chart.category_property_id.as_deref() == Some(property.id.as_str());
            categories = categories.child(
                button(
                    format!("dashboard-chart-category-{id}-{}", property.id),
                    &property.name,
                    t,
                )
                .role("radio")
                .checked(selected)
                .border(1., if selected { t.blue } else { t.line })
                .fill(if selected {
                    t.blue.alpha(0.14)
                } else {
                    Color::TRANSPARENT
                })
                .on_press_tx(move |s: &mut State, tx| {
                    s.dashboard_chart_category(&chart_id, property_id.clone());
                    tx.instant();
                }),
            );
        }
        panel = panel
            .child(t.sized_label("Group by", 12., t.muted))
            .child(categories);

        if database.properties.iter().any(|p| {
            p.kind == moss_core::PropertyKind::Date
                && chart.category_property_id.as_deref() == Some(p.id.as_str())
        }) {
            let mut buckets = row().w_full().flex_wrap().gap(4.);
            for (bucket, label, key) in [
                (DateBucket::Day, "Day", "day"),
                (DateBucket::Week, "Week", "week"),
                (DateBucket::Month, "Month", "month"),
                (DateBucket::Quarter, "Quarter", "quarter"),
                (DateBucket::Year, "Year", "year"),
            ] {
                let chart_id = id.clone();
                let selected = chart.date_bucket == bucket;
                buckets = buckets.child(
                    button(format!("dashboard-chart-bucket-{id}-{key}"), label, t)
                        .role("radio")
                        .checked(selected)
                        .border(1., if selected { t.blue } else { t.line })
                        .fill(if selected {
                            t.blue.alpha(0.14)
                        } else {
                            Color::TRANSPARENT
                        })
                        .on_press_tx(move |s: &mut State, tx| {
                            s.dashboard_chart_bucket(&chart_id, bucket);
                            tx.instant();
                        }),
                );
            }
            panel = panel
                .child(t.sized_label("Interval", 12., t.muted))
                .child(buckets);
        }
    }

    let mut aggregates = row().w_full().flex_wrap().gap(4.);
    let chart_id = id.clone();
    let selected = configured && chart.aggregation == Aggregate::Count;
    aggregates = aggregates.child(
        button(format!("dashboard-chart-count-{id}"), "Count", t)
            .role("radio")
            .checked(selected)
            .border(1., if selected { t.blue } else { t.line })
            .fill(if selected {
                t.blue.alpha(0.14)
            } else {
                Color::TRANSPARENT
            })
            .on_press_tx(move |s: &mut State, tx| {
                s.dashboard_chart_aggregate(&chart_id, Aggregate::Count, None);
                tx.instant();
            }),
    );
    for property in database.properties.iter().filter(|p| {
        matches!(
            p.kind,
            moss_core::PropertyKind::Number
                | moss_core::PropertyKind::Formula
                | moss_core::PropertyKind::Rollup
        )
    }) {
        for (aggregation, label, key) in [
            (Aggregate::Sum, "Sum", "sum"),
            (Aggregate::Average, "Average", "average"),
            (Aggregate::Min, "Min", "min"),
            (Aggregate::Max, "Max", "max"),
        ] {
            let chart_id = id.clone();
            let property_id = property.id.clone();
            let selected = configured
                && chart.aggregation == aggregation
                && chart.value_property_id.as_deref() == Some(property.id.as_str());
            aggregates = aggregates.child(
                button(
                    format!("dashboard-chart-{key}-{id}-{}", property.id),
                    format!("{label} {}", property.name),
                    t,
                )
                .role("radio")
                .checked(selected)
                .border(1., if selected { t.blue } else { t.line })
                .fill(if selected {
                    t.blue.alpha(0.14)
                } else {
                    Color::TRANSPARENT
                })
                .on_press_tx(move |s: &mut State, tx| {
                    s.dashboard_chart_aggregate(&chart_id, aggregation, Some(property_id.clone()));
                    tx.instant();
                }),
            );
        }
    }
    panel = panel
        .child(t.sized_label("Measure", 12., t.muted))
        .child(aggregates);
    if configured && chart.supports_cumulative() {
        let chart_id = id.clone();
        let next = !chart.cumulative;
        panel = panel.child(
            row().w_full().center_y().gap(6.).child(
                button(
                    format!("dashboard-chart-cumulative-{id}"),
                    "Cumulative (running total)",
                    t,
                )
                .role("switch")
                .checked(chart.cumulative)
                .border(1., if chart.cumulative { t.blue } else { t.line })
                .fill(if chart.cumulative {
                    t.blue.alpha(0.14)
                } else {
                    Color::TRANSPARENT
                })
                .on_press_tx(move |s: &mut State, tx| {
                    s.dashboard_chart_cumulative(&chart_id, next);
                    tx.instant();
                }),
            ),
        );
    }
    Some(panel)
}

pub fn widget_menu_popup(s: &State, t: Theme) -> Option<El> {
    if !s.database_views.dashboard.editing {
        return None;
    }
    let id = s.database_views.dashboard.widget_menu.as_ref()?.clone();
    let tab = s.tab()?;
    let db = tab.database.as_ref()?;
    let view = db.views.get(tab.view)?;
    if view.kind != ViewKind::Dashboard {
        return None;
    }
    let (config, _) = cached_dashboard_entry(&db.id, &view.id, &view.config).ok()?;
    let widget = config.widgets.iter().find(|w| w.id == id)?.clone();

    let anchor = format!("dashboard-widget-menu-{id}");
    let settings_id = id.clone();
    let filter_id = id.clone();
    let reset_id = id.clone();
    let dup_id = id.clone();
    let rem_id = id.clone();

    let mut cols_row = row().gap(3.).center_y();
    for cols in 1u8..=4 {
        let w_id = id.clone();
        let active = widget.width == cols;
        cols_row = cols_row.child(
            row()
                .key(format!("dashboard-width-{id}-{cols}"))
                .size(28., 24.)
                .center()
                .radius(5.)
                .fill(if active { t.blue } else { Color::TRANSPARENT })
                .border(1., if active { t.blue } else { t.line })
                .hover(if active { t.blue } else { t.hover })
                .role("radio")
                .checked(active)
                .label(format!("{cols} columns"))
                .focusable(true)
                .child(
                    rune::text(cols.to_string())
                        .font(TextStyle::new(12. * t.text_scale, 500.).family(t.family))
                        .color(if active { Color::WHITE } else { t.text }),
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.dashboard_set_width(&w_id, cols);
                    tx.instant();
                }),
        );
    }

    let active_height_label = crate::dashboard_view::height_preset_label(widget.height);
    let mut height_row = row().gap(3.).center_y();
    for (label, px) in crate::dashboard_view::HEIGHT_PRESETS {
        let h_id = id.clone();
        let active = active_height_label == label;
        height_row = height_row.child(
            row()
                .key(format!("dashboard-height-preset-{id}-{label}"))
                .size(28., 24.)
                .center()
                .radius(5.)
                .fill(if active { t.blue } else { Color::TRANSPARENT })
                .border(1., if active { t.blue } else { t.line })
                .hover(if active { t.blue } else { t.hover })
                .role("radio")
                .checked(active)
                .label(format!("Height {label}"))
                .focusable(true)
                .child(
                    rune::text(label)
                        .font(TextStyle::new(11.5 * t.text_scale, 500.).family(t.family))
                        .color(if active { Color::WHITE } else { t.text }),
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.dashboard_set_height(&h_id, px);
                    tx.instant();
                }),
        );
    }

    let mut popup = col()
        .key(format!("dashboard-widget-popover-{id}"))
        .w(232.)
        .padding(6.)
        .gap(3.)
        .fill(t.menu)
        .radius(10.)
        .border(1., t.line)
        .shadow(6., 20., Color::BLACK.alpha(0.22))
        .role("menu")
        .label("Widget options")
        .modal(true, |s: &mut State| {
            s.database_views.dashboard.widget_menu = None;
        })
        .child(
            super::menu::row_item(
                format!("dashboard-chart-settings-{id}"),
                "Chart settings",
                rune::icon(&super::phosphor::CHART_BAR, 15.).color(t.muted),
                t,
            )
            .role("menuitem")
            .on_press_tx(move |s: &mut State, tx| {
                s.database_views.dashboard.widget_menu = None;
                s.dashboard_toggle_chart_settings(&settings_id);
                tx.instant();
            }),
        )
        .child(
            super::menu::row_item(
                format!("dashboard-widget-filter-{id}"),
                "Filter widget",
                rune::icon(&super::phosphor::FUNNEL_SIMPLE, 15.).color(t.muted),
                t,
            )
            .role("menuitem")
            .on_press_tx(move |s: &mut State, tx| {
                let anchor = format!("dashboard-widget-{filter_id}");
                s.open_dashboard_widget_filter_builder(filter_id.clone(), Some(anchor));
                tx.instant();
            }),
        );

    if widget.query.is_some() {
        popup = popup.child(
            super::menu::row_item(
                format!("dashboard-widget-reset-{id}"),
                "Reset filters",
                rune::icon(&super::phosphor::ARROW_CLOCKWISE, 15.).color(t.muted),
                t,
            )
            .role("menuitem")
            .on_press_tx(move |s: &mut State, tx| {
                s.database_views.dashboard.widget_menu = None;
                s.dashboard_reset_widget_query(&reset_id);
                tx.instant();
            }),
        );
    }

    popup = popup
        .child(el().w_full().h(1.).my(2.).fill(t.line))
        .child(
            row()
                .w_full()
                .h(30.)
                .px(8.)
                .center_y()
                .gap(8.)
                .child(t.sized_label("Columns", 12.5, t.muted).grow(1.))
                .child(cols_row),
        )
        .child(
            row()
                .w_full()
                .h(30.)
                .px(8.)
                .center_y()
                .gap(8.)
                .child(t.sized_label("Height", 12.5, t.muted).grow(1.))
                .child(height_row),
        )
        .child(el().w_full().h(1.).my(2.).fill(t.line))
        .child(
            super::menu::row_item(
                format!("dashboard-copy-{id}"),
                "Duplicate",
                rune::icon(&super::phosphor::COPY, 15.).color(t.muted),
                t,
            )
            .role("menuitem")
            .on_press_tx(move |s: &mut State, tx| {
                s.database_views.dashboard.widget_menu = None;
                s.dashboard_duplicate_widget(&dup_id);
                tx.instant();
            }),
        )
        .child(
            super::menu::row_item(
                format!("dashboard-remove-{id}"),
                "Remove",
                rune::icon(&super::phosphor::TRASH, 15.).color(t.error),
                Theme { text: t.error, ..t },
            )
            .role("menuitem")
            .on_press_tx(move |s: &mut State, tx| {
                let d = &mut s.database_views.dashboard;
                d.widget_menu = None;
                if d.chart_settings.as_deref() == Some(rem_id.as_str()) {
                    d.chart_settings = None;
                    d.chart_settings_source = None;
                }
                s.dashboard_remove_widget(&rem_id);
                tx.instant();
            }),
        );

    Some(popup.anchored_fit(anchor, Side::Bottom, Align::End, 6.))
}
fn record_button(data: &WidgetData, widget_id: &str, record: &moss_core::Record, t: Theme) -> El {
    let database = data.database.id.clone();
    let id = record.id.clone();
    let mode = data
        .view
        .config
        .get("open_mode")
        .and_then(|v| v.as_str())
        .unwrap_or(
            if matches!(data.view.kind, ViewKind::Gallery | ViewKind::Calendar) {
                "center"
            } else {
                "side"
            },
        )
        .to_owned();
    button(
        format!("dashboard-record-{widget_id}-{id}"),
        &record.title,
        t,
    )
    .w_full()
    .on_press(move |s: &mut State| s.open_database_record(&database, &id, &mode))
}
fn render_records(data: &WidgetData, widget_id: &str, week_start: u8, t: Theme) -> El {
    let outer = col().grow(1.).min_h(0.).w_full().gap(4.);
    let mut content = col().grow(1.).min_h(0.).w_full().scroll(ScrollSpec {
        stick_bottom: false,
    });
    match data.view.kind {
        ViewKind::Table => {
            let index = data
                .database
                .views
                .iter()
                .position(|v| v.id == data.view.id)
                .unwrap_or(0);
            let props: Vec<_> = moss_core::record_layout::columns_for_view(&data.database, index)
                .into_iter()
                .filter(|p| super::property_visibility::visible(&data.database, index, &p.id))
                .collect();
            let mut heading = row().w_full().h(28.).gap(8.).fill(t.sidebar);
            for p in &props {
                heading = heading.child(t.label(&p.name, t.muted).w(120.).truncate());
            }
            content = content.child(heading);
            for record in &data.records {
                let mut cells = row().w_full().h(32.).gap(8.).center_y().border(1., t.line);
                for p in &props {
                    if p.kind == moss_core::PropertyKind::Title {
                        cells = cells.child(record_button(data, widget_id, record, t).w(120.));
                    } else if p.kind == moss_core::PropertyKind::Button {
                        let btn_label = moss_core::ButtonConfig::label(p);
                        let db_id = data.database.id.clone();
                        let rec_id = record.id.clone();
                        let prop_id = p.id.clone();
                        cells = cells.child(
                            button(
                                format!("dashboard-btn-{widget_id}-{}-{prop_id}", record.id),
                                btn_label,
                                t,
                            )
                            .w(120.)
                            .border(1., t.line)
                            .on_press(move |s: &mut State| {
                                s.execute_record_button(&db_id, &rec_id, &prop_id);
                            }),
                        );
                    } else {
                        let label = if p.kind == moss_core::PropertyKind::Relation {
                            record
                                .values
                                .get(&p.id)
                                .and_then(|v| v.as_array())
                                .map(|ids| format!("{} linked pages", ids.len()))
                                .unwrap_or_default()
                        } else {
                            record
                                .values
                                .get(&p.id)
                                .map(|val| {
                                    moss_core::format_number_value(p, val)
                                        .unwrap_or_else(|| crate::state::display_value(val))
                                })
                                .unwrap_or_default()
                        };
                        cells = cells.child(t.label(label, t.text).w(120.).truncate());
                    }
                }
                content = content.child(cells);
            }
        }
        ViewKind::Board => {
            let group = data
                .view
                .query
                .group_by
                .as_ref()
                .and_then(|id| data.database.properties.iter().find(|p| &p.id == id))
                .or_else(|| {
                    data.database.properties.iter().find(|p| {
                        matches!(
                            p.kind,
                            moss_core::PropertyKind::Status | moss_core::PropertyKind::Select
                        )
                    })
                });
            let mut groups: std::collections::BTreeMap<String, Vec<&moss_core::Record>> =
                Default::default();
            for record in &data.records {
                let value = group
                    .and_then(|p| record.values.get(&p.id))
                    .map(crate::state::display_value)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "No value".into());
                groups.entry(value).or_default().push(record);
            }
            let mut columns = row().gap(8.).items_start();
            for (name, records) in groups {
                let mut column = col().w(150.).gap(4.).child(t.label(name, t.muted));
                for record in records {
                    column = column.child(
                        row()
                            .border(1., t.line)
                            .radius(4.)
                            .child(record_button(data, widget_id, record, t)),
                    );
                }
                columns = columns.child(column);
            }
            content = content.child(columns);
        }
        ViewKind::Gallery => {
            let mut cards = row().w_full().flex_wrap().gap(8.);
            for record in &data.records {
                cards = cards.child(
                    col()
                        .w(150.)
                        .h(72.)
                        .border(1., t.line)
                        .radius(5.)
                        .child(record_button(data, widget_id, record, t)),
                );
            }
            content = content.child(cards);
        }
        ViewKind::Calendar | ViewKind::Timeline => {
            content = content.child(date_records(data, widget_id, week_start, t));
        }
        ViewKind::List | ViewKind::Feed => {
            let index = data
                .database
                .views
                .iter()
                .position(|v| v.id == data.view.id)
                .unwrap_or(0);
            let properties = moss_core::record_layout::properties(&data.database);
            for record in &data.records {
                let mut line = row()
                    .w_full()
                    .center_y()
                    .gap(6.)
                    .child(record_button(data, widget_id, record, t).grow(1.));
                for property in properties.iter().copied().filter(|p| {
                    p.kind != moss_core::PropertyKind::Relation
                        && super::property_visibility::visible(&data.database, index, &p.id)
                }) {
                    if let Some(value) = record.values.get(&property.id) {
                        line = line.child(
                            t.label(crate::state::display_value(value), t.muted)
                                .truncate(),
                        );
                    }
                }
                content = content.child(line);
            }
        }
        _ => {
            content = content.child(t.label("Widget layout is unavailable.", t.muted));
        }
    }
    if data.has_more {
        content = content.child(t.label(
            "Showing the first 100 matching records. Open the source for more.",
            t.muted,
        ));
    }
    outer.child(content)
}
fn date_records(data: &WidgetData, widget_id: &str, week_start: u8, t: Theme) -> El {
    use chrono::{Datelike, NaiveDate};
    let property = data
        .view
        .config
        .get("date_property_id")
        .and_then(|v| v.as_str())
        .and_then(|id| data.database.properties.iter().find(|p| p.id == id))
        .or_else(|| {
            data.database
                .properties
                .iter()
                .find(|p| p.kind == moss_core::PropertyKind::Date)
        });
    let Some(property) = property else {
        return col().child(t.label("Choose a Date property in the source view.", t.error));
    };
    let date = |record: &moss_core::Record| -> Option<NaiveDate> {
        let value = record.values.get(&property.id)?;
        let raw = value
            .as_str()
            .or_else(|| value.get("start").and_then(|v| v.as_str()))?;
        NaiveDate::parse_from_str(raw.get(..10)?, "%Y-%m-%d").ok()
    };
    if data.view.kind == ViewKind::Timeline {
        let earliest = data
            .records
            .iter()
            .filter_map(date)
            .min()
            .unwrap_or_else(|| chrono::Local::now().date_naive());
        let origin = earliest - chrono::Duration::days(3);
        let mut rows = col().gap(4.).child(t.label(
            format!("{} — {}", origin, origin + chrono::Duration::days(30)),
            t.muted,
        ));
        for record in &data.records {
            if let Some(start) = date(record) {
                let end = record
                    .values
                    .get(&property.id)
                    .and_then(|v| v.get("end"))
                    .and_then(|v| v.as_str())
                    .and_then(|raw| NaiveDate::parse_from_str(raw.get(..10)?, "%Y-%m-%d").ok())
                    .unwrap_or(start);
                let left = ((start - origin).num_days().clamp(0, 30) as f32) * 6.;
                let width = ((end - start).num_days().max(0) as f32 * 6. + 70.).clamp(70., 200.);
                rows = rows.child(
                    row().w_full().child(el().w(left)).child(
                        row()
                            .w(width)
                            .fill(t.selected)
                            .radius(4.)
                            .child(record_button(data, widget_id, record, t)),
                    ),
                );
            } else {
                rows = rows.child(
                    row()
                        .gap(6.)
                        .child(t.label("No date", t.muted))
                        .child(record_button(data, widget_id, record, t)),
                );
            }
        }
        return rows;
    }

    let month = data
        .records
        .iter()
        .filter_map(date)
        .min()
        .unwrap_or_else(|| chrono::Local::now().date_naive());
    let first = month.with_day(1).unwrap();
    let offset = crate::calendar_view::weekday_offset(first, week_start) as i64;
    let mut grid = col()
        .gap(2.)
        .child(t.label(format!("{} {}", first.format("%B"), first.year()), t.text));
    let mut header = row().w_full();
    for index in 0..7 {
        let day = crate::calendar_view::WEEKDAYS[(week_start as usize + index) % 7];
        header = header.child(t.label(day, t.muted).grow(1.));
    }
    grid = grid.child(header);
    for week in 0..6 {
        let mut row = row().w_full().items_start();
        for day in 0..7 {
            let current = first + chrono::Duration::days(week * 7 + day - offset);
            let mut cell = col()
                .grow(1.)
                .min_w(0.)
                .min_h(34.)
                .border(1., t.line)
                .child(t.label(
                    current.day().to_string(),
                    if current.month() == first.month() {
                        t.text
                    } else {
                        t.faint
                    },
                ));
            for record in data.records.iter().filter(|r| date(r) == Some(current)) {
                cell = cell.child(record_button(data, widget_id, record, t));
            }
            row = row.child(cell);
        }
        grid = grid.child(row);
    }
    grid
}

#[cfg(test)]
#[path = "dashboard_tests.rs"]
mod tests;
