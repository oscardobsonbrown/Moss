use super::*;

#[test]
fn sidebar_controls_and_history_work_at_narrow_and_wide_sizes() {
    for dark in [false, true] {
        let (s, path) = fixture();
        let mut rt = Runtime::new(
            s,
            ui::view,
            (850., 700.),
            Env {
                system_dark: dark,
                scale: 1.,
            },
        );
        rt.on_key = Some(key);
        rt.frame(0.);
        for width in [850., 1440.] {
            rt.set_viewport((width, 700.), 1.);
            rt.invalidate();
            rt.frame(1. / 120.);
            let header = rt.presented("sidebar-header").unwrap().0;
            let search = rt.presented("search-button").unwrap().0;
            let tabs = rt.presented("tab-strip").unwrap().0;
            let compose = rt.presented("sidebar-compose").unwrap().0;
            let section_action = rt.presented("sidebar-manage-sections").unwrap().0;
            assert!(header[1] + header[3] <= search[1]);
            assert!(tabs[0] >= search[0] + search[2]);
            assert!(
                (compose[0] + compose[2] / 2. - section_action[0] - section_action[2] / 2.).abs()
                    < 1.
            );
            let collapse = rt.presented("sidebar-collapse").unwrap().0;
            let workspace = rt.presented("workspace-picker").unwrap().0;
            assert!(
                collapse[1] > search[1]
                    && collapse[0] >= workspace[0] + workspace[2]
                    && (collapse[1] + collapse[3] / 2. - (workspace[1] + workspace[3] / 2.)).abs()
                        < 1.,
                "collapse button must sit beside the workspace picker vertically centered: {collapse:?} {workspace:?}"
            );
            assert!(rt.find("settings-button").is_none());
            assert!(rt.find("trash-button").is_none());
            click(&mut rt, "sidebar-collapse");
            assert!(rt.state.sidebar_collapsed());
            assert!(rt.find("sidebar").is_some());
            let expand = rt.presented("sidebar-expand").unwrap().0;
            let collapsed_workspace = rt.presented("workspace-picker").unwrap().0;
            let collapsed_icon = rt.presented("sidebar-workspace-icon").unwrap().0;
            assert!(
                expand[1] > search[1]
                    && expand[1] + expand[3] <= collapsed_workspace[1]
                    && (expand[0] + expand[2] / 2. - (collapsed_icon[0] + collapsed_icon[2] / 2.))
                        .abs()
                        < 1.,
                "expand button must stay above the workspace icon in the collapsed sidebar footer: {expand:?} {collapsed_workspace:?} {collapsed_icon:?}"
            );
            click(&mut rt, "sidebar-expand");
            assert!(rt.find("sidebar").is_some());
        }
        let first = rt.state.tab().unwrap().page.id.clone();
        click(&mut rt, "sidebar-compose");
        let second = rt.state.tab().unwrap().page.id.clone();
        assert_ne!(first, second);
        click(&mut rt, "history-back");
        assert_eq!(rt.state.tab().unwrap().page.id, first);
        click(&mut rt, "history-forward");
        assert_eq!(rt.state.tab().unwrap().page.id, second);
        drop(rt);
        std::fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn breadcrumbs_show_ancestor_levels_collapse_middle_and_navigate() {
    let (mut s, path) = fixture();
    let ws = s.workspace.id.clone();
    let root = s
        .store
        .create_page(&ws, None, "Work", "🏢", PageKind::Document)
        .unwrap();
    let q4 = s
        .store
        .create_page(&ws, Some(&root.id), "Q4 Plan", "🗓️", PageKind::Document)
        .unwrap();
    let launch = s
        .store
        .create_page(&ws, Some(&q4.id), "Launch", "🚀", PageKind::Document)
        .unwrap();
    let db = Database {
        id: new_id(),
        page_id: String::new(),
        name: "Tasks".into(),
        properties: vec![Property {
            id: "title".into(),
            name: "Name".into(),
            kind: PropertyKind::Title,
            config: serde_json::json!({}),
        }],
        views: vec![],
    };
    let db_page = s
        .store
        .create_database_page(&ws, Some(&launch.id), "Tasks", "", db.clone())
        .unwrap();
    let record = s
        .store
        .create_record(&db.id, "Ship v1", &Default::default())
        .unwrap();
    let record_page = s.store.ensure_record_page(&record.id).unwrap();
    s.refresh_pages();

    let mut rt = Runtime::new(s, ui::view, (1100., 720.), Env::new(true, 1.));
    rt.on_key = Some(key);
    rt.frame(0.);

    // Root page shows no ancestor crumbs or overflow button.
    rt.state.open_page(&root.id, false);
    rt.invalidate();
    rt.frame(1. / 60.);
    assert!(
        rt.find(&format!("breadcrumb-ancestor-{}", root.id))
            .is_none()
    );
    assert!(rt.find("breadcrumb-overflow").is_none());

    // 3-level page shows both ancestors directly (no overflow).
    rt.state.open_page(&launch.id, false);
    rt.invalidate();
    rt.frame(1. / 60.);
    assert!(
        rt.find(&format!("breadcrumb-ancestor-{}", root.id))
            .is_some()
    );
    assert!(rt.find(&format!("breadcrumb-ancestor-{}", q4.id)).is_some());
    assert!(rt.find("breadcrumb-overflow").is_none());

    // Clicking an ancestor navigates to it and Back returns to Launch.
    click(&mut rt, &format!("breadcrumb-ancestor-{}", q4.id));
    assert_eq!(rt.state.tab().unwrap().page.id, q4.id);
    click(&mut rt, "history-back");
    assert_eq!(rt.state.tab().unwrap().page.id, launch.id);

    // 5-level database record page collapses middle levels into breadcrumb-overflow.
    rt.state.open_page(&record_page.id, false);
    rt.invalidate();
    rt.frame(1. / 60.);
    assert!(
        rt.find(&format!("breadcrumb-ancestor-{}", root.id))
            .is_some()
    );
    assert!(rt.find("breadcrumb-overflow").is_some());
    assert!(
        rt.find(&format!("breadcrumb-ancestor-{}", db_page.id))
            .is_some()
    );
    assert!(rt.find(&format!("breadcrumb-ancestor-{}", q4.id)).is_none());
    assert!(
        rt.find(&format!("breadcrumb-ancestor-{}", launch.id))
            .is_none()
    );

    // Opening the overflow popup lists the middle levels and navigates on click.
    click(&mut rt, "breadcrumb-overflow");
    rt.frame(1. / 60.);
    assert_eq!(rt.state.modal, Some(state::Modal::BreadcrumbOverflow));
    assert!(
        rt.find(&format!("breadcrumb-overflow-item-{}", q4.id))
            .is_some()
    );
    assert!(
        rt.find(&format!("breadcrumb-overflow-item-{}", launch.id))
            .is_some()
    );
    click(&mut rt, &format!("breadcrumb-overflow-item-{}", q4.id));
    assert_eq!(rt.state.tab().unwrap().page.id, q4.id);
    assert!(rt.state.modal.is_none());

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn breadcrumbs_update_live_on_ancestor_rename_icon_change_and_reparent() {
    let (mut s, path) = fixture();
    let ws = s.workspace.id.clone();
    let root = s
        .store
        .create_page(&ws, None, "Original Root", "", PageKind::Document)
        .unwrap();
    let other_root = s
        .store
        .create_page(&ws, None, "Other Root", "🌿", PageKind::Document)
        .unwrap();
    let child = s
        .store
        .create_page(&ws, Some(&root.id), "Child", "", PageKind::Document)
        .unwrap();
    s.refresh_pages();

    s.open_page(&root.id, false);
    s.open_page(&child.id, true);
    let child_tab = s.active;
    assert_eq!(s.tabs[child_tab].ancestors.len(), 1);
    assert_eq!(s.tabs[child_tab].ancestors[0].title, "Original Root");

    // Rename root in its own tab -> child tab's breadcrumb updates live.
    s.open_page(&root.id, false);
    s.tabs[s.active].title.replace_text("Renamed Root");
    s.save_title();
    assert_eq!(s.tabs[child_tab].ancestors[0].title, "Renamed Root");

    // Change root's icon -> child tab's breadcrumb updates live.
    let mut updated = s.store.get_page(&root.id).unwrap().unwrap();
    updated.icon = "⭐".into();
    s.propagate_page_icon(updated);
    assert_eq!(s.tabs[child_tab].ancestors[0].icon, "⭐");

    // Reparent child under other_root -> child tab's ancestors refresh live.
    assert!(s.reparent_sidebar_page(&child.id, Some(&other_root.id), None));
    assert_eq!(s.tabs[child_tab].ancestors.len(), 1);
    assert_eq!(s.tabs[child_tab].ancestors[0].id, other_root.id);
    assert_eq!(s.tabs[child_tab].ancestors[0].title, "Other Root");

    drop(s);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn toolbar_breadcrumb_and_top_level_page_keep_identical_icon_and_title_spacing() {
    let (mut s, path) = fixture();
    let ws = s.workspace.id.clone();
    let root = s
        .store
        .create_page(&ws, None, "Command Centre", "🕹️", PageKind::Document)
        .unwrap();
    let child = s
        .store
        .create_page(&ws, Some(&root.id), "Pegasus", "🦄", PageKind::Document)
        .unwrap();
    s.refresh_pages();

    let mut rt = Runtime::new(s, ui::view, (1100., 720.), Env::new(false, 1.));
    rt.on_key = Some(key);
    rt.frame(0.);

    // Top-level page: measure icon center X, title start X, and back button center X.
    rt.state.open_page(&root.id, false);
    rt.invalidate();
    rt.frame(1. / 60.);
    let back = rt.presented("history-back").unwrap().0;
    let back_cx = back[0] + back[2] * 0.5;
    let top_icon = rt
        .presented(&format!("page-toolbar-icon-{}", root.id))
        .unwrap()
        .0;
    let top_title = rt
        .presented(&format!("page-toolbar-title-{}", root.id))
        .unwrap()
        .0;
    let top_icon_cx = top_icon[0] + top_icon[2] * 0.5;
    assert!(
        (top_icon_cx - back_cx).abs() < 0.5,
        "icon center must align with back arrow: top={top_icon_cx} back={back_cx}"
    );

    // Nested child page: ancestor Command Centre must stay at the exact same X,
    // and current page Pegasus must use the exact same icon-center-to-title distance.
    rt.state.open_page(&child.id, false);
    rt.invalidate();
    rt.frame(1. / 60.);
    let anc_icon = rt
        .presented(&format!("breadcrumb-ancestor-icon-{}", root.id))
        .unwrap()
        .0;
    let anc_title = rt
        .presented(&format!("breadcrumb-ancestor-title-{}", root.id))
        .unwrap()
        .0;
    let anc_icon_cx = anc_icon[0] + anc_icon[2] * 0.5;

    let cur_icon = rt
        .presented(&format!("page-toolbar-icon-{}", child.id))
        .unwrap()
        .0;
    let cur_title = rt
        .presented(&format!("page-toolbar-title-{}", child.id))
        .unwrap()
        .0;
    let cur_icon_cx = cur_icon[0] + cur_icon[2] * 0.5;

    assert!(
        (top_icon_cx - anc_icon_cx).abs() < 0.5,
        "icon center shifted: top={top_icon_cx} anc={anc_icon_cx}"
    );
    assert!(
        (top_title[0] - anc_title[0]).abs() < 0.5,
        "title x shifted: top={} anc={}",
        top_title[0],
        anc_title[0]
    );
    assert!(
        ((cur_title[0] - cur_icon_cx) - (anc_title[0] - anc_icon_cx)).abs() < 0.5,
        "icon-to-title spacing differs: cur={} anc={}",
        cur_title[0] - cur_icon_cx,
        anc_title[0] - anc_icon_cx
    );

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
#[ignore = "renders breadcrumb review PNGs to /tmp/moss-breadcrumb-review"]
fn render_breadcrumb_review_snapshots() {
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer, write_png};
    let out = std::path::Path::new("/tmp/moss-breadcrumb-review");
    std::fs::create_dir_all(out).unwrap();
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let size = (1100u32, 700u32);
    let (mut s, path) = fixture();
    s.prefs.dark = Some(true);
    let ws = s.workspace.id.clone();
    let root = s
        .store
        .create_page(&ws, None, "Work", "🏢", PageKind::Document)
        .unwrap();
    let q4 = s
        .store
        .create_page(&ws, Some(&root.id), "Q4 Plan", "🗓️", PageKind::Document)
        .unwrap();
    let launch = s
        .store
        .create_page(&ws, Some(&q4.id), "Launch", "🚀", PageKind::Document)
        .unwrap();
    let leaf = s
        .store
        .create_page(
            &ws,
            Some(&launch.id),
            "Command Centre",
            "🕹️",
            PageKind::Document,
        )
        .unwrap();
    let mut leaf_saved = s.store.get_page(&leaf.id).unwrap().unwrap();
    leaf_saved.cover = Some(PageCover::Gradient {
        start: "#acc7df".into(),
        end: "#efd3c2".into(),
    });
    s.store.update_page(&leaf_saved).unwrap();
    s.store
        .save_blocks(
            &leaf.id,
            &[moss_core::Block::paragraph(
                &leaf.id,
                "Notes for launch week.",
                0,
            )],
        )
        .unwrap();
    s.refresh_pages();

    let mut rt = Runtime::new(
        s,
        ui::view,
        (size.0 as f32, size.1 as f32),
        Env::new(true, 2.),
    );
    rt.on_key = Some(key);

    // 1) 3-level nested page over no cover (dark mode)
    rt.state.open_page(&launch.id, false);
    rt.state.tabs[rt.state.active].title.focused = false;
    rt.invalidate();
    rt.frame(0.);
    rt.frame(1. / 60.);
    let snap = |rt: &mut Runtime<State>, renderer: &mut Renderer, name: &str| {
        let px = (size.0 * 2, size.1 * 2);
        let target = Offscreen::with_format(&gpu.device, px.0, px.1, OFFSCREEN_FORMAT);
        renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
        renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, px);
        renderer.prepare(
            &gpu.device,
            &gpu.queue,
            &mut rt.text.atlas,
            &rt.instances,
            px,
        );
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        renderer.draw(&mut encoder, &target.view, rt.clear_color());
        target.copy(&mut encoder);
        renderer.submit(&gpu.queue, encoder);
        let rgba = target.read(&gpu.device);
        write_png(&out.join(format!("{name}.png")), px.0, px.1, &rgba).unwrap();
    };
    snap(&mut rt, &mut renderer, "three-levels");

    // 2) 4-level page over Dawn cover with overflow menu open
    rt.state.open_page(&leaf.id, false);
    rt.state.tabs[rt.state.active].title.focused = false;
    rt.invalidate();
    rt.frame(1. / 60.);
    snap(&mut rt, &mut renderer, "cover-collapsed");

    click(&mut rt, "breadcrumb-overflow");
    for _ in 0..12 {
        rt.frame(1. / 60.);
    }
    snap(&mut rt, &mut renderer, "cover-overflow-open");

    drop(rt);
    let _ = std::fs::remove_dir_all(path);
}
