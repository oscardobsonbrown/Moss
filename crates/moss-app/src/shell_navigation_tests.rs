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
