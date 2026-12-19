use super::{menu, phosphor, theme::Theme};
use crate::state::State;
use moss_core::ViewKind;
use rune::*;
use serde_json::json;

pub fn button(s: &State, t: Theme) -> El {
    let shade = |factor: f32| Color {
        r: t.blue.r * factor,
        g: t.blue.g * factor,
        b: t.blue.b * factor,
        a: t.blue.a,
    };
    row()
        .key("db-new-split")
        .h(32.)
        .center_y()
        .radius(999.)
        .clip_rounded(16.)
        .fill(t.blue)
        .border(1., t.blue)
        .child(
            row()
                .key("db-new")
                .h_full()
                .px(12.)
                .center_y()
                .hover(shade(0.86))
                .press(shade(0.72))
                .role("button")
                .label("New")
                .focusable(true)
                .child(
                    text("New")
                        .font(TextStyle::new(14., 500.))
                        .color(Color::WHITE),
                )
                .on_press(|s: &mut State| {
                    s.database_new_open = false;
                    s.add_record();
                }),
        )
        .child(el().w(1.).h(16.).fill(Color::WHITE.alpha(0.35)))
        .child(
            row()
                .key("db-new-options")
                .size(30., 32.)
                .center()
                .hover(shade(0.86))
                .press(shade(0.72))
                .role("button")
                .label("New item options")
                .expanded(s.database_new_open)
                .focusable(true)
                .child(rune::icon(&super::view_icons::TOOLBAR_CARET, 16.).color(Color::WHITE))
                .on_press(|s: &mut State| {
                    s.dismiss_cell_picker();
                    if s.cell_picker.is_some() {
                        return;
                    }
                    s.gallery_settings_open = false;
                    s.property_visibility = None;
                    s.undated_open = false;
                    s.modal = None;
                    s.database_new_open = !s.database_new_open;
                }),
        )
}

pub fn menu(s: &State, t: Theme) -> Option<El> {
    if !s.database_new_open {
        return None;
    }
    let tab = s.tab()?;
    let view = tab.database.as_ref()?.views.get(tab.view)?;
    let mode = view
        .config
        .get("open_mode")
        .and_then(|v| v.as_str())
        .filter(|mode| matches!(*mode, "side" | "center" | "full"))
        .unwrap_or(
            if matches!(view.kind, ViewKind::Gallery | ViewKind::Calendar) {
                "center"
            } else {
                "side"
            },
        );
    let center_icon = menu::catalog_icon("app-window", &phosphor::SQUARE);
    let mut body = col()
        .w_full()
        .gap(1.)
        .child(menu::section("New database item", true, t))
        .child(
            menu::row_item(
                "db-new-empty",
                "Empty item",
                rune::icon(&phosphor::FILE, 16.).color(t.muted),
                t,
            )
            .role("menuitem")
            .child(menu::badge("Default", t))
            .on_press(|s: &mut State| {
                s.database_new_open = false;
                s.add_record();
            }),
        )
        .child(menu::divider(t))
        .child(menu::section("Open pages in", false, t));

    for (value, label, icon) in [
        ("side", "Side peek", &phosphor::SIDEBAR_SIMPLE),
        ("center", "Center peek", center_icon),
        ("full", "Full page", &phosphor::ARROWS_OUT_SIMPLE),
    ] {
        let checked = mode == value;
        body = body.child(
            menu::row_item(
                format!("db-new-mode-{value}"),
                label,
                rune::icon(icon, 16.).color(t.muted),
                t,
            )
            .role("menuitemradio")
            .checked(checked)
            .fill(if checked {
                t.selected
            } else {
                Color::TRANSPARENT
            })
            .child(menu::end(
                format!("db-new-mode-{value}-end"),
                checked.then_some(&phosphor::CHECK),
                t,
            ))
            .on_press(move |s: &mut State| {
                save_mode(s, value);
            }),
        );
    }
    body = body.children(s.error.as_ref().map(|error| {
        text(error)
            .font(TextStyle::new(12., 400.).family(Family::Sans).lh(16.))
            .color(t.error)
            .wrap()
            .px(8.)
            .py(4.)
    }));
    Some(
        menu::surface("db-new-menu", 248., t)
            .role("menu")
            .label("New item options")
            .focus_group()
            .focus_return("db-new-options")
            .modal(true, |s: &mut State| s.database_new_open = false)
            .transition(super::motion::popover(Side::Bottom, Align::End))
            .child(body.instant_changes())
            .anchored_fit("db-new-options", Side::Bottom, Align::End, 4.),
    )
}

fn save_mode(s: &mut State, mode: &str) {
    let Some(tab) = s.tab() else { return };
    let Some(db) = tab.database.as_ref() else {
        return;
    };
    let Some(view) = db.views.get(tab.view) else {
        return;
    };
    let (db_id, view_id, kind) = (db.id.clone(), view.id.clone(), view.kind);
    match s.store.edit_view_config(&db_id, &view_id, kind, |config| {
        if config.is_null() {
            *config = json!({});
        }
        config
            .as_object_mut()
            .ok_or("invalid view configuration")?
            .insert("open_mode".into(), json!(mode));
        Ok(())
    }) {
        Ok(db) => {
            super::property_visibility::sync_database(s, &db);
            s.error = None;
            s.database_new_open = false;
        }
        Err(e) => s.error = Some(format!("Could not save the opening option: {e}")),
    }
}
