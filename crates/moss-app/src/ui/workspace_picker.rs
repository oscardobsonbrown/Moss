use super::{
    menu, phosphor,
    theme::{Theme, label},
};
use crate::state::State;
use rune::*;

pub fn popup(s: &State, t: Theme) -> El {
    let width = rune::memo::layout_with("workspace-picker", |rect| rect[2]).unwrap_or(254.);
    let header = row()
        .w_full()
        .px(8.)
        .py(6.)
        .gap(8.)
        .center_y()
        .child(
            el().key("workspace-header-icon")
                .size(20., 24.)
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
            col()
                .grow(1.)
                .min_w(0.)
                .gap(2.)
                .child(
                    text(&s.workspace.name)
                        .key("workspace-header-name")
                        .font(TextStyle::new(14., 600.))
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    text("Local workspace")
                        .font(TextStyle::new(11.5, 400.).family(Family::Sans).lh(15.))
                        .color(t.muted),
                ),
        );
    let settings = item("workspace-settings", "Settings", t)
        .child(
            el().key("workspace-settings-icon")
                .size(20., 24.)
                .center()
                .child(rune::icon(&phosphor::GEAR_SIX, 16.).color(t.muted)),
        )
        .child(
            text("Settings")
                .key("workspace-settings-label")
                .font(TextStyle::new(13.5, 400.).family(Family::Sans).lh(19.))
                .color(t.text)
                .grow(1.),
        )
        .child(menu::shortcut("⌘,", t))
        .on_press(|s: &mut State| s.open_settings());
    let trash = item("workspace-trash", "Trash", t)
        .child(
            el().key("workspace-trash-icon")
                .size(20., 24.)
                .center()
                .child(rune::icon(&phosphor::TRASH, 16.).color(t.muted)),
        )
        .child(
            text("Trash")
                .key("workspace-trash-label")
                .font(TextStyle::new(13.5, 400.).family(Family::Sans).lh(19.))
                .color(t.text),
        )
        .on_press(|s: &mut State| s.open_trash());
    let list = col()
        .key("workspace-list")
        .w_full()
        .min_h(0.)
        .max_h(260.)
        .shrink()
        .gap(1.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .children(s.workspaces.iter().map(|workspace| {
            let id = workspace.id.clone();
            let checked = id == s.workspace.id;
            item(format!("workspace-{id}"), &workspace.name, t)
                .role("menuitemradio")
                .checked(checked)
                .fill(if checked {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    el().key(format!("workspace-icon-{id}"))
                        .size(20., 24.)
                        .center()
                        .child(super::custom_icon::render(
                            s,
                            &workspace.icon,
                            16.,
                            t.text,
                            t,
                        )),
                )
                .child(
                    text(&workspace.name)
                        .key(format!("workspace-name-{id}"))
                        .font(TextStyle::new(13.5, 400.).family(Family::Sans).lh(19.))
                        .color(t.text)
                        .min_w(0.)
                        .grow(1.)
                        .truncate(),
                )
                .children(checked.then(|| rune::icon(&phosphor::CHECK, 15.).color(t.text)))
                .on_press_tx(move |s: &mut State, tx| {
                    tx.instant();
                    s.switch_workspace(&id);
                })
        }));
    let create = item("workspace-create", "New workspace", t)
        .child(
            el().key("workspace-create-icon")
                .size(20., 24.)
                .center()
                .child(rune::icon(&phosphor::PLUS, 16.).color(t.blue)),
        )
        .child(
            text("New workspace")
                .key("workspace-create-label")
                .font(TextStyle::new(13.5, 400.).family(Family::Sans).lh(19.))
                .color(t.blue),
        )
        .on_press(|s: &mut State| s.open_create_workspace());
    col()
        .key("workspace-menu")
        .w(width)
        .max_h(520.)
        .min_h(0.)
        .padding(4.)
        .fill(t.menu)
        .radius(menu::RADIUS)
        .border(1., t.line)
        .shadow(
            8.,
            28.,
            Color::BLACK.alpha(if t.dark { 0.42 } else { 0.14 }),
        )
        .role("menu")
        .label("Workspaces")
        .focus_group()
        .focus_return("workspace-picker")
        .modal(true, |s: &mut State| s.modal = None)
        .transition(super::motion::popover(Side::Top, Align::Start))
        .child(
            col()
                .w_full()
                .min_h(0.)
                .shrink()
                .gap(1.)
                .instant_changes()
                .child(header)
                .child(rule(t))
                .child(settings)
                .child(trash)
                .child(rule(t))
                .child(menu::section("On this Mac", true, t))
                .child(list)
                .child(rule(t))
                .child(create)
                .children(
                    s.error
                        .as_ref()
                        .map(|error| label(error, t.error).wrap().px(10.).py(6.)),
                ),
        )
        .anchored_fit("workspace-picker", Side::Top, Align::Start, 4.)
}

pub fn create_dialog(s: &State, t: Theme) -> El {
    let preview_icon =
        if let Some(asset) = moss_core::custom_icon_asset(&s.settings.create_workspace_icon) {
            super::custom_icon::render_asset(s, asset, 46., 9., t)
        } else {
            let preview_glyph = if s.settings.create_workspace_icon.trim().is_empty() {
                s.settings
                    .create_workspace_name
                    .text
                    .trim()
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "◈".into())
            } else {
                s.settings.create_workspace_icon.clone()
            };
            text(preview_glyph)
                .font(TextStyle::new(22., 600.).family(Family::Sans))
                .color(t.text)
        };
    let name_field = super::inputs::invalid(
        super::inputs::field(
            &s.settings.create_workspace_name,
            "create-workspace-name",
            "Workspace name",
            t,
        )
        .label("Workspace name")
        .on_edit(|s: &mut State| &mut s.settings.create_workspace_name)
        .on_input_change(|s: &mut State, tx| {
            s.settings.create_workspace_error = None;
            tx.instant();
        })
        .on_submit(|s: &mut State, tx| {
            tx.instant();
            s.submit_create_workspace();
        }),
        s.settings.create_workspace_error.is_some(),
        t,
    );
    let scrim_alpha = if t.dark { 0.48 } else { 0.30 };
    let shadow_alpha = if t.dark { 0.42 } else { 0.20 };

    let dialog = col()
        .key("create-workspace-dialog")
        .w(440.)
        .padding(20.)
        .gap(14.)
        .fill(t.bg)
        .radius(12.)
        .border(1., t.line)
        .shadow(14., 44., Color::BLACK.alpha(shadow_alpha))
        .role("dialog")
        .label("Create workspace")
        .focus_group()
        .focus_return("workspace-picker")
        .modal(true, |s: &mut State| s.close_create_workspace())
        .transition(super::motion::modal())
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text("Create workspace")
                        .font(TextStyle::new(15., 600.).family(Family::Sans).lh(20.))
                        .color(t.text)
                        .grow(1.),
                )
                .child(
                    row()
                        .key("close-create-workspace")
                        .role("button")
                        .label("Close")
                        .focusable(true)
                        .size(26., 26.)
                        .center()
                        .radius(6.)
                        .hover(t.hover)
                        .press(t.selected)
                        .child(rune::icon(&super::phosphor::X, 14.).color(t.muted))
                        .on_press_tx(|s: &mut State, tx| {
                            tx.instant();
                            s.close_create_workspace();
                        }),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(12.)
                .center_y()
                .child(
                    el().key("create-workspace-icon")
                        .role("button")
                        .label("Choose workspace icon")
                        .expanded(s.settings.create_workspace_icon_open)
                        .focusable(true)
                        .size(48., 48.)
                        .center()
                        .radius(10.)
                        .fill(t.sidebar)
                        .hover(t.hover)
                        .press(t.selected)
                        .border(1., t.line)
                        .child(preview_icon)
                        .on_press_tx(|s: &mut State, tx| {
                            tx.instant();
                            s.toggle_create_workspace_icon_picker();
                        }),
                )
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(6.)
                        .child(
                            text("Name")
                                .font(TextStyle::new(12.5, 500.).family(Family::Sans).lh(16.))
                                .color(t.muted),
                        )
                        .child(name_field),
                ),
        )
        .children(s.settings.create_workspace_error.as_ref().map(|err| {
            text(err)
                .key("create-workspace-error")
                .font(TextStyle::new(12., 400.).family(Family::Sans).lh(16.))
                .color(t.error)
                .wrap()
        }))
        .child(super::settings::description_text(
            "Starts an empty local workspace on this Mac.",
            t,
        ))
        .child(
            row()
                .w_full()
                .pt(4.)
                .gap(8.)
                .center_y()
                .child(el().grow(1.))
                .child(
                    super::settings::action_button("create-workspace-cancel", "Cancel", false, t)
                        .on_press_tx(|s: &mut State, tx| {
                            tx.instant();
                            s.close_create_workspace();
                        }),
                )
                .child(
                    super::settings::action_button(
                        "create-workspace-submit",
                        "Create workspace",
                        true,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.submit_create_workspace();
                    }),
                ),
        )
        .children(
            s.settings
                .create_workspace_icon_open
                .then(|| create_icon_picker(s, t).raise()),
        );

    el().key("modal-scrim")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .fill(Color::BLACK.alpha(scrim_alpha))
        .center()
        .child(dialog)
}

fn create_icon_picker(s: &State, t: Theme) -> El {
    let matches =
        crate::emoji_catalog::matches(&s.settings.create_workspace_icon_search.text, None);
    let visible: Vec<_> = matches.into_iter().take(48).collect();
    let rows = visible.chunks(8).enumerate().map(|(r, chunk)| {
        row()
            .w_full()
            .gap(2.)
            .children(chunk.iter().enumerate().map(|(c, item)| {
                let glyph = item.glyph;
                row()
                    .key(format!("create-workspace-icon-choice-{r}-{c}"))
                    .size(32., 32.)
                    .center()
                    .radius(5.)
                    .hover(t.hover)
                    .press(t.selected)
                    .role("button")
                    .label(item.name)
                    .focusable(true)
                    .child(text(glyph).font(TextStyle::new(18., 400.)))
                    .on_press_tx(move |s: &mut State, tx| {
                        tx.instant();
                        s.set_create_workspace_icon(glyph);
                    })
            }))
    });

    let tab = s.settings.create_workspace_icon_tab;
    let mut panel = col()
        .key("create-workspace-icon-picker")
        .w(288.)
        .padding(8.)
        .gap(8.)
        .fill(t.menu)
        .radius(10.)
        .border(1., t.line)
        .shadow(
            8.,
            24.,
            Color::BLACK.alpha(if t.dark { 0.45 } else { 0.18 }),
        )
        .role("dialog")
        .label("Choose workspace icon")
        .focus_group()
        .modal(true, |s: &mut State| {
            s.toggle_create_workspace_icon_picker()
        })
        .child(
            row()
                .w_full()
                .gap(2.)
                .center_y()
                .child(
                    super::page_icon_picker::tab_button(
                        "create-workspace-icon-tab-emoji",
                        "Emoji",
                        tab == crate::page_personalization::PageIconTab::Emoji,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.set_create_workspace_icon_tab(
                            crate::page_personalization::PageIconTab::Emoji,
                        );
                    }),
                )
                .child(
                    super::page_icon_picker::tab_button(
                        "create-workspace-icon-tab-custom",
                        "Custom",
                        tab == crate::page_personalization::PageIconTab::Custom,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.set_create_workspace_icon_tab(
                            crate::page_personalization::PageIconTab::Custom,
                        );
                    }),
                )
                .child(el().grow(1.))
                .children((!s.settings.create_workspace_icon.is_empty()).then(|| {
                    super::settings::action_button(
                        "create-workspace-icon-remove",
                        "Remove",
                        false,
                        t,
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        tx.instant();
                        s.set_create_workspace_icon("");
                    })
                })),
        )
        .child(el().w_full().h(1.).fill(t.line));

    if tab == crate::page_personalization::PageIconTab::Custom {
        let generation = s.settings.create_workspace_icon_generation;
        panel = panel
            .child(
                super::page_icon_picker::upload_button(
                    "create-workspace-icon-upload",
                    "Upload an image",
                    t,
                )
                .on_press_tx(move |_: &mut State, tx| {
                    tx.open_file(
                        FileDialogOptions {
                            title: "Choose a workspace icon".into(),
                            ..Default::default()
                        }
                        .filter("Images", &["png", "jpg", "jpeg", "webp"]),
                        move |s: &mut State, result, _| {
                            if s.settings.create_workspace_icon_generation != generation {
                                return;
                            }
                            match result {
                                Ok(Some(path)) => s.upload_workspace_icon(true, generation, path),
                                Ok(None) => {}
                                Err(error) => {
                                    s.settings.create_workspace_icon_error = Some(error.to_string())
                                }
                            }
                        },
                    );
                }),
            )
            .child(super::settings::description_text(
                "Recommended size is 280 × 280 px. PNG, JPEG, or WebP up to 12 MiB.",
                t,
            ));
        if s.settings.create_workspace_icon_loading {
            panel = panel.child(super::settings::description_text("Importing image…", t));
        }
        if let Some(error) = &s.settings.create_workspace_icon_error {
            panel = panel.child(
                text(error)
                    .font(TextStyle::new(12., 400.).family(Family::Sans).lh(16.))
                    .color(t.error)
                    .wrap(),
            );
        }
        if !s.settings.create_workspace_icon_custom_icons.is_empty() {
            let mut grid = row().w_full().flex_wrap().gap(2.);
            for (index, asset) in s
                .settings
                .create_workspace_icon_custom_icons
                .iter()
                .enumerate()
            {
                let value = moss_core::format_custom_icon(asset);
                grid = grid.child(
                    row()
                        .key(format!("create-workspace-icon-custom-{index}"))
                        .size(32., 32.)
                        .center()
                        .radius(5.)
                        .hover(t.hover)
                        .press(t.selected)
                        .role("button")
                        .label("Use uploaded icon")
                        .focusable(true)
                        .child(super::custom_icon::render_asset(s, asset, 22., 4., t))
                        .on_press_tx(move |s: &mut State, tx| {
                            tx.instant();
                            s.set_create_workspace_icon(&value);
                        }),
                );
            }
            panel = panel.child(
                col()
                    .w_full()
                    .max_h(160.)
                    .gap(4.)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(super::settings::description_text("Uploaded", t))
                    .child(grid),
            );
        }
        return panel.anchored_fit("create-workspace-icon", Side::Bottom, Align::Start, 6.);
    }

    panel
        .child(
            super::inputs::field(
                &s.settings.create_workspace_icon_search,
                "create-workspace-icon-search",
                "Filter emoji…",
                t,
            )
            .label("Filter emoji")
            .on_edit(|s: &mut State| &mut s.settings.create_workspace_icon_search)
            .on_input_change(|_: &mut State, tx| tx.instant()),
        )
        .child(
            col()
                .w_full()
                .max_h(210.)
                .gap(2.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .children(rows)
                .children(visible.is_empty().then(|| {
                    super::settings::description_text("No matching emoji", t).padding(10.)
                })),
        )
        .anchored_fit("create-workspace-icon", Side::Bottom, Align::Start, 6.)
}

fn rule(t: Theme) -> El {
    menu::divider(t)
}

fn item(key: impl Into<String>, name: &str, t: Theme) -> El {
    row()
        .key(key)
        .w_full()
        .h(menu::ROW_HEIGHT)
        .px(8.)
        .gap(8.)
        .center_y()
        .radius(6.)
        .hover(super::sidebar_actions::row_hover(t))
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .press(super::sidebar_actions::row_press(t))
        .role("menuitem")
        .label(name)
        .focusable(true)
}
