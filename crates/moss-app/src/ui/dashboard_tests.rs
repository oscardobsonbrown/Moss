use super::*;
use rune::{Cx, Env, Runtime};
fn surface(s: &State, _: &mut Cx<State>) -> El {
    let tab = s.tab().unwrap();
    let t = Theme::new(false);
    col()
        .w_full()
        .h_full()
        .child(view(s, tab, tab.database.as_ref().unwrap(), t))
        .children(widget_menu_popup(s, t).map(El::raise))
        .children(drag_preview(s, t))
}
fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}
#[test]
fn add_figure_from_a_saved_view() {
    let path =
        std::env::temp_dir().join(format!("moss-dashboard-add-figure-{}", moss_core::new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    s.new_page(true, None);
    let db = s.tab().unwrap().database.clone().unwrap();
    let db = s
        .store
        .create_view(&db.id, "Dashboard", ViewKind::Dashboard)
        .unwrap();
    let index = db
        .views
        .iter()
        .position(|v| v.kind == ViewKind::Dashboard)
        .unwrap();
    let source = db.views[0].clone();
    s.tabs[s.active].database = Some(db.clone());
    s.tabs[s.active].view = index;
    s.database_views.dashboard.candidates = vec![db.clone()];
    s.database_views.dashboard.editing = true;
    let mut rt = Runtime::with_text(
        s,
        surface,
        (1440., 900.),
        Env {
            system_dark: false,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    click(&mut rt, "dashboard-add");
    click(&mut rt, &format!("dashboard-figure-{}", source.id));
    let config = DashboardConfig::read(
        &rt.state.tab().unwrap().database.as_ref().unwrap().views[index].config,
    )
    .unwrap();
    assert_eq!(config.widgets.len(), 1);
    assert_eq!(config.widgets[0].view_id, source.id);
    assert_eq!(config.widgets[0].layout["chart"]["kind"], "number");
    assert!(rt.state.database_views.dashboard.editing);
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}
#[test]
fn chart_settings_change_a_dashboard_figure() {
    let path =
        std::env::temp_dir().join(format!("moss-dashboard-settings-{}", moss_core::new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    s.new_page(true, None);
    let db = s.tab().unwrap().database.clone().unwrap();
    let db = s
        .store
        .create_view(&db.id, "Dashboard", ViewKind::Dashboard)
        .unwrap();
    let index = db
        .views
        .iter()
        .position(|v| v.kind == ViewKind::Dashboard)
        .unwrap();
    let source = db.views[0].clone();
    s.tabs[s.active].database = Some(db.clone());
    s.tabs[s.active].view = index;
    s.dashboard_add_figure(db.id.clone(), source.id.clone());
    let config =
        DashboardConfig::read(&s.tab().unwrap().database.as_ref().unwrap().views[index].config)
            .unwrap();
    let id = config.widgets[0].id.clone();
    s.database_views
        .dashboard
        .widgets
        .insert(id.clone(), Err("Too many chart groups.".into()));
    s.database_views.dashboard.editing = true;
    let mut rt = Runtime::with_text(
        s,
        surface,
        (1440., 900.),
        Env {
            system_dark: false,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    click(&mut rt, &format!("dashboard-widget-menu-{id}"));
    click(&mut rt, &format!("dashboard-chart-settings-{id}"));
    let number = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(format!("dashboard-chart-type-{id}-number").as_str()))
        .unwrap();
    assert_eq!(number.role, "radio");
    click(&mut rt, &format!("dashboard-chart-type-{id}-bar"));
    let changed = DashboardConfig::read(
        &rt.state.tab().unwrap().database.as_ref().unwrap().views[index].config,
    )
    .unwrap();
    assert_eq!(changed.widgets[0].layout["chart"]["kind"], "vertical_bar");
    assert!(changed.widgets[0].layout["chart"]["category_property_id"].is_string());
    assert!(
        changed.widgets[0].layout["chart"]
            .get("cumulative")
            .is_none()
    );
    click(&mut rt, &format!("dashboard-chart-cumulative-{id}"));
    let cumulative = DashboardConfig::read(
        &rt.state.tab().unwrap().database.as_ref().unwrap().views[index].config,
    )
    .unwrap();
    assert_eq!(cumulative.widgets[0].layout["chart"]["cumulative"], true);
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}
#[test]
fn widget_record_open_uses_source_identity() {
    let path = std::env::temp_dir().join(format!("moss-dashboard-ui-{}", moss_core::new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    s.new_page(true, None);
    let db = s.tab().unwrap().database.clone().unwrap();
    let record = s
        .store
        .create_record(&db.id, "Widget record", &Default::default())
        .unwrap();
    let db = s
        .store
        .create_view(&db.id, "Dashboard", ViewKind::Dashboard)
        .unwrap();
    let index = db
        .views
        .iter()
        .position(|v| v.kind == ViewKind::Dashboard)
        .unwrap();
    let source = db.views[0].clone();
    s.tabs[s.active].database = Some(db.clone());
    s.tabs[s.active].view = index;
    s.dashboard_add_widget(db.id.clone(), source.id.clone());
    let config =
        DashboardConfig::read(&s.tab().unwrap().database.as_ref().unwrap().views[index].config)
            .unwrap();
    let id = config.widgets[0].id.clone();
    s.database_views.dashboard.widgets.insert(
        id.clone(),
        Ok(WidgetData {
            database: db,
            view: source,
            records: vec![record.clone()],
            has_more: false,
            chart: None,
            map: None,
            map_base: None,
        }),
    );
    s.database_views.dashboard.editing = true;
    let mut rt = Runtime::with_text(
        s,
        surface,
        (1440., 900.),
        Env {
            system_dark: false,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    assert!(
        rt.state.database_views.dashboard.editing,
        "edit did not open"
    );
    let pos = rt.find("dashboard-add");
    click(&mut rt, "dashboard-add");
    assert!(
        rt.state.database_views.dashboard.adding,
        "add did not open: add={:?} edit={:?} find={pos:?}",
        rt.presented("dashboard-add"),
        rt.presented("dashboard-edit")
    );
    click(&mut rt, "dashboard-source-search");
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("project".into()),
        mods: rune::Mods::default(),
    });
    rt.frame(1. / 60.);
    assert_eq!(
        rt.state.database_views.dashboard.source_input.text,
        "project"
    );
    click(&mut rt, "dashboard-source-search-submit");
    assert_eq!(rt.state.database_views.dashboard.source_search, "project");
    click(&mut rt, "dashboard-add");
    click(&mut rt, "dashboard-edit");
    click(&mut rt, &format!("dashboard-record-{id}-{}", record.id));
    assert_eq!(rt.state.record_peek.as_ref().unwrap().record.id, record.id);
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}
#[test]
fn map_widget_scroll_clips_content_and_keeps_markers_reachable() {
    for height in [120, 300] {
        for editing in [false, true] {
            let path =
                std::env::temp_dir().join(format!("moss-dashboard-map-{}", moss_core::new_id()));
            let mut s = State::open(path.clone(), None).unwrap();
            s.new_page(true, None);
            let db = s.tab().unwrap().database.clone().unwrap();
            let db = s.store.create_view(&db.id, "Map", ViewKind::Map).unwrap();
            let db = s
                .store
                .create_view(&db.id, "Dashboard", ViewKind::Dashboard)
                .unwrap();
            let dashboard = db
                .views
                .iter()
                .position(|v| v.kind == ViewKind::Dashboard)
                .unwrap();
            let source = db
                .views
                .iter()
                .find(|v| v.kind == ViewKind::Map)
                .unwrap()
                .clone();
            s.tabs[s.active].database = Some(db.clone());
            s.tabs[s.active].view = dashboard;
            s.dashboard_add_widget(db.id.clone(), source.id.clone());
            let id = s.tab().unwrap().database.as_ref().unwrap().views[dashboard].config["dashboard"]["widgets"][0]["id"].as_str().unwrap().to_owned();
            s.dashboard_resize_widget(&id, height - 300);
            s.database_views.dashboard.editing = editing;
            let base = crate::map_view::MapViewport::default();
            let point = moss_core::MapPoint {
                record_id: "fixture-record".into(),
                title: "Fixture".into(),
                place: moss_core::PlaceValue {
                    name: "Origin".into(),
                    latitude: 0.,
                    longitude: 0.,
                },
            };
            s.database_views.dashboard.widgets.insert(
                id.clone(),
                Ok(WidgetData {
                    database: db,
                    view: source,
                    records: Vec::new(),
                    has_more: false,
                    chart: None,
                    map: Some(moss_core::MapPoints {
                        points: vec![point],
                        truncated: false,
                    }),
                    map_base: Some(base),
                }),
            );
            let error = "A long tile failure message ".repeat(20);
            let mut loader = crate::map_view::MapTileLoader::new(std::sync::Arc::new(|| {}));
            loader.error = Some(error.clone());
            s.database_views
                .dashboard
                .map_tiles
                .insert(id.clone(), loader);
            let mut rt = Runtime::with_text(
                s,
                surface,
                (1440., 900.),
                Env {
                    system_dark: false,
                    scale: 1.,
                },
                rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
            );
            rt.frame(0.);
            let card_key = format!("dashboard-widget-{id}");
            let canvas_key = format!("dashboard-map-{id}-canvas");
            let error_key = format!("dashboard-map-error-{id}");
            let lookup = |rt: &Runtime<State>, key: &str| {
                rt.elements()
                    .into_iter()
                    .find(|e| e.key.as_deref() == Some(key))
                    .unwrap()
            };
            let card = lookup(&rt, &card_key);
            let canvas = lookup(&rt, &canvas_key);
            let message = lookup(&rt, &error_key);
            assert_eq!(card.rect[3], f32::from(height));
            assert!((canvas.rect[3] - (f32::from(height) - 80.).max(40.)).abs() < 0.1);
            assert!(message.rect[0] + message.rect[2] <= card.rect[0] + card.rect[2] + 0.1);
            assert_eq!(message.help.as_deref(), Some(error.as_str()));
            assert!(
                canvas.visible[3] <= 0.
                    || (canvas.visible[1] >= card.visible[1] - 0.1
                        && canvas.visible[1] + canvas.visible[3]
                            <= card.visible[1] + card.visible[3] + 0.1),
                "height={height} editing={editing} card={:?} canvas={:?}",
                card.visible,
                canvas.visible
            );
            rt.update(|_, tx| tx.scroll_to(&card_key, 0., 10_000.));
            for _ in 0..30 {
                rt.frame(1. / 60.);
            }
            let card = lookup(&rt, &card_key);
            let canvas = lookup(&rt, &canvas_key);
            assert!(
                canvas.visible[3] > 0.
                    && canvas.visible[1] >= card.visible[1] - 0.1
                    && canvas.visible[1] + canvas.visible[3]
                        <= card.visible[1] + card.visible[3] + 0.1
            );
            let marker = lookup(&rt, &format!("dashboard-map-{id}-marker-0"));
            assert!(
                marker.visible[2] > 0. && marker.visible[3] > 0.,
                "marker should be reachable after scrolling: {marker:?}"
            );
            if height == 300 && !editing {
                let before_x = marker.rect[0];
                let x = canvas.visible[0] + 12.;
                let y = canvas.visible[1] + 8.;
                rt.pointer_down(x, y);
                rt.pointer_move(x + 30., y + 8.);
                rt.frame(1. / 60.);
                let drag = rt
                    .state
                    .database_views
                    .dashboard
                    .map_drag
                    .as_ref()
                    .expect("drag preview");
                assert!((drag.preview.longitude - drag.start.longitude).abs() > 0.001);
                let moved = lookup(&rt, &format!("dashboard-map-{id}-marker-0"));
                assert!(
                    (moved.rect[0] - before_x - 30.).abs() < 1.0,
                    "marker before={before_x} after={:?}",
                    moved.rect
                );
                rt.key(rune::KeyEvent {
                    key: rune::Key::Escape,
                    mods: rune::Mods::default(),
                });
                rt.frame(1. / 60.);
                assert!(rt.state.database_views.dashboard.map_drag.is_none());
                assert!(
                    !rt.state
                        .database_views
                        .dashboard
                        .map_viewports
                        .contains_key(&id)
                );
            }
            drop(rt);
            std::fs::remove_dir_all(path).unwrap();
        }
    }
}

#[test]
fn widget_drag_shows_preview_and_drop_indicator_and_reorders_on_release() {
    let path = std::env::temp_dir().join(format!("moss-dashboard-drag-{}", moss_core::new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    s.new_page(true, None);
    let db = s.tab().unwrap().database.clone().unwrap();
    let db = s
        .store
        .create_view(&db.id, "Dashboard", ViewKind::Dashboard)
        .unwrap();
    let index = db
        .views
        .iter()
        .position(|v| v.kind == ViewKind::Dashboard)
        .unwrap();
    let source = db.views[0].clone();
    s.tabs[s.active].database = Some(db.clone());
    s.tabs[s.active].view = index;
    s.dashboard_add_figure(db.id.clone(), source.id.clone());
    s.dashboard_add_figure(db.id.clone(), source.id.clone());
    let config =
        DashboardConfig::read(&s.tab().unwrap().database.as_ref().unwrap().views[index].config)
            .unwrap();
    let first = config.widgets[0].id.clone();
    let second = config.widgets[1].id.clone();
    s.database_views.dashboard.editing = true;
    let mut rt = Runtime::with_text(
        s,
        surface,
        (1440., 900.),
        Env {
            system_dark: false,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    rt.frame(1. / 60.);
    let first_rect = rt.state.database_views.dashboard.widget_rects[&first];
    let second_rect = rt.state.database_views.dashboard.widget_rects[&second];
    let start_x = first_rect[0] + 40.;
    let start_y = first_rect[1] + 60.;
    let drop_x = second_rect[0] + second_rect[2] * 0.75;
    let drop_y = second_rect[1] + 60.;

    rt.pointer_down(start_x, start_y);
    rt.pointer_move(drop_x, drop_y);
    rt.frame(1. / 60.);
    assert!(
        rt.find("dashboard-drag-preview").is_some(),
        "expected floating drag preview while dragging widget"
    );
    assert!(
        rt.find(&format!("dashboard-drop-{second}")).is_some(),
        "expected blue drop bar on target widget"
    );
    rt.pointer_up(drop_x, drop_y);
    rt.frame(1. / 60.);

    let reordered = DashboardConfig::read(
        &rt.state.tab().unwrap().database.as_ref().unwrap().views[index].config,
    )
    .unwrap();
    assert_eq!(reordered.widgets[0].id, second);
    assert_eq!(reordered.widgets[1].id, first);
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn intuitive_dashboard_filter_auto_selects_toggles_and_shows_widget_badge() {
    let path =
        std::env::temp_dir().join(format!("moss-dashboard-filter-ux-{}", moss_core::new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    s.new_page(true, None);
    let db = s.tab().unwrap().database.clone().unwrap();
    let db = s
        .store
        .add_property(&db.id, "Class", moss_core::PropertyKind::Select)
        .unwrap();
    let db = s
        .store
        .add_property(&db.id, "Tags", moss_core::PropertyKind::MultiSelect)
        .unwrap();
    let db = s
        .store
        .create_view(&db.id, "Dashboard", ViewKind::Dashboard)
        .unwrap();
    let index = db
        .views
        .iter()
        .position(|v| v.kind == ViewKind::Dashboard)
        .unwrap();
    let source = db.views[0].clone();
    s.tabs[s.active].database = Some(db.clone());
    s.tabs[s.active].view = index;
    s.dashboard_add_figure(db.id.clone(), source.id.clone());
    let config =
        DashboardConfig::read(&s.tab().unwrap().database.as_ref().unwrap().views[index].config)
            .unwrap();
    let widget_id = config.widgets[0].id.clone();
    s.database_views.dashboard.widgets.insert(
        widget_id.clone(),
        Ok(WidgetData {
            database: db.clone(),
            view: source.clone(),
            records: Vec::new(),
            has_more: false,
            chart: None,
            map: None,
            map_base: None,
        }),
    );

    // 1. Opening global filter auto-selects top categorical/tag field (Tags before Class).
    s.dashboard_open_filter(None);
    assert!(s.database_views.dashboard.filtering);
    assert_eq!(
        s.database_views
            .dashboard
            .filter_property
            .as_ref()
            .map(|(n, _)| n.as_str()),
        Some("Tags")
    );

    // 2. Toggle MultiSelect tag ON, verify panel stays open & filter saved, then toggle OFF.
    s.dashboard_toggle_filter_value("Taxable");
    assert!(s.database_views.dashboard.filtering);
    let cfg =
        DashboardConfig::read(&s.tab().unwrap().database.as_ref().unwrap().views[index].config)
            .unwrap();
    assert_eq!(cfg.global_filters.len(), 1);
    assert_eq!(cfg.global_filters[0].property_name, "Tags");
    assert_eq!(cfg.global_filters[0].value, serde_json::json!("Taxable"));

    s.dashboard_toggle_filter_value("Taxable");
    let cfg =
        DashboardConfig::read(&s.tab().unwrap().database.as_ref().unwrap().views[index].config)
            .unwrap();
    assert!(cfg.global_filters.is_empty());

    // 3. Single-choice Select replaces previous option instead of stacking impossible AND rules.
    s.database_views.dashboard.filter_property =
        Some(("Class".into(), moss_core::PropertyKind::Select));
    s.dashboard_toggle_filter_value("Asset");
    s.dashboard_toggle_filter_value("Liability");
    let cfg =
        DashboardConfig::read(&s.tab().unwrap().database.as_ref().unwrap().views[index].config)
            .unwrap();
    assert_eq!(cfg.global_filters.len(), 1);
    assert_eq!(cfg.global_filters[0].value, serde_json::json!("Liability"));

    // 4. Clear all global filters in one click.
    s.dashboard_clear_filters();
    let cfg =
        DashboardConfig::read(&s.tab().unwrap().database.as_ref().unwrap().views[index].config)
            .unwrap();
    assert!(cfg.global_filters.is_empty());

    // 5. Per-widget filter renders an inline badge on the widget card header.
    s.dashboard_open_filter(Some(widget_id.clone()));
    s.database_views.dashboard.filter_property =
        Some(("Class".into(), moss_core::PropertyKind::Select));
    s.dashboard_toggle_filter_value("Asset");
    let mut rt = Runtime::with_text(
        s,
        surface,
        (1440., 900.),
        Env {
            system_dark: false,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    assert!(
        rt.find(&format!("dashboard-widget-filter-badge-{widget_id}"))
            .is_some(),
        "expected per-widget active filter badge on card header"
    );
    click(
        &mut rt,
        &format!("dashboard-widget-filter-clear-{widget_id}"),
    );
    let cfg = DashboardConfig::read(
        &rt.state.tab().unwrap().database.as_ref().unwrap().views[index].config,
    )
    .unwrap();
    assert!(cfg.widgets[0].query.is_none());
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn dashboard_expands_past_viewport_and_scrolls_inside_db_body() {
    let path = std::env::temp_dir().join(format!("moss-dashboard-scroll-{}", moss_core::new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    s.new_page(true, None);
    let db = s.tab().unwrap().database.clone().unwrap();
    let db = s
        .store
        .create_view(&db.id, "Dashboard", ViewKind::Dashboard)
        .unwrap();
    let index = db
        .views
        .iter()
        .position(|v| v.kind == ViewKind::Dashboard)
        .unwrap();
    let source = db.views[0].clone();
    s.tabs[s.active].database = Some(db.clone());
    s.tabs[s.active].view = index;
    // Add 6 full-width-ish widgets so total height >> 600px viewport
    for _ in 0..6 {
        s.dashboard_add_figure(db.id.clone(), source.id.clone());
    }
    let config =
        DashboardConfig::read(&s.tab().unwrap().database.as_ref().unwrap().views[index].config)
            .unwrap();
    let last_id = config.widgets.last().unwrap().id.clone();
    for w in &config.widgets {
        s.dashboard_set_width(&w.id, 4);
        s.dashboard_set_height(&w.id, 320);
    }
    let mut rt = Runtime::with_text(
        s,
        crate::ui::view,
        (1100., 600.),
        Env {
            system_dark: false,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    rt.frame(1. / 60.);
    let before = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(format!("dashboard-widget-{last_id}").as_str()))
        .unwrap()
        .rect[1];
    rt.update(|_, tx| tx.scroll_to("db-body", 0., 800.));
    for _ in 0..20 {
        rt.frame(1. / 60.);
    }
    let after = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(format!("dashboard-widget-{last_id}").as_str()))
        .unwrap()
        .rect[1];
    assert!(
        after < before - 100.,
        "expected dashboard to scroll inside db-body: before={before}, after={after}"
    );
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}
