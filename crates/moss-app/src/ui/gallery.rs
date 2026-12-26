use super::theme::{Theme, button};
use crate::state::{State, Tab};
use moss_core::{CoverFit, Database, PageCover, PropertyKind, Record, ViewKind};
use rune::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardSize {
    Small,
    Medium,
    Large,
}
impl CardSize {
    fn from_view(config: &Value) -> Self {
        match config.get("gallery_card_size").and_then(Value::as_str) {
            Some("small") => Self::Small,
            Some("large") => Self::Large,
            _ => Self::Medium,
        }
    }
    fn dimensions(self) -> (f32, f32) {
        match self {
            Self::Small => (220., 125.),
            Self::Medium => (346., 192.),
            // shortcut: Large geometry is provisional until a reference capture is available.
            Self::Large => (460., 256.),
        }
    }
}

pub(crate) fn shows_cover(preview: Option<&str>, has_cover: bool, preview_text: &str) -> bool {
    match preview {
        Some("page_cover") => true,
        Some("page_content") => has_cover && preview_text.trim().is_empty(),
        None => has_cover,
        _ => false,
    }
}

fn page_preview(config: &Value) -> bool {
    matches!(
        config.get("gallery_preview").and_then(Value::as_str),
        None | Some("page_content") | Some("page_cover")
    )
}

fn card_fit(config: &Value, page_fit: CoverFit) -> CoverFit {
    match config.get("gallery_fit").and_then(Value::as_str) {
        Some("cover") => CoverFit::Cover,
        Some("contain") => CoverFit::Contain,
        Some("fill") => CoverFit::Fill,
        _ => page_fit,
    }
}

pub fn view(s: &State, tab: &Tab, db: &Database, t: Theme) -> El {
    let Some(view) = db.views.get(tab.view) else {
        return col();
    };
    let (width, preview_height) = CardSize::from_view(&view.config).dimensions();
    let preview = page_preview(&view.config);
    let properties = moss_core::record_layout::properties(db);
    let mut grid = row()
        .key("gallery-grid")
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .items_start()
        .gap(12.);
    for (index, record) in tab.records.iter().enumerate() {
        grid = grid.child(card(
            s,
            tab,
            db,
            &properties,
            record,
            tab.gallery_previews
                .get(&record.id)
                .map(String::as_str)
                .unwrap_or(""),
            index,
            width,
            preview_height,
            preview,
            t,
        ));
    }
    let tile_height = if preview { preview_height + 40. } else { 40. };
    grid.child(
        row()
            .key("gallery-new")
            .w(width)
            .h(tile_height)
            .center()
            .border(1., t.line)
            .radius(10.)
            .hover(t.hover)
            .role("button")
            .label("New page")
            .focusable(true)
            .gap(4.)
            .child(super::icons::glyph("+", 14., t.muted))
            .child(t.label("New page", t.muted))
            .on_press(|s: &mut State| s.create_peek(BTreeMap::new())),
    )
}

fn card(
    s: &State,
    tab: &Tab,
    db: &Database,
    properties: &[&moss_core::Property],
    record: &Record,
    preview_text: &str,
    index: usize,
    width: f32,
    preview_height: f32,
    preview: bool,
    t: Theme,
) -> El {
    let mut content = col()
        .key(format!("record-card-{index}"))
        .w(width)
        .min_w(0.)
        .radius(10.)
        .clip_rounded(10.)
        .fill(t.bg)
        .hover(t.hover)
        .role("button")
        .label(&record.title)
        .focusable(true);
    if preview {
        let cover = tab.gallery_covers.get(&record.id);
        let preview_mode = db.views[tab.view]
            .config
            .get("gallery_preview")
            .and_then(Value::as_str);
        let show_cover = shows_cover(preview_mode, cover.is_some(), preview_text);
        let mut preview_frame = col()
            .key(format!("gallery-preview-{index}"))
            .w_full()
            .h(preview_height)
            .corners([10., 10., 0., 0.])
            .clip_corners([10., 10., 0., 0.])
            .fill(t.sidebar);
        if show_cover {
            if let Some(cover) = cover {
                match cover {
                    PageCover::Color { color } => {
                        if let Some(color) = super::page_cover::parse_color(color) {
                            preview_frame = preview_frame.fill(color);
                        }
                    }
                    PageCover::Gradient { start, end } => {
                        if let (Some(a), Some(b)) = (
                            super::page_cover::parse_color(start),
                            super::page_cover::parse_color(end),
                        ) {
                            preview_frame = preview_frame.gradient(a, b);
                        }
                    }
                    PageCover::Image {
                        asset,
                        position,
                        position_x,
                        fit,
                    } => {
                        let effective_fit = card_fit(&db.views[tab.view].config, *fit);
                        if effective_fit == CoverFit::Contain {
                            preview_frame = preview_frame.fill(Color::WHITE);
                        }
                        let id = record.id.clone();
                        let drawn_asset = asset.clone();
                        // Key the layout tracker by (record.id, asset) so pagination, filtering,
                        // search, and cover replacement never reuse a stale slot NodeId.
                        preview_frame = preview_frame.child(
                            el().key(format!("gallery-cover-track-{}-{asset}", record.id))
                                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                                .inert()
                                .on_drawn_layout_tx(move |s: &mut State, rect, tx| {
                                    s.page_cover
                                        .gallery_covers
                                        .insert(id.clone(), (drawn_asset.clone(), rect));
                                    s.page_cover.wake_if_unloaded(&drawn_asset, tx);
                                    tx.live_only();
                                }),
                        );
                        if let Some(image) = s.page_cover.images.get(asset) {
                            if let Some([iw, ih]) = image.size() {
                                let layout = super::page_cover::image_layout(
                                    width,
                                    preview_height,
                                    iw,
                                    ih,
                                    effective_fit,
                                    *position_x,
                                    *position,
                                );
                                preview_frame = preview_frame.child(
                                    el().key(format!("gallery-cover-image-{index}"))
                                        .absolute(layout.x, layout.y)
                                        .size(layout.width, layout.height)
                                        .pixels(image.pixels()),
                                );
                            }
                        } else if s.page_cover.image_errors.contains_key(asset) {
                            preview_frame = preview_frame.center().child(t.sized_label(
                                "Cover unavailable",
                                12.,
                                t.muted,
                            ));
                        }
                    }
                }
            }
        } else {
            preview_frame = preview_frame
                .padding(18.)
                .child(t.label(preview_text, t.muted).w_full().wrap());
        }
        content = content.child(preview_frame);
    }
    content = content.child(
        row()
            .w_full()
            .min_h(40.)
            .px(12.)
            .py(10.)
            .gap(6.)
            .items_start()
            .child(super::record_icon::view(
                s,
                tab,
                record,
                format!("record-icon-gallery-{index}"),
                t,
            ))
            .child(
                text(if record.title.is_empty() {
                    "Untitled"
                } else {
                    &record.title
                })
                .key(format!("gallery-title-{index}"))
                .font(TextStyle::new(14. * t.text_scale, 600.).family(t.family))
                .color(t.text)
                .min_w(0.)
                .grow(1.)
                .wrap(),
            ),
    );
    for property in properties
        .iter()
        .copied()
        .filter(|p| super::property_visibility::visible(db, tab.view, &p.id))
    {
        let value = record.values.get(&property.id);
        if property.kind == PropertyKind::Place || value.is_some_and(|value| !value.is_null()) {
            let mut property_row = row()
                .w_full()
                .px(12.)
                .pb(6.)
                .gap(6.)
                .center_y()
                .child(t.label(format!("{}:", property.name), t.muted));
            let label = if value.is_none_or(Value::is_null) {
                t.label("Empty", t.faint)
            } else {
                super::property_value::view(s, property, value, t)
            };
            property_row = property_row.child(label);
            if property.kind == PropertyKind::Place {
                let record_id = record.id.clone();
                let property_id = property.id.clone();
                property_row = property_row
                    .key(format!("gallery-value-{index}-{property_id}"))
                    .role("button")
                    .label(format!("Edit {}", property.name))
                    .focusable(true)
                    .on_press(move |s: &mut State| s.open_place_picker(&record_id, &property_id));
            } else {
                property_row = property_row.key(format!("gallery-value-{index}-{}", property.id));
            }
            content = content.child(property_row);
        }
    }
    content
        // Paint the crisp 1 px card border over the cover preview so rounded edges stay clean.
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(10.)
                .border(1., t.line)
                .inert(),
        )
        .on_press(move |s: &mut State| s.open_record(index))
}

fn selected_button(key: impl Into<String>, label: &str, selected: bool, t: Theme) -> El {
    button(key, label, t)
        .label(if selected {
            format!("{label} ✓")
        } else {
            label.to_owned()
        })
        .gap(6.)
        .children(selected.then(|| super::icons::glyph("✓", 14., t.text)))
}

pub(crate) fn layout_controls(s: &State, t: Theme) -> Option<El> {
    let config = &s.tab()?.database.as_ref()?.views.get(s.tab()?.view)?.config;
    let size = CardSize::from_view(config);
    let preview = config.get("gallery_preview").and_then(Value::as_str);
    let mut panel = col()
        .key("gallery-layout-controls")
        .w_full()
        .gap(4.)
        .child(t.label("Card size", t.muted).px(8.).pt(4.));
    for (label, value, selected) in [
        ("Small", "small", size == CardSize::Small),
        ("Medium", "medium", size == CardSize::Medium),
        ("Large", "large", size == CardSize::Large),
    ] {
        panel = panel.child(
            selected_button(format!("gallery-size-{value}"), label, selected, t)
                .w_full()
                .on_press_tx(move |s: &mut State, tx| {
                    save_setting(s, "gallery_card_size", json!(value));
                    tx.instant();
                }),
        );
    }
    panel = panel.child(t.label("Card preview", t.muted).px(8.).pt(4.));
    for (label, value, selected) in [
        (
            "Page content",
            "page_content",
            preview == Some("page_content"),
        ),
        (
            "Page cover",
            "page_cover",
            matches!(preview, None | Some("page_cover")),
        ),
        ("None", "none", preview == Some("none")),
    ] {
        panel = panel.child(
            selected_button(format!("gallery-preview-{value}"), label, selected, t)
                .w_full()
                .on_press_tx(move |s: &mut State, tx| {
                    save_setting(s, "gallery_preview", json!(value));
                    tx.instant();
                }),
        );
    }
    if preview
        .is_some_and(|value| value != "page_content" && value != "page_cover" && value != "none")
    {
        panel = panel.child(
            t.label("This preview type is not available yet.", t.muted)
                .wrap(),
        );
    }
    panel = panel.child(t.label("Image fit", t.muted).px(8.).pt(4.));
    let gallery_fit = config.get("gallery_fit").and_then(Value::as_str);
    let mut fit_row = row().w_full().px(8.).gap(4.);
    for (label, value, selected) in [
        (
            "Cover",
            "cover",
            matches!(gallery_fit, None | Some("cover")),
        ),
        ("Contain", "contain", gallery_fit == Some("contain")),
        ("Fill", "fill", gallery_fit == Some("fill")),
    ] {
        fit_row = fit_row.child(
            row()
                .key(format!("gallery-fit-{value}"))
                .grow(1.)
                .h(28.)
                .center()
                .radius(5.)
                .fill(if selected { t.selected } else { t.bg })
                .border(
                    if selected { 1.5 } else { 1. },
                    if selected { t.blue } else { t.line },
                )
                .hover(if selected { t.selected } else { t.hover })
                .role("button")
                .label(if selected {
                    format!("Image fit: {label} ✓")
                } else {
                    format!("Image fit: {label}")
                })
                .focusable(true)
                .child(t.sized_label(label, 12., if selected { t.text } else { t.muted }))
                .on_press_tx(move |s: &mut State, tx| {
                    save_setting(s, "gallery_fit", json!(value));
                    tx.instant();
                }),
        );
    }
    panel = panel.child(fit_row);
    panel = panel.child(t.label("Load limit", t.muted).px(8.).pt(4.));
    let limit = crate::records::view_load_limit(&s.tab()?.database.as_ref()?.views[s.tab()?.view]);
    for value in [10, 25, 50, 100] {
        panel = panel.child(
            selected_button(
                format!("gallery-limit-{value}"),
                &value.to_string(),
                value == limit,
                t,
            )
            .w_full()
            .on_press_tx(move |s: &mut State, tx| {
                if save_setting(s, "load_limit", json!(value)) {
                    s.move_record_page(0);
                }
                tx.instant();
            }),
        );
    }
    Some(panel)
}

fn save_setting(s: &mut State, key: &str, value: Value) -> bool {
    let Some(tab) = s.tab() else { return false };
    let Some(db) = tab.database.as_ref() else {
        return false;
    };
    let Some(view) = db.views.get(tab.view) else {
        return false;
    };
    let db_id = db.id.clone();
    let view_id = view.id.clone();
    let result = s
        .store
        .edit_view_config(&db_id, &view_id, ViewKind::Gallery, |config| {
            if config.is_null() {
                *config = json!({});
            }
            let map = config.as_object_mut().ok_or("invalid view configuration")?;
            map.insert(key.into(), value);
            Ok(())
        });
    match result {
        Ok(db) => {
            super::property_visibility::sync_database(s, &db);
            if let Some(editor) = &mut s.view_management {
                if editor.database_id == db_id {
                    if let Some(saved_view) = db.views.iter().find(|v| v.id == view_id) {
                        editor.expected = Some(saved_view.clone());
                        editor.error = None;
                    }
                }
            }
            s.error = None;
            true
        }
        Err(e) => {
            s.error = Some(format!("Gallery settings are not saved: {e}"));
            false
        }
    }
}
