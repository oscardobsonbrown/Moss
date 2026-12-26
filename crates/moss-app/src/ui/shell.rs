use super::theme::{Theme, button, label};
use crate::state::{Modal, State};
use rune::*;
use std::hash::{Hash, Hasher};

use super::phosphor::{
    CARET_LEFT as BACK_ICON, CARET_RIGHT as FORWARD_ICON, NOTE_PENCIL as COMPOSE_ICON,
    SIDEBAR_SIMPLE as SIDEBAR_ICON,
};
fn shell_icon(
    key: impl Into<String>,
    name: &str,
    icon: &'static Icon,
    enabled: bool,
    t: Theme,
) -> El {
    row()
        .key(key)
        .size(28., 28.)
        .center()
        .radius(5.)
        .hover(t.hover)
        .role("button")
        .label(name)
        .focusable(enabled)
        .child(rune::icon(icon, 18.).color(if enabled {
            t.muted
        } else {
            t.faint.alpha(0.45)
        }))
}

pub(super) fn compose_button(key: &str, t: Theme) -> El {
    shell_icon(key, "New page", &COMPOSE_ICON, true, t).on_press_tx(|s: &mut State, tx| {
        s.begin_page(None);
        tx.instant();
    })
}

pub fn titlebar(s: &State, cx: &mut Cx<State>, t: Theme, sidebar_width: f32) -> El {
    let insets = cx.chrome_insets();
    let compact_header = s.sidebar_collapsed() || s.focus_mode.enabled;
    let back_enabled = s.navigation_position > 0 && !s.navigation_history.is_empty();
    let forward_enabled = s.navigation_position + 1 < s.navigation_history.len();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    insets.leading.to_bits().hash(&mut hasher);
    insets.trailing.to_bits().hash(&mut hasher);
    sidebar_width.to_bits().hash(&mut hasher);
    compact_header.hash(&mut hasher);
    s.active.hash(&mut hasher);
    back_enabled.hash(&mut hasher);
    forward_enabled.hash(&mut hasher);
    t.dark.hash(&mut hasher);
    t.bg.r.to_bits().hash(&mut hasher);
    t.text_scale.to_bits().hash(&mut hasher);
    t.scale.to_bits().hash(&mut hasher);
    s.tabs.len().hash(&mut hasher);
    for tab in &s.tabs {
        tab.page.id.hash(&mut hasher);
        tab.page.icon.hash(&mut hasher);
        super::custom_icon::memo_state(s, &tab.page.icon).hash(&mut hasher);
        tab.title.text.hash(&mut hasher);
    }
    if let Some(sess) = &s.recorder.session {
        sess.owner_page_id.hash(&mut hasher);
        (sess.phase as u8).hash(&mut hasher);
    }
    let version = hasher.finish();
    rune::memo("titlebar", version, || {
        let light = t.bg.r >= 0.1;
        let tabs = s.tabs.iter().enumerate().map(|(i, tab)| {
            let title = if tab.title.text.is_empty() {
                "Untitled"
            } else {
                &tab.title.text
            };
            row()
                .key(format!("tab-{i}"))
                .h(28.)
                .min_w(100.)
                .max_w(240.)
                .px(5.)
                .gap(7.)
                .center_y()
                .radius(7.)
                .hover(t.hover)
                .hover_group()
                .child({
                    let indicator = el()
                        .key(format!("tab-indicator-{i}"))
                        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                        .radius(7.)
                        .fill(if light { t.bg } else { t.selected })
                        .border(1., t.line)
                        .opacity(if i == s.active { 1. } else { 0. })
                        .opacity_motion(super::motion::TAB_INDICATOR);
                    if light {
                        indicator.shadow(1., 3., Color::BLACK.alpha(0.08))
                    } else {
                        indicator
                    }
                })
                .child(
                    row()
                        .min_w(0.)
                        .max_w(187.)
                        .h_full()
                        .gap(7.)
                        .center_y()
                        .role("tab")
                        .label(title)
                        .focus_selected(i == s.active)
                        .focusable(true)
                        .child(row().size(20., 20.).center().child(
                            if s.recorder.is_live_on(&tab.page.id) {
                                el().size(7., 7.).radius(3.5).fill(
                                    if s.recorder.is_paused_on(&tab.page.id) {
                                        rune::color::oklch(0.68, 0.14, 75.)
                                    } else {
                                        t.error
                                    },
                                )
                            } else if tab.page.icon.is_empty() {
                                rune::icon(&super::icons::PAGE_BLANK, 16.).color(t.muted)
                            } else if moss_core::custom_icon_asset(&tab.page.icon).is_some() {
                                super::custom_icon::render(s, &tab.page.icon, 16., t.muted, t)
                            } else {
                                super::theme::sized_label(&tab.page.icon, 14., t.muted)
                            },
                        ))
                        .child({
                            let title = label(title, if i == s.active { t.text } else { t.muted });
                            if light {
                                title.min_w(0.).grow(1.).truncate()
                            } else {
                                title.truncate()
                            }
                        })
                        .on_press_tx(move |s: &mut State, _| {
                            if !s.flush_current() {
                                return;
                            }
                            s.active = i;
                            s.filter = TextEdit::new(&s.tabs[i].title_search);
                            let page = s.tabs[i].page.clone();
                            if s.recorder.sheet.open
                                && s.recorder.sheet.page_id.as_deref() != Some(page.id.as_str())
                            {
                                s.close_transcript_sheet();
                            }
                            s.load_comments(&page.id);
                            s.record_navigation_deferred(Some(&page), &page.id);
                            s.defer_save_preferences();
                        }),
                )
                .child({
                    let close = row()
                        .key(format!("close-tab-{i}"))
                        .size(20., 20.)
                        .center()
                        .radius(5.)
                        .hover(t.hover)
                        .role("button")
                        .label("Close tab")
                        .focusable(true)
                        .child(rune::icon(&super::phosphor::X, 14.).color(t.muted))
                        .on_press_tx(move |s: &mut State, tx| {
                            tx.instant();
                            s.close_tab(i);
                        });
                    if i != s.active {
                        close.focusable(false).group_opacity(0., 1.)
                    } else {
                        close
                    }
                })
        });
        row()
            .key("titlebar")
            .w_full()
            .h(super::CHROME_EDGE)
            .fill(t.sidebar)
            .window_drag()
            .center_y()
            .pl((sidebar_width + 8.).max(insets.leading + 8.))
            .pr(insets.trailing + 8.)
            .children(compact_header.then(|| compose_button("sidebar-compose", t)))
            .children(compact_header.then(|| {
                row().w(16.).h(28.).center().child(
                    el().key("sidebar-header-divider")
                        .size(1., 18.)
                        .fill(t.line)
                        .role("separator"),
                )
            }))
            .child({
                let button = shell_icon("history-back", "Back", &BACK_ICON, back_enabled, t);
                if back_enabled {
                    button.on_press_tx(|s: &mut State, tx| {
                        s.navigate_history(false);
                        tx.instant();
                    })
                } else {
                    button
                }
            })
            .child({
                let button = shell_icon(
                    "history-forward",
                    "Forward",
                    &FORWARD_ICON,
                    forward_enabled,
                    t,
                );
                if forward_enabled {
                    button.on_press_tx(|s: &mut State, tx| {
                        s.navigate_history(true);
                        tx.instant();
                    })
                } else {
                    button
                }
            })
            .child(
                row()
                    .key("tab-strip")
                    .grow(1.)
                    .min_w(0.)
                    .h_full()
                    .scroll_x()
                    .child(
                        row().h_full().gap(4.).center_y().children(tabs).child(
                            shell_icon("new-tab", "New tab", &super::phosphor::PLUS, true, t)
                                .size(28., 28.)
                                .on_press(|s: &mut State| s.open_new_tab_search()),
                        ),
                    ),
            )
            .children((!compact_header).then(|| {
                el().key("sidebar-header-divider")
                    .absolute(sidebar_width - 0.5, (super::CHROME_EDGE - 18.) / 2.)
                    .size(1., 18.)
                    .fill(t.line)
                    .role("separator")
            }))
            .children((!compact_header).then(|| {
                row()
                    .key("sidebar-header")
                    .absolute(insets.leading + 8., (super::CHROME_EDGE - 28.) / 2.)
                    .w((sidebar_width - insets.leading - 16.).max(0.))
                    .h(28.)
                    .pr(8.)
                    .center_y()
                    .child(el().grow(1.))
                    .child(compose_button("sidebar-compose", t))
            }))
    })
}
pub fn sidebar(s: &State, t: Theme, width: f32) -> El {
    let compact = s.sidebar_compact();
    let theme_key = (
        t.dark,
        t.bg.r.to_bits(),
        t.text_scale.to_bits(),
        t.scale.to_bits(),
    );
    let search = rune::memo("search-button", (compact, theme_key), || {
        row()
            .key("search-button")
            .w_full()
            .h(32.)
            .px(12.)
            .gap(8.)
            .center_y()
            .radius(6.)
            .border(1., if compact { Color::TRANSPARENT } else { t.line })
            .hover(super::sidebar_actions::row_hover(t))
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .press(super::sidebar_actions::row_press(t))
            .role("button")
            .label("Search")
            .focusable(true)
            .child(
                rune::icon(&super::sidebar_actions::SEARCH, 16.)
                    .color(t.faint)
                    .key("sidebar-search-icon")
                    .offset(if compact { -8. } else { 0. }, 0.)
                    .offset_motion(super::motion::SIDEBAR)
                    .w(20.),
            )
            .child(
                t.label("Search", t.faint)
                    .font(TextStyle::new(14., 400.).family(Family::Sans))
                    .key("sidebar-search-label")
                    .grow(1.)
                    .opacity(if compact { 0. } else { 1. })
                    .opacity_motion(super::motion::SIDEBAR),
            )
            .child(
                t.label("⌘K", t.faint)
                    .key("sidebar-search-shortcut")
                    .opacity(if compact { 0. } else { 1. })
                    .opacity_motion(super::motion::SIDEBAR),
            )
            .on_press(|s: &mut State| s.open_search())
    });
    let collapsed = s.sidebar_collapsed();
    let focus_mode = s.focus_mode.enabled;
    let workspace_open = s.modal == Some(Modal::Workspace);
    let footer = rune::memo(
        "sidebar-footer",
        (
            compact,
            collapsed,
            focus_mode,
            workspace_open,
            &s.workspace.id,
            &s.workspace.name,
            &s.workspace.icon,
            super::custom_icon::memo_state(s, &s.workspace.icon),
            theme_key,
        ),
        || {
            let toggle_key = if collapsed || focus_mode {
                "sidebar-expand"
            } else {
                "sidebar-collapse"
            };
            let toggle_label = if focus_mode {
                "Pin sidebar"
            } else if collapsed {
                "Expand sidebar"
            } else {
                "Collapse sidebar"
            };
            let workspace_trigger = row()
                .key("workspace-picker")
                .h(40.)
                .px(12.)
                .gap(8.)
                .center_y()
                .radius(5.)
                .fill(if workspace_open {
                    t.selected
                } else {
                    t.sidebar
                })
                .hover(super::sidebar_actions::row_hover(t))
                .hover_motion(Anim::INSTANT, Anim::INSTANT)
                .press(super::sidebar_actions::row_press(t))
                .role("button")
                .label("Switch workspace")
                .expanded(workspace_open)
                .focusable(true)
                .child(
                    el().key("sidebar-workspace-icon")
                        .size(20., 24.)
                        .offset(if compact { -8. } else { 0. }, 0.)
                        .offset_motion(super::motion::SIDEBAR)
                        .center()
                        .child(super::custom_icon::render(
                            s,
                            &s.workspace.icon,
                            16.,
                            t.text,
                            t,
                        )),
                )
                .child(
                    text(&s.workspace.name)
                        .key("sidebar-workspace-name")
                        .font(TextStyle::new(14., 500.))
                        .color(t.text)
                        .truncate()
                        .grow(1.)
                        .min_w(0.)
                        .opacity(if compact { 0. } else { 1. })
                        .opacity_motion(super::motion::SIDEBAR),
                )
                .child(
                    rune::icon(&super::view_icons::TOOLBAR_CARET, 16.)
                        .key("sidebar-workspace-chevron")
                        .color(t.text)
                        .opacity(if compact { 0. } else { 1. })
                        .opacity_motion(super::motion::SIDEBAR),
                )
                .on_press(|s: &mut State| {
                    if s.sidebar_collapsed() {
                        s.open_sidebar_reveal_for_keyboard();
                    }
                    s.modal = Some(Modal::Workspace);
                });
            let toggle_button = row()
                .key(toggle_key)
                .size(28., 28.)
                .center()
                .radius(5.)
                .hover(super::sidebar_actions::row_hover(t))
                .hover_motion(Anim::INSTANT, Anim::INSTANT)
                .press(super::sidebar_actions::row_press(t))
                .role("button")
                .label(toggle_label)
                .focusable(true)
                .child(
                    rune::icon(&SIDEBAR_ICON, 18.)
                        .key(format!("sidebar-icon-{toggle_key}"))
                        .color(t.muted),
                )
                .on_press_tx(|s: &mut State, tx| {
                    s.toggle_sidebar();
                    tx.instant();
                });
            if compact {
                col()
                    .w_full()
                    .gap(4.)
                    .child(
                        row()
                            .h(12.)
                            .w(28.)
                            .center()
                            .child(el().key("rail-group-utilities").size(20., 1.).fill(t.line)),
                    )
                    .child(toggle_button)
                    .child(workspace_trigger.w_full())
                    .child(el().h(8.))
            } else {
                col()
                    .w_full()
                    .gap(4.)
                    .child(el().h(4.))
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(4.)
                            .child(workspace_trigger.grow(1.).min_w(0.))
                            .child(toggle_button),
                    )
                    .child(el().h(4.))
            }
        },
    );
    let scroll_fade_strength = |hidden: f32| -> f32 {
        let k = (hidden / 24.).clamp(0., 1.);
        k * k * (3. - 2. * k)
    };
    let scroll_pos = s.sidebar_sections.scroll.get();
    let top_fade = Live::new(scroll_fade_strength(scroll_pos.offset[1]));
    let bottom_fade = Live::new(scroll_fade_strength(
        (scroll_pos.max[1] - scroll_pos.offset[1]).max(0.),
    ));
    let fade_stops = [
        (0.00, t.sidebar.alpha(1.000)),
        (0.14, t.sidebar.alpha(0.840)),
        (0.28, t.sidebar.alpha(0.600)),
        (0.42, t.sidebar.alpha(0.390)),
        (0.56, t.sidebar.alpha(0.220)),
        (0.70, t.sidebar.alpha(0.105)),
        (0.85, t.sidebar.alpha(0.030)),
        (1.00, t.sidebar.alpha(0.000)),
    ];
    col()
        .key("sidebar")
        .motion(Spring::NONE)
        .w(width)
        .min_w(width)
        .h_full()
        .fill(t.sidebar)
        .px(8.)
        .gap(2.)
        .child(el().h(6.))
        .child(search)
        .child(el().h(18.))
        .child(
            col()
                .grow(1.)
                .min_h(0.)
                .w_full()
                .child(
                    col()
                        .key("sidebar-scroll")
                        .drawn_rect_into(&s.sidebar_sections.viewport_rect)
                        .grow(1.)
                        .min_h(0.)
                        .w_full()
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .scroll_margin(36.)
                        .on_scroll_offset({
                            let scroll = s.sidebar_sections.scroll.clone();
                            let top_fade = top_fade.clone();
                            let bottom_fade = bottom_fade.clone();
                            move |position| {
                                scroll.set(position);
                                let top = (position.offset[1] / 24.).clamp(0., 1.);
                                let bottom = ((position.max[1] - position.offset[1]).max(0.) / 24.)
                                    .clamp(0., 1.);
                                top_fade.set(top * top * (3. - 2. * top));
                                bottom_fade.set(bottom * bottom * (3. - 2. * bottom));
                            }
                        })
                        .child(super::sidebar_sections::view(s, t, width)),
                )
                .child(
                    el().key("sidebar-scroll-fade-top")
                        .pin(Some(0.), Some(0.), Some(0.), None)
                        .h(44.)
                        .linear_gradient(std::f32::consts::PI, fade_stops)
                        .live_opacity(&top_fade)
                        .inert()
                        .a11y_hidden(),
                )
                .child(
                    el().key("sidebar-scroll-fade-bottom")
                        .pin(Some(0.), None, Some(0.), Some(0.))
                        .h(44.)
                        .linear_gradient(0., fade_stops)
                        .live_opacity(&bottom_fade)
                        .inert()
                        .a11y_hidden(),
                ),
        )
        .child(footer)
}
fn toolbar_icon(
    icon: &'static Icon,
    size: f32,
    base: Color,
    cover: Option<(Color, &Live<f32>, &Live<f32>)>,
) -> El {
    let Some((over, over_live, base_live)) = cover else {
        return rune::icon(icon, size).color(base);
    };
    el().size(size, size)
        .child(
            rune::icon(icon, size)
                .color(over)
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .live_opacity(over_live),
        )
        .child(
            rune::icon(icon, size)
                .color(base)
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .live_opacity(base_live)
                .inert()
                .a11y_hidden(),
        )
}

fn toolbar_title(title: &str, base: Color, cover: Option<(Color, &Live<f32>, &Live<f32>)>) -> El {
    let Some((over, over_live, base_live)) = cover else {
        return label(title, base).truncate().min_w(0.);
    };
    row()
        .min_w(0.)
        .child(
            label(title, over)
                .truncate()
                .min_w(0.)
                .live_opacity(over_live),
        )
        .child(
            label(title, base)
                .truncate()
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .live_opacity(base_live)
                .inert()
                .a11y_hidden(),
        )
}

fn toolbar_separator(base: Color, cover: Option<(Color, &Live<f32>, &Live<f32>)>) -> El {
    let Some((over, over_live, base_live)) = cover else {
        return super::theme::sized_label("/", 13., base)
            .px(2.)
            .a11y_hidden();
    };
    row()
        .px(2.)
        .a11y_hidden()
        .child(
            super::theme::sized_label("/", 13., over)
                .live_opacity(over_live)
                .a11y_hidden(),
        )
        .child(
            super::theme::sized_label("/", 13., base)
                .pin(Some(2.), Some(0.), None, None)
                .live_opacity(base_live)
                .inert()
                .a11y_hidden(),
        )
}

fn breadcrumb_ancestor_button(
    s: &State,
    ancestor: &moss_core::BreadcrumbItem,
    t: Theme,
    button_hover: Color,
    cover_colors: Option<super::page_cover::CoverToolbarColors>,
    over_muted: Option<(Color, &Live<f32>, &Live<f32>)>,
) -> El {
    let title = if ancestor.title.is_empty() {
        "Untitled"
    } else {
        ancestor.title.as_str()
    };
    let target_id = ancestor.id.clone();
    row()
        .key(format!("breadcrumb-ancestor-{}", ancestor.id))
        .h(26.)
        .px(5.)
        .gap(5.)
        .center_y()
        .radius(5.)
        .hover(button_hover)
        .role("button")
        .label(format!("Open {title}"))
        .focusable(true)
        .child(
            el().key(format!("breadcrumb-ancestor-icon-{}", ancestor.id))
                .size(18., 18.)
                .center()
                .child(if ancestor.icon.is_empty() {
                    toolbar_icon(&super::icons::PAGE_BLANK, 16., t.muted, over_muted)
                } else {
                    super::custom_icon::render(
                        s,
                        &ancestor.icon,
                        16.,
                        cover_colors.map_or(t.muted, |c| c.muted),
                        t,
                    )
                }),
        )
        .child(
            toolbar_title(title, t.muted, over_muted)
                .key(format!("breadcrumb-ancestor-title-{}", ancestor.id))
                .max_w(160.)
                .min_w(0.),
        )
        .on_press_tx(move |s: &mut State, tx| {
            s.open_page(&target_id, false);
            tx.instant();
        })
}

pub fn breadcrumb_overflow_popup(s: &State, t: Theme) -> Option<El> {
    let tab = s.tab()?;
    if tab.ancestors.len() < 3 {
        return None;
    }
    let hidden = &tab.ancestors[1..tab.ancestors.len() - 1];
    let items = hidden.iter().map(|ancestor| {
        let title = if ancestor.title.is_empty() {
            "Untitled"
        } else {
            ancestor.title.as_str()
        };
        let target_id = ancestor.id.clone();
        let icon = if ancestor.icon.is_empty() {
            rune::icon(&super::icons::PAGE_BLANK, 16.).color(t.muted)
        } else {
            super::custom_icon::render(s, &ancestor.icon, 16., t.text, t)
        };
        super::menu::row_item(
            format!("breadcrumb-overflow-item-{}", ancestor.id),
            title,
            icon,
            t,
        )
        .on_press_tx(move |s: &mut State, tx| {
            s.open_page(&target_id, false);
            tx.instant();
        })
    });
    Some(
        col()
            .key("breadcrumb-overflow-menu")
            .w(240.)
            .max_h(320.)
            .padding(6.)
            .gap(2.)
            .fill(t.menu)
            .radius(8.)
            .border(1., t.line)
            .shadow(4., 16., Color::BLACK.alpha(0.16))
            .role("menu")
            .label("Hidden breadcrumb levels")
            .focus_group()
            .focus_return("breadcrumb-overflow")
            .modal(true, |s: &mut State| s.modal = None)
            .transition(super::motion::popover(Side::Bottom, Align::Start))
            .child(
                col()
                    .w_full()
                    .min_h(0.)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .gap(2.)
                    .children(items),
            )
            .anchored_fit("breadcrumb-overflow", Side::Bottom, Align::Start, 4.),
    )
}

pub(super) fn page_toolbar(
    s: &State,
    t: Theme,
    cover_tone: Option<super::page_cover::CoverToolbarTone>,
) -> El {
    let mut toolbar_hasher = std::collections::hash_map::DefaultHasher::new();
    t.dark.hash(&mut toolbar_hasher);
    t.bg.r.to_bits().hash(&mut toolbar_hasher);
    t.text_scale.to_bits().hash(&mut toolbar_hasher);
    t.scale.to_bits().hash(&mut toolbar_hasher);
    s.presence_open.hash(&mut toolbar_hasher);
    s.active.hash(&mut toolbar_hasher);
    (s.modal == Some(Modal::BreadcrumbOverflow)).hash(&mut toolbar_hasher);
    cover_tone.hash(&mut toolbar_hasher);
    if let Some(tab) = s.tab() {
        true.hash(&mut toolbar_hasher);
        tab.page.id.hash(&mut toolbar_hasher);
        tab.page.icon.hash(&mut toolbar_hasher);
        super::custom_icon::memo_state(s, &tab.page.icon).hash(&mut toolbar_hasher);
        tab.title.text.hash(&mut toolbar_hasher);
        tab.ancestors.len().hash(&mut toolbar_hasher);
        for ancestor in &tab.ancestors {
            ancestor.hash(&mut toolbar_hasher);
            super::custom_icon::memo_state(s, &ancestor.icon).hash(&mut toolbar_hasher);
        }
        s.agent_presence.get(&tab.page.id).hash(&mut toolbar_hasher);
        s.recorder
            .is_recording_on(&tab.page.id)
            .hash(&mut toolbar_hasher);
        s.recorder
            .is_paused_on(&tab.page.id)
            .hash(&mut toolbar_hasher);
    } else {
        false.hash(&mut toolbar_hasher);
    }
    let toolbar_version = toolbar_hasher.finish();
    rune::memo("page-toolbar", toolbar_version, || {
        let cover_colors = cover_tone.map(super::page_cover::cover_toolbar_colors);
        let button_hover = cover_colors.map_or(t.hover, |c| c.hover);
        let overflow_open = s.modal == Some(Modal::BreadcrumbOverflow);
        let mut bar = row()
            .key("page-toolbar")
            .h(super::PAGE_TOOLBAR_HEIGHT)
            .w_full()
            .pl(8.)
            .pr(16.)
            .center_y()
            .gap(6.);
        if let (Some(tab), Some(_)) = (s.tab(), cover_colors) {
            bar = bar.pin(Some(0.), Some(0.), Some(0.), None).child(
                el().key("page-toolbar-backdrop")
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .fill(t.bg)
                    .live_opacity(&tab.toolbar_backdrop)
                    .on_press_tx(|_: &mut State, tx| tx.instant())
                    .a11y_hidden(),
            );
        }
        bar.children(s.tab().map(|tab| {
            let id = tab.page.id.clone();
            let anchor = format!("page-toolbar-icon-{id}");
            let key = anchor.clone();
            let over_muted =
                cover_colors.map(|c| (c.muted, &tab.toolbar_over_cover, &tab.toolbar_backdrop));
            let over_sep = cover_colors.map(|c| {
                (
                    c.muted.alpha(c.muted.a * 0.65),
                    &tab.toolbar_over_cover,
                    &tab.toolbar_backdrop,
                )
            });
            let over_text =
                cover_colors.map(|c| (c.text, &tab.toolbar_over_cover, &tab.toolbar_backdrop));
            let mut crumbs = row().gap(2.).center_y().min_w(0.);
            if tab.ancestors.len() >= 3 {
                crumbs = crumbs
                    .child(breadcrumb_ancestor_button(
                        s,
                        &tab.ancestors[0],
                        t,
                        button_hover,
                        cover_colors,
                        over_muted,
                    ))
                    .child(toolbar_separator(t.faint, over_sep))
                    .child(
                        row()
                            .key("breadcrumb-overflow")
                            .size(26., 26.)
                            .center()
                            .radius(5.)
                            .hover(button_hover)
                            .role("button")
                            .label("Show hidden breadcrumb levels")
                            .expanded(overflow_open)
                            .focusable(true)
                            .child(toolbar_icon(
                                &super::phosphor::DOTS_THREE,
                                16.,
                                t.muted,
                                over_muted,
                            ))
                            .on_press(|s: &mut State| {
                                s.modal = if s.modal == Some(Modal::BreadcrumbOverflow) {
                                    None
                                } else {
                                    Some(Modal::BreadcrumbOverflow)
                                };
                            }),
                    )
                    .child(toolbar_separator(t.faint, over_sep))
                    .child(breadcrumb_ancestor_button(
                        s,
                        tab.ancestors.last().unwrap(),
                        t,
                        button_hover,
                        cover_colors,
                        over_muted,
                    ))
                    .child(toolbar_separator(t.faint, over_sep));
            } else {
                for ancestor in &tab.ancestors {
                    crumbs = crumbs
                        .child(breadcrumb_ancestor_button(
                            s,
                            ancestor,
                            t,
                            button_hover,
                            cover_colors,
                            over_muted,
                        ))
                        .child(toolbar_separator(t.faint, over_sep));
                }
            }
            crumbs.child(
                row()
                    .h(26.)
                    .pl(2.)
                    .gap(2.)
                    .center_y()
                    .min_w(0.)
                    .child(
                        el().key(key)
                            .size(24., 26.)
                            .center()
                            .radius(4.)
                            .hover(button_hover)
                            .role("button")
                            .label("Change page icon")
                            .focusable(true)
                            .child(if tab.page.icon.is_empty() {
                                toolbar_icon(&super::icons::PAGE_BLANK, 16., t.muted, over_muted)
                            } else {
                                super::custom_icon::render(
                                    s,
                                    &tab.page.icon,
                                    16.,
                                    cover_colors.map_or(t.text, |c| c.text),
                                    t,
                                )
                            })
                            .on_press(move |s: &mut State| s.open_page_icon_picker(&id, &anchor)),
                    )
                    .child(
                        toolbar_title(
                            if tab.title.text.is_empty() {
                                "Untitled"
                            } else {
                                &tab.title.text
                            },
                            t.text,
                            over_text,
                        )
                        .key(format!("page-toolbar-title-{}", tab.page.id)),
                    ),
            )
        }))
        .child(el().grow(1.))
        .children(s.tab().and_then(|tab| presence(s, &tab.page.id, "", t)))
        .children(s.tab().map(|tab| {
            let cover = cover_colors.map(|c| {
                (
                    c.muted,
                    c.hover,
                    &tab.toolbar_over_cover,
                    &tab.toolbar_backdrop,
                )
            });
            page_actions_button(s, Some(&tab.page.id), cover, t)
        }))
    })
}

fn page_actions_button(
    s: &State,
    page_id: Option<&str>,
    cover: Option<(Color, Color, &Live<f32>, &Live<f32>)>,
    t: Theme,
) -> El {
    let recording_here = page_id.is_some_and(|id| s.recorder.is_recording_on(id));
    let paused_here = page_id.is_some_and(|id| s.recorder.is_paused_on(id));
    let button = if let Some((muted, hover, over_live, base_live)) = cover {
        row()
            .key("page-actions")
            .size(28., 28.)
            .center()
            .radius(5.)
            .hover(hover)
            .role("button")
            .label("Actions")
            .focusable(true)
            .child(toolbar_icon(
                &super::phosphor::DOTS_THREE,
                18.,
                t.muted,
                Some((muted, over_live, base_live)),
            ))
    } else {
        shell_icon(
            "page-actions",
            "Actions",
            &super::phosphor::DOTS_THREE,
            true,
            t,
        )
    };
    button
        .children((recording_here || paused_here).then(|| {
            el().size(6., 6.)
                .radius(3.)
                .fill(if paused_here {
                    rune::color::oklch(0.68, 0.14, 75.)
                } else {
                    t.error
                })
                .pin(None, Some(4.), Some(4.), None)
                .inert()
        }))
        .on_press(|s: &mut State| {
            s.recorder.conflict_open = false;
            s.page_actions_search = TextEdit::new("");
            s.modal = Some(Modal::PageActions);
        })
}

pub fn focus_tabs_chrome(s: &State, cx: &mut Cx<State>, t: Theme) -> Option<El> {
    if !s.focus_mode.enabled || !s.focus_mode.tabs_visible {
        return None;
    }
    let bar = col()
        .key("focus-tabs-chrome")
        .pin(Some(0.), Some(0.), Some(0.), None)
        .w_full()
        .fill(t.sidebar)
        .shadow(
            4.,
            14.,
            Color::BLACK.alpha(if t.dark { 0.36 } else { 0.08 }),
        )
        .transition(super::motion::chrome_slide(Edge::Top))
        .on_hover_change(|s: &mut State, inside, tx| {
            s.focus_tabs_hover(inside, tx);
        })
        .on_press_tx(|_: &mut State, tx| tx.live_only())
        .on_key(|s: &mut State, event, tx| {
            if event.key == Key::Escape {
                if s.focus_mode.enabled && s.focus_mode.tabs_visible && s.modal.is_none() {
                    s.dismiss_focus_reveal_by_key();
                    tx.instant();
                    return true;
                }
            } else if s.focus_mode.enabled && s.focus_mode.tabs_visible {
                s.open_focus_tabs_for_keyboard();
            }
            false
        })
        .child(titlebar(s, cx, t, 0.))
        .child(el().w_full().h(1.).fill(t.line).inert());
    Some(if s.focus_mode.tabs_keyboard_open {
        bar.modal(true, |s: &mut State| s.dismiss_focus_reveal_by_key())
    } else {
        bar
    })
}

pub fn focus_actions_chrome(s: &State, t: Theme) -> Option<El> {
    if !s.focus_mode.enabled || !s.focus_mode.actions_visible {
        return None;
    }
    let controls = row()
        .key("focus-actions-chrome")
        .pin(None, Some(6.), Some(6.), None)
        .h(28.)
        .gap(6.)
        .center_y()
        .transition(super::motion::fade())
        .on_hover_change(|s: &mut State, inside, tx| {
            s.focus_actions_hover(inside, tx);
        })
        .on_key(|s: &mut State, event, tx| {
            if event.key == Key::Escape {
                if s.focus_mode.enabled
                    && s.focus_mode.actions_visible
                    && s.modal.is_none()
                    && s.page_icon_picker.is_none()
                    && s.page_cover.editor.is_none()
                {
                    s.dismiss_focus_reveal_by_key();
                    tx.instant();
                    return true;
                }
            } else if s.focus_mode.enabled && s.focus_mode.actions_visible {
                s.open_focus_actions_for_keyboard();
            }
            false
        })
        .children(s.tab().and_then(|tab| presence(s, &tab.page.id, "", t)))
        .child(
            page_actions_button(s, s.tab().map(|tab| tab.page.id.as_str()), None, t).radius(14.),
        );
    Some(if s.focus_mode.actions_keyboard_open {
        controls.modal(true, |s: &mut State| s.dismiss_focus_reveal_by_key())
    } else {
        controls
    })
}

pub fn content(s: &State, cx: &Cx<State>, t: Theme, width: f32) -> El {
    let focus = s.focus_mode.enabled;
    let body = match s.tab() {
        Some(tab) if tab.choosing_type => super::page_creation::view(s, t, width),
        Some(tab) if tab.database.is_some() => super::database::view(s, t, width),
        Some(_) => super::editor::view(s, cx, t, width),
        None => col()
            .grow(1.)
            .w_full()
            .center()
            .gap(16.)
            .child(label("Your workspace", t.text))
            .child(
                super::database::new_page_button("empty-create", t).on_press_tx(
                    |s: &mut State, tx| {
                        s.begin_page(None);
                        tx.instant();
                    },
                ),
            ),
    };
    let content = col().key("content");
    let content = if s
        .database_views
        .table_move
        .as_ref()
        .is_some_and(|drag| drag.active)
    {
        content
    } else {
        content.instant_changes()
    };
    let corners = if focus {
        [0., 0., 0., 0.]
    } else {
        [10., 0., 0., 0.]
    };
    let cover_tone = (!focus)
        .then(|| {
            s.tab()
                .filter(|tab| !tab.choosing_type)
                .and_then(|tab| super::page_cover::active_cover(s, &tab.page))
                .map(|cover| super::page_cover::cover_toolbar_tone(cover, t))
        })
        .flatten();
    if let (Some(tab), Some(_)) = (s.tab(), cover_tone) {
        let progress = if tab.database.is_some() {
            0.
        } else {
            super::page_cover::toolbar_scroll_progress(
                tab.scroll.get().offset[1],
                super::page_cover::banner_height_for(s, "document"),
            )
        };
        tab.toolbar_backdrop.set(progress);
        tab.toolbar_over_cover.set(1. - progress);
    }
    content
        .grow(1.)
        .min_w(0.)
        .h_full()
        .fill(t.bg)
        .corners(corners)
        .clip_corners(corners)
        .children((!focus && cover_tone.is_none()).then(|| page_toolbar(s, t, None)))
        .child(body)
        .children((!focus && cover_tone.is_some()).then(|| page_toolbar(s, t, cover_tone)))
        .children(super::recorder::transcript_sheet(s, t))
        .children(s.error.as_ref().map(|err| {
            row()
                .w_full()
                .padding(10.)
                .gap(12.)
                .fill(t.sidebar)
                .child(label(err, t.text).wrap().grow(1.))
                .child(
                    button("dismiss-error", "Dismiss", t).on_press(|s: &mut State| s.error = None),
                )
        }))
}

pub fn sidebar_resize(s: &State, t: Theme, width: f32, window_width: f32) -> El {
    let original = s
        .prefs
        .sidebar_widths
        .get(&s.workspace.id)
        .copied()
        .filter(|w| w.is_finite())
        .unwrap_or(270.);
    el().key("sidebar-resize")
        .pin(Some(width - 3.), Some(super::CHROME_EDGE), None, Some(0.))
        .w(6.)
        .cursor(Cursor::ResizeColumn)
        .hover_group()
        .role("sidebar-grip")
        .label("Resize sidebar. Use Left and Right arrows.")
        .focusable(true)
        .on_press_tx(|_: &mut State, tx| tx.instant())
        .on_drag(move |s: &mut State, drag, tx| {
            tx.instant();
            if drag.phase == Phase::Down {
                drag.data = original;
                return;
            }
            if drag.cancelled() || drag.dx.abs() < 0.5 {
                s.prefs
                    .sidebar_widths
                    .insert(s.workspace.id.clone(), drag.data);
            } else {
                // Use window coordinates: the handle itself moves during the drag.
                s.set_sidebar_width(drag.window_point()[0] + 3. - drag.start_x, window_width);
            }
            if drag.phase == Phase::Up {
                s.save_preferences();
            }
        })
        .on_step(move |s: &mut State, step, tx| {
            s.set_sidebar_width(
                s.sidebar_width(window_width) + step as f32 * 10.,
                window_width,
            );
            s.save_preferences();
            tx.instant();
        })
        .on_step_limit(move |s: &mut State, end, tx| {
            s.set_sidebar_width(if end { 480. } else { 200. }, window_width);
            s.save_preferences();
            tx.instant();
        })
        .child(
            el().w(1.)
                .h_full()
                .absolute(2.5, 0.)
                .fill(t.line)
                .group_opacity(0., 1.),
        )
}

pub fn presence(s: &State, page_id: &str, prefix: &str, t: Theme) -> Option<El> {
    let agents = s.agent_presence.get(page_id)?;
    Some(
        row()
            .center_y()
            .gap(4.)
            .children(agents.iter().map(|(session, name)| {
                let session_id = session.clone();
                let key = format!("{prefix}presence-agent-{session}");
                let initial = name
                    .chars()
                    .next()
                    .unwrap_or('?')
                    .to_uppercase()
                    .to_string();
                let mut avatar = row()
                    .key(&key)
                    .size(28., 28.)
                    .center()
                    .role("button")
                    .label(name)
                    .focusable(true)
                    .child(super::comments::agent_avatar(initial, 28., t).a11y_hidden())
                    .on_press(move |s: &mut State| {
                        s.presence_open = if s.presence_open.as_ref() == Some(&session_id) {
                            None
                        } else {
                            Some(session_id.clone())
                        };
                    });
                if s.presence_open.as_ref() == Some(session) {
                    avatar = avatar.child(
                        col()
                            .key(format!("{prefix}presence-name-{session}"))
                            .padding(8.)
                            .fill(t.bg)
                            .border(1., t.line)
                            .radius(6.)
                            .transition(super::motion::popover(Side::Bottom, Align::End))
                            .child(t.label(name, t.text))
                            .anchored(&key, Side::Bottom, Align::End, 4.)
                            .raise(),
                    );
                }
                avatar
            })),
    )
}
