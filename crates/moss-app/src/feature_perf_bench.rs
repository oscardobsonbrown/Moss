use crate::filter_builder::{Conjunction, FilterNodeDraft};
use crate::state::State;
use moss_core::dashboard::DashboardConfig;
use moss_core::{FilterOp, PropertyKind, ViewKind, new_id};
use rune::{Env, Runtime};
use std::time::{Duration, Instant};

fn bench_median(iters: usize, mut f: impl FnMut()) -> Duration {
    for _ in 0..3 {
        f();
    }
    let mut times = Vec::with_capacity(iters);
    for _ in 0..iters {
        let start = Instant::now();
        f();
        times.push(start.elapsed());
    }
    times.sort();
    times[times.len() / 2]
}

fn drive_dashboard_to_idle(rt: &mut Runtime<State>, expected_widgets: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        rt.update(|s, tx| {
            crate::dashboard_view::poll(s, 0., tx);
        });
        if rt.state.database_views.dashboard.widgets.len() >= expected_widgets
            && rt
                .state
                .database_views
                .dashboard
                .widgets
                .values()
                .all(|v| v.is_ok())
            && !rt.state.database_views.dashboard.is_loading()
        {
            break;
        }
        std::thread::yield_now();
    }
}

#[test]
#[ignore]
fn bench_moss_app_features() {
    let path = std::env::temp_dir().join(format!("moss-feature-perf-{}", new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    let finance_page = s
        .store
        .create_finance_suite(&s.workspace.id, None, "Finance")
        .unwrap();
    s.refresh_pages();
    s.open_page(&finance_page.id, false);

    let mut rt = Runtime::with_text(
        s,
        crate::ui::view,
        (1440., 900.),
        Env {
            system_dark: true,
            scale: 2.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    drive_dashboard_to_idle(&mut rt, 8);
    rt.frame(1. / 60.);
    assert!(rt.state.database_views.dashboard.widgets.len() >= 8);

    // 1. Full 8-widget dashboard cold reload from SQLite
    let d_dash_reload = bench_median(10, || {
        rt.state.database_views.dashboard.force_reload_for_bench();
        drive_dashboard_to_idle(&mut rt, 8);
    });

    // 2. Dashboard layout mutation (width resize + poll settle)
    let first_widget_id = {
        let tab = rt.state.tab().unwrap();
        let db = tab.database.as_ref().unwrap();
        let cfg = DashboardConfig::read(&db.views[tab.view].config).unwrap();
        cfg.widgets[0].id.clone()
    };
    let mut toggle = false;
    let d_dash_layout_mut = bench_median(15, || {
        toggle = !toggle;
        rt.state
            .dashboard_set_width(&first_widget_id, if toggle { 2 } else { 1 });
        drive_dashboard_to_idle(&mut rt, 8);
    });

    // 3. Dashboard idle poll tick (runs on every animation frame!)
    let d_dash_idle_poll = bench_median(50, || {
        for _ in 0..200 {
            rt.update(|s, tx| {
                let changed = crate::dashboard_view::poll(s, 0., tx);
                std::hint::black_box(changed);
            });
        }
    });

    // 4. Dashboard global filter fields scan (200x)
    let d_filter_fields = bench_median(50, || {
        for _ in 0..200 {
            let fields = crate::filter_builder::dashboard_global_filter_fields(&rt.state);
            std::hint::black_box(fields);
        }
    });

    // 5. Full 8-widget Finance dashboard frame build + layout in Rune
    rt.frame(1. / 60.);
    let d_dash_frame = bench_median(60, || {
        rt.invalidate();
        rt.frame(1. / 60.);
    });

    // 6. Airtable Filter Builder frame build + layout (4 conditions + nested Or group)
    rt.state
        .open_filter_builder(Some("db-filter-builder".into()));
    let root_id = rt.state.filter_builder.as_ref().unwrap().root.id.clone();
    rt.state.filter_builder_add_condition(&root_id);
    rt.state.filter_builder_add_condition(&root_id);
    rt.state.filter_builder_add_group(&root_id);
    if let Some(FilterNodeDraft::Group(g)) =
        rt.state.filter_builder.as_ref().unwrap().root.items.last()
    {
        let gid = g.id.clone();
        rt.state.filter_builder_add_condition(&gid);
    }
    rt.state
        .filter_builder_set_conjunction(&root_id, Conjunction::Any);
    rt.frame(1. / 60.);
    let d_filter_frame = bench_median(60, || {
        rt.invalidate();
        rt.frame(1. / 60.);
    });
    rt.state.close_filter_builder();

    // 7. Yahoo Finance JSON quote parsing batch (500 parses)
    let sample_yahoo = br#"{"chart":{"result":[{"meta":{"regularMarketPrice":248.73,"currency":"USD","symbol":"AAPL"}}],"error":null}}"#;
    let d_quote_parse = bench_median(50, || {
        for _ in 0..500 {
            let p = crate::live_quotes::parse_yahoo_chart_price(sample_yahoo);
            std::hint::black_box(p);
        }
    });

    let tab = rt.state.tab().unwrap();
    let db = tab.database.as_ref().unwrap();
    assert_eq!(db.views[tab.view].kind, ViewKind::Dashboard);
    let _ = (FilterOp::Eq, PropertyKind::MultiSelect);

    println!("=== MOSS-APP BENCHMARKS (median) ===");
    println!(
        "app_dashboard_full_reload      : {:>8.2} ms",
        d_dash_reload.as_secs_f64() * 1e3
    );
    println!(
        "app_dashboard_layout_mutation  : {:>8.2} ms",
        d_dash_layout_mut.as_secs_f64() * 1e3
    );
    println!(
        "app_dashboard_idle_poll_200x   : {:>8.2} us",
        d_dash_idle_poll.as_secs_f64() * 1e6
    );
    println!(
        "app_filter_fields_scan_200x    : {:>8.2} us",
        d_filter_fields.as_secs_f64() * 1e6
    );
    println!(
        "app_dashboard_frame_render     : {:>8.2} us",
        d_dash_frame.as_secs_f64() * 1e6
    );
    println!(
        "app_filter_builder_frame       : {:>8.2} us",
        d_filter_frame.as_secs_f64() * 1e6
    );
    println!(
        "app_quote_parse_500x           : {:>8.2} us",
        d_quote_parse.as_secs_f64() * 1e6
    );

    drop(rt);
    let _ = std::fs::remove_dir_all(path);
}

fn drive_graph_blocks_to_idle(rt: &mut Runtime<State>, expected_entries: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        rt.update(|s, tx| {
            crate::graph_block::poll(s, 0., tx);
        });
        if rt.state.graph_block.entries.len() >= expected_entries
            && !rt.state.graph_block.is_loading()
        {
            for (k, v) in &rt.state.graph_block.entries {
                if let Err(err) = v {
                    panic!("graph block {k} failed to load: {err}");
                }
            }
            return;
        }
        std::thread::yield_now();
    }
    panic!(
        "timed out waiting for graph blocks: loaded={}, loading={}",
        rt.state.graph_block.entries.len(),
        rt.state.graph_block.is_loading()
    );
}

#[test]
#[ignore]
fn bench_graph_blocks_performance() {
    use moss_core::{
        Block, BlockKind, PageKind,
        chart::{Aggregate, ChartType},
        graph::{GraphBlock, GraphSource, simple_table_projection},
        simple_table::SimpleTable,
    };

    let path = std::env::temp_dir().join(format!("moss-graph-perf-{}", new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    let _finance_page = s
        .store
        .create_finance_suite(&s.workspace.id, None, "Finance")
        .unwrap();
    let dbs: Vec<_> = s
        .store
        .search_relation_databases(&s.workspace.id, "", 50)
        .unwrap()
        .into_iter()
        .filter(|db| db.views.iter().any(|v| v.kind == ViewKind::Table))
        .collect();
    assert!(dbs.len() >= 2, "finance suite should seed table databases");

    // Create a 200-block non-Graph page to test switching and zero-overhead idle poll
    let plain_page = s
        .store
        .create_page(
            &s.workspace.id,
            None,
            "Long Document",
            "",
            PageKind::Document,
        )
        .unwrap();
    let plain_blocks: Vec<Block> = (0..200)
        .map(|i| Block::paragraph(&plain_page.id, &format!("Paragraph block {i} text."), i))
        .collect();
    s.store.save_blocks(&plain_page.id, &plain_blocks).unwrap();

    // Create a Graph page with 4 live Database-backed Graph cards in a 2x2 grid + a 200-row SimpleTable
    let graph_page = s
        .store
        .create_page(
            &s.workspace.id,
            None,
            "Metrics Overview",
            "",
            PageKind::Document,
        )
        .unwrap();

    let mut table_rows = Vec::with_capacity(200);
    table_rows.push(vec!["Category".into(), "Amount".into()]);
    for i in 0..199 {
        table_rows.push(vec![
            format!("Bucket {}", i % 8),
            format!("${:.2}", (i as f64 + 1.0) * 12.5),
        ]);
    }
    let big_table = SimpleTable {
        version: 1,
        header_row: true,
        header_column: false,
        rows: table_rows,
    };
    let mut table_block = Block::paragraph(&graph_page.id, "", 4);
    table_block.kind = BlockKind::SimpleTable;
    big_table.write(&mut table_block).unwrap();

    let chart_kinds = [
        ChartType::VerticalBar,
        ChartType::Line,
        ChartType::Donut,
        ChartType::Number,
    ];
    let mut graph_blocks = Vec::new();
    for (idx, kind) in chart_kinds.iter().enumerate() {
        let db = &dbs[idx % dbs.len()];
        let mut block = Block::paragraph(&graph_page.id, "", idx as i64);
        block.kind = BlockKind::Graph;
        let mut g = GraphBlock::default();
        let table_view = db.views.iter().find(|v| v.kind == ViewKind::Table);
        g.source = Some(GraphSource::Database {
            database_id: db.id.clone(),
            view_id: table_view.map(|v| v.id.clone()),
        });
        g.chart = moss_core::graph::default_chart_for_database(db, table_view);
        g.chart.kind = *kind;
        g.write(&mut block).unwrap();
        graph_blocks.push(block);
    }
    let ids: Vec<String> = graph_blocks.iter().map(|b| b.id.clone()).collect();
    let mut all_blocks = graph_blocks;
    all_blocks.push(table_block);
    s.store.save_blocks(&graph_page.id, &all_blocks).unwrap();
    s.refresh_pages();

    // Arrange 4 Graph cards into a 2x2 compact grid
    s.open_page(&graph_page.id, false);
    assert!(s.move_editor_block(
        &ids[1],
        &crate::editor_drag::Target {
            id: ids[0].clone(),
            side: crate::editor_drag::Side::Right,
        }
    ));
    assert!(s.move_editor_block(
        &ids[2],
        &crate::editor_drag::Target {
            id: ids[0].clone(),
            side: crate::editor_drag::Side::After,
        }
    ));
    assert!(s.move_editor_block(
        &ids[3],
        &crate::editor_drag::Target {
            id: ids[1].clone(),
            side: crate::editor_drag::Side::After,
        }
    ));

    let mut rt = Runtime::with_text(
        s,
        crate::ui::view,
        (1440., 900.),
        Env {
            system_dark: true,
            scale: 2.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.frame(0.);
    drive_graph_blocks_to_idle(&mut rt, 4);
    rt.frame(1. / 60.);
    assert_eq!(rt.state.graph_block.entries.len(), 4);

    // 1. Open Graph page (disk read + state setup)
    let d_open_only = bench_median(25, || {
        rt.state.open_page(&plain_page.id, false);
        let start = Instant::now();
        rt.state.open_page(&graph_page.id, false);
        std::hint::black_box(start.elapsed());
    });
    let mut open_samples = Vec::with_capacity(25);
    let mut open_frame_samples = Vec::with_capacity(25);
    for i in 0..25 {
        rt.state.open_page(&plain_page.id, false);
        rt.frame(i as f64 * 0.05);
        let t0 = Instant::now();
        rt.state.open_page(&graph_page.id, false);
        open_samples.push(t0.elapsed());
        rt.invalidate();
        rt.frame(i as f64 * 0.05 + 0.016);
        open_frame_samples.push(t0.elapsed());
    }
    open_samples.sort();
    open_frame_samples.sort();
    let d_graph_open_disk = open_samples[open_samples.len() / 2];
    let d_graph_open_frame = open_frame_samples[open_frame_samples.len() / 2];
    let _ = d_open_only;

    // Settle Graph background worker before idle + frame benchmarks
    drive_graph_blocks_to_idle(&mut rt, 4);
    rt.frame(2.0);

    // 2. Full 4-Graph background reload from SQLite
    let d_graph_reload = bench_median(15, || {
        rt.state.graph_block.force_reload_for_bench();
        drive_graph_blocks_to_idle(&mut rt, 4);
    });

    // 3. Idle poll tick on 4-Graph page (200x)
    let d_graph_idle_poll = bench_median(50, || {
        for _ in 0..200 {
            rt.update(|s, tx| {
                let changed = crate::graph_block::poll(s, 0., tx);
                std::hint::black_box(changed);
            });
        }
    });

    // 4. Full Rune frame build + layout with 4 live Graph cards in a 2x2 grid at 2x Retina
    let d_graph_frame = bench_median(60, || {
        rt.invalidate();
        rt.frame(2.1);
    });

    // 5. Idle poll tick on a 200-block non-Graph page (200x)
    rt.state.open_page(&plain_page.id, false);
    rt.update(|s, tx| {
        crate::graph_block::poll(s, 0., tx);
    });
    let d_plain_idle_poll = bench_median(50, || {
        for _ in 0..200 {
            rt.update(|s, tx| {
                let changed = crate::graph_block::poll(s, 0., tx);
                std::hint::black_box(changed);
            });
        }
    });

    // 6. SimpleTable 200-row projection (100x)
    let mut table_cfg = moss_core::graph::default_chart_for_simple_table(&big_table);
    table_cfg.aggregation = Aggregate::Sum;
    let d_simple_table_proj = bench_median(50, || {
        for _ in 0..100 {
            let proj = simple_table_projection(&big_table, &table_cfg).unwrap();
            std::hint::black_box(proj);
        }
    });

    println!("=== GRAPH BLOCK BENCHMARKS (median, release feature-off) ===");
    println!(
        "graph_page_open_disk           : {:>8.3} ms  (budget < 8.800 ms)",
        d_graph_open_disk.as_secs_f64() * 1e3
    );
    println!(
        "graph_page_open_plus_1st_frame : {:>8.3} ms  (budget < 8.800 ms)",
        d_graph_open_frame.as_secs_f64() * 1e3
    );
    println!(
        "graph_4_cards_bg_reload        : {:>8.3} ms",
        d_graph_reload.as_secs_f64() * 1e3
    );
    println!(
        "graph_page_idle_poll_200x      : {:>8.2} us",
        d_graph_idle_poll.as_secs_f64() * 1e6
    );
    println!(
        "plain_200blk_idle_poll_200x    : {:>8.2} us",
        d_plain_idle_poll.as_secs_f64() * 1e6
    );
    println!(
        "graph_4_cards_2x2_frame_render : {:>8.2} us",
        d_graph_frame.as_secs_f64() * 1e6
    );
    println!(
        "graph_simple_table_200r_100x   : {:>8.2} us",
        d_simple_table_proj.as_secs_f64() * 1e6
    );

    assert!(
        d_graph_open_frame.as_secs_f64() * 1e3 < 8.8,
        "graph page open + first frame exceeded 8.8ms budget: {:.3}ms",
        d_graph_open_frame.as_secs_f64() * 1e3
    );

    drop(rt);
    let _ = std::fs::remove_dir_all(path);
}
