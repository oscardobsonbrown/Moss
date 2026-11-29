use super::*;
use crate::{
    Database, DatabaseView, FilterExpr, FilterOp, FilterRule, PageKind, Property, PropertyKind,
    RecordQuery, ViewKind, new_id, record_icons::blocks_have_content,
};
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn map_block_round_trips_and_preserves_unrelated_config() {
    let mut block = Block::paragraph("page-1", "", 0);
    block.kind = BlockKind::Map;
    block.config = json!({ "column": { "group": "g1", "index": 0 } });

    let map = MapBlock {
        version: 1,
        title: Some("Japan Trip".into()),
        source: Some(MapBlockSource::Pins {
            pins: vec![MapBlockPin {
                id: "pin-1".into(),
                label: "Tokyo Tower".into(),
                place: PlaceValue {
                    name: "Tokyo, Japan".into(),
                    latitude: 35.6586,
                    longitude: 139.7454,
                },
            }],
        }),
        camera: Some(MapBlockCamera {
            latitude: 35.6586,
            longitude: 139.7454,
            zoom: 13.0,
        }),
        style: MapBlockStyle {
            card: MapCardStyle::Outline,
            show_title: false,
        },
        height: 420,
    };
    map.write(&mut block).unwrap();
    assert_eq!(block.config["column"]["group"], "g1");

    let loaded = MapBlock::read(&block).unwrap();
    assert_eq!(loaded, map);

    let pts = pins_points(match &loaded.source {
        Some(MapBlockSource::Pins { pins }) => pins,
        _ => unreachable!(),
    });
    assert_eq!(pts.len(), 1);
    assert_eq!(pts[0].title, "Tokyo Tower");
}

#[test]
fn map_block_validates_height_camera_and_sources() {
    let mut map = MapBlock::default();
    map.height = 80;
    assert!(map.validate().is_err());

    map.height = DEFAULT_HEIGHT;
    map.camera = Some(MapBlockCamera {
        latitude: 120.0,
        longitude: 0.0,
        zoom: 4.0,
    });
    assert!(map.validate().is_err());

    map.camera = None;
    map.source = Some(MapBlockSource::Database {
        database_id: "   ".into(),
        view_id: None,
        place_property_id: None,
    });
    assert!(map.validate().is_err());
}

#[test]
fn map_block_database_data_supports_views_filters_and_place_properties() {
    let mut store = Store::in_memory().unwrap();
    let ws = store.create_workspace("Travel", "").unwrap();
    let other_ws = store.create_workspace("Private", "").unwrap();

    let status_id = new_id();
    let place_id = new_id();
    let view_id = new_id();
    let db_def = Database {
        id: new_id(),
        page_id: String::new(),
        name: "Destinations".into(),
        properties: vec![
            Property {
                id: new_id(),
                name: "Name".into(),
                kind: PropertyKind::Title,
                config: json!({}),
            },
            Property {
                id: status_id.clone(),
                name: "Status".into(),
                kind: PropertyKind::Select,
                config: json!({"options": [{"name": "Visited"}, {"name": "Wishlist"}]}),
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
            name: "Visited Only".into(),
            kind: ViewKind::Map,
            query: RecordQuery {
                filter: Some(FilterExpr::Rule(FilterRule {
                    property_id: status_id.clone(),
                    op: FilterOp::Eq,
                    value: json!("Visited"),
                })),
                ..Default::default()
            },
            config: json!({"map_property_id": place_id}),
        }],
    };
    let db_page = store
        .create_database_page(&ws.id, None, "Destinations", "", db_def)
        .unwrap();
    let db = store.get_database_by_page(&db_page.id).unwrap().unwrap();
    store
        .create_record(
            &db.id,
            "Tokyo",
            &BTreeMap::from([
                (status_id.clone(), json!("Visited")),
                (
                    place_id.clone(),
                    json!(PlaceValue {
                        name: "Tokyo".into(),
                        latitude: 35.68,
                        longitude: 139.76,
                    }),
                ),
            ]),
        )
        .unwrap();
    store
        .create_record(
            &db.id,
            "Lisbon",
            &BTreeMap::from([
                (status_id.clone(), json!("Wishlist")),
                (
                    place_id.clone(),
                    json!(PlaceValue {
                        name: "Lisbon".into(),
                        latitude: 38.72,
                        longitude: -9.14,
                    }),
                ),
            ]),
        )
        .unwrap();

    let world = MapBounds {
        south: -85.0,
        west: -180.0,
        north: 85.0,
        east: 180.0,
    };
    let all = store
        .map_block_database_data(&ws.id, &db.id, None, None, world, 500)
        .unwrap();
    assert_eq!(all.points.points.len(), 2);
    assert!(all.extent.is_some());

    let filtered = store
        .map_block_database_data(&ws.id, &db.id, Some(&view_id), None, world, 500)
        .unwrap();
    assert_eq!(filtered.points.points.len(), 1);
    assert_eq!(filtered.points.points[0].title, "Tokyo");
    assert_eq!(filtered.view_name.as_deref(), Some("Visited Only"));

    // Cross-workspace access is rejected
    assert!(
        store
            .map_block_database_data(&other_ws.id, &db.id, None, None, world, 500)
            .is_err()
    );
}

#[test]
fn map_block_remaps_ids_in_archive_and_counts_as_record_content() {
    let mut store = Store::in_memory().unwrap();
    let ws = store.create_workspace("Atlas", "").unwrap();
    let place_id = new_id();
    let view_id = new_id();
    let db_def = Database {
        id: new_id(),
        page_id: String::new(),
        name: "Sites".into(),
        properties: vec![
            Property {
                id: new_id(),
                name: "Name".into(),
                kind: PropertyKind::Title,
                config: json!({}),
            },
            Property {
                id: place_id.clone(),
                name: "Place".into(),
                kind: PropertyKind::Place,
                config: json!({}),
            },
        ],
        views: vec![DatabaseView {
            id: view_id.clone(),
            name: "Map".into(),
            kind: ViewKind::Map,
            query: Default::default(),
            config: json!({}),
        }],
    };
    let db_page = store
        .create_database_page(&ws.id, None, "Sites", "", db_def)
        .unwrap();
    let db = store.get_database_by_page(&db_page.id).unwrap().unwrap();

    let doc = store
        .create_page(&ws.id, None, "Overview", "", PageKind::Document)
        .unwrap();
    let mut block = Block::paragraph(&doc.id, "", 0);
    block.kind = BlockKind::Map;
    MapBlock {
        source: Some(MapBlockSource::Database {
            database_id: db.id.clone(),
            view_id: Some(view_id.clone()),
            place_property_id: Some(place_id.clone()),
        }),
        ..Default::default()
    }
    .write(&mut block)
    .unwrap();
    assert!(blocks_have_content(std::slice::from_ref(&block)));
    store.save_blocks(&doc.id, &[block]).unwrap();

    let archive = store.export_workspace(&ws.id).unwrap();
    let imported = store.import_workspace(&archive).unwrap();
    let imported_pages = store.list_pages(&imported.id).unwrap();
    let imported_doc = imported_pages
        .iter()
        .find(|p| p.title == "Overview")
        .unwrap();
    let imported_db_page = imported_pages.iter().find(|p| p.title == "Sites").unwrap();
    let imported_db = store
        .get_database_by_page(&imported_db_page.id)
        .unwrap()
        .unwrap();
    let imported_blocks = store.get_blocks(&imported_doc.id).unwrap();
    let imported_map = MapBlock::read(&imported_blocks[0]).unwrap();
    assert_eq!(
        imported_map.source,
        Some(MapBlockSource::Database {
            database_id: imported_db.id.clone(),
            view_id: Some(imported_db.views[0].id.clone()),
            place_property_id: Some(imported_db.properties[1].id.clone()),
        })
    );
}
