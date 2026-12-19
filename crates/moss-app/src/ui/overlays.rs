use super::{
    menu, phosphor,
    theme::{Theme, button, icon_button, label},
};
use crate::state::{Modal, SearchPreview, State};
use moss_core::{PageKind, SearchHit};
use rune::*;

pub fn overlay(s: &State, t: Theme) -> Option<El> {
    let modal = s.modal?;
    if matches!(modal, Modal::PageActions | Modal::Appearance) {
        return Some(super::page_settings::overlay(s, t));
    }
    if modal == Modal::Workspace {
        return Some(super::workspace_picker::popup(s, t));
    }
    if modal == Modal::CreateWorkspace {
        return Some(super::workspace_picker::create_dialog(s, t));
    }
    if modal == Modal::Settings {
        return Some(super::settings::overlay(s, t));
    }
    if modal == Modal::BreadcrumbOverflow {
        return super::shell::breadcrumb_overflow_popup(s, t);
    }
    if modal == Modal::Views {
        return Some(
            menu::surface("modal", menu::WIDTH, t)
                .min_h(0.)
                .role("dialog")
                .label("Database views")
                .modal(true, |s: &mut State| s.modal = None)
                .transition(super::motion::popover(Side::Bottom, Align::End))
                .child(views(s, t).instant_changes())
                .children(
                    s.error
                        .as_ref()
                        .map(|err| label(err, t.error).wrap().px(8.).py(4.)),
                )
                .anchored_fit("db-views", Side::Bottom, Align::End, 4.),
        );
    }
    if modal == Modal::Search {
        return Some(search_palette(s, t));
    }
    let name = "Trash";
    Some(
        el().key("modal-scrim")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(Color::BLACK.alpha(if t.dark { 0.42 } else { 0.20 }))
            .transition(super::motion::scrim())
            .center()
            .child(
                col()
                    .key("modal")
                    .w(600.)
                    .max_h(700.)
                    .fill(t.menu)
                    .radius(12.)
                    .shadow(
                        16.,
                        48.,
                        Color::BLACK.alpha(if t.dark { 0.52 } else { 0.16 }),
                    )
                    .border(1., t.line)
                    .padding(14.)
                    .gap(10.)
                    .role("dialog")
                    .label(name)
                    .modal(true, |s: &mut State| s.modal = None)
                    .transition(super::motion::modal())
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .child(
                                text(name)
                                    .font(TextStyle::new(14.5, 600.).family(Family::Sans))
                                    .color(t.text),
                            )
                            .child(el().grow(1.))
                            .child(
                                icon_button("close-modal", "Close", "×", t)
                                    .on_press(|s: &mut State| s.modal = None),
                            ),
                    )
                    .child(trash(s, t).instant_changes())
                    .children(s.error.as_ref().map(|err| label(err, t.error).wrap())),
            ),
    )
}

fn hit_icon(s: &State, hit: &SearchHit, t: Theme) -> El {
    if !hit.icon.is_empty() {
        return super::custom_icon::render(s, &hit.icon, 16., t.text, t);
    }
    let glyph = match hit.kind {
        PageKind::Database => &phosphor::TABLE,
        PageKind::Record => &phosphor::FILE,
        PageKind::Document => &phosphor::FILE_TEXT,
    };
    rune::icon(glyph, 16.).color(t.muted)
}

fn filter_chip(
    key: &str,
    icon: &'static Icon,
    title: impl Into<String>,
    active: bool,
    dropdown: bool,
    t: Theme,
) -> El {
    let title = title.into();
    let fill = if active {
        t.blue.alpha(if t.dark { 0.18 } else { 0.11 })
    } else {
        Color::TRANSPARENT
    };
    let border = if active {
        t.blue.alpha(if t.dark { 0.45 } else { 0.35 })
    } else {
        Color::TRANSPARENT
    };
    let ink = if active { t.blue } else { t.muted };
    row()
        .key(key)
        .h(26.)
        .px(9.)
        .gap(5.)
        .center_y()
        .radius(999.)
        .fill(fill)
        .border(1., border)
        .hover(if active {
            t.blue.alpha(if t.dark { 0.24 } else { 0.16 })
        } else {
            t.hover
        })
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .press(t.selected)
        .role("button")
        .label(&title)
        .focusable(true)
        .child(rune::icon(icon, 13.).color(ink))
        .child(
            text(title)
                .font(
                    TextStyle::new(12.5, if active { 500. } else { 400. })
                        .family(Family::Sans)
                        .lh(16.),
                )
                .color(ink),
        )
        .children(dropdown.then(|| rune::icon(&phosphor::CARET_DOWN, 11.).color(ink)))
}

fn header_toggle(key: &str, title: &str, icon: &'static Icon, active: bool, t: Theme) -> El {
    let fill = if active {
        t.blue.alpha(if t.dark { 0.18 } else { 0.11 })
    } else {
        Color::TRANSPARENT
    };
    let border = if active {
        t.blue.alpha(if t.dark { 0.45 } else { 0.35 })
    } else {
        Color::TRANSPARENT
    };
    let ink = if active { t.blue } else { t.muted };
    row()
        .key(key)
        .size(28., 28.)
        .center()
        .radius(7.)
        .fill(fill)
        .border(1., border)
        .hover(if active {
            t.blue.alpha(if t.dark { 0.24 } else { 0.16 })
        } else {
            t.hover
        })
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .press(t.selected)
        .role("button")
        .label(title)
        .help(title)
        .focusable(true)
        .child(rune::icon(icon, 15.).color(ink))
}

fn keycap_icon(icon: &'static Icon, t: Theme) -> El {
    let bg = if t.dark {
        Color::WHITE.alpha(0.065)
    } else {
        Color::BLACK.alpha(0.055)
    };
    row()
        .size(19., 19.)
        .center()
        .radius(4.)
        .fill(bg)
        .border(1., t.line)
        .child(rune::icon(icon, 10.).color(t.muted))
}

fn keycap_text(glyph: &str, t: Theme) -> El {
    let bg = if t.dark {
        Color::WHITE.alpha(0.065)
    } else {
        Color::BLACK.alpha(0.055)
    };
    row()
        .min_w(19.)
        .h(19.)
        .px(5.)
        .center()
        .radius(4.)
        .fill(bg)
        .border(1., t.line)
        .child(
            text(glyph)
                .font(TextStyle::new(11., 500.).family(Family::Sans).lh(13.))
                .color(t.muted),
        )
}

fn search_palette(s: &State, t: Theme) -> El {
    let show_preview = s.search_ui.show_preview;
    let show_filters = s.search_ui.show_filters
        || s.all_workspaces
        || s.search_ui.title_only
        || s.search_ui.kind_filter.is_some();
    let width = if show_preview { 780. } else { 580. };
    let placeholder = if s.search_new_tab {
        "Open page or database in new tab…".to_owned()
    } else {
        format!(
            "Search pages, databases, and records in {}…",
            s.workspace.name
        )
    };
    let active_page_id = s.tab().map(|tab| tab.page.id.as_str());
    let querying = !s.search.text.trim().is_empty();
    let enter_icon = menu::catalog_icon("arrow-elbow-down-left", &phosphor::ARROW_RIGHT);
    let globe_icon = menu::catalog_icon("globe", &phosphor::HOUSE);
    let stack_icon = menu::catalog_icon("stack", &phosphor::SQUARES_FOUR);

    let search_input = super::inputs::search_bar(&s.search, "search-input", &placeholder, t)
        .label("Search pages and databases")
        .on_edit(|s: &mut State| &mut s.search)
        .on_input_change(|s: &mut State, _| s.run_search())
        .on_input_key(|s: &mut State, event, tx| {
            if matches!(event.key, Key::Down | Key::Up) {
                let count = s.hits.len() + usize::from(s.search_new_tab);
                if count > 0 {
                    let next = if event.key == Key::Down {
                        (s.search_selected + 1).min(count - 1)
                    } else {
                        s.search_selected.saturating_sub(1)
                    };
                    s.set_search_selected(next);
                }
                tx.instant();
                return true;
            }
            if event.key == Key::Enter && event.mods.cmd {
                if s.search_new_tab && s.search_selected == 0 {
                    s.begin_page(None);
                } else {
                    let idx = s
                        .search_selected
                        .saturating_sub(usize::from(s.search_new_tab));
                    s.open_search_hit_in_tab(idx, true);
                }
                tx.instant();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, tx| {
            if s.search_new_tab && s.search_selected == 0 {
                s.begin_page(None);
            } else {
                s.open_search_hit(s.search_selected - usize::from(s.search_new_tab));
            }
            tx.instant();
        });

    let header = row()
        .w_full()
        .h(50.)
        .pl(16.)
        .pr(12.)
        .gap(10.)
        .center_y()
        .child(rune::icon(&phosphor::MAGNIFYING_GLASS, 17.).color(t.muted))
        .child(search_input)
        .children((!s.search.text.is_empty()).then(|| {
            let clear_bg = if t.dark {
                Color::WHITE.alpha(0.08)
            } else {
                Color::BLACK.alpha(0.065)
            };
            row()
                .key("search-clear")
                .size(20., 20.)
                .center()
                .radius(999.)
                .fill(clear_bg)
                .hover(t.selected)
                .role("button")
                .label("Clear search")
                .focusable(true)
                .child(rune::icon(&phosphor::X, 11.).color(t.muted))
                .on_press_tx(|s: &mut State, tx| {
                    s.search.replace_text("");
                    s.search.focused = true;
                    s.run_search();
                    tx.instant();
                })
        }))
        .child(
            row()
                .gap(4.)
                .center_y()
                .child(
                    header_toggle(
                        "search-toggle-preview",
                        "Toggle preview pane",
                        &phosphor::SIDEBAR_SIMPLE,
                        show_preview,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        s.search_ui.show_preview = !s.search_ui.show_preview;
                        if s.search_ui.show_preview {
                            s.refresh_search_preview();
                        }
                        s.search.focused = true;
                        tx.instant();
                    }),
                )
                .child(
                    header_toggle(
                        "search-toggle-filters",
                        "Toggle search filters",
                        &phosphor::FUNNEL_SIMPLE,
                        show_filters,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        s.search_ui.show_filters = !s.search_ui.show_filters;
                        s.search.focused = true;
                        tx.instant();
                    }),
                ),
        );

    let type_label = match s.search_ui.kind_filter {
        None => "All types",
        Some(PageKind::Document) => "Pages",
        Some(PageKind::Database) => "Databases",
        Some(PageKind::Record) => "Records",
    };

    let filter_bar = show_filters.then(|| {
        col()
            .w_full()
            .child(
                row()
                    .w_full()
                    .px(12.)
                    .py(7.)
                    .gap(6.)
                    .center_y()
                    .child(
                        filter_chip(
                            "search-filter-title",
                            &phosphor::TEXT_AA,
                            "Title only",
                            s.search_ui.title_only,
                            false,
                            t,
                        )
                        .on_press_tx(|s: &mut State, tx| {
                            s.search_ui.title_only = !s.search_ui.title_only;
                            s.run_search();
                            s.search.focused = true;
                            tx.instant();
                        }),
                    )
                    .child(
                        filter_chip(
                            "search-scope",
                            globe_icon,
                            if s.all_workspaces {
                                "All workspaces"
                            } else {
                                "This workspace"
                            },
                            s.all_workspaces,
                            true,
                            t,
                        )
                        .on_press_tx(|s: &mut State, tx| {
                            s.all_workspaces = !s.all_workspaces;
                            s.run_search();
                            s.search.focused = true;
                            tx.instant();
                        }),
                    )
                    .child(
                        filter_chip(
                            "search-filter-type",
                            stack_icon,
                            type_label,
                            s.search_ui.kind_filter.is_some(),
                            true,
                            t,
                        )
                        .on_press_tx(|s: &mut State, tx| {
                            s.search_ui.kind_filter = match s.search_ui.kind_filter {
                                None => Some(PageKind::Document),
                                Some(PageKind::Document) => Some(PageKind::Database),
                                Some(PageKind::Database) => Some(PageKind::Record),
                                Some(PageKind::Record) => None,
                            };
                            s.run_search();
                            s.search.focused = true;
                            tx.instant();
                        }),
                    ),
            )
            .child(el().w_full().h(1.).fill(t.line))
    });

    // Memoize results + preview panes so caret blinks skip rebuilding 30 result rows + preview card
    let body_memo_key = (
        s.search_ui.rev,
        s.search_selected,
        show_preview,
        s.search_new_tab,
        querying,
        active_page_id.map(str::to_owned),
        s.workspace.name.clone(),
        t.dark,
        t.scale.to_bits(),
    );
    let body_row = rune::memo("search-palette-body", body_memo_key, || {
        let mut results = col().w_full().min_w(0.).px(8.).pt(6.).pb(8.).gap(2.);

        if s.search_new_tab {
            let sel = s.search_selected == 0;
            results = results
                .child(menu::section("Quick actions", true, t))
                .child(
                    row()
                        .key("search-new-page")
                        .w_full()
                        .h(36.)
                        .px(9.)
                        .gap(10.)
                        .center_y()
                        .radius(7.)
                        .fill(if sel { t.selected } else { Color::TRANSPARENT })
                        .hover(t.hover)
                        .hover_motion(Anim::INSTANT, Anim::INSTANT)
                        .role("button")
                        .label("New page")
                        .focusable(true)
                        .child(
                            row()
                                .size(20., 20.)
                                .center()
                                .radius(5.)
                                .fill(t.blue.alpha(if t.dark { 0.20 } else { 0.12 }))
                                .child(rune::icon(&phosphor::PLUS, 12.).color(t.blue)),
                        )
                        .child(
                            text("New empty page")
                                .font(TextStyle::new(13.5, 450.).family(Family::Sans).lh(18.))
                                .color(t.text)
                                .grow(1.)
                                .min_w(0.)
                                .truncate(),
                        )
                        .child(menu::badge("⌘N", t))
                        .children(sel.then(|| rune::icon(enter_icon, 12.).color(t.faint)))
                        .on_hover_change(|s: &mut State, inside, tx| {
                            if inside && s.search_selected != 0 {
                                s.set_search_selected(0);
                                tx.instant();
                            }
                        })
                        .on_press_tx(|s: &mut State, tx| {
                            s.begin_page(None);
                            tx.instant();
                        }),
                );
        }

        if s.hits.is_empty() {
            let empty_msg = if !querying && s.all_workspaces {
                "Enter a search to find pages across all workspaces."
            } else if !querying {
                "Find a page, note, or database record."
            } else {
                "No matching pages or records."
            };
            results = results.child(
                col()
                    .w_full()
                    .py(36.)
                    .px(16.)
                    .gap(6.)
                    .center()
                    .child(rune::icon(&phosphor::MAGNIFYING_GLASS, 18.).color(t.faint))
                    .child(
                        text(empty_msg)
                            .font(TextStyle::new(13., 400.).family(Family::Sans).lh(18.))
                            .color(t.muted),
                    ),
            );
        } else if querying {
            results = results.child(menu::section(
                format!("Search results ({})", s.hits.len()),
                !s.search_new_tab,
                t,
            ));
            for (i, h) in s.hits.iter().enumerate() {
                let sel_idx = i + usize::from(s.search_new_tab);
                let selected = sel_idx == s.search_selected;
                let title = if h.title.trim().is_empty() {
                    "Untitled"
                } else {
                    h.title.as_str()
                };
                let is_current = active_page_id == Some(h.page_id.as_str());
                let meta = s.search_ui.hit_meta.get(i);
                let path = meta.map(|m| m.path.as_str()).unwrap_or("");
                let edited = meta.map(|m| m.edited_label.as_str()).unwrap_or("");
                let sub = match (path.is_empty(), edited.is_empty()) {
                    (false, false) => format!("{path} · {edited}"),
                    (false, true) => path.to_owned(),
                    (true, false) => edited.to_owned(),
                    (true, true) => h.snippet.clone(),
                };
                results = results.child(
                    row()
                        .key(format!("search-hit-{i}"))
                        .w_full()
                        .min_h(48.)
                        .px(9.)
                        .py(7.)
                        .gap(10.)
                        .radius(7.)
                        .fill(if selected {
                            t.selected
                        } else {
                            Color::TRANSPARENT
                        })
                        .hover(t.hover)
                        .hover_motion(Anim::INSTANT, Anim::INSTANT)
                        .role("button")
                        .label(title)
                        .focusable(true)
                        .child(
                            row()
                                .size(20., 20.)
                                .pt(1.)
                                .center()
                                .child(hit_icon(s, h, t)),
                        )
                        .child(
                            col()
                                .grow(1.)
                                .min_w(0.)
                                .gap(2.)
                                .child(
                                    row()
                                        .w_full()
                                        .gap(6.)
                                        .center_y()
                                        .child(
                                            text(title)
                                                .font(
                                                    TextStyle::new(13.5, 500.)
                                                        .family(Family::Sans)
                                                        .lh(18.),
                                                )
                                                .color(t.text)
                                                .min_w(0.)
                                                .truncate(),
                                        )
                                        .children(
                                            is_current.then(|| menu::badge("Current page", t)),
                                        ),
                                )
                                .children((!sub.is_empty()).then(|| {
                                    text(sub)
                                        .font(
                                            TextStyle::new(12., 400.).family(Family::Sans).lh(16.),
                                        )
                                        .color(t.faint)
                                        .truncate()
                                })),
                        )
                        .children(selected.then(|| {
                            row()
                                .h_full()
                                .center_y()
                                .child(rune::icon(enter_icon, 12.).color(t.faint))
                        }))
                        .on_hover_change(move |s: &mut State, inside, tx| {
                            if inside && s.search_selected != sel_idx {
                                s.set_search_selected(sel_idx);
                                tx.instant();
                            }
                        })
                        .on_press_tx(move |s: &mut State, tx| {
                            s.open_search_hit(i);
                            tx.instant();
                        }),
                );
            }
        } else {
            let mut last_bucket: Option<&'static str> = None;
            for (i, h) in s.hits.iter().enumerate() {
                let meta = s.search_ui.hit_meta.get(i);
                let bucket = meta.map(|m| m.bucket).unwrap_or("Older");
                if last_bucket != Some(bucket) {
                    let first = last_bucket.is_none() && !s.search_new_tab;
                    results = results.child(menu::section(bucket, first, t));
                    last_bucket = Some(bucket);
                }
                let sel_idx = i + usize::from(s.search_new_tab);
                let selected = sel_idx == s.search_selected;
                let title = if h.title.trim().is_empty() {
                    "Untitled"
                } else {
                    h.title.as_str()
                };
                let is_current = active_page_id == Some(h.page_id.as_str());
                let path = meta.map(|m| m.path.as_str()).unwrap_or("");
                results = results.child(
                    row()
                        .key(format!("search-hit-{i}"))
                        .w_full()
                        .h(36.)
                        .px(9.)
                        .gap(10.)
                        .center_y()
                        .radius(7.)
                        .fill(if selected {
                            t.selected
                        } else {
                            Color::TRANSPARENT
                        })
                        .hover(t.hover)
                        .hover_motion(Anim::INSTANT, Anim::INSTANT)
                        .role("button")
                        .label(title)
                        .focusable(true)
                        .child(row().size(20., 20.).center().child(hit_icon(s, h, t)))
                        .child(
                            row()
                                .grow(1.)
                                .min_w(0.)
                                .gap(6.)
                                .center_y()
                                .child(
                                    text(title)
                                        .font(
                                            TextStyle::new(13.5, 450.).family(Family::Sans).lh(18.),
                                        )
                                        .color(t.text)
                                        .min_w(0.)
                                        .truncate(),
                                )
                                .children((!path.is_empty()).then(|| {
                                    text(format!("— {path}"))
                                        .font(
                                            TextStyle::new(12.5, 400.).family(Family::Sans).lh(18.),
                                        )
                                        .color(t.faint)
                                        .min_w(0.)
                                        .truncate()
                                })),
                        )
                        .children(is_current.then(|| menu::badge("Current", t)))
                        .children(selected.then(|| rune::icon(enter_icon, 12.).color(t.faint)))
                        .on_hover_change(move |s: &mut State, inside, tx| {
                            if inside && s.search_selected != sel_idx {
                                s.set_search_selected(sel_idx);
                                tx.instant();
                            }
                        })
                        .on_press_tx(move |s: &mut State, tx| {
                            s.open_search_hit(i);
                            tx.instant();
                        }),
                );
            }
        }

        let results_pane = col()
            .grow(1.)
            .min_w(0.)
            .min_h(340.)
            .max_h(416.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(results);

        let preview_pane = show_preview.then(|| {
            let preview_bg = if t.dark { t.bg } else { t.sidebar };
            let card = if s.search_new_tab && s.search_selected == 0 {
                new_page_preview_card(s, preview_bg, t)
            } else if let Some(preview) = &s.search_ui.preview {
                hit_preview_card(s, preview, preview_bg, t)
            } else {
                col()
                    .key("search-preview-empty")
                    .w_full()
                    .grow(1.)
                    .center()
                    .fill(preview_bg)
                    .radius(9.)
                    .border(1., t.line)
                    .child(
                        text("Select a result to preview")
                            .font(TextStyle::new(12., 400.).family(Family::Sans))
                            .color(t.faint),
                    )
            };
            col()
                .w(276.)
                .min_h(340.)
                .max_h(416.)
                .pl(4.)
                .pr(10.)
                .py(10.)
                .child(card)
        });

        row()
            .w_full()
            .child(results_pane)
            .children(preview_pane)
            .instant_changes()
    });

    let footer = rune::memo("search-palette-footer", (t.dark, t.scale.to_bits()), || {
        row()
            .w_full()
            .h(36.)
            .px(14.)
            .gap(16.)
            .center_y()
            .child(
                row()
                    .gap(18.)
                    .center_y()
                    .child(
                        row()
                            .gap(7.)
                            .center_y()
                            .child(
                                row()
                                    .gap(3.)
                                    .center_y()
                                    .child(keycap_icon(&phosphor::ARROW_UP, t))
                                    .child(keycap_icon(&phosphor::ARROW_DOWN, t)),
                            )
                            .child(
                                text("Navigate")
                                    .font(TextStyle::new(11.5, 400.).family(Family::Sans))
                                    .color(t.faint),
                            ),
                    )
                    .child(
                        row()
                            .gap(7.)
                            .center_y()
                            .child(keycap_icon(enter_icon, t))
                            .child(
                                text("Open")
                                    .font(TextStyle::new(11.5, 400.).family(Family::Sans))
                                    .color(t.faint),
                            ),
                    )
                    .child(
                        row()
                            .gap(7.)
                            .center_y()
                            .child(
                                row()
                                    .gap(3.)
                                    .center_y()
                                    .child(keycap_text("⌘", t))
                                    .child(keycap_icon(enter_icon, t)),
                            )
                            .child(
                                text("Open in new tab")
                                    .font(TextStyle::new(11.5, 400.).family(Family::Sans))
                                    .color(t.faint),
                            ),
                    ),
            )
            .child(el().grow(1.))
            .child(
                row().gap(7.).center_y().child(keycap_text("Esc", t)).child(
                    text("Close")
                        .font(TextStyle::new(11.5, 400.).family(Family::Sans))
                        .color(t.faint),
                ),
            )
    });

    el().key("modal-scrim")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .fill(Color::BLACK.alpha(if t.dark { 0.42 } else { 0.18 }))
        .transition(super::motion::scrim())
        .center()
        .child(
            col()
                .key("modal")
                .w(width)
                .fill(t.menu)
                .radius(12.)
                .shadow(
                    20.,
                    56.,
                    Color::BLACK.alpha(if t.dark { 0.56 } else { 0.16 }),
                )
                .border(1., t.line)
                .role("dialog")
                .label(if s.search_new_tab {
                    "Open in new tab"
                } else {
                    "Search"
                })
                .modal(true, |s: &mut State| s.modal = None)
                .transition(super::motion::modal())
                .child(header.instant_changes())
                .child(el().w_full().h(1.).fill(t.line))
                .children(filter_bar.map(|bar| bar.instant_changes()))
                .child(body_row)
                .children(
                    s.error
                        .as_ref()
                        .map(|err| label(err, t.error).wrap().px(14.).pb(8.)),
                )
                .child(el().w_full().h(1.).fill(t.line))
                .child(footer),
        )
}

fn new_page_preview_card(s: &State, preview_bg: Color, t: Theme) -> El {
    col()
        .key("search-preview-card")
        .w_full()
        .grow(1.)
        .fill(preview_bg)
        .radius(9.)
        .border(1., t.line)
        .child(
            row().w_full().px(14.).pt(10.).pb(8.).child(
                text("New page")
                    .font(TextStyle::new(11.5, 400.).family(Family::Sans).lh(15.))
                    .color(t.faint),
            ),
        )
        .child(el().w_full().h(1.).fill(t.line))
        .child(
            col()
                .w_full()
                .grow(1.)
                .padding(14.)
                .gap(10.)
                .child(
                    row()
                        .size(28., 28.)
                        .center()
                        .radius(7.)
                        .fill(t.blue.alpha(if t.dark { 0.20 } else { 0.12 }))
                        .child(rune::icon(&phosphor::PLUS, 14.).color(t.blue)),
                )
                .child(
                    text("Create an empty page")
                        .font(TextStyle::new(15.5, 600.).family(Family::Sans).lh(20.))
                        .color(t.text),
                )
                .child(
                    text("Opens a blank page in a new tab with Page and Database choices.")
                        .font(TextStyle::new(12.5, 400.).family(Family::Sans).lh(19.))
                        .color(t.muted)
                        .wrap(),
                )
                .child(el().grow(1.))
                .child(el().w_full().h(1.).fill(t.line))
                .child(
                    row()
                        .w_full()
                        .pt(2.)
                        .child(
                            text(format!("{} workspace", s.workspace.name))
                                .font(TextStyle::new(11., 400.).family(Family::Sans))
                                .color(t.faint)
                                .grow(1.),
                        )
                        .child(
                            text("Instant")
                                .font(TextStyle::new(11., 400.).family(Family::Sans))
                                .color(t.faint),
                        ),
                ),
        )
}

fn hit_preview_card(s: &State, preview: &SearchPreview, preview_bg: Color, t: Theme) -> El {
    let icon_el = if !preview.icon.is_empty() {
        super::custom_icon::render(s, &preview.icon, 24., t.text, t)
    } else {
        let glyph = match preview.kind {
            PageKind::Database => &phosphor::TABLE,
            PageKind::Record => &phosphor::FILE,
            PageKind::Document => &phosphor::FILE_TEXT,
        };
        rune::icon(glyph, 20.).color(t.muted)
    };
    let props_section = (!preview.props.is_empty()).then(|| {
        col()
            .w_full()
            .gap(6.)
            .pb(10.)
            .children(preview.props.iter().map(|prop| {
                let value_el = if let Some(color) = &prop.pill_color {
                    let dot = super::property_value::option_tag_dot(color, t.dark);
                    let fill = super::property_value::option_tag_fill(color, t.dark);
                    row()
                        .h(22.)
                        .pl(8.)
                        .pr(9.)
                        .gap(6.)
                        .center_y()
                        .radius(999.)
                        .fill(fill)
                        .child(el().size(6., 6.).radius(999.).fill(dot))
                        .child(
                            text(&prop.value)
                                .font(TextStyle::new(11.5, 500.).family(Family::Sans).lh(15.))
                                .color(t.text)
                                .truncate(),
                        )
                } else {
                    row().h(22.).pl(8.).center_y().min_w(0.).child(
                        text(&prop.value)
                            .font(TextStyle::new(12., 400.).family(Family::Sans).lh(16.))
                            .color(t.text)
                            .truncate(),
                    )
                };
                row()
                    .w_full()
                    .h(22.)
                    .gap(8.)
                    .center_y()
                    .child(
                        text(&prop.name)
                            .font(TextStyle::new(12., 400.).family(Family::Sans).lh(16.))
                            .color(t.faint)
                            .w(74.)
                            .truncate(),
                    )
                    .child(row().grow(1.).min_w(0.).center_y().child(value_el))
            }))
    });

    col()
        .key("search-preview-card")
        .w_full()
        .grow(1.)
        .fill(preview_bg)
        .radius(9.)
        .border(1., t.line)
        .child(
            row().w_full().px(14.).pt(10.).pb(8.).child(
                text(if preview.breadcrumb.is_empty() {
                    preview.workspace_name.as_str()
                } else {
                    preview.breadcrumb.as_str()
                })
                .font(TextStyle::new(11.5, 400.).family(Family::Sans).lh(15.))
                .color(t.faint)
                .truncate(),
            ),
        )
        .child(el().w_full().h(1.).fill(t.line))
        .child(
            col()
                .w_full()
                .grow(1.)
                .padding(14.)
                .gap(10.)
                .child(icon_el)
                .child(
                    text(&preview.title)
                        .font(TextStyle::new(15.5, 600.).family(Family::Sans).lh(20.))
                        .color(t.text)
                        .wrap(),
                )
                .children(props_section)
                .children((!preview.props.is_empty()).then(|| el().w_full().h(1.).fill(t.line)))
                .child(
                    text(if preview.excerpt.is_empty() {
                        "Empty page"
                    } else {
                        preview.excerpt.as_str()
                    })
                    .font(TextStyle::new(12.5, 400.).family(Family::Sans).lh(19.))
                    .color(if preview.excerpt.is_empty() {
                        t.faint
                    } else {
                        t.muted
                    })
                    .wrap(),
                )
                .child(el().grow(1.))
                .child(el().w_full().h(1.).fill(t.line))
                .child(
                    row()
                        .w_full()
                        .pt(2.)
                        .gap(8.)
                        .child(
                            text(format!("{} workspace", preview.workspace_name))
                                .font(TextStyle::new(11., 400.).family(Family::Sans))
                                .color(t.faint)
                                .grow(1.)
                                .min_w(0.)
                                .truncate(),
                        )
                        .children((!preview.edited_label.is_empty()).then(|| {
                            text(&preview.edited_label)
                                .font(TextStyle::new(11., 400.).family(Family::Sans))
                                .color(t.faint)
                        })),
                ),
        )
}

fn trash(s: &State, t: Theme) -> El {
    col()
        .gap(8.)
        .w_full()
        .child(
            text("Items stay in Trash for 30 days.")
                .font(TextStyle::new(12.5, 400.).family(Family::Sans))
                .color(t.muted),
        )
        .child(
            col()
                .w_full()
                .max_h(460.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .children(s.trash.iter().enumerate().map(|(i, p)| {
                    let id = p.id.clone();
                    row()
                        .w_full()
                        .h(42.)
                        .px(6.)
                        .gap(10.)
                        .center_y()
                        .radius(6.)
                        .hover(t.hover)
                        .child(
                            row()
                                .grow(1.)
                                .min_w(0.)
                                .gap(8.)
                                .center_y()
                                .child(el().size(20., 20.).center().child(if p.icon.is_empty() {
                                    rune::icon(&super::icons::PAGE_BLANK, 16.).color(t.muted)
                                } else {
                                    super::custom_icon::render(s, &p.icon, 16., t.text, t)
                                }))
                                .child(
                                    super::theme::sized_label(&p.title, 13.5, t.text)
                                        .grow(1.)
                                        .min_w(0.)
                                        .truncate(),
                                ),
                        )
                        .child(button(format!("restore-{i}"), "Restore", t).on_press_tx(
                            move |s: &mut State, tx| {
                                tx.instant();
                                s.restore_page(&id);
                            },
                        ))
                }))
                .children(s.trash.is_empty().then(|| {
                    text("Trash is empty")
                        .font(TextStyle::new(13., 400.).family(Family::Sans))
                        .color(t.muted)
                        .padding(20.)
                })),
        )
}

fn views(s: &State, t: Theme) -> El {
    let Some(db) = s.tab().and_then(|t| t.database.as_ref()) else {
        return col();
    };
    let query = s.view_search.text.to_lowercase();
    let input = super::inputs::menu_search(&s.view_search, "view-search", "Search views…", t)
        .label("Search views")
        .on_edit(|s: &mut State| &mut s.view_search)
        .on_input_change(|_: &mut State, tx| tx.instant())
        .on_submit(|s: &mut State, tx| {
            let query = s.view_search.text.to_lowercase();
            let index = s.tab().and_then(|t| t.database.as_ref()).and_then(|db| {
                db.views
                    .iter()
                    .position(|v| v.name.to_lowercase().contains(&query))
            });
            if let Some(index) = index {
                if s.select_database_view(index) {
                    s.modal = None;
                }
            }
            tx.instant();
        });
    col()
        .w_full()
        .min_h(0.)
        .shrink()
        .gap(2.)
        .child(menu::search_input_row(input, t))
        .child(menu::section("Views", true, t))
        .child(
            col()
                .key("view-options")
                .w_full()
                .max_h(320.)
                .min_h(0.)
                .shrink()
                .gap(1.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .children(
                    db.views
                        .iter()
                        .enumerate()
                        .filter(|(_, view)| view.name.to_lowercase().contains(&query))
                        .map(|(i, v)| {
                            let selected = s.tab().is_some_and(|tab| tab.view == i);
                            menu::row_item(
                                format!("select-view-{i}"),
                                &v.name,
                                super::view_icons::for_view(v, t.muted, t.dark)
                                    .key(format!("view-option-icon-{i}")),
                                t,
                            )
                            .fill(if selected {
                                t.selected
                            } else {
                                Color::TRANSPARENT
                            })
                            .child(menu::end(
                                format!("select-view-{i}-end"),
                                selected.then_some(&menu::CHECK),
                                t,
                            ))
                            .on_press_tx(move |s: &mut State, tx| {
                                if s.select_database_view(i) {
                                    s.modal = None;
                                }
                                tx.instant();
                            })
                        }),
                ),
        )
}
