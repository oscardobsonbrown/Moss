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
