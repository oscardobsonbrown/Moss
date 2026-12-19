use super::{
    menu, phosphor,
    theme::{Theme, label},
};
use crate::{
    fonts,
    page_appearance::AppearanceSurface,
    state::{Modal, State},
};
use moss_core::PageFont;
use rune::*;

pub fn overlay(s: &State, t: Theme) -> El {
    let appearance = s.modal == Some(Modal::Appearance);
    let settings = s.tab().map(|t| t.page.settings).unwrap_or_default();
    let query = s.page_actions_search.text.trim().to_lowercase();
    let matches_query = |name: &str| query.is_empty() || name.to_lowercase().contains(&query);

    let search_input = super::inputs::menu_search(
        &s.page_actions_search,
        "page-actions-search",
        "Search actions…",
        t,
    )
    .label("Search actions")
    .on_edit(|s: &mut State| &mut s.page_actions_search)
    .on_input_change(|_: &mut State, tx| tx.instant());

    let mut group1: Vec<El> = Vec::new();
    if matches_query("Appearance & layout") {
        group1.push(
            menu::row_item(
                "appearance-menu-item",
                "Appearance & layout",
                rune::icon(&phosphor::TEXT_AA, 16.).color(t.muted),
                t,
            )
            .role("menuitem")
            .expanded(appearance)
            .fill(if appearance {
                t.hover
            } else {
                Color::TRANSPARENT
            })
            .child(menu::end(
                "appearance-menu-arrow",
                Some(&phosphor::CARET_RIGHT),
                t,
            ))
            .on_hover_change(|s: &mut State, inside, tx| {
                s.appearance_hover(AppearanceSurface::Row, inside, tx)
            })
            .on_press(|s: &mut State| s.modal = Some(Modal::Appearance))
            .on_key(|s: &mut State, event, tx| {
                if matches!(event.key, Key::Right | Key::Enter)
                    || matches!(&event.key, Key::Text(text) if text == " ")
                {
                    s.appearance_open_keyboard();
                    tx.instant();
                    true
                } else {
                    false
                }
            }),
        );
    }
    if matches_query("Full Width") {
        group1.push(
            toggle(
                "page-actions-full-width",
                &phosphor::ARROWS_OUT_LINE_HORIZONTAL,
                "Full width",
                settings.full_width,
                t,
            )
            .on_hover_change(|s: &mut State, inside, tx| s.appearance_hover_sibling(inside, tx))
            .on_press_tx(|s: &mut State, tx| {
                tx.instant();
                if let Some(tab) = s.tab() {
                    let mut next = tab.page.settings;
                    next.full_width = !next.full_width;
                    s.set_page_settings(next);
                }
            }),
        );
    }
    if matches_query("Focus view") {
        group1.push(
            toggle_with_shortcut(
                "page-actions-focus-mode",
                &phosphor::FLOWER_LOTUS,
                "Focus view",
                Some("⌘⇧F"),
                s.focus_mode.enabled,
                t,
            )
            .on_hover_change(|s: &mut State, inside, tx| s.appearance_hover_sibling(inside, tx))
            .on_press_tx(|s: &mut State, tx| {
                tx.instant();
                s.toggle_focus_mode();
            }),
        );
    }
    if s.tab().is_some_and(|tab| tab.database.is_some()) {
        if matches_query("Page icon") {
            group1.push(
                menu::row_item(
                    "database-page-icon",
                    "Page icon",
                    rune::icon(&phosphor::SMILEY, 16.).color(t.muted),
                    t,
                )
                .role("menuitem")
                .on_hover_change(|s: &mut State, inside, tx| s.appearance_hover_sibling(inside, tx))
                .on_press(|s: &mut State| {
                    if let Some(id) = s.tab().map(|tab| tab.page.id.clone()) {
                        s.modal = None;
                        s.open_page_icon_picker(&id, "page-actions");
                    }
                }),
            );
        }
        if matches_query("Page cover") {
            group1.push(
                menu::row_item(
                    "database-page-cover",
                    "Page cover",
                    rune::icon(&phosphor::IMAGES_SQUARE, 16.).color(t.muted),
                    t,
                )
                .role("menuitem")
                .on_hover_change(|s: &mut State, inside, tx| s.appearance_hover_sibling(inside, tx))
                .on_press(|s: &mut State| {
                    if let Some(page) = s.tab().map(|tab| tab.page.clone()) {
                        s.modal = None;
                        s.open_page_cover(&page, "page-actions");
                    }
                }),
            );
        }
    }

    let mut group2: Vec<El> = Vec::new();
    let active_page = s.tab().map(|tab| tab.page.id.as_str());
    let sess = s.recorder.session.as_ref();
    let owns_here = sess.is_some_and(|r| Some(r.owner_page_id.as_str()) == active_page);
    let live_here =
        owns_here && sess.is_some_and(|r| r.phase == crate::recorder::RecorderPhase::Recording);
    let record_label = if live_here {
        "Recording"
    } else if owns_here && sess.is_some_and(|r| r.phase == crate::recorder::RecorderPhase::Paused) {
        "Recorder paused"
    } else if owns_here
        && sess.is_some_and(|r| r.phase == crate::recorder::RecorderPhase::Processing)
    {
        "Transcribing…"
    } else if owns_here {
        "Dismiss recorder"
    } else {
        "Record"
    };
    let record_trail = if live_here
        || (owns_here && sess.is_some_and(|r| r.phase == crate::recorder::RecorderPhase::Paused))
    {
        sess.map(|r| crate::recorder::format_duration_ms(r.elapsed_ms))
    } else if sess.is_some() && !owns_here {
        Some("Active elsewhere".to_owned())
    } else if !owns_here {
        Some("⌘⇧R".to_owned())
    } else {
        None
    };
    if matches_query(record_label) || matches_query("Record") {
        let ink = if live_here { t.error } else { t.text };
        let icon_ink = if live_here { t.error } else { t.muted };
        group2.push(
            menu::row_item(
                "page-record",
                record_label,
                rune::icon(&phosphor::MICROPHONE, 16.).color(icon_ink),
                Theme { text: ink, ..t },
            )
            .role("menuitem")
            .on_hover_change(|s: &mut State, inside, tx| s.appearance_hover_sibling(inside, tx))
            .children(record_trail.map(|tr| {
                text(tr)
                    .font(TextStyle::new(11., 400.).family(Family::Mono).lh(16.))
                    .color(if live_here { t.error } else { t.faint })
            }))
            .on_press_tx(|s: &mut State, tx| {
                tx.instant();
                s.trigger_page_record();
            }),
        );
    }
    if matches_query("History") {
        group2.push(
            menu::row_item(
                "page-history",
                "History",
                rune::icon(&phosphor::CLOCK_COUNTER_CLOCKWISE, 16.).color(t.muted),
                t,
            )
            .role("menuitem")
            .on_hover_change(|s: &mut State, inside, tx| s.appearance_hover_sibling(inside, tx))
            .on_press(|s: &mut State| {
                if let Some(id) = s.tab().map(|tab| tab.page.id.clone()) {
                    s.modal = None;
                    s.open_history(&id);
                }
            }),
        );
    }
    if matches_query("Comments") {
        let chat_icon = menu::catalog_icon("chat-circle", &phosphor::DOTS_THREE);
        group2.push(
            menu::row_item(
                "page-comments",
                "Comments",
                rune::icon(chat_icon, 16.).color(t.muted),
                t,
            )
            .role("menuitem")
            .on_hover_change(|s: &mut State, inside, tx| s.appearance_hover_sibling(inside, tx))
            .on_press(|s: &mut State| {
                if let Some(id) = s.tab().map(|tab| tab.page.id.clone()) {
                    s.modal = None;
                    s.open_comments(&id, None);
                }
            }),
        );
    }
    if matches_query("New subpage") {
        let subpage_icon = menu::catalog_icon("file-plus", &phosphor::PLUS);
        group2.push(
            menu::row_item(
                "create-subpage",
                "New subpage",
                rune::icon(subpage_icon, 16.).color(t.muted),
                t,
            )
            .role("menuitem")
            .on_hover_change(|s: &mut State, inside, tx| s.appearance_hover_sibling(inside, tx))
            .on_press_tx(|s: &mut State, tx| {
                let parent = s.tab().map(|tab| tab.page.id.clone());
                s.begin_page(parent);
                tx.instant();
            }),
        );
    }

    let mut group3: Vec<El> = Vec::new();
    if matches_query("Move to Trash") {
        group3.push(
            menu::danger_row_item("delete-page", "Move to Trash", &phosphor::TRASH, t)
                .role("menuitem")
                .on_hover_change(|s: &mut State, inside, tx| s.appearance_hover_sibling(inside, tx))
                .on_press_tx(|s: &mut State, tx| {
                    tx.instant();
                    s.trash_page();
                }),
        );
    }

    let empty = group1.is_empty() && group2.is_empty() && group3.is_empty();
    let meta_footer = s.tab().map(|tab| {
        let meta_key = (
            tab.page.id.clone(),
            tab.page.updated_at.clone(),
            tab.blocks.len(),
            tab.database.is_some(),
            t.dark,
            t.scale.to_bits(),
        );
        rune::memo("page-actions-footer-meta", meta_key, || {
            let mut meta_lines: Vec<String> = Vec::new();
            if let Ok(date) = chrono::DateTime::parse_from_rfc3339(&tab.page.updated_at) {
                meta_lines.push(format!(
                    "Last edited {}",
                    date.with_timezone(&chrono::Local).format("%-d %b, %H:%M")
                ));
            }
            let words: usize = tab
                .blocks
                .iter()
                .map(|b| b.edit.text.split_whitespace().count())
                .sum();
            if words > 0 || tab.database.is_none() {
                let noun = if words == 1 { "word" } else { "words" };
                meta_lines.push(format!("{words} {noun}"));
            }
            if meta_lines.is_empty() {
                el()
            } else {
                col()
                    .w_full()
                    .child(menu::divider(t))
                    .child(menu::footer_meta(&meta_lines, t))
            }
        })
    });

    let mut items_col = col().w_full().gap(1.).focus_group();
    let mut has_prev = false;
    for group in [group1, group2, group3] {
        if group.is_empty() {
            continue;
        }
        if has_prev {
            items_col = items_col.child(menu::divider(t));
        }
        items_col = items_col.children(group);
        has_prev = true;
    }
    if empty {
        items_col = items_col.child(
            text("No matching actions")
                .font(TextStyle::new(12., 400.).family(Family::Sans).lh(16.))
                .color(t.faint)
                .px(8.)
                .py(10.),
        );
    }

    let body = col()
        .w_full()
        .gap(1.)
        .child(menu::search_input_row(search_input, t))
        .child(items_col)
        .children(meta_footer);

    let menu = menu::surface("page-actions-menu", 256., t)
        .role("menu")
        .label("Page actions")
        .focus_return("page-actions")
        .modal(true, |s: &mut State| {
            s.modal = None;
            s.page_appearance = Default::default();
            s.page_actions_search = TextEdit::new("");
        })
        .on_key(|s: &mut State, event, tx| {
            if matches!(event.key, Key::Escape | Key::Left) && s.modal == Some(Modal::Appearance) {
                s.appearance_close();
                tx.instant();
                return true;
            }
            false
        })
        .child(body.instant_changes())
        .children(
            s.error
                .as_ref()
                .map(|e| label(e, t.error).wrap().px(8.).py(4.)),
        );
    menu.transition(super::motion::popover(Side::Bottom, Align::End))
        .children(appearance.then(|| appearance_panel(s, t)))
        .anchored("page-actions", Side::Bottom, Align::End, 6.)
}

fn appearance_panel(s: &State, t: Theme) -> El {
    let settings = s.tab().map(|t| t.page.settings).unwrap_or_default();
    let previews = [
        (PageFont::Default, "Default", "font-default"),
        (PageFont::Serif, "Serif", "font-serif"),
        (PageFont::Mono, "Mono", "font-mono"),
    ];
    col()
        .key("page-appearance")
        .w(292.)
        .padding(10.)
        .gap(8.)
        .fill(t.menu)
        .radius(menu::RADIUS)
        .border(1., t.line)
        .shadow(
            8.,
            28.,
            Color::BLACK.alpha(if t.dark { 0.42 } else { 0.14 }),
        )
        .role("group")
        .label("Appearance & layout")
        .on_hover_change(|s: &mut State, inside, tx| {
            s.appearance_hover(AppearanceSurface::Panel, inside, tx)
        })
        .child(menu::section("Font style", true, t).px(2.))
        .child(
            row()
                .w_full()
                .gap(4.)
                .role("radiogroup")
                .label("Font style")
                .focus_group()
                .children(previews.into_iter().map(|(font, name, key)| {
                    col()
                        .key(key)
                        .grow(1.)
                        .h(62.)
                        .center()
                        .gap(4.)
                        .radius(6.)
                        .hover(t.hover)
                        .fill(if settings.font == font {
                            t.selected
                        } else {
                            t.menu
                        })
                        .role("radio")
                        .label(name)
                        .checked(settings.font == font)
                        .focusable(true)
                        .focus_selected(settings.font == font)
                        .child(
                            text("Ag")
                                .font(TextStyle::new(24., 500.).family(fonts::family(font)))
                                .color(if settings.font == font {
                                    t.blue
                                } else {
                                    t.text
                                }),
                        )
                        .child(
                            text(name)
                                .font(TextStyle::new(12., 400.).family(Family::Sans))
                                .color(t.muted),
                        )
                        .on_press_tx(move |s: &mut State, tx| {
                            tx.instant();
                            if let Some(tab) = s.tab() {
                                let mut next = tab.page.settings;
                                next.font = font;
                                s.set_page_settings(next);
                            }
                        })
                })),
        )
        .child(menu::divider(t))
        .child(menu::section("Preferences", true, t).px(2.))
        .child(
            toggle(
                "page-small-text",
                &phosphor::TEXT_AA,
                "Small text",
                settings.small_text,
                t,
            )
            .on_press_tx(|s: &mut State, tx| {
                tx.instant();
                if let Some(tab) = s.tab() {
                    let mut next = tab.page.settings;
                    next.small_text = !next.small_text;
                    s.set_page_settings(next);
                }
            }),
        )
        .child(
            toggle(
                "page-full-width",
                &phosphor::ARROWS_OUT_LINE_HORIZONTAL,
                "Full width",
                settings.full_width,
                t,
            )
            .on_press_tx(|s: &mut State, tx| {
                tx.instant();
                if let Some(tab) = s.tab() {
                    let mut next = tab.page.settings;
                    next.full_width = !next.full_width;
                    s.set_page_settings(next);
                }
            }),
        )
        .transition(super::motion::popover(Side::Left, Align::Start))
        .anchored("appearance-menu-item", Side::Left, Align::Start, 6.)
}

fn toggle(key: &str, icon: &'static Icon, name: &str, on: bool, t: Theme) -> El {
    toggle_with_shortcut(key, icon, name, None, on, t)
}

fn toggle_with_shortcut(
    key: &str,
    icon: &'static Icon,
    name: &str,
    shortcut: Option<&str>,
    on: bool,
    t: Theme,
) -> El {
    let off_fill = if t.dark {
        Color::WHITE.alpha(0.22)
    } else {
        Color::BLACK.alpha(0.22)
    };
    row()
        .key(key)
        .w_full()
        .h(menu::ROW_HEIGHT)
        .px(10.)
        .gap(8.)
        .center_y()
        .radius(6.)
        .hover(super::sidebar_actions::row_hover(t))
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .press(super::sidebar_actions::row_press(t))
        .role("switch")
        .label(name)
        .checked(on)
        .focusable(true)
        .child(menu::icon_slot(
            format!("{key}-icon"),
            rune::icon(icon, 16.).color(t.muted),
        ))
        .child(
            text(name)
                .font(TextStyle::new(13.5, 400.).family(Family::Sans).lh(19.))
                .color(t.text)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .children(shortcut.map(|hint| menu::shortcut(hint, t)))
        .child(
            el().size(28., 16.)
                .radius(8.)
                .fill(if on { t.blue } else { off_fill })
                .child(
                    el().size(12., 12.)
                        .radius(6.)
                        .fill(Color::WHITE)
                        .absolute(if on { 14. } else { 2. }, 2.),
                ),
        )
}

#[cfg(test)]
#[path = "../page_appearance_tests.rs"]
mod tests;
