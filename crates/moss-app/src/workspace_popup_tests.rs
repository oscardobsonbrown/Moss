use super::*;
use moss_core::new_id;
use std::path::PathBuf;

fn runtime(width: f32, window_width: f32, dark: bool) -> (Runtime<State>, PathBuf) {
    let path = std::env::temp_dir().join(format!("moss-workspace-popup-{}", new_id()));
    let mut state = State::open(path.clone(), None).unwrap();
    state.store.create_workspace("Other workspace", "").unwrap();
    state.workspaces = state.store.list_workspaces().unwrap();
    state.set_sidebar_width(width, window_width);
    state.prefs.dark = Some(dark);
    let mut rt = Runtime::with_text(
        state,
        ui::view,
        (window_width, 600.),
        Env {
            system_dark: dark,
            scale: 1.,
        },
        rune::text::TextSystem::new(fonts::all(), fonts::FAMILIES),
    );
    rt.on_key = Some(key);
    rt.frame(0.);
    (rt, path)
}

fn click(rt: &mut Runtime<State>, name: &str) {
    let (x, y) = rt.find(name).unwrap_or_else(|| panic!("missing {name}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 120.);
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..60 {
        rt.frame(1. / 120.);
    }
}

#[test]
fn agent_setup_is_keyboard_accessible_with_access_off() {
    fn tab_to(rt: &mut Runtime<State>, target: &str) {
        for _ in 0..20 {
            let tree = rt.accessibility_tree();
            if tree
                .nodes
                .iter()
                .any(|(id, node)| *id == tree.focus && node.author_id() == Some(target))
            {
                return;
            }
            super::press(rt, Key::Tab);
        }
        panic!("Tab did not reach {target}");
    }

    let (mut rt, path) = runtime(220., 850., false);
    rt.set_full_keyboard_access(true);
    click(&mut rt, "workspace-picker");
    settle(&mut rt);
    click(&mut rt, "workspace-settings");
    settle(&mut rt);
    tab_to(&mut rt, "settings-nav-connections");
    super::press(&mut rt, Key::Text(" ".into()));
    assert_eq!(
        rt.state.settings.section,
        crate::settings::SettingsSection::Connections
    );
    assert!(!rt.state.prefs.mcp_enabled);

    tab_to(&mut rt, "agent-setup-copy-codex");
    tab_to(&mut rt, "agent-setup-copy-json");
    super::press(&mut rt, Key::Text(" ".into()));
    assert!(rt.state.settings.agent_feedback.is_some());
    if let Some(copy) = rt.copy_request.take() {
        let config: serde_json::Value = serde_json::from_str(copy.content().text()).unwrap();
        let moss = &config["mcpServers"]["moss"];
        assert_eq!(moss["env"]["MOSS_DATA_DIR"].as_str(), path.to_str());
        assert!(moss["command"].as_str().unwrap().ends_with("/moss-mcp"));
    }
    tab_to(&mut rt, "settings-nav-preferences");
    super::press(&mut rt, Key::Text(" ".into()));
    assert_eq!(
        rt.state.settings.section,
        crate::settings::SettingsSection::Preferences
    );
    assert!(rt.state.modal == Some(state::Modal::Settings));
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

fn info(rt: &Runtime<State>, name: &str) -> rune::runtime::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(name) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {name}"))
}

fn escape(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(1. / 120.);
}

#[test]
fn workspace_menu_is_anchored_inside_the_window_at_both_sidebar_widths() {
    for dark in [false, true] {
        for (width, window_width) in [(200., 850.), (480., 850.), (480., 900.)] {
            let (mut rt, path) = runtime(width, window_width, dark);
            assert_eq!(
                rt.state.sidebar_width(window_width),
                width.min(window_width - 400.)
            );
            click(&mut rt, "workspace-picker");
            settle(&mut rt);
            let [x, y, w, h] = info(&rt, "workspace-menu").target;
            let [_, trigger_y, _, _] = info(&rt, "workspace-picker").target;
            assert!(x >= 0. && y >= 0. && x + w <= window_width && y + h <= 600.);
            assert!(y + h <= trigger_y + 1., "menu must be above trigger");
            assert!(rt.find("modal-scrim").is_none());
            assert!(rt.find("close-modal").is_none());
            assert_eq!(info(&rt, "workspace-picker").expanded, Some(true));
            let current = format!("workspace-{}", rt.state.workspace.id);
            assert_eq!(info(&rt, &current).role, "menuitemradio");
            drop(rt);
            std::fs::remove_dir_all(path).unwrap();
        }
    }
}

#[test]
fn workspace_menu_aligns_its_icon_and_text_columns_with_the_sidebar() {
    for dark in [false, true] {
        for (width, scale) in [(200., 1.), (270., 2.), (480., 1.)] {
            let (mut rt, path) = runtime(width, 1000., dark);
            rt.set_viewport((1000., 600.), scale);
            rt.frame(0.);
            click(&mut rt, "workspace-picker");
            settle(&mut rt);
            let current = rt.state.workspace.id.clone();
            let trigger = info(&rt, "workspace-picker").target;
            let menu = info(&rt, "workspace-menu").target;
            assert!(
                (trigger[0] - menu[0]).abs() < 1. && (trigger[2] - menu[2]).abs() < 1.,
                "{trigger:?} {menu:?}"
            );
            let icon = info(&rt, "sidebar-workspace-icon").target;
            for key in [
                "workspace-header-icon".to_owned(),
                "workspace-settings-icon".to_owned(),
                "workspace-trash-icon".to_owned(),
                "workspace-create-icon".to_owned(),
                format!("workspace-icon-{current}"),
            ] {
                let slot = info(&rt, &key).target;
                assert!(
                    (slot[0] - icon[0]).abs() < 1. && (slot[2] - 20.).abs() < 1.,
                    "{key}: {slot:?} {icon:?}"
                );
            }
            let heading = info(&rt, "workspace-header-name").target;
            for key in [
                "workspace-settings-label".to_owned(),
                "workspace-trash-label".to_owned(),
                "workspace-create-label".to_owned(),
                format!("workspace-name-{current}"),
            ] {
                let label = info(&rt, &key).target;
                assert!(
                    (label[0] - heading[0]).abs() < 1.,
                    "{key}: {label:?} {heading:?}"
                );
            }
            drop(rt);
            std::fs::remove_dir_all(path).unwrap();
        }
    }
}

#[test]
fn workspace_menu_dismissal_and_actions_preserve_context() {
    let (mut rt, path) = runtime(200., 850., false);
    click(&mut rt, "workspace-picker");
    settle(&mut rt);
    escape(&mut rt);
    settle(&mut rt);
    assert!(rt.find("workspace-menu").is_none());
    assert!(info(&rt, "workspace-picker").focused);

    click(&mut rt, "workspace-picker");
    settle(&mut rt);
    rt.pointer_down(800., 50.);
    rt.pointer_up(800., 50.);
    rt.frame(1. / 120.);
    settle(&mut rt);
    assert!(rt.find("workspace-menu").is_none());

    click(&mut rt, "workspace-picker");
    settle(&mut rt);
    let current = format!("workspace-{}", rt.state.workspace.id);
    click(&mut rt, &current);
    settle(&mut rt);
    assert!(rt.find("workspace-menu").is_none());

    click(&mut rt, "workspace-picker");
    settle(&mut rt);
    let other = rt
        .state
        .workspaces
        .iter()
        .find(|w| w.id != rt.state.workspace.id)
        .unwrap()
        .id
        .clone();
    click(&mut rt, &format!("workspace-{other}"));
    settle(&mut rt);
    assert!(rt.find("workspace-menu").is_some());
    assert!(
        rt.state
            .error
            .as_deref()
            .unwrap_or("")
            .contains("not available")
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().unwrap_or("").contains("not available"))
    );

    click(&mut rt, "workspace-settings");
    settle(&mut rt);
    assert!(rt.state.modal == Some(state::Modal::Settings));
    assert!(rt.find("workspace-menu").is_none());
    escape(&mut rt);
    settle(&mut rt);

    click(&mut rt, "workspace-picker");
    settle(&mut rt);
    click(&mut rt, "workspace-trash");
    settle(&mut rt);
    assert!(rt.state.modal == Some(state::Modal::Trash));
    assert!(rt.find("workspace-menu").is_none());
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn workspace_menu_pointer_fades_and_keyboard_opens_instantly() {
    let (mut rt, path) = runtime(200., 850., false);
    click(&mut rt, "workspace-picker");
    let pointer_opacity = info(&rt, "workspace-menu").opacity;
    assert!(
        pointer_opacity < 1.,
        "pointer open should fade: {pointer_opacity}"
    );
    settle(&mut rt);
    escape(&mut rt);
    settle(&mut rt);
    assert!(info(&rt, "workspace-picker").focused);
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    rt.frame(1. / 120.);
    let keyboard_opacity = info(&rt, "workspace-menu").opacity;
    assert!(
        keyboard_opacity >= 0.99,
        "keyboard open should be instant: {keyboard_opacity}"
    );
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn create_workspace_dialog_validates_creates_and_persists() {
    let (mut rt, path) = runtime(240., 1000., false);
    let before = rt.state.workspaces.len();

    click(&mut rt, "workspace-picker");
    settle(&mut rt);
    click(&mut rt, "workspace-create");
    settle(&mut rt);
    assert_eq!(rt.state.modal, Some(state::Modal::CreateWorkspace));
    assert!(rt.find("create-workspace-dialog").is_some());

    // Blank name is rejected with inline error.
    click(&mut rt, "create-workspace-submit");
    settle(&mut rt);
    assert!(rt.find("create-workspace-error").is_some());
    assert_eq!(rt.state.workspaces.len(), before);

    // Icon picker opens and Escape closes only the icon picker first.
    click(&mut rt, "create-workspace-icon");
    settle(&mut rt);
    assert!(rt.find("create-workspace-icon-picker").is_some());
    escape(&mut rt);
    settle(&mut rt);
    assert!(rt.find("create-workspace-icon-picker").is_none());
    assert_eq!(rt.state.modal, Some(state::Modal::CreateWorkspace));

    // Select an icon and submit a valid name.
    click(&mut rt, "create-workspace-icon");
    settle(&mut rt);
    click(&mut rt, "create-workspace-icon-choice-0-0");
    settle(&mut rt);
    let chosen_icon = rt.state.settings.create_workspace_icon.clone();
    assert!(!chosen_icon.is_empty());

    rt.state
        .settings
        .create_workspace_name
        .replace_text("Research Lab");
    rt.invalidate();
    rt.frame(1. / 120.);
    click(&mut rt, "create-workspace-submit");
    settle(&mut rt);

    assert_eq!(rt.state.modal, None);
    assert_eq!(rt.state.workspaces.len(), before + 1);
    let created = rt
        .state
        .workspaces
        .iter()
        .find(|w| w.name == "Research Lab")
        .cloned()
        .expect("new workspace missing");
    assert_eq!(created.icon, chosen_icon);
    assert!(!rt.state.store.list_pages(&created.id).unwrap().is_empty());

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn standby_window_bind_and_unbind_round_trip() {
    let path = std::env::temp_dir().join(format!("moss-standby-{}", new_id()));
    let mut primary = State::open(path.clone(), None).unwrap();
    let created = primary.store.create_workspace("Lab", "🧪").unwrap();
    crate::workspace_windows::create_starter_page(&mut primary.store, &created.id).unwrap();
    primary.save_preferences();

    let mut standby = State::open_standby(
        path.clone(),
        primary.shared_preferences.clone(),
        primary.handles.clone(),
        primary.standby_handles.clone(),
        primary.local_service.clone(),
        primary.sync.clone(),
    )
    .unwrap();
    assert!(standby.standby);
    assert!(standby.tabs.is_empty());
    // Saving preferences on a standby window must be a no-op.
    standby.save_preferences();
    assert_eq!(
        standby.shared_preferences.lock().unwrap().workspace,
        primary.workspace.id
    );

    standby.bind_workspace(&created.id).unwrap();
    assert!(!standby.standby);
    assert_eq!(standby.workspace.id, created.id);
    assert_eq!(standby.workspace.name, "Lab");
    assert_eq!(standby.tabs.len(), 1);

    standby.unbind_to_standby();
    assert!(standby.standby);
    assert!(standby.tabs.is_empty());
    assert!(standby.workspace.id.is_empty());

    drop(standby);
    drop(primary);
    std::fs::remove_dir_all(path).unwrap();
}
