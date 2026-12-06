use super::*;
use moss_core::new_id;

#[test]
fn all_local_emoji_pass_atomic_validation_and_conflict_keeps_draft() {
    let path = std::env::temp_dir().join(format!("moss-icons-{}", new_id()));
    let mut s = State::open(path.clone(), None).unwrap();
    let page = s.tab().unwrap().page.clone();
    let mut expected = page.icon.clone();
    for emoji in emoji_catalog::matches("", None) {
        let saved = s
            .store
            .set_page_icon_if_unchanged(&s.workspace.id, &page.id, &expected, emoji.glyph)
            .unwrap_or_else(|e| panic!("{} {:?}: {e}", emoji.name, emoji.glyph));
        expected = saved.icon;
    }
    s.open_page_icon_picker(&page.id, "test-anchor");
    s.store
        .set_page_icon_if_unchanged(&s.workspace.id, &page.id, &expected, "⭐")
        .unwrap();
    s.choose_page_icon("🧑‍💻");
    assert!(s.page_icon_picker.as_ref().unwrap().error.is_some());
    s.dismiss_page_icon_picker();
    assert!(s.page_icon_picker.is_some());
    assert!(!s.flush_current());
    assert_eq!(s.store.get_page(&page.id).unwrap().unwrap().icon, "⭐");
    s.page_icon_picker = None;
    s.open_page_icon_picker(&page.id, "test-anchor");
    s.choose_page_icon("🧑‍💻");
    assert!(s.page_icon_picker.is_none());
    assert_eq!(s.store.get_page(&page.id).unwrap().unwrap().icon, "🧑‍💻");
    assert_eq!(s.recent_page_icons, ["🧑‍💻"]);
    s.open_page_icon_picker(&page.id, "test-anchor");
    s.choose_page_icon("");
    assert_eq!(s.store.get_page(&page.id).unwrap().unwrap().icon, "");
    s.open_page_icon_picker(&page.id, "test-anchor");
    assert!(s.flush_current());
    assert!(s.page_icon_picker.is_none());
    drop(s);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn picker_is_bounded_searchable_and_saves_emoji_at_both_scales() {
    for scale in [1., 2.] {
        let path = std::env::temp_dir().join(format!("moss-icon-ui-{}", new_id()));
        let mut state = State::open(path.clone(), None).unwrap();
        let id = state.tab().unwrap().page.id.clone();
        let anchor = format!("page-header-icon-{id}");
        state.open_page_icon_picker(&id, &anchor);
        let mut rt = rune::Runtime::new(
            state,
            crate::ui::view,
            (850., 600.),
            rune::Env {
                system_dark: false,
                scale,
            },
        );
        rt.on_key = Some(crate::key);
        rt.frame(0.);
        rt.frame(1.);
        let rect = rt.presented("page-icon-picker").unwrap().0;
        assert!(
            rect[0] >= 0.
                && rect[1] >= 0.
                && rect[0] + rect[2] <= 850.
                && rect[1] + rect[3] <= 600.,
            "{rect:?}"
        );
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|e| e
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("page-icon-option-")))
                .count(),
            emoji_catalog::PAGE_SIZE
        );
        let first = rt.presented("page-icon-option-0").unwrap().0;
        let eighth = rt.presented("page-icon-option-7").unwrap().0;
        let ninth = rt.presented("page-icon-option-8").unwrap().0;
        assert_eq!(first[1], eighth[1]);
        assert!(ninth[1] > first[1]);
        let (x, y) = rt.find("page-icon-next").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        assert_eq!(rt.state.page_icon_picker.as_ref().unwrap().page, 1);
        let (x, y) = rt.find("page-icon-search").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        rt.key(rune::KeyEvent {
            key: rune::Key::Text("flag: australia".into()),
            mods: rune::Mods::default(),
        });
        rt.frame(0.);
        assert_eq!(rt.state.page_icon_picker.as_ref().unwrap().page, 0);
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        });
        rt.frame(0.);
        assert!(rt.state.page_icon_picker.is_none());
        assert_eq!(rt.state.store.get_page(&id).unwrap().unwrap().icon, "🇦🇺");
        drop(rt);
        std::fs::remove_dir_all(path).unwrap();
    }
}

const TINY_PNG: [u8; 69] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 0, 3, 1,
    1, 0, 201, 254, 146, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn sync_frame(rt: &mut rune::Runtime<State>) {
    rt.invalidate();
    rt.frame(0.);
    rt.frame(1.);
}

fn click_key(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.frame(1. / 60.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

#[test]
fn custom_tab_uploads_renders_reuses_and_reports_errors() {
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let path = std::env::temp_dir().join(format!("moss-custom-icon-ui-{}", new_id()));
    let mut state = State::open(path.clone(), None).unwrap();
    state.page_cover.set_waker(Arc::new(|| {}));
    let id = state.tab().unwrap().page.id.clone();
    let original_icon = state.tab().unwrap().page.icon.clone();
    let png_path = path.join("logo.png");
    let bad_path = path.join("bad.png");
    std::fs::write(&png_path, TINY_PNG).unwrap();
    std::fs::write(&bad_path, b"not a valid image").unwrap();

    let mut rt = rune::Runtime::new(state, crate::ui::view, (1000., 700.), rune::Env::default());
    rt.on_key = Some(crate::key);
    rt.poll = Some(crate::poll);
    rt.frame(0.);

    // Open picker and switch to the Custom tab.
    rt.state
        .open_page_icon_picker(&id, &format!("page-header-icon-{id}"));
    sync_frame(&mut rt);
    assert!(rt.find("page-icon-search").is_some());
    assert!(rt.find("page-icon-tab-custom").is_some());
    click_key(&mut rt, "page-icon-tab-custom");
    assert!(rt.find("page-icon-upload").is_some());
    assert!(rt.find("page-icon-search").is_none());

    // Invalid file surfaces an error inside the picker and leaves the page icon unchanged.
    let generation = rt.state.page_icon_picker.as_ref().unwrap().generation;
    rt.state.upload_page_icon(&id, generation, bad_path);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        rt.invalidate();
        rt.frame(1. / 60.);
        if rt
            .state
            .page_icon_picker
            .as_ref()
            .is_some_and(|p| p.error.is_some())
        {
            break;
        }
        assert!(Instant::now() < deadline, "expected icon import error");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        rt.state.store.get_page(&id).unwrap().unwrap().icon,
        original_icon
    );

    // Dismiss error and upload a valid PNG.
    click_key(&mut rt, "page-icon-discard");
    assert!(rt.state.page_icon_picker.is_none());
    rt.state
        .open_page_icon_picker(&id, &format!("page-header-icon-{id}"));
    sync_frame(&mut rt);
    click_key(&mut rt, "page-icon-tab-custom");
    let generation = rt.state.page_icon_picker.as_ref().unwrap().generation;
    rt.state.upload_page_icon(&id, generation, png_path);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        rt.invalidate();
        rt.frame(1. / 60.);
        if rt.state.page_icon_picker.is_none() {
            break;
        }
        assert!(Instant::now() < deadline, "custom page icon did not save");
        std::thread::sleep(Duration::from_millis(2));
    }
    let saved_icon = rt.state.store.get_page(&id).unwrap().unwrap().icon;
    let digest = moss_core::custom_icon_asset(&saved_icon)
        .expect("saved icon must be a custom asset")
        .to_owned();
    assert_eq!(rt.state.tab().unwrap().page.icon, saved_icon);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        rt.invalidate();
        rt.frame(1. / 60.);
        if rt
            .state
            .page_cover
            .images
            .get(&digest)
            .is_some_and(|img| img.size().is_some())
        {
            break;
        }
        assert!(Instant::now() < deadline, "custom icon did not decode");
        std::thread::sleep(Duration::from_millis(2));
    }

    // Reuse the uploaded icon on a second page from the Custom tab's Uploaded grid.
    rt.state.new_page(false, None);
    let second_id = rt.state.tab().unwrap().page.id.clone();
    rt.state
        .open_page_icon_picker(&second_id, &format!("page-header-icon-{second_id}"));
    sync_frame(&mut rt);
    click_key(&mut rt, "page-icon-tab-custom");
    assert!(rt.find("page-icon-custom-0").is_some());
    click_key(&mut rt, "page-icon-custom-0");
    assert!(rt.state.page_icon_picker.is_none());
    assert_eq!(
        rt.state.store.get_page(&second_id).unwrap().unwrap().icon,
        saved_icon
    );

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn workspace_icon_pickers_upload_custom_icons() {
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let path = std::env::temp_dir().join(format!("moss-ws-custom-icon-ui-{}", new_id()));
    let mut state = State::open(path.clone(), None).unwrap();
    state.page_cover.set_waker(Arc::new(|| {}));
    let png_path = path.join("ws.png");
    std::fs::write(&png_path, TINY_PNG).unwrap();

    let mut rt = rune::Runtime::new(state, crate::ui::view, (1100., 760.), rune::Env::default());
    rt.on_key = Some(crate::key);
    rt.poll = Some(crate::poll);
    rt.frame(0.);

    // Settings -> General -> Workspace icon custom upload.
    rt.state.open_settings();
    rt.state
        .select_settings_section(crate::settings::SettingsSection::General);
    sync_frame(&mut rt);
    click_key(&mut rt, "settings-workspace-icon");
    assert!(rt.find("settings-icon-tab-custom").is_some());
    click_key(&mut rt, "settings-icon-tab-custom");
    assert!(rt.find("settings-icon-upload").is_some());
    let generation = rt.state.settings.icon_generation;
    rt.state
        .upload_workspace_icon(false, generation, png_path.clone());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        rt.invalidate();
        rt.frame(1. / 60.);
        if moss_core::custom_icon_asset(&rt.state.workspace.icon).is_some() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "workspace custom icon did not save"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let ws_icon = rt.state.workspace.icon.clone();
    rt.state.close_settings();
    sync_frame(&mut rt);

    // Create workspace dialog -> Workspace icon custom upload.
    rt.state.open_create_workspace();
    sync_frame(&mut rt);
    click_key(&mut rt, "create-workspace-icon");
    assert!(rt.find("create-workspace-icon-tab-custom").is_some());
    click_key(&mut rt, "create-workspace-icon-tab-custom");
    assert!(rt.find("create-workspace-icon-upload").is_some());
    let generation = rt.state.settings.create_workspace_icon_generation;
    rt.state.upload_workspace_icon(true, generation, png_path);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        rt.invalidate();
        rt.frame(1. / 60.);
        if rt.state.settings.create_workspace_icon == ws_icon {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "create-workspace custom icon did not save"
        );
        std::thread::sleep(Duration::from_millis(2));
    }

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}
