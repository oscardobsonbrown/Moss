use super::*;

fn setup(width: f32, dark: bool, scale: f32, collapsed_sidebar: bool) -> (Runtime<State>, PathBuf) {
    let (mut state, path) = fixture();
    state.set_sidebar_width(280., width);
    if collapsed_sidebar {
        state.toggle_sidebar();
    }
    let mut rt = Runtime::new(
        state,
        ui::view,
        (width, 900.),
        Env {
            system_dark: dark,
            scale,
        },
    );
    rt.on_key = Some(key);
    rt.poll = Some(poll);
    rt.frame(0.);
    (rt, path)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0
}

fn frames(rt: &mut Runtime<State>, count: usize) {
    for _ in 0..count {
        rt.frame(1. / 60.);
    }
}

fn press_cmd_shift_f(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: Mods {
            shift: true,
            cmd: true,
            ..Default::default()
        },
    });
    rt.frame(1. / 120.);
}

#[test]
fn focus_view_lives_in_overflow_menu_hides_all_chrome_and_restores_layout() {
    for collapsed in [false, true] {
        for (dark, scale) in [(false, 1.), (true, 2.)] {
            let (mut rt, path) = setup(1200., dark, scale, collapsed);
            let workspace = rt.state.workspace.id.clone();
            let before_content = rect(&rt, "content");
            assert!(before_content[0] > 0. && before_content[1] > 0.);
            assert!(rt.find("titlebar").is_some());
            assert!(rt.find("page-toolbar").is_some());
            assert!(rt.find("sidebar-surface").is_some());
            assert!(
                rt.find("focus-mode-toggle").is_none(),
                "Focus view must live in the overflow menu, not a standalone toolbar button"
            );

            click(&mut rt, "page-actions");
            frames(&mut rt, 2);
            click(&mut rt, "page-actions-focus-mode");
            frames(&mut rt, 3);
            assert!(rt.state.focus_mode.enabled);
            assert!(rt.state.modal.is_none());
            assert!(rt.find("titlebar").is_none());
            assert!(rt.find("page-toolbar").is_none());
            assert!(rt.find("page-actions").is_none());
            assert!(rt.find("sidebar-surface").is_none());
            assert!(rt.find("sidebar-resize").is_none());
            assert_eq!(rect(&rt, "content"), [0., 0., 1200., 900.]);
            assert_eq!(rt.state.sidebar_collapsed(), collapsed);
            assert_eq!(rt.state.prefs.sidebar_widths[&workspace], 280.);

            press_cmd_shift_f(&mut rt);
            frames(&mut rt, 3);
            assert!(!rt.state.focus_mode.enabled);
            assert!(rt.find("titlebar").is_some());
            assert!(rt.find("page-toolbar").is_some());
            assert!(rt.find("sidebar-surface").is_some());
            assert_eq!(rect(&rt, "content"), before_content);
            assert_eq!(rt.state.sidebar_collapsed(), collapsed);
            assert_eq!(rt.state.prefs.sidebar_widths[&workspace], 280.);

            drop(rt);
            std::fs::remove_dir_all(path).unwrap();
        }
    }
}

#[test]
fn focus_view_closes_side_panels_when_entered_from_overflow_menu() {
    let (mut rt, path) = setup(1200., false, 1., false);
    let page_id = rt.state.tab().unwrap().page.id.clone();
    rt.state.open_comments(&page_id, None);
    rt.invalidate();
    rt.frame(0.);
    assert!(rt.state.comments.open);

    click(&mut rt, "page-actions");
    frames(&mut rt, 2);
    assert!(rt.find("page-actions-focus-mode").is_some());
    click(&mut rt, "page-actions-focus-mode");
    frames(&mut rt, 2);

    assert!(rt.state.focus_mode.enabled);
    assert!(rt.state.modal.is_none());
    assert!(!rt.state.comments.open);
    assert_eq!(rect(&rt, "content"), [0., 0., 1200., 900.]);

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn top_edge_reveals_only_tabs_separately_from_page_actions() {
    let (mut rt, path) = setup(1200., false, 1., false);
    press_cmd_shift_f(&mut rt);
    frames(&mut rt, 2);
    let content = rect(&rt, "content");
    assert_eq!(content, [0., 0., 1200., 900.]);

    // Moving in the middle of the page does not reveal chrome or trigger live_only warnings.
    rt.pointer_move(600., 450.);
    frames(&mut rt, 4);
    assert!(!rt.state.focus_mode.has_reveal());
    assert!(rt.live_only_warnings().is_empty());

    // Moving near the top edge reveals ONLY tabs (40 pt titlebar), not page actions.
    rt.pointer_move(500., 10.);
    frames(&mut rt, 20);
    assert!(rt.state.focus_mode.tabs_visible);
    assert!(!rt.state.focus_mode.actions_visible);
    assert!(rt.find("focus-tabs-chrome").is_some());
    assert!(rt.find("titlebar").is_some());
    assert!(rt.find("focus-actions-chrome").is_none());
    assert!(rt.find("page-actions").is_none());
    assert!(rt.find("page-toolbar").is_none());
    assert_eq!(rect(&rt, "focus-tabs-chrome")[3], ui::CHROME_EDGE + 1.);
    assert_eq!(rect(&rt, "content"), content);

    // Leaving tabs honors leave grace, and re-entry cancels hiding.
    rt.pointer_move(600., 450.);
    frames(&mut rt, 3);
    assert!(rt.state.focus_mode.tabs_visible, "grace keeps tabs open");
    rt.pointer_move(500., 20.);
    frames(&mut rt, 12);
    assert!(rt.state.focus_mode.tabs_visible, "re-entry cancels hide");

    // Leaving and waiting past grace hides tabs cleanly.
    rt.pointer_move(600., 450.);
    frames(&mut rt, 30);
    assert!(!rt.state.focus_mode.tabs_visible);
    assert!(rt.find("focus-tabs-chrome").is_none());
    assert_eq!(rect(&rt, "content"), content);
    assert!(rt.live_only_warnings().is_empty());

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn top_right_reveals_page_actions_separately_and_overflow_menu_exits_focus_view() {
    let (mut rt, path) = setup(1200., false, 1., true);
    press_cmd_shift_f(&mut rt);
    frames(&mut rt, 2);
    let content = rect(&rt, "content");

    // Moving near the top-right corner reveals ONLY the floating page-actions pill, not tabs.
    rt.pointer_move(1170., 22.);
    frames(&mut rt, 25);
    assert!(rt.state.focus_mode.actions_visible);
    assert!(!rt.state.focus_mode.tabs_visible);
    assert!(rt.find("focus-actions-chrome").is_some());
    assert!(rt.find("page-actions").is_some());
    assert!(rt.find("titlebar").is_none());
    assert_eq!(rect(&rt, "content"), content);
    let actions = rect(&rt, "page-actions");
    assert_eq!(actions, [1200. - 6. - 28., 6., 28., 28.]);

    // Open overflow menu from the revealed control and move pointer into the menu -> stays visible.
    click(&mut rt, "page-actions");
    frames(&mut rt, 5);
    assert!(matches!(rt.state.modal, Some(state::Modal::PageActions)));
    let menu = rect(&rt, "page-actions-menu");
    assert!(
        menu[0] + menu[2] <= 1200. - 6. + 0.5,
        "menu must stay inset from right edge: {menu:?}"
    );
    rt.pointer_move(menu[0] + menu[2] / 2., menu[1] + menu[3] / 2.);
    frames(&mut rt, 25);
    assert!(rt.state.focus_mode.actions_visible);

    // Clicking Focus view in the overflow menu exits Focus view and preserves collapsed sidebar.
    click(&mut rt, "page-actions-focus-mode");
    frames(&mut rt, 5);
    assert!(!rt.state.focus_mode.enabled);
    assert!(rt.state.modal.is_none());
    assert!(rt.state.sidebar_collapsed());
    assert!(rt.find("titlebar").is_some());
    assert!(rt.find("page-toolbar").is_some());

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn left_edge_pointer_reveals_full_sidebar_without_reflow_even_when_saved_collapsed() {
    let (mut rt, path) = setup(1200., true, 2., true);
    let target = rt
        .state
        .store
        .create_page(
            &rt.state.workspace.id,
            None,
            "Second Note",
            "🌿",
            PageKind::Document,
        )
        .unwrap();
    rt.state.refresh_pages();
    press_cmd_shift_f(&mut rt);
    frames(&mut rt, 2);
    let content = rect(&rt, "content");
    assert_eq!(content, [0., 0., 1200., 900.]);
    assert!(rt.find("sidebar-surface").is_none());

    // Moving near left edge below the titlebar band reveals full expanded sidebar.
    rt.pointer_move(8., 240.);
    frames(&mut rt, 25);
    assert!(rt.state.focus_mode.sidebar_visible);
    assert!(!rt.state.focus_mode.tabs_visible);
    assert!(!rt.state.focus_mode.actions_visible);
    assert_eq!(rect(&rt, "content"), content);
    let panel = rect(&rt, "sidebar-surface");
    assert!(
        (panel[2] - 280.).abs() < 1.,
        "expected expanded sidebar: {panel:?}"
    );
    assert_eq!(panel[1], 0., "focus sidebar should reach top edge");

    // Moving inside revealed sidebar keeps it open and allows opening a page while staying focused.
    rt.pointer_move(140., 240.);
    frames(&mut rt, 15);
    assert!(rt.state.focus_mode.sidebar_visible);
    click(&mut rt, &format!("page-open-{}", target.id));
    frames(&mut rt, 2);
    assert_eq!(rt.state.tab().unwrap().page.id, target.id);
    assert!(rt.state.focus_mode.enabled);

    // Opening Workspace picker from revealed sidebar keeps sidebar visible while pointer is on popup.
    click(&mut rt, "workspace-picker");
    frames(&mut rt, 5);
    assert!(matches!(rt.state.modal, Some(state::Modal::Workspace)));
    let settings = rect(&rt, "workspace-settings");
    rt.pointer_move(
        settings[0] + settings[2] / 2.,
        settings[1] + settings[3] / 2.,
    );
    frames(&mut rt, 25);
    assert!(rt.state.focus_mode.sidebar_visible);
    press(&mut rt, Key::Escape);
    frames(&mut rt, 2);

    // Moving back onto the page hides the sidebar after leave grace.
    rt.pointer_move(700., 450.);
    frames(&mut rt, 30);
    assert!(!rt.state.focus_mode.sidebar_visible);
    assert!(rt.find("sidebar-surface").is_none());
    assert_eq!(rect(&rt, "content"), content);

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn escape_dismisses_revealed_chrome_and_pin_sidebar_exits_focus_view() {
    let (mut rt, path) = setup(1200., false, 1., true);
    press_cmd_shift_f(&mut rt);
    frames(&mut rt, 2);

    // Escape dismisses revealed tabs without exiting focus view; requires leaving edge to re-open.
    rt.pointer_move(500., 10.);
    frames(&mut rt, 20);
    assert!(rt.state.focus_mode.tabs_visible);
    press(&mut rt, Key::Escape);
    frames(&mut rt, 20);
    assert!(rt.state.focus_mode.enabled);
    assert!(!rt.state.focus_mode.tabs_visible);
    rt.pointer_move(505., 10.);
    frames(&mut rt, 5);
    assert!(
        !rt.state.focus_mode.tabs_visible,
        "suppressed until leaving top trigger"
    );
    rt.pointer_move(500., 300.);
    frames(&mut rt, 2);
    rt.pointer_move(500., 10.);
    frames(&mut rt, 20);
    assert!(rt.state.focus_mode.tabs_visible);

    // Reveal left sidebar, click Pin sidebar -> exits focus view with sidebar expanded.
    rt.pointer_move(8., 240.);
    frames(&mut rt, 25);
    assert!(rt.state.focus_mode.sidebar_visible);
    assert!(!rt.state.focus_mode.tabs_visible);
    click(&mut rt, "sidebar-expand");
    frames(&mut rt, 5);
    assert!(!rt.state.focus_mode.enabled);
    assert!(!rt.state.sidebar_collapsed());

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}
