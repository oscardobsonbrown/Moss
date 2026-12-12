use super::theme::{Theme, label};
use crate::state::State;
use rune::*;

pub fn popup(s: &State, t: Theme) -> Option<El> {
    let menu = s.sidebar_page_menu.as_ref()?;
    let id = menu.page.id.clone();
    let title = if menu.page.title.is_empty() {
        "Untitled"
    } else {
        &menu.page.title
    };
    let mut body = col().w_full().gap(0.).instant_changes();
    if menu.renaming {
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
                        .child(if menu.page.icon.is_empty() {
                            rune::icon(&super::icons::PAGE_BLANK, 16.).color(t.muted)
                        } else {
                            super::custom_icon::render(s, &menu.page.icon, 16., t.text, t)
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
                            menu.error.is_some(),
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
                        .child(rune::icon(&super::phosphor::CHECK, 16.).color(Color::WHITE))
                        .on_press_tx(|s: &mut State, tx| {
                            s.rename_sidebar_page();
                            tx.instant();
                        }),
                ),
        );
    } else {
        body = body.child(label("Page", t.muted).px(8.).py(4.));
        let target = id.clone();
        body = body.child(
            item("sidebar-page-open", "Open", "↗", t.text, t).on_press_tx(
                move |s: &mut State, tx| {
                    s.open_page(&target, false);
                    tx.instant();
                },
            ),
        );
        let target = id.clone();
        body = body.child(
            item("sidebar-page-open-tab", "Open in new tab", "↗", t.text, t).on_press_tx(
                move |s: &mut State, tx| {
                    s.open_page(&target, true);
                    tx.instant();
                },
            ),
        );
        body = body.child(rule(t)).child(
            item("sidebar-page-rename", "Rename", "Aa", t.text, t).on_press_tx(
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
        let anchor = menu.icon_anchor.clone();
        body = body.child(
            item("sidebar-page-icon", "Edit icon", "☺", t.text, t)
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
                "☆",
                t.text,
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
        let anchor = menu.icon_anchor.clone();
        body = body.child(
            item("sidebar-page-section", "Add to section", "+", t.text, t).on_press_tx(
                move |s: &mut State, tx| {
                    s.open_sidebar_section_menu(
                        crate::sidebar_section_menu::SectionMenuMode::ChooseSection(target.clone()),
                        &anchor,
                    );
                    tx.instant();
                },
            ),
        );
        let target = id.clone();
        body = body
            .child(
                item("sidebar-page-new-subpage", "New subpage", "+", t.text, t).on_press_tx(
                    move |s: &mut State, tx| {
                        s.begin_page(Some(target.clone()));
                        tx.instant();
                    },
                ),
            )
            .child(rule(t));
        body = body.child(
            item("sidebar-page-trash", "Move to Trash", "♧", t.error, t).on_press_tx(
                move |s: &mut State, tx| {
                    s.trash_page_by_id(&id);
                    tx.instant();
                },
            ),
        );
        if let Ok(date) = chrono::DateTime::parse_from_rfc3339(&menu.page.updated_at) {
            body = body.child(rule(t)).child(
                label(
                    format!(
                        "Last edited {}",
                        date.with_timezone(&chrono::Local).format("%e %b, %H:%M")
                    ),
                    t.muted,
                )
                .px(8.)
                .py(4.),
            );
        }
    }
    body = body.children(
        menu.error
            .as_ref()
            .map(|error| label(error, t.error).wrap().px(8.).py(4.)),
    );
    let popup = col()
        .key("sidebar-page-menu")
        .w(if menu.renaming { 300. } else { 232. })
        .max_h(500.)
        .min_h(0.)
        .padding(if menu.renaming { 6. } else { 4. })
        .fill(t.menu)
        .border(1., t.line)
        .radius(8.)
        .shadow(4., 16., Color::BLACK.alpha(0.18))
        .role(if menu.renaming { "dialog" } else { "menu" })
        .label(if menu.renaming {
            format!("Rename {title}")
        } else {
            format!("Page actions for {title}")
        })
        .focus_group()
        .focus_return(
            menu.anchor
                .clone()
                .unwrap_or_else(|| menu.icon_anchor.replacen("-icon-", "-open-", 1)),
        )
        .modal(true, |s: &mut State| s.close_sidebar_page_menu())
        .child(body);
    let popup = if let Some(anchor) = &menu.anchor {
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
                    .absolute(menu.point.x, menu.point.y),
            )
            .child(popup),
    )
}

fn rule(t: Theme) -> El {
    el().w_full().h(1.).fill(t.line).my(4.)
}

fn item(key: &str, name: &str, icon: &str, ink: Color, t: Theme) -> El {
    row()
        .key(key)
        .w_full()
        .h(26.)
        .px(8.)
        .gap(8.)
        .center_y()
        .radius(4.)
        .hover(super::sidebar_actions::row_hover(t))
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .press(super::sidebar_actions::row_press(t))
        .role("menuitem")
        .label(name)
        .focusable(true)
        .child(
            el().size(18., 18.)
                .center()
                .child(super::icons::glyph(icon, 16., ink)),
        )
        .child(
            text(name)
                .font(TextStyle::new(14., 400.).lh(20.))
                .color(ink),
        )
}
