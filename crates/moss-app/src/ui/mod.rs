mod advanced_properties;
mod block_commands;
mod board;
mod board_card;
mod board_menu;
mod board_settings;
mod calendar;
mod cell_recovery;
mod chart;
mod charts;
mod child_pages;
pub(crate) mod comments;
mod custom_icon;
mod dashboard;
mod database;
mod database_new;
mod database_properties;
mod database_toolbar;
mod editor;
mod editor_colors;
pub(crate) mod editor_layout;
mod filter_builder;
mod gallery;
mod graph_block;
mod history;
mod icons;
mod image_block;
mod inputs;
pub(crate) mod map;
mod map_block;
mod map_canvas;
mod map_clusters;
mod map_controls;
mod menu;
mod metadata_menu;
pub(crate) mod motion;
mod overlays;
mod page_cover;
mod page_creation;
mod page_icon_picker;
mod page_settings;
mod phosphor;
mod place_picker;
mod property_controls;
mod property_icons;
mod property_value;
pub(crate) mod property_visibility;
mod record_icon;
mod record_metadata;
mod record_peek;
mod recorder;
mod settings;
mod shell;
mod side_sheet;
mod sidebar_actions;
mod sidebar_section_menu;
mod sidebar_sections;
mod sidebar_surface;
mod simple_table;
mod software_update;
mod table;
mod text_toolbar;
mod theme;
mod timeline;
pub(crate) mod view_icons;
mod view_management;
mod workspace_picker;
use crate::state::State;
use rune::*;
pub(crate) const CHROME_EDGE: f32 = 40.;
pub(crate) const PAGE_TOOLBAR_HEIGHT: f32 = 42.;
pub(crate) const COLLAPSED_SIDEBAR_WIDTH: f32 = 44.;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.prefs.dark.unwrap_or(cx.system_dark());
    let mut t = theme::Theme::new(dark);
    t.scale = cx.env().scale;
    t.caret_visible = s.caret.visible;
    let window_width = cx.layout_with("root", |r| r[2]).unwrap_or(850.);
    let has_side_peek = s
        .record_peek
        .as_ref()
        .is_some_and(|peek| peek.mode == crate::state::PeekMode::Side);
    let focus = s.focus_mode.enabled;
    let resize_width = window_width;
    let expanded_sidebar_width = s.sidebar_width(resize_width);
    let sidebar_width = if focus {
        0.
    } else if s.sidebar_collapsed() {
        COLLAPSED_SIDEBAR_WIDTH
    } else {
        expanded_sidebar_width
    };
    let available_width = (window_width - sidebar_width).max(0.);
    let center_peek_comments = s.record_peek.as_ref().is_some_and(|peek| {
        peek.mode == crate::state::PeekMode::Center
            && s.comments
                .page_id
                .as_ref()
                .is_some_and(|id| &peek.page.id == id)
    });
    let center_peek_history = s.record_peek.as_ref().is_some_and(|peek| {
        peek.mode == crate::state::PeekMode::Center
            && s.history.open
            && s.history.page_id.as_ref() == Some(&peek.page.id)
    });
    let history_visible = s.history.open
        && !center_peek_history
        && s.history.page_id.as_ref().is_some_and(|id| {
            s.tab().is_some_and(|tab| &tab.page.id == id)
                || s.record_peek
                    .as_ref()
                    .is_some_and(|peek| &peek.page.id == id)
        });
    let comments_width = if (!center_peek_comments
        && s.comments.open
        && s.comments.page_id.as_ref().is_some_and(|id| {
            s.tab().is_some_and(|tab| &tab.page.id == id)
                || s.record_peek
                    .as_ref()
                    .is_some_and(|peek| &peek.page.id == id)
        }))
        || history_visible
    {
        300_f32.min((available_width * 0.4).max(0.))
    } else {
        0.
    };
    let peek_width = if has_side_peek {
        let min_sidebar = if focus { 0. } else { COLLAPSED_SIDEBAR_WIDTH };
        let max_overlay = (window_width - min_sidebar - comments_width).max(240.);
        (available_width * 0.5)
            .clamp(side_sheet::DEFAULT_WIDTH, 420.)
            .min(max_overlay)
    } else {
        0.
    };
    cx.caption_color(if dark { Color::WHITE } else { Color::BLACK });
    cx.titlebar_height(CHROME_EDGE);
    let mut root = col()
        .key("root")
        .w_full()
        .h_full()
        .fill(if focus { t.bg } else { t.sidebar })
        .color(t.text)
        .motion(Spring::NONE)
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT);
    if focus || s.sidebar_collapsed() || s.sidebar_keyboard_controls {
        root = root.on_pointer_move_local(move |s: &mut State, point, tx| {
            let had_keyboard = s.sidebar_keyboard_controls;
            s.sidebar_keyboard_controls = false;
            s.sidebar_reveal_pointer(point.window_x, point.window_y);
            let focus_changed = s.focus_pointer_move(
                point.window_x,
                point.window_y,
                expanded_sidebar_width,
                window_width,
                tx,
            );
            if focus_changed {
                tx.animated();
            } else if !had_keyboard {
                tx.live_only();
            }
        });
    }
    root.on_paste_content(|s: &mut State, content, tx| {
        if s.modal.is_some() || s.block_commands.is_some() {
            return;
        }
        let peek = s.record_peek.is_some();
        if !peek
            && s.tab()
                .is_none_or(|t| t.choosing_type || t.database.is_some())
        {
            return;
        }
        let anchor = s
            .editor_selection
            .as_ref()
            .filter(|sel| sel.peek == peek)
            .and_then(|sel| sel.ids.last().cloned());
        if s.paste_editor_image_content(anchor.as_deref(), peek, content) {
            s.editor_selection = None;
            tx.instant();
        } else if s.paste_into_editor_selection(peek, content, Some(tx)) {
            tx.instant();
        }
    })
    .on_key(|s: &mut State, event, tx| {
        if event.key == Key::Tab {
            s.sidebar_keyboard_controls = true;
        }
        if event.key == Key::Tab && s.focus_mode.enabled {
            if s.focus_mode.sidebar_visible {
                s.open_focus_sidebar_for_keyboard();
            }
            if s.focus_mode.tabs_visible {
                s.open_focus_tabs_for_keyboard();
            }
            if s.focus_mode.actions_visible {
                s.open_focus_actions_for_keyboard();
            }
        }
        if event.key == Key::Tab && s.sidebar_collapsed() && s.sidebar_reveal.visible {
            s.open_sidebar_reveal_for_keyboard();
        }
        tx.instant();
        false
    })
    .children((!focus).then(|| shell::titlebar(s, cx, t, sidebar_width)))
    .child(
        row()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .children((!focus).then(|| el().w(sidebar_width).min_w(sidebar_width).h_full()))
            .child(shell::content(
                s,
                cx,
                t,
                (available_width - comments_width).max(0.),
            ))
            .children(
                (!center_peek_comments)
                    .then(|| comments::panel(s, t, comments_width))
                    .flatten(),
            )
            .children(
                (!center_peek_history)
                    .then(|| history::panel(s, t, comments_width))
                    .flatten(),
            ),
    )
    .children(
        (!focus && !s.sidebar_collapsed())
            .then(|| shell::sidebar_resize(s, t, sidebar_width, resize_width)),
    )
    // Sticky and frozen Table cells are raised. Raise the later root
    // overlays too, so both paint and pointer input follow overlay order.
    .children(sidebar_surface::view(s, cx, t, expanded_sidebar_width).map(El::raise))
    .children(shell::focus_tabs_chrome(s, cx, t).map(El::raise))
    .children(shell::focus_actions_chrome(s, t).map(El::raise))
    .children(record_peek::side(s, cx, t, peek_width, comments_width))
    .children(record_peek::center(s, cx, t).map(El::raise))
    .children(recorder::floating_pill(s, t, sidebar_width, comments_width).map(El::raise))
    .children(text_toolbar::view(s, cx, t).map(El::raise))
    .children(database_new::menu(s, t).map(El::raise))
    .children(database::undated_overlay(s, t).map(El::raise))
    .children(gallery::settings(s, t).map(El::raise))
    .children(property_controls::cell_picker_popup(s, t).map(El::raise))
    .children(property_visibility::overlay(s, t).map(El::raise))
    .children(overlays::overlay(s, t).map(El::raise))
    .children(metadata_menu::popup(s, t).map(El::raise))
    .children(database_properties::popup(s, t).map(El::raise))
    .children(sidebar_page_menu::popup(s, t).map(El::raise))
    .children(sidebar_section_menu::popup(s, t).map(El::raise))
    .children(view_management::popup(s, t).map(El::raise))
    .children(filter_builder::popup(s, t).map(El::raise))
    .children(filter_builder::picker_popup(s, t).map(El::raise))
    .children(dashboard::widget_menu_popup(s, t).map(El::raise))
    .children(graph_block::popup(s, t).map(El::raise))
    .children(map_block::popup(s, t).map(El::raise))
    .children(board_menu::popup(s, t).map(El::raise))
    .children(board_card::drag_preview(s, t))
    .children(dashboard::drag_preview(s, t))
    .children(calendar::drag_preview(s, t))
    .children(sidebar_sections::page_drag_preview(s, t))
    .children(page_icon_picker::popup(s, t).map(El::raise))
    .children(page_cover::popup(s, t).map(El::raise))
    .children(map_clusters::popup(s, t).map(El::raise))
    .children(map_controls::popup(s, t).map(El::raise))
    .children(block_commands::popup(s, t).map(El::raise))
    .children(recorder::conflict_popup(s, t).map(El::raise))
    .children(software_update::toast(s, t).map(El::raise))
}

mod sidebar_page_menu;
mod sidebar_tree;
