use super::{
    editor, map, phosphor,
    theme::{Theme, button, primary_button},
};
use crate::{
    block_commands::BlockCommandMode,
    map_block::{
        HEIGHT_PRESETS, MapBlockTarget, MapPopoverPage, MapSettingsTab, height_preset_label,
    },
    state::State,
};
use moss_core::{
    Block, PropertyKind, ViewKind,
    map_block::{MapBlock, MapBlockDatabaseData, MapBlockPin, MapBlockSource, pins_points},
};
use rune::*;
use std::time::Duration;

pub(super) fn view(
    s: &State,
    block: &Block,
    index: usize,
    compact_column: bool,
    t: Theme,
    available_width: f32,
    rect: &rune::Live<[f32; 4]>,
) -> El {
    row()
        .key(format!("block-{}", block.id))
        .drawn_rect_into(rect)
        .w_full()
        .min_w(0.)
        .hover_group_shared(format!("block-hover-{}", block.id))
        .children((!compact_column).then(|| editor::gutter(s, &block.id, index, false, 26., t)))
        .child(content(
            s,
            block,
            index,
            false,
            compact_column,
            t,
            available_width,
        ))
}

fn compact_block_actions_button(
    s: &State,
    block_id: &str,
    index: usize,
    peek: bool,
    radius: f32,
    action_opacity: f32,
    t: Theme,
) -> El {
    let menu_open = s
        .block_commands
        .as_ref()
        .is_some_and(|menu| menu.peek == peek && menu.block_id == block_id);
    let menu_key = if peek {
        format!("peek-block-menu-{index}")
    } else {
        format!("block-menu-{index}")
    };
    let menu_anchor = menu_key.clone();
    let menu_id = block_id.to_owned();
    let drag_id = block_id.to_owned();
    let opacity = if menu_open { 1. } else { action_opacity };
    row()
        .key(menu_key)
        .size(24., 24.)
        .center()
        .radius(radius)
        .fill(if menu_open {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .press(t.selected)
        .group_opacity(opacity, 1.)
        .preserve_focus_on_press(true)
        .role("button")
        .label("Block actions")
        .help("Drag to move or click for actions")
        .focusable(true)
        .child(
            rune::icon(&phosphor::DOTS_SIX_VERTICAL, 14.).color(if menu_open {
                t.text
            } else {
                t.muted
            }),
        )
        .on_drag(move |s: &mut State, drag, tx| {
            s.drag_editor_block(&drag_id, drag, peek);
            tx.instant();
        })
        .on_press(move |s: &mut State| {
            if s.editor_drag_suppress_press {
                s.editor_drag_suppress_press = false;
                return;
            }
            s.open_block_commands_in(&menu_id, &menu_anchor, BlockCommandMode::Change, peek);
        })
}

enum ResolvedMap<'a> {
    Unlinked,
    Loading,
    Error(String),
    Database(&'a MapBlockDatabaseData),
    Pins(&'a [MapBlockPin]),
}

fn resolve_map<'a>(s: &'a State, block: &Block, map: &'a MapBlock) -> ResolvedMap<'a> {
    match &map.source {
        None => ResolvedMap::Unlinked,
        Some(MapBlockSource::Database { .. }) => match s.map_block.entries.get(&block.id) {
            None => ResolvedMap::Loading,
            Some(Err(err)) => ResolvedMap::Error(err.clone()),
            Some(Ok(data)) => ResolvedMap::Database(data),
        },
        Some(MapBlockSource::Pins { pins }) => ResolvedMap::Pins(pins),
    }
}

fn auto_title(map: &MapBlock, resolved: &ResolvedMap<'_>) -> String {
    if let Some(custom) = map
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return custom.to_owned();
    }
    match resolved {
        ResolvedMap::Database(data) => match &data.view_name {
            Some(view) => format!("{} · {view}", data.database.name),
            None => data.database.name.clone(),
        },
        ResolvedMap::Pins(pins) => match pins {
            [] => "Map".into(),
            [only] => only.display_title().to_owned(),
            many => format!("Map · {} pins", many.len()),
        },
        _ => "Map".into(),
    }
}

fn source_summary(resolved: &ResolvedMap<'_>) -> String {
    match resolved {
        ResolvedMap::Database(data) => match &data.view_name {
            Some(view) => format!("{} · {view}", data.database.name),
            None => data.database.name.clone(),
        },
        ResolvedMap::Pins(pins) => {
            if pins.len() == 1 {
                "1 pin".into()
            } else {
                format!("{} pins", pins.len())
            }
        }
        ResolvedMap::Loading => "Loading…".into(),
        ResolvedMap::Error(_) => "Unavailable".into(),
        ResolvedMap::Unlinked => "Select source".into(),
    }
}

fn place_property_name(data: &MapBlockDatabaseData) -> String {
    data.database
        .properties
        .iter()
        .find(|p| p.id == data.place_property_id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Place".into())
}

fn pin_entry_controls(s: &State, target: &MapBlockTarget, id: &str, t: Theme) -> El {
    let mut section = col().w_full().gap(6.);

    // 1. Photon place search
    let submit_search = |s: &mut State, tx: &mut Tx| {
        s.map_start_place_search();
        tx.wake_after(Duration::from_millis(50));
    };
    section = section.child(
        row()
            .w_full()
            .min_w(0.)
            .gap(6.)
            .center_y()
            .child(
                super::inputs::field(
                    &s.map_block.pin_search_input,
                    &format!("map-pin-search-{id}"),
                    "Search a place (e.g. Tokyo, Sydney)…",
                    t,
                )
                .grow(1.)
                .min_w(0.)
                .label("Search places")
                .on_edit(|s: &mut State| &mut s.map_block.pin_search_input)
                .on_input_change(|s: &mut State, tx| {
                    s.map_block.pin_search_error = None;
                    tx.instant();
                })
                .on_submit(submit_search),
            )
            .child(
                row()
                    .key(format!("map-pin-search-go-{id}"))
                    .size(30., 30.)
                    .center()
                    .radius(6.)
                    .fill(t.sidebar)
                    .border(1., t.line)
                    .hover(t.hover)
                    .role("button")
                    .label("Search places")
                    .help("Search places")
                    .focusable(true)
                    .child(rune::icon(&phosphor::MAGNIFYING_GLASS, 14.).color(t.muted))
                    .on_press_tx(submit_search),
            ),
    );

    if s.map_block.pin_search_loading {
        section = section.child(t.sized_label("Searching places…", 12., t.muted).px(4.));
    }
    if !s.map_block.pin_search_results.is_empty() {
        let mut results = col().w_full().gap(2.);
        for (idx, place) in s.map_block.pin_search_results.iter().take(5).enumerate() {
            let t_clone = target.clone();
            let place_clone = place.clone();
            results = results.child(
                row()
                    .key(format!("map-pin-result-{idx}-{id}"))
                    .w_full()
                    .h(28.)
                    .px(8.)
                    .gap(8.)
                    .center_y()
                    .radius(5.)
                    .hover(t.hover)
                    .role("button")
                    .label(format!("Add pin {}", place.name))
                    .focusable(true)
                    .child(rune::icon(&phosphor::MAP_PIN, 13.).color(t.blue))
                    .child(
                        t.sized_label(&place.name, 12.5, t.text)
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.map_add_pin(t_clone.clone(), String::new(), place_clone.clone());
                        tx.instant();
                    }),
            );
        }
        section = section.child(results);
    }

    // 2. Manual coordinates entry (works offline and in tests)
    let coord_target_lat = target.clone();
    let coord_target_lon = target.clone();
    let coord_target_btn = target.clone();
    section = section
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(6.)
                .child(
                    super::inputs::field(
                        &s.map_block.pin_label_input,
                        &format!("map-pin-label-{id}"),
                        "Label (optional)",
                        t,
                    )
                    .grow(1.4)
                    .min_w(0.)
                    .label("Pin label")
                    .on_edit(|s: &mut State| &mut s.map_block.pin_label_input),
                )
                .child(
                    super::inputs::field(
                        &s.map_block.pin_lat_input,
                        &format!("map-pin-lat-{id}"),
                        "Lat",
                        t,
                    )
                    .grow(1.)
                    .min_w(0.)
                    .label("Latitude")
                    .on_edit(|s: &mut State| &mut s.map_block.pin_lat_input)
                    .on_submit(move |s: &mut State, tx| {
                        s.map_add_pin_from_coords(coord_target_lat.clone());
                        tx.instant();
                    }),
                )
                .child(
                    super::inputs::field(
                        &s.map_block.pin_lon_input,
                        &format!("map-pin-lon-{id}"),
                        "Lon",
                        t,
                    )
                    .grow(1.)
                    .min_w(0.)
                    .label("Longitude")
                    .on_edit(|s: &mut State| &mut s.map_block.pin_lon_input)
                    .on_submit(move |s: &mut State, tx| {
                        s.map_add_pin_from_coords(coord_target_lon.clone());
                        tx.instant();
                    }),
                ),
        )
        .child(
            primary_button(format!("map-pin-add-coords-{id}"), "Add pin", t)
                .w_full()
                .on_press_tx(move |s: &mut State, tx| {
                    s.map_add_pin_from_coords(coord_target_btn.clone());
                    tx.instant();
                }),
        );

    if let Some(err) = &s.map_block.pin_search_error {
        section = section.child(t.sized_label(err, 12., t.error).wrap().px(2.));
    }

    section
}

fn database_choices_list(
    s: &State,
    target: &MapBlockTarget,
    active_source: Option<&MapBlockSource>,
    max_dbs: usize,
    t: Theme,
) -> El {
    let mut dbs = col().w_full().gap(4.);
    if s.map_block.candidates.is_empty() {
        dbs = dbs.child(
            t.sized_label(
                if s.map_block.source_search.trim().is_empty() {
                    "No databases with a Place property in this workspace."
                } else {
                    "No matching location databases."
                },
                12.,
                t.muted,
            )
            .px(4.)
            .py(4.),
        );
    } else {
        for db in s.map_block.candidates.iter().take(max_dbs) {
            let selected_all = matches!(
                active_source,
                Some(MapBlockSource::Database { database_id, view_id: None, .. }) if database_id == &db.id
            );
            let t_db = target.clone();
            let db_id = db.id.clone();
            let mut item = col().w_full().gap(3.).child(
                row()
                    .key(format!("map-source-db-{}", db.id))
                    .w_full()
                    .h(30.)
                    .px(8.)
                    .gap(8.)
                    .center_y()
                    .radius(5.)
                    .fill(if selected_all {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(t.hover)
                    .role("button")
                    .label(format!("Link database {}", db.name))
                    .focusable(true)
                    .child(rune::icon(&phosphor::TABLE, 14.).color(t.muted))
                    .child(
                        t.sized_label(&db.name, 13., t.text)
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                    )
                    .child(t.sized_label("All records", 11., t.muted))
                    .children(selected_all.then(|| rune::icon(&phosphor::CHECK, 13.).color(t.blue)))
                    .on_press_tx(move |s: &mut State, tx| {
                        s.map_link_database(t_db.clone(), db_id.clone(), None);
                        tx.instant();
                    }),
            );
            let views: Vec<_> = db
                .views
                .iter()
                .filter(|v| v.kind != ViewKind::Dashboard)
                .collect();
            if !views.is_empty() {
                let mut pills = row().w_full().flex_wrap().pl(24.).gap(4.);
                for view in views {
                    let selected_view = matches!(
                        active_source,
                        Some(MapBlockSource::Database { database_id, view_id: Some(vid), .. })
                            if database_id == &db.id && vid == &view.id
                    );
                    let t_view = target.clone();
                    let db_id = db.id.clone();
                    let view_id = view.id.clone();
                    pills = pills.child(
                        row()
                            .key(format!("map-source-view-{}", view.id))
                            .h(22.)
                            .px(7.)
                            .center_y()
                            .radius(5.)
                            .fill(if selected_view {
                                t.blue.alpha(0.14)
                            } else {
                                t.sidebar
                            })
                            .border(1., if selected_view { t.blue } else { t.line })
                            .hover(t.hover)
                            .role("button")
                            .label(format!("Link {} · {}", db.name, view.name))
                            .focusable(true)
                            .child(t.sized_label(
                                &view.name,
                                11.5,
                                if selected_view { t.blue } else { t.text },
                            ))
                            .on_press_tx(move |s: &mut State, tx| {
                                s.map_link_database(
                                    t_view.clone(),
                                    db_id.clone(),
                                    Some(view_id.clone()),
                                );
                                tx.instant();
                            }),
                    );
                }
                item = item.child(pills);
            }
            dbs = dbs.child(item);
        }
    }
    dbs
}

/// Compact 1-step onboarding card shown when a fresh `/map` block is inserted.
fn onboarding_card(
    s: &State,
    target: &MapBlockTarget,
    index: usize,
    compact_column: bool,
    t: Theme,
) -> El {
    let id = &target.block_id;
    let action_opacity = if s.sidebar_keyboard_controls { 1. } else { 0. };
    let mut header = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(rune::icon(&phosphor::MAP_PIN, 16.).color(t.blue))
        .child(
            rune::text("Add a map")
                .font(TextStyle::new(13.5 * t.text_scale, 600.).family(t.family))
                .color(t.text),
        )
        .child(
            t.sized_label("Pin a place or link a location database", 12., t.muted)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        );
    if compact_column {
        header = header.child(compact_block_actions_button(
            s,
            id,
            index,
            target.peek,
            5.,
            action_opacity,
            t,
        ));
    }
    let mut card = col()
        .key(format!("map-card-{id}"))
        .hover_group()
        .grow(1.)
        .min_w(0.)
        .padding(14.)
        .gap(10.)
        .fill(t.menu)
        .border(1., t.line)
        .radius(10.)
        .shadow(
            2.,
            12.,
            Color::BLACK.alpha(if t.dark { 0.22 } else { 0.06 }),
        )
        .child(header)
        .child(
            t.sized_label("Drop a pin on this page", 11.5, t.muted)
                .px(2.),
        )
        .child(pin_entry_controls(s, target, id, t))
        .child(el().w_full().h(1.).fill(t.line))
        .child(
            t.sized_label("Or link a database with Place properties", 11.5, t.muted)
                .px(2.),
        )
        .child(
            super::inputs::field(
                &s.map_block.source_input,
                &format!("map-source-search-{id}"),
                "Search location databases…",
                t,
            )
            .label("Search location databases")
            .on_edit(|s: &mut State| &mut s.map_block.source_input)
            .on_input_change(|s: &mut State, tx| {
                s.map_block.source_search = s.map_block.source_input.text.clone();
                tx.instant();
            })
            .on_submit(|s: &mut State, tx| {
                s.map_block.source_search = s.map_block.source_input.text.clone();
                tx.instant();
            }),
        );

    if let Some(error) = &s.map_block.error {
        card = card.child(t.label(error, t.error).wrap());
    }

    card = card.child(database_choices_list(s, target, None, 6, t));
    col().grow(1.).min_w(0.).py(4.).child(card)
}

pub(super) fn content(
    s: &State,
    block: &Block,
    index: usize,
    peek: bool,
    compact_column: bool,
    t: Theme,
    available_width: f32,
) -> El {
    let target = MapBlockTarget {
        page_id: block.page_id.clone(),
        block_id: block.id.clone(),
        peek,
    };
    let map_cfg = match MapBlock::read(block) {
        Ok(cfg) => cfg,
        Err(error) => {
            return col()
                .key(format!("map-invalid-{}", block.id))
                .grow(1.)
                .min_w(0.)
                .padding(14.)
                .gap(6.)
                .radius(8.)
                .border(1., t.line)
                .fill(t.sidebar.alpha(0.35))
                .child(t.label(error, t.error).wrap());
        }
    };

    if map_cfg.source.is_none() {
        return onboarding_card(s, &target, index, compact_column, t);
    }

    let settings_open = s.map_block.settings.as_ref() == Some(&target);
    let editing_title = s.map_block.editing_title.as_ref() == Some(&target);
    let display_height = s
        .map_block
        .height_drag
        .as_ref()
        .filter(|h| h.target == target)
        .map(|h| h.preview)
        .unwrap_or(map_cfg.height);
    let resizing = s
        .map_block
        .height_drag
        .as_ref()
        .is_some_and(|h| h.target == target);

    let card_key = format!("map-card-{}", block.id);
    let settings_key = format!("map-settings-{}", block.id);
    let card_w = rune::memo::layout_with(&card_key, |r| r[2])
        .filter(|&w| w > 80.)
        .unwrap_or_else(|| (available_width.min(860.) - if peek { 72. } else { 140. }).max(240.));

    let resolved = resolve_map(s, block, &map_cfg);
    let title = auto_title(&map_cfg, &resolved);
    let dragging = s
        .map_block
        .drag
        .as_ref()
        .is_some_and(|d| d.block_id == block.id);

    let open_source_page = match &resolved {
        ResolvedMap::Database(data) => Some(data.database.page_id.clone()),
        _ => None,
    };

    let controls_opacity = if settings_open || dragging || resizing || s.sidebar_keyboard_controls {
        1.
    } else {
        0.
    };

    let canvas_w = card_w.max(120.) as f64;
    let canvas_h = (display_height as f64).max(120.);
    let viewport = s.map_block.viewport_for(&block.id, canvas_w, canvas_h);

    let mut card = el()
        .key(&card_key)
        .hover_group()
        .instant_changes()
        .w_full()
        .min_w(0.)
        .h(display_height as f32)
        .border(
            1.,
            if settings_open || resizing {
                t.blue
            } else {
                Color::TRANSPARENT
            },
        )
        .radius(8.)
        .clip_rounded(8.);

    // Unified map controls pill (hidden at rest, visible when hovering/active on the map)
    let zoom_in_id = block.id.clone();
    let zoom_out_id = block.id.clone();
    let reset_id = block.id.clone();
    let settings_target = target.clone();
    let settings_anchor = settings_key.clone();
    let mut controls = row()
        .key(format!("map-block-navigation-{}", block.id))
        .center_y()
        .padding(2.)
        .gap(1.)
        .fill(t.menu)
        .radius(6.)
        .border(1., t.line)
        .shadow(2., 8., Color::BLACK.alpha(0.14))
        .group_opacity(controls_opacity, 1.)
        .pin(None, Some(8.), Some(8.), None)
        .raise();

    let is_canvas = matches!(&resolved, ResolvedMap::Database(_) | ResolvedMap::Pins(_));
    if is_canvas {
        controls = controls
            .child(
                map::zoom_button(
                    format!("map-block-out-{}", block.id),
                    "Zoom out",
                    &phosphor::MINUS,
                    t,
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.map_block_zoom(&zoom_out_id, -1);
                    tx.instant();
                }),
            )
            .child(el().w(1.).h(18.).fill(t.line))
            .child(
                map::zoom_button(
                    format!("map-block-in-{}", block.id),
                    "Zoom in",
                    &phosphor::PLUS,
                    t,
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.map_block_zoom(&zoom_in_id, 1);
                    tx.instant();
                }),
            )
            .child(el().w(1.).h(18.).fill(t.line))
            .child(
                map::zoom_button(
                    format!("map-block-reset-{}", block.id),
                    "Reset view",
                    &phosphor::CORNERS_OUT,
                    t,
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.map_block_reset_camera(&reset_id);
                    tx.instant();
                }),
            )
            .child(el().w(1.).h(18.).fill(t.line));
    }

    if let Some(page_id) = open_source_page {
        controls = controls
            .child(
                row()
                    .key(format!("map-open-source-{}", block.id))
                    .size(28., 28.)
                    .center()
                    .radius(4.)
                    .hover(t.hover)
                    .press(t.selected)
                    .role("button")
                    .label("Open source database")
                    .help("Open source database")
                    .focusable(true)
                    .child(rune::icon(&phosphor::ARROW_UP_RIGHT, 15.).color(t.muted))
                    .on_press(move |s: &mut State| {
                        if peek {
                            let _ = s.close_peek();
                        }
                        s.open_page(&page_id, true);
                    }),
            )
            .child(el().w(1.).h(18.).fill(t.line));
    }

    controls = controls.child(
        row()
            .key(&settings_key)
            .size(28., 28.)
            .center()
            .radius(4.)
            .fill(if settings_open {
                t.selected
            } else {
                Color::TRANSPARENT
            })
            .hover(t.hover)
            .press(t.selected)
            .role("button")
            .label("Map preferences")
            .help("Map preferences")
            .focusable(true)
            .child(
                rune::icon(&phosphor::SLIDERS_HORIZONTAL, 15.).color(if settings_open {
                    t.text
                } else {
                    t.muted
                }),
            )
            .on_press_tx(move |s: &mut State, tx| {
                s.open_map_popover(
                    settings_target.clone(),
                    settings_anchor.clone(),
                    MapPopoverPage::Main,
                );
                tx.instant();
            }),
    );

    if compact_column {
        controls =
            controls
                .child(el().w(1.).h(18.).fill(t.line))
                .child(compact_block_actions_button(
                    s, &block.id, index, peek, 4., 1., t,
                ));
    }

    card = match &resolved {
        ResolvedMap::Unlinked => card,
        ResolvedMap::Loading => card.child(
            row()
                .key(format!("map-loading-{}", block.id))
                .w_full()
                .h_full()
                .fill(t.sidebar.alpha(0.35))
                .center()
                .child(t.sized_label("Loading map…", 13., t.muted)),
        ),
        ResolvedMap::Error(error) => {
            let source_target = target.clone();
            let source_anchor = settings_key.clone();
            card.child(
                col()
                    .key(format!("map-error-{}", block.id))
                    .w_full()
                    .h_full()
                    .fill(t.sidebar.alpha(0.35))
                    .center()
                    .gap(8.)
                    .px(16.)
                    .child(t.sized_label(error, 13., t.muted).wrap())
                    .child(
                        row()
                            .gap(6.)
                            .child(
                                button(format!("map-retry-{}", block.id), "Retry", t).on_press(
                                    |s: &mut State| {
                                        s.map_retry();
                                    },
                                ),
                            )
                            .child(
                                button(
                                    format!("map-change-source-{}", block.id),
                                    "Choose source",
                                    t,
                                )
                                .on_press_tx(
                                    move |s: &mut State, tx| {
                                        s.open_map_popover(
                                            source_target.clone(),
                                            source_anchor.clone(),
                                            MapPopoverPage::Source,
                                        );
                                        tx.instant();
                                    },
                                ),
                            ),
                    ),
            )
        }
        ResolvedMap::Database(_) | ResolvedMap::Pins(_) => {
            let (points, db_id, open_mode) = match &resolved {
                ResolvedMap::Database(data) => {
                    let mode = data
                        .view_config
                        .get("open_mode")
                        .and_then(|v| v.as_str())
                        .unwrap_or("center");
                    (data.points.points.clone(), data.database.id.as_str(), mode)
                }
                ResolvedMap::Pins(pins) => (pins_points(pins), "", "center"),
                _ => unreachable!(),
            };
            let loader = s.map_block.tiles.get(&block.id);
            let surface = s.map_block.surfaces.get(&block.id);
            if let Some(surface) = surface {
                surface.sync_from_view(viewport, t.dark, t.scale);
            }
            let pan_id = block.id.clone();
            let mag_id = block.id.clone();
            let map_el = map::canvas(
                &points,
                loader.map(|l| l.tiles.as_slice()).unwrap_or(&[]),
                surface.map(|sf| sf.native_surface()),
                viewport,
                t,
                db_id,
                open_mode,
                &format!("map-block-{}", block.id),
            )
            .cursor(if dragging {
                Cursor::Grabbing
            } else {
                Cursor::Grab
            })
            .on_drag(move |s: &mut State, drag, tx| {
                if drag.phase == Phase::Down {
                    s.map_block_drag_start(&pan_id);
                } else if drag.cancelled() || drag.phase == Phase::Up {
                    s.map_block_drag_end(&pan_id, drag.dx, drag.dy, drag.cancelled());
                } else {
                    s.map_block_drag_move(&pan_id, drag.dx, drag.dy);
                }
                tx.instant();
            })
            .on_magnify(move |s: &mut State, event, tx| {
                s.map_block_magnify(&mag_id, &event);
                tx.instant();
                true
            });
            card.child(map_el)
        }
    };

    // Optional floating title pill when explicitly enabled or being renamed inline
    if map_cfg.style.show_title || editing_title {
        let title_pill = if editing_title {
            let style = TextStyle::new(13. * t.text_scale, 500.)
                .family(t.family)
                .lh(18. * t.text_scale);
            row()
                .pin(Some(8.), Some(8.), None, None)
                .h(28.)
                .w(220.)
                .px(8.)
                .center_y()
                .radius(6.)
                .fill(t.menu.alpha(0.95))
                .border(1., t.blue)
                .shadow(2., 8., Color::BLACK.alpha(0.14))
                .raise()
                .child(
                    super::inputs::line(&s.map_block.inline_title_input, style, t)
                        .key(format!("map-inline-title-{}", block.id))
                        .grow(1.)
                        .min_w(0.)
                        .placeholder("Automatic title", t.input_hint)
                        .label("Map title")
                        .on_edit(|s: &mut State| &mut s.map_block.inline_title_input)
                        .on_input_key(|s: &mut State, event, tx| {
                            if event.key == Key::Escape {
                                s.cancel_map_title_edit();
                                tx.instant();
                                return true;
                            }
                            false
                        })
                        .on_submit(|s: &mut State, tx| {
                            s.finish_map_title_edit();
                            tx.instant();
                        }),
                )
        } else {
            let edit_target = target.clone();
            let current_title = title.clone();
            row()
                .key(format!("map-title-{}", block.id))
                .pin(Some(8.), Some(8.), None, None)
                .h(28.)
                .max_w(260.)
                .px(9.)
                .center_y()
                .radius(6.)
                .fill(t.menu.alpha(0.90))
                .border(1., t.line)
                .hover(t.hover)
                .shadow(2., 8., Color::BLACK.alpha(0.12))
                .raise()
                .role("button")
                .label(format!("Rename map {title}"))
                .help("Click to rename")
                .focusable(true)
                .child(
                    rune::text(&title)
                        .font(TextStyle::new(12.5 * t.text_scale, 500.).family(t.family))
                        .color(t.text)
                        .min_w(0.)
                        .truncate(),
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.start_map_title_edit(edit_target.clone(), current_title.clone());
                    tx.instant();
                })
        };
        card = card.child(title_pill);
    }

    card = card.child(controls);

    // Bottom drag height resize handle matching Graph and Dashboard cards
    let resize_target = target.clone();
    let base_height = map_cfg.height;
    card = card.child(
        row()
            .key(format!("map-height-{}", block.id))
            .pin(Some(14.), None, Some(14.), Some(2.))
            .h(8.)
            .center()
            .cursor(Cursor::ResizeRow)
            .role("button")
            .label("Resize map height")
            .help("Drag to resize height")
            .child(
                el().w(40.)
                    .h(3.)
                    .radius(2.)
                    .fill(if resizing { t.blue } else { t.line })
                    .group_opacity(if resizing { 1. } else { 0. }, 1.),
            )
            .on_drag(move |s: &mut State, drag, tx| {
                s.map_height_drag(resize_target.clone(), base_height, drag, tx);
            }),
    );

    if resizing {
        card = card.child(
            row()
                .key(format!("map-height-badge-{}", block.id))
                .pin(None, None, Some(14.), Some(12.))
                .px(7.)
                .h(20.)
                .center()
                .radius(999.)
                .fill(t.blue)
                .child(
                    rune::text(height_preset_label(display_height))
                        .font(TextStyle::new(11. * t.text_scale, 600.).family(t.family))
                        .color(Color::WHITE),
                ),
        );
    }

    col().grow(1.).min_w(0.).py(4.).child(card)
}

fn popover_row(
    key: String,
    label_text: &str,
    value_text: &str,
    t: Theme,
    on_press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .w_full()
        .h(30.)
        .px(8.)
        .gap(8.)
        .center_y()
        .radius(6.)
        .hover(t.hover)
        .role("button")
        .label(format!("{label_text}: {value_text}"))
        .focusable(true)
        .child(t.sized_label(label_text, 12.5, t.muted))
        .child(
            t.sized_label(value_text, 12.5, t.text)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .child(rune::icon(&phosphor::CARET_RIGHT, 12.).color(t.faint))
        .on_press_tx(on_press)
}

fn subpage_header(title: &str, id: &str, t: Theme) -> El {
    row()
        .w_full()
        .h(28.)
        .center_y()
        .gap(6.)
        .child(
            row()
                .key(format!("map-back-{id}"))
                .size(24., 24.)
                .center()
                .radius(5.)
                .hover(t.hover)
                .role("button")
                .label("Back")
                .focusable(true)
                .child(rune::icon(&phosphor::CARET_LEFT, 14.).color(t.muted))
                .on_press_tx(|s: &mut State, tx| {
                    s.map_block.settings_page = MapPopoverPage::Main;
                    s.map_block.error = None;
                    tx.instant();
                }),
        )
        .child(
            rune::text(title)
                .font(TextStyle::new(13. * t.text_scale, 600.).family(t.family))
                .color(t.text)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .child(
            row()
                .key(format!("map-close-sub-{id}"))
                .size(24., 24.)
                .center()
                .radius(5.)
                .hover(t.hover)
                .role("button")
                .label("Close map settings")
                .focusable(true)
                .child(rune::icon(&phosphor::X, 13.).color(t.muted))
                .on_press_tx(|s: &mut State, tx| {
                    s.close_map_settings();
                    tx.instant();
                }),
        )
}

fn toggle_row(
    key: String,
    label_text: &str,
    checked: bool,
    t: Theme,
    on_press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .w_full()
        .h(30.)
        .px(8.)
        .gap(8.)
        .center_y()
        .radius(6.)
        .hover(t.hover)
        .role("switch")
        .checked(checked)
        .label(label_text)
        .focusable(true)
        .child(
            t.sized_label(label_text, 12.5, t.text)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .child(
            row()
                .size(30., 18.)
                .padding(2.)
                .radius(999.)
                .fill(if checked { t.blue } else { t.line })
                .center_y()
                .justify_start()
                .child(
                    el().size(14., 14.)
                        .radius(999.)
                        .fill(Color::WHITE)
                        .ml(if checked { 12. } else { 0. }),
                ),
        )
        .on_press_tx(on_press)
}

/// Anchored floating inspector popover rendered in the root overlay layer.
pub fn popup(s: &State, t: Theme) -> Option<El> {
    let target = s.map_block.settings.as_ref()?.clone();
    let block = s.map_block_ref(&target)?;
    let map_cfg = MapBlock::read(block).ok()?;
    let resolved = resolve_map(s, block, &map_cfg);
    let anchor = s.map_block.settings_anchor.clone();
    let id = &target.block_id;
    let page = s.map_block.settings_page;

    let mut body = col()
        .key(format!("map-settings-panel-{id}"))
        .w(304.)
        .max_h(460.)
        .padding(10.)
        .gap(8.)
        .fill(t.menu)
        .border(1., t.line)
        .radius(10.)
        .shadow(
            6.,
            24.,
            Color::BLACK.alpha(if t.dark { 0.36 } else { 0.16 }),
        )
        .role("dialog")
        .label("Edit map")
        .focus_group()
        .modal(true, |s: &mut State| {
            s.escape_map_settings();
        })
        .transition(super::motion::popover(Side::Bottom, Align::End));

    if page == MapPopoverPage::Main {
        let mut tabs = row()
            .padding(2.)
            .gap(2.)
            .radius(6.)
            .fill(t.sidebar)
            .center_y();
        for (tab_kind, label, key) in [
            (MapSettingsTab::Data, "Data", "data"),
            (MapSettingsTab::Style, "Style", "style"),
        ] {
            let active = s.map_block.settings_tab == tab_kind;
            let t_clone = target.clone();
            tabs = tabs.child(
                row()
                    .key(format!("map-tab-{key}-{id}"))
                    .h(22.)
                    .px(9.)
                    .center_y()
                    .radius(4.)
                    .fill(if active { t.bg } else { Color::TRANSPARENT })
                    .border(1., if active { t.line } else { Color::TRANSPARENT })
                    .role("tab")
                    .checked(active)
                    .label(label)
                    .focusable(true)
                    .child(
                        rune::text(label)
                            .font(
                                TextStyle::new(
                                    11.5 * t.text_scale,
                                    if active { 600. } else { 450. },
                                )
                                .family(t.family),
                            )
                            .color(if active { t.text } else { t.muted }),
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.map_block.settings_tab = tab_kind;
                        if tab_kind == MapSettingsTab::Style {
                            let current = s
                                .map_block_ref(&t_clone)
                                .and_then(|b| MapBlock::read(b).ok())
                                .and_then(|m| m.title)
                                .unwrap_or_default();
                            s.map_block.title_input.replace_text(&current);
                        }
                        tx.instant();
                    }),
            );
        }
        body = body.child(
            row()
                .w_full()
                .center_y()
                .child(tabs)
                .child(el().grow(1.))
                .child(
                    row()
                        .key(format!("map-close-{id}"))
                        .size(24., 24.)
                        .center()
                        .radius(5.)
                        .hover(t.hover)
                        .role("button")
                        .label("Close map settings")
                        .focusable(true)
                        .child(rune::icon(&phosphor::X, 13.).color(t.muted))
                        .on_press_tx(|s: &mut State, tx| {
                            s.close_map_settings();
                            tx.instant();
                        }),
                ),
        );

        let mut content = col()
            .w_full()
            .min_h(0.)
            .shrink()
            .gap(6.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            });

        match s.map_block.settings_tab {
            MapSettingsTab::Data => {
                content = content.child(popover_row(
                    format!("map-row-source-{id}"),
                    "Source",
                    &source_summary(&resolved),
                    t,
                    |s, tx| {
                        s.open_map_source_page();
                        tx.instant();
                    },
                ));

                if let ResolvedMap::Database(data) = &resolved {
                    let place_props: Vec<_> = data
                        .database
                        .properties
                        .iter()
                        .filter(|p| p.kind == PropertyKind::Place)
                        .collect();
                    if !place_props.is_empty() {
                        content = content.child(popover_row(
                            format!("map-row-place-{id}"),
                            "Place field",
                            &place_property_name(data),
                            t,
                            |s, tx| {
                                s.map_block.settings_page = MapPopoverPage::PlaceProperty;
                                tx.instant();
                            },
                        ));
                    }
                } else if let ResolvedMap::Pins(pins) = &resolved {
                    content = content.child(popover_row(
                        format!("map-row-pins-{id}"),
                        "Pins",
                        &if pins.len() == 1 {
                            "1 pin".to_owned()
                        } else {
                            format!("{} pins", pins.len())
                        },
                        t,
                        |s, tx| {
                            s.map_block.settings_page = MapPopoverPage::Pins;
                            tx.instant();
                        },
                    ));
                }

                content = content.child(el().w_full().h(1.).fill(t.line));

                let save_target = target.clone();
                let clear_target = target.clone();
                let mut camera_row = row().w_full().gap(6.).child(
                    primary_button(format!("map-save-camera-{id}"), "Save view", t)
                        .grow(1.)
                        .on_press_tx(move |s: &mut State, tx| {
                            s.map_block_save_camera(save_target.clone());
                            tx.instant();
                        }),
                );
                if map_cfg.camera.is_some() {
                    camera_row = camera_row.child(
                        button(format!("map-auto-fit-{id}"), "Auto-fit", t)
                            .border(1., t.line)
                            .on_press_tx(move |s: &mut State, tx| {
                                s.map_block_clear_saved_camera(clear_target.clone());
                                tx.instant();
                            }),
                    );
                }
                content = content
                    .child(t.sized_label("Camera", 11.5, t.muted).px(4.))
                    .child(camera_row);
            }
            MapSettingsTab::Style => {
                let title_target_change = target.clone();
                let title_target_submit = target.clone();
                let show_title_target = target.clone();
                content = content
                    .child(t.sized_label("Title", 11.5, t.muted).px(4.))
                    .child(
                        super::inputs::field(
                            &s.map_block.title_input,
                            &format!("map-title-input-{id}"),
                            "Automatic title",
                            t,
                        )
                        .label("Map title")
                        .on_edit(|s: &mut State| &mut s.map_block.title_input)
                        .on_input_change(move |s: &mut State, tx| {
                            let val = s.map_block.title_input.text.clone();
                            s.map_set_title(title_target_change.clone(), &val);
                            tx.instant();
                        })
                        .on_submit(move |s: &mut State, tx| {
                            let val = s.map_block.title_input.text.clone();
                            s.map_set_title(title_target_submit.clone(), &val);
                            tx.instant();
                        }),
                    )
                    .child(toggle_row(
                        format!("map-toggle-title-{id}"),
                        "Show title",
                        map_cfg.style.show_title,
                        t,
                        move |s, tx| {
                            s.map_toggle_show_title(show_title_target.clone());
                            tx.instant();
                        },
                    ));

                let mut height_seg = row()
                    .w_full()
                    .padding(2.)
                    .gap(2.)
                    .radius(7.)
                    .fill(t.sidebar);
                for (label, px) in HEIGHT_PRESETS {
                    let active = map_cfg.height.abs_diff(px) <= 8;
                    let t_clone = target.clone();
                    height_seg = height_seg.child(
                        row()
                            .key(format!("map-height-preset-{label}-{id}"))
                            .grow(1.)
                            .h(24.)
                            .center()
                            .radius(5.)
                            .fill(if active { t.bg } else { Color::TRANSPARENT })
                            .border(1., if active { t.line } else { Color::TRANSPARENT })
                            .role("button")
                            .checked(active)
                            .label(format!("Map height {label}"))
                            .focusable(true)
                            .child(t.sized_label(label, 12., if active { t.text } else { t.muted }))
                            .on_press_tx(move |s: &mut State, tx| {
                                s.map_set_height(t_clone.clone(), px);
                                tx.instant();
                            }),
                    );
                }

                content = content
                    .child(t.sized_label("Height", 11.5, t.muted).px(4.))
                    .child(height_seg);
            }
        }

        if let Some(error) = &s.map_block.error {
            content = content.child(t.sized_label(error, 12., t.error).wrap().px(4.));
        }
        body = body.child(content);
    } else if page == MapPopoverPage::Source {
        body = body.child(subpage_header("Map source", id, t));
        let mut content = col()
            .w_full()
            .min_h(0.)
            .shrink()
            .gap(8.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                row()
                    .key(format!("map-source-pins-{id}"))
                    .w_full()
                    .h(30.)
                    .px(8.)
                    .gap(8.)
                    .center_y()
                    .radius(5.)
                    .fill(
                        if matches!(map_cfg.source, Some(MapBlockSource::Pins { .. })) {
                            t.selected
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .hover(t.hover)
                    .role("button")
                    .label("Standalone page pins")
                    .focusable(true)
                    .child(rune::icon(&phosphor::MAP_PIN, 14.).color(t.blue))
                    .child(
                        t.sized_label("Standalone pins on this page", 12.5, t.text)
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                    )
                    .child(rune::icon(&phosphor::CARET_RIGHT, 12.).color(t.faint))
                    .on_press_tx(|s: &mut State, tx| {
                        s.map_block.settings_page = MapPopoverPage::Pins;
                        tx.instant();
                    }),
            )
            .child(el().w_full().h(1.).fill(t.line))
            .child(
                super::inputs::field(
                    &s.map_block.source_input,
                    &format!("map-source-search-{id}"),
                    "Search location databases…",
                    t,
                )
                .label("Search location databases")
                .on_edit(|s: &mut State| &mut s.map_block.source_input)
                .on_input_change(|s: &mut State, tx| {
                    s.map_block.source_search = s.map_block.source_input.text.clone();
                    tx.instant();
                })
                .on_submit(|s: &mut State, tx| {
                    s.map_block.source_search = s.map_block.source_input.text.clone();
                    tx.instant();
                }),
            )
            .child(database_choices_list(
                s,
                &target,
                map_cfg.source.as_ref(),
                40,
                t,
            ));
        if let Some(error) = &s.map_block.error {
            content = content.child(t.sized_label(error, 12., t.error).wrap().px(4.));
        }
        body = body.child(content);
    } else if page == MapPopoverPage::PlaceProperty {
        body = body.child(subpage_header("Place field", id, t));
        let mut list = col()
            .w_full()
            .min_h(0.)
            .shrink()
            .gap(2.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            });
        if let ResolvedMap::Database(data) = &resolved {
            for prop in data
                .database
                .properties
                .iter()
                .filter(|p| p.kind == PropertyKind::Place)
            {
                let selected = prop.id == data.place_property_id;
                let t_clone = target.clone();
                let pid = prop.id.clone();
                list = list.child(
                    row()
                        .key(format!("map-place-prop-{}-{id}", prop.id))
                        .w_full()
                        .h(30.)
                        .px(8.)
                        .gap(8.)
                        .center_y()
                        .radius(5.)
                        .fill(if selected {
                            t.selected
                        } else {
                            Color::TRANSPARENT
                        })
                        .hover(t.hover)
                        .role("button")
                        .label(format!("Use place property {}", prop.name))
                        .focusable(true)
                        .child(rune::icon(&phosphor::MAP_PIN, 13.).color(t.muted))
                        .child(
                            t.sized_label(&prop.name, 12.5, t.text)
                                .grow(1.)
                                .min_w(0.)
                                .truncate(),
                        )
                        .children(selected.then(|| rune::icon(&phosphor::CHECK, 13.).color(t.blue)))
                        .on_press_tx(move |s: &mut State, tx| {
                            s.map_set_place_property(t_clone.clone(), pid.clone());
                            tx.instant();
                        }),
                );
            }
        }
        body = body.child(list);
    } else if page == MapPopoverPage::Pins {
        body = body.child(subpage_header("Pins", id, t));
        let mut content = col()
            .w_full()
            .min_h(0.)
            .shrink()
            .gap(8.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(pin_entry_controls(s, &target, id, t));

        if let Some(MapBlockSource::Pins { pins }) = &map_cfg.source
            && !pins.is_empty()
        {
            content = content.child(el().w_full().h(1.).fill(t.line));
            let mut list = col().w_full().gap(2.);
            for pin in pins {
                let focus_block = block.id.clone();
                let focus_place = pin.place.clone();
                let remove_target = target.clone();
                let remove_id = pin.id.clone();
                list = list.child(
                    row()
                        .key(format!("map-pin-item-{}", pin.id))
                        .w_full()
                        .h(30.)
                        .px(6.)
                        .gap(6.)
                        .center_y()
                        .radius(5.)
                        .hover(t.hover)
                        .child(
                            row()
                                .key(format!("map-pin-focus-{}", pin.id))
                                .grow(1.)
                                .min_w(0.)
                                .h(26.)
                                .gap(6.)
                                .center_y()
                                .role("button")
                                .label(format!("Focus pin {}", pin.display_title()))
                                .focusable(true)
                                .child(rune::icon(&phosphor::MAP_PIN, 13.).color(t.blue))
                                .child(
                                    t.sized_label(pin.display_title(), 12.5, t.text)
                                        .grow(1.)
                                        .min_w(0.)
                                        .truncate(),
                                )
                                .on_press_tx(move |s: &mut State, tx| {
                                    s.map_focus_pin(&focus_block, &focus_place);
                                    tx.instant();
                                }),
                        )
                        .child(
                            row()
                                .key(format!("map-pin-remove-{}", pin.id))
                                .size(22., 22.)
                                .center()
                                .radius(4.)
                                .hover(t.selected)
                                .role("button")
                                .label(format!("Remove pin {}", pin.display_title()))
                                .focusable(true)
                                .child(rune::icon(&phosphor::X, 12.).color(t.muted))
                                .on_press_tx(move |s: &mut State, tx| {
                                    s.map_remove_pin(remove_target.clone(), &remove_id);
                                    tx.instant();
                                }),
                        ),
                );
            }
            content = content.child(list);
        }
        body = body.child(content);
    }

    Some(body.anchored_fit(anchor, Side::Bottom, Align::End, 6.))
}
