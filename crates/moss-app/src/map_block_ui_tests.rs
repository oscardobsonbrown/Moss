use super::*;
use moss_core::{
    Database, DatabaseView, PlaceValue, Property, PropertyKind, RecordQuery, ViewKind,
    map_block::{MapBlock, MapBlockSource},
    new_id,
};
use serde_json::json;
use std::collections::BTreeMap;

fn pump_map_worker(rt: &mut Runtime<State>, clock: &mut f64) {
    for _ in 0..80 {
        *clock += 0.025;
        rt.frame(*clock);
        if !rt.state.map_block.is_loading() {
            *clock += 0.025;
            rt.frame(*clock);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn slash_map_links_location_database_and_supports_popover_camera_and_style() {
    let (mut s, path) = fixture();
    let place_id = new_id();
    let view_id = new_id();
    let db_def = Database {
        id: new_id(),
        page_id: String::new(),
        name: "Trips".into(),
        properties: vec![
            Property {
                id: new_id(),
                name: "Destination".into(),
                kind: PropertyKind::Title,
                config: json!({}),
            },
            Property {
                id: place_id.clone(),
                name: "Location".into(),
                kind: PropertyKind::Place,
                config: json!({}),
            },
        ],
        views: vec![DatabaseView {
            id: view_id.clone(),
            name: "All Stops".into(),
            kind: ViewKind::Map,
            query: RecordQuery::default(),
            config: json!({"map_property_id": place_id}),
        }],
    };
    let db_page = s
        .store
        .create_database_page(&s.workspace.id, None, "Trips", "", db_def)
        .unwrap();
    let db = s.store.get_database_by_page(&db_page.id).unwrap().unwrap();
    s.store
        .create_record(
            &db.id,
            "Tokyo",
            &BTreeMap::from([(
                place_id.clone(),
                json!(PlaceValue {
                    name: "Tokyo, Japan".into(),
                    latitude: 35.6812,
                    longitude: 139.7671,
                }),
            )]),
        )
        .unwrap();
    s.store
        .create_record(
            &db.id,
            "Kyoto",
            &BTreeMap::from([(
                place_id.clone(),
                json!(PlaceValue {
                    name: "Kyoto, Japan".into(),
                    latitude: 35.0116,
                    longitude: 135.7681,
                }),
            )]),
        )
        .unwrap();

    s.new_page(false, None);
    let page = s.tab().unwrap().page.id.clone();
    let id = s.tab().unwrap().blocks[0].block.id.clone();

    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (960., 700.),
        Env {
            system_dark: false,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.on_key = Some(key);
    rt.poll = Some(crate::poll);
    let mut clock = 0.0;
    rt.frame(clock);

    // Insert Map via /map slash command
    click(&mut rt, &format!("block-input-{id}"));
    press(&mut rt, Key::Text("/".into()));
    press(&mut rt, Key::Text("map".into()));
    press(&mut rt, Key::Enter);

    assert_eq!(rt.state.tab().unwrap().blocks[0].block.kind, BlockKind::Map);
    assert!(rt.find(&format!("map-source-search-{id}")).is_some());

    // Wait for location database candidates to load
    pump_map_worker(&mut rt, &mut clock);
    assert!(rt.find(&format!("map-source-view-{view_id}")).is_some());

    // Link database view -> morphs into frameless interactive map with markers
    click(&mut rt, &format!("map-source-view-{view_id}"));
    pump_map_worker(&mut rt, &mut clock);
    let card_rect = rt.presented(&format!("map-card-{id}")).unwrap().0;
    let canvas_rect = rt.presented(&format!("map-block-{id}-canvas")).unwrap().0;
    assert!((card_rect[2] - canvas_rect[2]).abs() < 2.5);
    assert!((card_rect[3] - canvas_rect[3]).abs() < 2.5);
    assert!(rt.find(&format!("map-block-{id}-marker-0")).is_some());
    assert!(rt.find(&format!("map-title-{id}")).is_none());

    // Unified map controls stay hidden when pointer is outside the map
    rt.pointer_move(10., 10.);
    clock += 0.05;
    rt.frame(clock);
    let nav_hidden = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(format!("map-block-navigation-{id}").as_str()))
        .expect("unified map controls");
    assert!(nav_hidden.opacity < 0.01);

    // Hovering the map reveals the unified controls (zoom, reset, open source, preferences)
    let (cx, cy) = rt.find(&format!("map-card-{id}")).unwrap();
    rt.pointer_move(cx, cy);
    clock += 0.05;
    rt.frame(clock);
    let nav_visible = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(format!("map-block-navigation-{id}").as_str()))
        .expect("unified map controls");
    assert!(nav_visible.opacity > 0.99);
    assert!(rt.find(&format!("map-open-source-{id}")).is_some());
    assert!(rt.find(&format!("map-settings-{id}")).is_some());

    // Zoom in, open preferences from the unified bar, save camera view, enable title, and set height
    click(&mut rt, &format!("map-block-in-{id}"));
    clock += 0.05;
    rt.frame(clock);
    click(&mut rt, &format!("map-settings-{id}"));
    clock += 0.05;
    rt.frame(clock);
    assert!(rt.find(&format!("map-settings-panel-{id}")).is_some());

    click(&mut rt, &format!("map-save-camera-{id}"));
    click(&mut rt, &format!("map-tab-style-{id}"));
    click(&mut rt, &format!("map-toggle-title-{id}"));
    click(&mut rt, &format!("map-height-preset-L-{id}"));
    clock += 0.05;
    rt.frame(clock);

    // Close popover and rename the floating title pill inline
    press(&mut rt, Key::Escape);
    assert!(rt.state.map_block.settings.is_none());
    click(&mut rt, &format!("map-title-{id}"));
    press(&mut rt, Key::Text("Japan Route".into()));
    press(&mut rt, Key::Enter);
    clock += 0.05;
    rt.frame(clock);

    let saved = rt.state.store.get_blocks(&page).unwrap();
    let map = MapBlock::read(&saved[0]).unwrap();
    assert_eq!(
        map.source,
        Some(MapBlockSource::Database {
            database_id: db.id.clone(),
            view_id: Some(view_id),
            place_property_id: Some(place_id),
        })
    );
    assert_eq!(map.title.as_deref(), Some("Japan Route"));
    assert!(map.style.show_title);
    assert!(map.camera.is_some());
    assert_eq!(map.height, 420);

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn standalone_map_block_supports_adding_and_removing_pins_on_a_plain_page() {
    let (mut s, path) = fixture();
    s.new_page(false, None);
    let page = s.tab().unwrap().page.id.clone();
    let id = s.tab().unwrap().blocks[0].block.id.clone();

    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (960., 700.),
        Env {
            system_dark: true,
            scale: 2.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.on_key = Some(key);
    rt.poll = Some(crate::poll);
    let mut clock = 0.0;
    rt.frame(clock);

    click(&mut rt, &format!("block-input-{id}"));
    press(&mut rt, Key::Text("/".into()));
    press(&mut rt, Key::Text("map".into()));
    press(&mut rt, Key::Enter);

    // Drop a pin by coordinates directly on the onboarding card
    rt.state
        .map_block
        .pin_label_input
        .replace_text("Sydney Opera House");
    rt.state.map_block.pin_lat_input.replace_text("-33.8568");
    rt.state.map_block.pin_lon_input.replace_text("151.2153");
    rt.invalidate();
    clock += 0.05;
    rt.frame(clock);
    click(&mut rt, &format!("map-pin-add-coords-{id}"));
    clock += 0.05;
    rt.frame(clock);

    assert!(rt.find(&format!("map-block-{id}-canvas")).is_some());
    assert!(rt.find(&format!("map-block-{id}-marker-0")).is_some());

    // Open popover -> drill into Pins -> verify Escape steps back to Main before closing
    let (cx, cy) = rt.find(&format!("map-card-{id}")).unwrap();
    rt.pointer_move(cx, cy);
    clock += 0.05;
    rt.frame(clock);
    click(&mut rt, &format!("map-settings-{id}"));
    clock += 0.05;
    rt.frame(clock);
    click(&mut rt, &format!("map-row-pins-{id}"));
    assert_eq!(
        rt.state.map_block.settings_page,
        crate::map_block::MapPopoverPage::Pins
    );
    press(&mut rt, Key::Escape);
    assert_eq!(
        rt.state.map_block.settings_page,
        crate::map_block::MapPopoverPage::Main
    );
    assert!(rt.state.map_block.settings.is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.state.map_block.settings.is_none());

    let saved = rt.state.store.get_blocks(&page).unwrap();
    let map = MapBlock::read(&saved[0]).unwrap();
    let pins = match map.source {
        Some(MapBlockSource::Pins { pins }) => pins,
        other => panic!("expected Pins source, got {other:?}"),
    };
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].display_title(), "Sydney Opera House");

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn side_by_side_map_and_graph_blocks_share_equal_12px_spacing() {
    let (mut s, path) = fixture();
    let created = s
        .store
        .create_page(
            &s.workspace.id,
            None,
            "Travel Dashboard",
            "",
            moss_core::PageKind::Document,
        )
        .unwrap();
    let page = created.id;

    let mut m1 = moss_core::Block::paragraph(&page, "", 0);
    m1.kind = BlockKind::Map;
    MapBlock {
        source: Some(MapBlockSource::Pins {
            pins: vec![moss_core::map_block::MapBlockPin {
                id: new_id(),
                label: "Tokyo".into(),
                place: PlaceValue {
                    name: "Tokyo".into(),
                    latitude: 35.68,
                    longitude: 139.76,
                },
            }],
        }),
        ..Default::default()
    }
    .write(&mut m1)
    .unwrap();

    let mut m2 = moss_core::Block::paragraph(&page, "", 1);
    m2.kind = BlockKind::Map;
    MapBlock {
        source: Some(MapBlockSource::Pins {
            pins: vec![moss_core::map_block::MapBlockPin {
                id: new_id(),
                label: "Paris".into(),
                place: PlaceValue {
                    name: "Paris".into(),
                    latitude: 48.85,
                    longitude: 2.35,
                },
            }],
        }),
        ..Default::default()
    }
    .write(&mut m2)
    .unwrap();

    let mut m3 = moss_core::Block::paragraph(&page, "", 2);
    m3.kind = BlockKind::Map;
    MapBlock {
        source: Some(MapBlockSource::Pins { pins: vec![] }),
        ..Default::default()
    }
    .write(&mut m3)
    .unwrap();

    let id1 = m1.id.clone();
    let id2 = m2.id.clone();
    let id3 = m3.id.clone();
    s.store.save_blocks(&page, &[m1, m2, m3]).unwrap();
    s.open_page(&page, false);

    assert!(s.move_editor_block(
        &id2,
        &crate::editor_drag::Target {
            id: id1.clone(),
            side: crate::editor_drag::Side::Right,
        }
    ));
    assert!(s.move_editor_block(
        &id3,
        &crate::editor_drag::Target {
            id: id1.clone(),
            side: crate::editor_drag::Side::After,
        }
    ));

    let mut rt = Runtime::with_text(
        s,
        ui::view,
        (1100., 900.),
        Env {
            system_dark: true,
            scale: 1.,
        },
        rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
    );
    rt.on_key = Some(key);
    rt.frame(0.);

    let r1 = rt.presented(&format!("map-card-{id1}")).unwrap().0;
    let r2 = rt.presented(&format!("map-card-{id2}")).unwrap().0;
    let r3 = rt.presented(&format!("map-card-{id3}")).unwrap().0;

    let horizontal_gap = r2[0] - (r1[0] + r1[2]);
    let vertical_gap = r3[1] - (r1[1] + r1[3]);
    assert!((horizontal_gap - 12.).abs() < 0.5, "h={horizontal_gap}");
    assert!((vertical_gap - 12.).abs() < 0.5, "v={vertical_gap}");

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}
