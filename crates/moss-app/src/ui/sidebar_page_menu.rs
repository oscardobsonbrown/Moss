use super::{
    menu, phosphor,
    theme::{Theme, label},
};
use crate::state::State;
use rune::*;

pub fn popup(s: &State, t: Theme) -> Option<El> {
    let current = s.sidebar_page_menu.as_ref()?;
    let id = current.page.id.clone();
    let title = if current.page.title.is_empty() {
        "Untitled"
    } else {
        &current.page.title
    };
    let mut body = col().w_full().gap(1.).instant_changes();
    if current.renaming {
        let icon_target = id.clone();
        body = body.child(
            row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(
                    el().key("sidebar-page-rename-icon")
                        .size(32., 32.)
                        .center()
                        .radius(6.)
                        .fill(t.sidebar)
                        .border(1., t.line)
                        .hover(super::sidebar_actions::row_hover(t))
                        .hover_motion(Anim::INSTANT, Anim::INSTANT)
                        .press(super::sidebar_actions::row_press(t))
                        .role("button")
                        .label("Change icon")
                        .help("Change icon")
                        .focusable(true)
                        .child(if current.page.icon.is_empty() {
                            rune::icon(&super::icons::PAGE_BLANK, 16.).color(t.muted)
                        } else {
                            super::custom_icon::render(s, &current.page.icon, 16., t.text, t)
                        })
                        .on_press(move |s: &mut State| {
                            s.open_page_icon_picker_keeping_menu(
                                &icon_target,
                                "sidebar-page-rename-icon",
                            )
                        }),
                )
                .child(
                    el().grow(1.).min_w(0.).child(
                        super::inputs::invalid(
                            super::inputs::field(
                                &s.sidebar_page_name,
                                "sidebar-page-name",
                                "Untitled",
                                t,
                            ),
                            current.error.is_some(),
                            t,
                        )
                        .label("Page name")
                        .on_edit(|s: &mut State| &mut s.sidebar_page_name)
                        .on_submit(|s: &mut State, tx| {
                            s.rename_sidebar_page();
                            tx.instant();
                        }),
                    ),
                )
                .child(
                    el().key("sidebar-page-rename-save")
                        .size(32., 32.)
                        .center()
                        .radius(6.)
                        .fill(t.blue)
                        .hover(t.blue.alpha(0.88))
                        .hover_motion(Anim::INSTANT, Anim::INSTANT)
                        .press(t.blue.alpha(0.80))
                        .role("button")
                        .label("Save name")
                        .help("Save name")
                        .focusable(true)
                        .child(rune::icon(&phosphor::CHECK, 16.).color(Color::WHITE))
                        .on_press_tx(|s: &mut State, tx| {
                            s.rename_sidebar_page();
                            tx.instant();
                        }),
                ),
        );
    } else {
        let folder_plus = menu::catalog_icon("folder-simple-plus", &phosphor::PLUS);
        let file_plus = menu::catalog_icon("file-plus", &phosphor::PLUS);
        body = body.child(menu::section("Page", true, t));
        let target = id.clone();
        body = body.child(
            item("sidebar-page-open", "Open", &phosphor::FILE, t).on_press_tx(
                move |s: &mut State, tx| {
                    s.open_page(&target, false);
                    tx.instant();
                },
            ),
        );
        let target = id.clone();
        body = body.child(
            item(
                "sidebar-page-open-tab",
                "Open in new tab",
                &phosphor::ARROW_UP_RIGHT,
                t,
            )
            .on_press_tx(move |s: &mut State, tx| {
                s.open_page(&target, true);
                tx.instant();
            }),
        );
        body = body.child(menu::divider(t)).child(
            item("sidebar-page-rename", "Rename", &phosphor::NOTE_PENCIL, t).on_press_tx(
                |s: &mut State, tx| {
                    if let Some(menu) = &mut s.sidebar_page_menu {
                        menu.renaming = true;
                    }
                    s.sidebar_page_name.focused = true;
                    s.sidebar_page_name
                        .set_selection(0, s.sidebar_page_name.text.len());
                    tx.instant();
                },
            ),
        );
        let target = id.clone();
        let anchor = current.icon_anchor.clone();
        body = body.child(
            item("sidebar-page-icon", "Edit icon", &phosphor::SMILEY, t)
                .on_press(move |s: &mut State| s.open_page_icon_picker(&target, &anchor)),
        );
        let target = id.clone();
        body = body.child(
            item(
                "sidebar-page-favorite",
                if s.is_sidebar_favorite(&id) {
                    "Remove from Favorites"
                } else {
                    "Add to Favorites"
                },
                &phosphor::STAR,
                t,
            )
            .on_press_tx(move |s: &mut State, tx| {
                if s.toggle_sidebar_favorite(&target) {
                    s.close_sidebar_page_menu();
                }
                tx.instant();
            }),
        );
        let target = id.clone();
        let anchor = current.icon_anchor.clone();
        body = body.child(
            item("sidebar-page-section", "Add to section", folder_plus, t)
                .child(menu::end(
                    "sidebar-page-section-arrow",
                    Some(&phosphor::CARET_RIGHT),
                    t,
                ))
                .on_press_tx(move |s: &mut State, tx| {
                    s.open_sidebar_section_menu(
                        crate::sidebar_section_menu::SectionMenuMode::ChooseSection(target.clone()),
                        &anchor,
                    );
                    tx.instant();
                }),
        );
        let target = id.clone();
        body = body
            .child(
                item("sidebar-page-new-subpage", "New subpage", file_plus, t).on_press_tx(
                    move |s: &mut State, tx| {
                        s.begin_page(Some(target.clone()));
                        tx.instant();
                    },
                ),
            )
            .child(menu::divider(t));
        body = body.child(
            menu::danger_row_item("sidebar-page-trash", "Move to Trash", &phosphor::TRASH, t)
                .role("menuitem")
                .on_press_tx(move |s: &mut State, tx| {
                    s.trash_page_by_id(&id);
                    tx.instant();
                }),
        );
        if let Ok(date) = chrono::DateTime::parse_from_rfc3339(&current.page.updated_at) {
            body = body.child(menu::divider(t)).child(menu::footer_meta(
                &[format!(
                    "Last edited {}",
                    date.with_timezone(&chrono::Local).format("%-d %b, %H:%M")
                )],
                t,
            ));
        }
    }
    body = body.children(
        current
            .error
            .as_ref()
            .map(|error| label(error, t.error).wrap().px(8.).py(4.)),
    );
    let popup = menu::surface(
        "sidebar-page-menu",
        if current.renaming { 300. } else { 236. },
        t,
    )
    .max_h(520.)
    .min_h(0.)
    .padding(if current.renaming { 6. } else { menu::PADDING })
    .role(if current.renaming { "dialog" } else { "menu" })
    .label(if current.renaming {
        format!("Rename {title}")
    } else {
        format!("Page actions for {title}")
    })
    .focus_group()
    .focus_return(
        current
            .anchor
            .clone()
            .unwrap_or_else(|| current.icon_anchor.replacen("-icon-", "-open-", 1)),
    )
    .modal(true, |s: &mut State| s.close_sidebar_page_menu())
    .child(body);
    let popup = if let Some(anchor) = &current.anchor {
        popup
            .transition(super::motion::popover(Side::Right, Align::Start))
            .anchored_fit(anchor, Side::Right, Align::Start, 4.)
    } else {
        popup
            .transition(super::motion::popover(Side::Bottom, Align::Start))
            .anchored_fit("sidebar-page-menu-anchor", Side::Bottom, Align::Start, 0.)
    };
    Some(
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .child(
                el().key("sidebar-page-menu-anchor")
                    .size(0., 0.)
                    .absolute(current.point.x, current.point.y),
            )
            .child(popup),
    )
}

fn item(key: &str, name: &str, icon: &'static Icon, t: Theme) -> El {
    menu::row_item(key, name, rune::icon(icon, 16.).color(t.muted), t).role("menuitem")
}
