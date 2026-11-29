use super::*;
use moss_core::{
    Database, DatabaseView, Property, PropertyKind, RecordQuery, ViewKind,
    chart::{Aggregate, ChartType},
    graph::{GraphBlock, GraphCardStyle, GraphPalette, GraphSource},
    new_id,
    simple_table::SimpleTable,
};
use serde_json::json;
use std::collections::BTreeMap;

fn pump_graph_worker(rt: &mut Runtime<State>, clock: &mut f64) {
    for _ in 0..80 {
        *clock += 0.025;
        rt.frame(*clock);
        if !rt.state.graph_block.is_loading() {
            *clock += 0.025;
            rt.frame(*clock);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn slash_graph_uses_compact_source_card_and_notion_popover_on_small_windows() {
    let (mut s, path) = fixture();
    let status_id = new_id();
    let amount_id = new_id();
    let view_id = new_id();
    let db_def = Database {
        id: new_id(),
        page_id: String::new(),
        name: "Budget".into(),
        properties: vec![
            Property {
                id: new_id(),
                name: "Item".into(),
                kind: PropertyKind::Title,
                config: json!({}),
            },
            Property {
                id: status_id.clone(),
                name: "Category".into(),
                kind: PropertyKind::Select,
                config: json!({"options": [{"name": "Food"}, {"name": "Travel"}]}),
            },
            Property {
                id: amount_id.clone(),
                name: "Amount".into(),
                kind: PropertyKind::Number,
                config: json!({"number_format": "currency"}),
            },
        ],
        views: vec![DatabaseView {
            id: view_id.clone(),
            name: "Main Table".into(),
            kind: ViewKind::Table,
            query: RecordQuery::default(),
            config: json!({}),
        }],
    };
    let db_page = s
        .store
        .create_database_page(&s.workspace.id, None, "Budget", "", db_def)
        .unwrap();
    let db = s.store.get_database_by_page(&db_page.id).unwrap().unwrap();
    s.store
        .create_record(
            &db.id,
            "Groceries",
            &BTreeMap::from([
                (status_id.clone(), json!("Food")),
                (amount_id.clone(), json!(120)),
            ]),
        )
        .unwrap();
    s.store
        .create_record(
            &db.id,
            "Flight",
            &BTreeMap::from([
                (status_id.clone(), json!("Travel")),
                (amount_id.clone(), json!(450)),
            ]),
        )
        .unwrap();

    s.new_page(false, None);
    let page = s.tab().unwrap().page.id.clone();
    let id = s.tab().unwrap().blocks[0].block.id.clone();

    // Small minimum-sized desktop window to verify anchored popover fits without scrolling
    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (880., 640.),
        Env {
            system_dark: false,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.on_key = Some(key);
    rt.poll = Some(crate::poll);
    let mut clock = 0.0;
    rt.frame(clock);

    // Insert Graph via /graph slash command -> compact 1-step source card appears directly
    click(&mut rt, &format!("block-input-{id}"));
    press(&mut rt, Key::Text("/".into()));
    press(&mut rt, Key::Text("graph".into()));
    press(&mut rt, Key::Enter);

    assert_eq!(
        rt.state.tab().unwrap().blocks[0].block.kind,
        BlockKind::Graph
    );
    assert!(rt.find(&format!("graph-source-search-{id}")).is_some());
    assert!(rt.find(&format!("graph-settings-panel-{id}")).is_none());

    // Wait for workspace database candidates to load in the compact source card
    pump_graph_worker(&mut rt, &mut clock);
    assert!(rt.find(&format!("graph-source-view-{view_id}")).is_some());

    // 1 click links to Budget Main Table and morphs immediately into the live chart card
    click(&mut rt, &format!("graph-source-view-{view_id}"));
    pump_graph_worker(&mut rt, &mut clock);
    assert!(
        rt.find(&format!("graph-chart-{id}-bars-vertical"))
            .is_some()
    );

    // Inline click-to-edit title directly on the card header
    click(&mut rt, &format!("graph-title-{id}"));
    assert!(rt.find(&format!("graph-inline-title-{id}")).is_some());
    press(&mut rt, Key::Text("Spend Breakdown".into()));
    press(&mut rt, Key::Enter);
    clock += 0.05;
    rt.frame(clock);

    // Move pointer outside the card: both header action buttons stay hidden until hover
    rt.pointer_move(10., 10.);
    clock += 0.05;
    rt.frame(clock);
    let open_btn = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(format!("graph-open-source-{id}").as_str()))
        .expect("open source button");
    let edit_btn = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(format!("graph-settings-{id}").as_str()))
        .expect("edit graph button");
    assert!(open_btn.opacity < 0.01);
    assert!(edit_btn.opacity < 0.01);

    // Hovering the graph card reveals both icon buttons
    let (card_x, card_y) = rt.find(&format!("graph-card-{id}")).unwrap();
    rt.pointer_move(card_x, card_y);
    clock += 0.05;
    rt.frame(clock);
    let open_btn = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(format!("graph-open-source-{id}").as_str()))
        .expect("open source button");
    let edit_btn = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(format!("graph-settings-{id}").as_str()))
        .expect("edit graph button");
    assert!(open_btn.opacity > 0.99);
    assert!(edit_btn.opacity > 0.99);

    // Open Notion-style anchored popover via Edit icon button
    click(&mut rt, &format!("graph-settings-{id}"));
    clock += 0.05;
    rt.frame(clock);
    assert!(rt.find(&format!("graph-settings-panel-{id}")).is_some());

    // Switch type to Donut using icon segmented control
    click(&mut rt, &format!("graph-type-donut-{id}"));
    pump_graph_worker(&mut rt, &mut clock);
    assert!(rt.find(&format!("graph-chart-{id}-donut")).is_some());

    // Drill into Measure sub-page, pick Sum, then pick Amount
    click(&mut rt, &format!("graph-row-measure-{id}"));
    click(&mut rt, &format!("graph-calc-sum-{id}"));
    click(&mut rt, &format!("graph-value-{amount_id}-{id}"));
    pump_graph_worker(&mut rt, &mut clock);

    // Switch to Style tab inside popover and customize card, palette, height, and legend
    click(&mut rt, &format!("graph-tab-style-{id}"));
    click(&mut rt, &format!("graph-card-style-outline-{id}"));
    click(&mut rt, &format!("graph-palette-emerald-{id}"));
    click(&mut rt, &format!("graph-height-preset-L-{id}"));
    click(&mut rt, &format!("graph-toggle-legend-{id}"));
    clock += 0.05;
    rt.frame(clock);

    // Verify full persistence in SQLite store
    let saved = rt.state.store.get_blocks(&page).unwrap();
    let graph = GraphBlock::read(&saved[0]).unwrap();
    assert_eq!(
        graph.source,
        Some(GraphSource::Database {
            database_id: db.id.clone(),
            view_id: Some(view_id),
        })
    );
    assert_eq!(graph.chart.kind, ChartType::Donut);
    assert_eq!(graph.chart.aggregation, Aggregate::Sum);
    assert_eq!(
        graph.chart.value_property_id.as_deref(),
        Some(amount_id.as_str())
    );
    assert_eq!(graph.title.as_deref(), Some("Spend Breakdown"));
    assert_eq!(graph.style.card, GraphCardStyle::Outline);
    assert_eq!(graph.style.palette, GraphPalette::Emerald);
    assert!(!graph.style.show_legend);
    assert_eq!(graph.height, 380);

    // Escape closes the popover cleanly
    press(&mut rt, Key::Escape);
    assert!(rt.state.graph_block.settings.is_none());
    assert!(rt.find(&format!("graph-settings-panel-{id}")).is_none());

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn graph_links_to_simple_table_on_same_page_and_updates_live() {
    let (mut s, path) = fixture();
    let created = s
        .store
        .create_page(
            &s.workspace.id,
            None,
            "Quarterly Report",
            "",
            moss_core::PageKind::Document,
        )
        .unwrap();
    let page = created.id;

    let mut table_block = moss_core::Block::paragraph(&page, "", 0);
    table_block.kind = BlockKind::SimpleTable;
    let table_id = table_block.id.clone();
    SimpleTable {
        version: 1,
        header_row: true,
        header_column: false,
        rows: vec![
            vec!["Quarter".into(), "Sales".into()],
            vec!["Q1".into(), "$100".into()],
            vec!["Q2".into(), "$250".into()],
        ],
    }
    .write(&mut table_block)
    .unwrap();

    let mut graph_block = moss_core::Block::paragraph(&page, "", 1);
    graph_block.kind = BlockKind::Graph;
    let graph_id = graph_block.id.clone();
    s.store
        .save_blocks(&page, &[table_block, graph_block])
        .unwrap();
    s.open_page(&page, false);

    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (960., 700.),
        Env {
            system_dark: true,
            scale: 2.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.on_key = Some(key);
    rt.frame(0.);

    // Compact onboarding source card lists the page's SimpleTable immediately
    assert!(rt.find(&format!("graph-source-table-{table_id}")).is_some());
    click(&mut rt, &format!("graph-source-table-{table_id}"));
    assert!(
        rt.find(&format!("graph-chart-{graph_id}-bars-vertical"))
            .is_some()
    );

    // Hover card to reveal the Edit icon button, then open popover and switch to Number KPI
    let edit_before = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(format!("graph-settings-{graph_id}").as_str()))
        .expect("edit graph button");
    assert!(edit_before.opacity < 0.01);
    let (card_x, card_y) = rt.find(&format!("graph-card-{graph_id}")).unwrap();
    rt.pointer_move(card_x, card_y);
    rt.frame(0.25);
    let edit_after = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(format!("graph-settings-{graph_id}").as_str()))
        .expect("edit graph button");
    assert!(edit_after.opacity > 0.99);

    click(&mut rt, &format!("graph-settings-{graph_id}"));
    rt.frame(0.5);
    click(&mut rt, &format!("graph-type-number-{graph_id}"));
    assert!(rt.find(&format!("graph-chart-{graph_id}-number")).is_some());

    let saved = rt.state.store.get_blocks(&page).unwrap();
    let graph = GraphBlock::read(&saved[1]).unwrap();
    assert_eq!(
        graph.source,
        Some(GraphSource::SimpleTable {
            block_id: table_id.clone(),
        })
    );
    assert_eq!(graph.chart.kind, ChartType::Number);
    assert_eq!(graph.chart.aggregation, Aggregate::Sum);

    // Edit table cell and confirm projection reflects the new total immediately
    rt.state
        .start_simple_table_cell(&page, &table_id, 2, 1, false);
    rt.state.simple_table.input.replace_text("$400");
    assert!(rt.state.finish_simple_table());
    rt.frame(1.0);

    let updated_table = SimpleTable::read(&rt.state.store.get_blocks(&page).unwrap()[0]).unwrap();
    let proj = moss_core::graph::simple_table_projection(&updated_table, &graph.chart).unwrap();
    assert_eq!(proj.points[0].value, Some(500.0));

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn graph_renders_in_record_peek_via_chart_alias_and_escape_steps_back_from_subpage() {
    let (mut s, path) = fixture();
    s.new_page(true, None);
    let db = s.tab().unwrap().database.clone().unwrap();
    let record = s
        .store
        .create_record(&db.id, "Summary", &BTreeMap::new())
        .unwrap();
    s.open_database_record(&db.id, &record.id, "center");
    let block_id = s.record_peek.as_ref().unwrap().blocks[0].block.id.clone();

    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (960., 700.),
        Env {
            system_dark: false,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.on_key = Some(key);
    rt.poll = Some(crate::poll);
    let mut clock = 0.0;
    rt.frame(clock);

    click(&mut rt, &format!("peek-block-{block_id}"));
    press(&mut rt, Key::Text("/".into()));
    press(&mut rt, Key::Text("chart".into()));
    press(&mut rt, Key::Enter);

    assert_eq!(
        rt.state.record_peek.as_ref().unwrap().blocks[0].block.kind,
        BlockKind::Graph
    );
    assert!(rt.find(&format!("graph-card-{block_id}")).is_some());
    pump_graph_worker(&mut rt, &mut clock);

    // Link directly to the database from inside the record peek
    click(&mut rt, &format!("graph-source-db-{}", db.id));
    pump_graph_worker(&mut rt, &mut clock);

    // Open popover, drill into Measure, verify Escape steps back to Main then closes
    click(&mut rt, &format!("graph-settings-{block_id}"));
    clock += 0.1;
    rt.frame(clock);
    click(&mut rt, &format!("graph-row-measure-{block_id}"));
    assert_eq!(
        rt.state.graph_block.settings_page,
        crate::graph_block::GraphPopoverPage::Measure
    );
    press(&mut rt, Key::Escape);
    assert_eq!(
        rt.state.graph_block.settings_page,
        crate::graph_block::GraphPopoverPage::Main
    );
    assert!(rt.state.graph_block.settings.is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.state.graph_block.settings.is_none());

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn side_by_side_and_stacked_graphs_share_equal_horizontal_and_vertical_spacing() {
    let (mut s, path) = fixture();
    let created = s
        .store
        .create_page(
            &s.workspace.id,
            None,
            "Metrics Board",
            "",
            moss_core::PageKind::Document,
        )
        .unwrap();
    let page = created.id;

    let mut table_block = moss_core::Block::paragraph(&page, "", 0);
    table_block.kind = BlockKind::SimpleTable;
    let table_id = table_block.id.clone();
    SimpleTable {
        version: 1,
        header_row: true,
        header_column: false,
        rows: vec![
            vec!["Status".into(), "Count".into()],
            vec!["Done".into(), "2".into()],
            vec!["Open".into(), "4".into()],
        ],
    }
    .write(&mut table_block)
    .unwrap();

    let make_graph = |order: i64| {
        let mut block = moss_core::Block::paragraph(&page, "", order);
        block.kind = BlockKind::Graph;
        let mut graph = GraphBlock::default();
        graph.source = Some(GraphSource::SimpleTable {
            block_id: table_id.clone(),
        });
        graph.chart.kind = ChartType::Number;
        graph.chart.aggregation = Aggregate::Count;
        graph.write(&mut block).unwrap();
        block
    };

    let g1 = make_graph(1);
    let g2 = make_graph(2);
    let g3 = make_graph(3);

    let id1 = g1.id.clone();
    let id2 = g2.id.clone();
    let id3 = g3.id.clone();

    s.store
        .save_blocks(&page, &[table_block, g1, g2, g3])
        .unwrap();
    s.open_page(&page, false);

    // Arrange g1 and g2 side by side, and stack g3 below g1 in column 0
    assert!(s.move_editor_block(
        &id2,
        &crate::editor_drag::Target {
            id: id1.clone(),
            side: crate::editor_drag::Side::Right,
        }
    ));
    assert!(s.move_editor_block(
        &id3,
        &crate::editor_drag::Target {
            id: id1.clone(),
            side: crate::editor_drag::Side::After,
        }
    ));

    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (1100., 900.),
        Env {
            system_dark: true,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.on_key = Some(key);
    rt.frame(0.);

    let r1 = rt.presented(&format!("graph-card-{id1}")).unwrap().0;
    let r2 = rt.presented(&format!("graph-card-{id2}")).unwrap().0;
    let r3 = rt.presented(&format!("graph-card-{id3}")).unwrap().0;

    let horizontal_gap = r2[0] - (r1[0] + r1[2]);
    let vertical_gap = r3[1] - (r1[1] + r1[3]);
    assert!(
        (horizontal_gap - 12.).abs() < 0.5,
        "expected 12px horizontal gap, got {horizontal_gap} (r1={r1:?}, r2={r2:?})"
    );
    assert!(
        (vertical_gap - 12.).abs() < 0.5,
        "expected 12px vertical gap, got {vertical_gap} (r1={r1:?}, r3={r3:?})"
    );
    assert!(
        (horizontal_gap - vertical_gap).abs() < 0.5,
        "horizontal ({horizontal_gap}) and vertical ({vertical_gap}) gaps must match"
    );

    // Left card's Edit button stays unobstructed despite the tight 12px column gap
    let (cx1, cy1) = rt.find(&format!("graph-card-{id1}")).unwrap();
    rt.pointer_move(cx1, cy1);
    rt.frame(0.1);
    click(&mut rt, &format!("graph-settings-{id1}"));
    rt.frame(0.2);
    assert!(rt.find(&format!("graph-settings-panel-{id1}")).is_some());
    press(&mut rt, Key::Escape);
    rt.frame(0.3);

    // Right compact-column card keeps its drag/actions handle inside the card header
    let idx2 = rt
        .state
        .tab()
        .unwrap()
        .blocks
        .iter()
        .position(|b| b.block.id == id2)
        .unwrap();
    let (cx2, cy2) = rt.find(&format!("graph-card-{id2}")).unwrap();
    rt.pointer_move(cx2, cy2);
    rt.frame(0.4);
    let menu2_key = format!("block-menu-{idx2}");
    let menu2 = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(menu2_key.as_str()))
        .expect("compact column graph drag/actions button");
    assert!(menu2.opacity > 0.99);

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}
