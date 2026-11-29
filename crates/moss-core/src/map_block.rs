use crate::{
    Block, BlockKind, Database, DatabaseView, MapBounds, MapPoint, MapPoints, PageKind, PlaceValue,
    PropertyKind, RecordQuery, Store, ViewKind, store::invalid,
};
use rusqlite::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Value};

pub const MIN_HEIGHT: u16 = 180;
pub const MAX_HEIGHT: u16 = 760;
pub const DEFAULT_HEIGHT: u16 = 320;
pub const MAX_PINS: usize = 200;

fn default_version() -> u8 {
    1
}

fn default_height() -> u16 {
    DEFAULT_HEIGHT
}

fn default_zoom() -> f64 {
    2.0
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MapCardStyle {
    #[default]
    Card,
    Outline,
    Minimal,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MapBlockPin {
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub place: PlaceValue,
}

impl MapBlockPin {
    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("Pin ID must not be empty.".into());
        }
        if self.label.len() > 200 || self.label.chars().any(char::is_control) {
            return Err("Pin label is invalid.".into());
        }
        if !self.place.valid() {
            return Err("Pin place is invalid.".into());
        }
        Ok(())
    }

    pub fn display_title(&self) -> &str {
        let label = self.label.trim();
        if !label.is_empty() {
            label
        } else {
            &self.place.name
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapBlockSource {
    Database {
        database_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place_property_id: Option<String>,
    },
    Pins {
        #[serde(default)]
        pins: Vec<MapBlockPin>,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct MapBlockCamera {
    #[serde(default)]
    pub latitude: f64,
    #[serde(default)]
    pub longitude: f64,
    #[serde(default = "default_zoom")]
    pub zoom: f64,
}

impl Default for MapBlockCamera {
    fn default() -> Self {
        Self {
            latitude: 0.0,
            longitude: 0.0,
            zoom: default_zoom(),
        }
    }
}

impl MapBlockCamera {
    pub fn validate(&self) -> std::result::Result<(), String> {
        if !self.latitude.is_finite()
            || !(-90.0..=90.0).contains(&self.latitude)
            || !self.longitude.is_finite()
            || !(-180.0..=180.0).contains(&self.longitude)
            || !self.zoom.is_finite()
            || !(0.0..=18.0).contains(&self.zoom)
        {
            return Err("Map camera coordinates or zoom are invalid.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MapBlockStyle {
    #[serde(default)]
    pub card: MapCardStyle,
    #[serde(default)]
    pub show_title: bool,
}

impl Default for MapBlockStyle {
    fn default() -> Self {
        Self {
            card: MapCardStyle::Minimal,
            show_title: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MapBlock {
    #[serde(default = "default_version")]
    pub version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<MapBlockSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<MapBlockCamera>,
    #[serde(default)]
    pub style: MapBlockStyle,
    #[serde(default = "default_height")]
    pub height: u16,
}

impl Default for MapBlock {
    fn default() -> Self {
        Self {
            version: 1,
            title: None,
            source: None,
            camera: None,
            style: MapBlockStyle::default(),
            height: DEFAULT_HEIGHT,
        }
    }
}

impl MapBlock {
    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.version != 1 {
            return Err("Unsupported map block version.".into());
        }
        if !(MIN_HEIGHT..=MAX_HEIGHT).contains(&self.height) {
            return Err(format!(
                "Map height must be between {MIN_HEIGHT} and {MAX_HEIGHT} pixels."
            ));
        }
        if let Some(title) = &self.title
            && (title.len() > 200 || title.chars().any(char::is_control))
        {
            return Err("Map title is invalid.".into());
        }
        if let Some(camera) = &self.camera {
            camera.validate()?;
        }
        if let Some(source) = &self.source {
            match source {
                MapBlockSource::Database {
                    database_id,
                    view_id,
                    place_property_id,
                } => {
                    if database_id.trim().is_empty() {
                        return Err("Linked database is missing.".into());
                    }
                    if view_id.as_deref().is_some_and(|v| v.trim().is_empty()) {
                        return Err("Linked database view is invalid.".into());
                    }
                    if place_property_id
                        .as_deref()
                        .is_some_and(|p| p.trim().is_empty())
                    {
                        return Err("Selected place property is invalid.".into());
                    }
                }
                MapBlockSource::Pins { pins } => {
                    if pins.len() > MAX_PINS {
                        return Err(format!("Map supports at most {MAX_PINS} standalone pins."));
                    }
                    for pin in pins {
                        pin.validate()?;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn read(block: &Block) -> std::result::Result<Self, String> {
        if block.kind != BlockKind::Map {
            return Err("Block is not a map.".into());
        }
        let map = match block.config.get("map") {
            Some(value) => serde_json::from_value::<Self>(value.clone())
                .map_err(|_| "Map configuration is invalid.".to_owned())?,
            None => Self::default(),
        };
        map.validate()?;
        Ok(map)
    }

    pub fn write(&self, block: &mut Block) -> std::result::Result<(), String> {
        if block.kind != BlockKind::Map {
            return Err("Block is not a map.".into());
        }
        self.validate()?;
        let mut config = match block.config.take() {
            Value::Object(map) => map,
            _ => JsonMap::new(),
        };
        config.insert(
            "map".into(),
            serde_json::to_value(self).map_err(|e| e.to_string())?,
        );
        block.config = Value::Object(config);
        Ok(())
    }
}

pub fn pins_points(pins: &[MapBlockPin]) -> Vec<MapPoint> {
    pins.iter()
        .filter(|pin| pin.place.valid())
        .map(|pin| MapPoint {
            record_id: pin.id.clone(),
            title: pin.display_title().to_owned(),
            place: pin.place.clone(),
        })
        .collect()
}

pub fn pins_extent(pins: &[MapBlockPin]) -> Option<MapBounds> {
    let mut extent: Option<MapBounds> = None;
    for pin in pins {
        if !pin.place.valid() {
            continue;
        }
        match &mut extent {
            None => {
                extent = Some(MapBounds {
                    south: pin.place.latitude,
                    north: pin.place.latitude,
                    west: pin.place.longitude,
                    east: pin.place.longitude,
                });
            }
            Some(bounds) => {
                bounds.south = bounds.south.min(pin.place.latitude);
                bounds.north = bounds.north.max(pin.place.latitude);
                bounds.west = bounds.west.min(pin.place.longitude);
                bounds.east = bounds.east.max(pin.place.longitude);
            }
        }
    }
    extent
}

#[derive(Clone, Debug)]
pub struct MapBlockDatabaseData {
    pub database: Database,
    pub view_name: Option<String>,
    pub view_config: Value,
    pub place_property_id: String,
    pub points: MapPoints,
    pub extent: Option<MapBounds>,
}

impl Store {
    /// Load matching map points and full pin extent for a Map block linked to a workspace database.
    pub fn map_block_database_data(
        &self,
        workspace_id: &str,
        database_id: &str,
        view_id: Option<&str>,
        place_property_id: Option<&str>,
        bounds: MapBounds,
        limit: u32,
    ) -> Result<MapBlockDatabaseData> {
        let db = self
            .get_database(database_id)?
            .ok_or_else(|| invalid("Linked database is missing."))?;
        let page = self
            .get_page(&db.page_id)?
            .ok_or_else(|| invalid("Linked database page is missing."))?;
        if page.workspace_id != workspace_id
            || page.deleted_at.is_some()
            || page.kind != PageKind::Database
        {
            return Err(invalid("Linked database is unavailable."));
        }
        let (view, view_name) = if let Some(vid) = view_id {
            let found = db
                .views
                .iter()
                .find(|v| v.id == vid && v.kind != ViewKind::Dashboard)
                .cloned()
                .ok_or_else(|| invalid("Linked database view is missing."))?;
            let name = found.name.clone();
            (found, Some(name))
        } else {
            (
                DatabaseView {
                    id: String::new(),
                    name: String::new(),
                    kind: ViewKind::Map,
                    query: RecordQuery::default(),
                    config: Value::Null,
                },
                None,
            )
        };
        let resolved_place = place_property_id
            .and_then(|id| {
                db.properties
                    .iter()
                    .find(|p| p.id == id && p.kind == PropertyKind::Place)
                    .map(|p| p.id.clone())
            })
            .or_else(|| {
                view.config
                    .get("map_property_id")
                    .and_then(Value::as_str)
                    .and_then(|id| {
                        db.properties
                            .iter()
                            .find(|p| p.id == id && p.kind == PropertyKind::Place)
                            .map(|p| p.id.clone())
                    })
            })
            .or_else(|| {
                db.properties
                    .iter()
                    .find(|p| p.kind == PropertyKind::Place)
                    .map(|p| p.id.clone())
            })
            .ok_or_else(|| invalid("Linked database has no Place property."))?;

        let points = self.map_points(&db.id, &view.query, "", &resolved_place, bounds, limit)?;
        let extent = self.map_extent(&db.id, &view.query, "", &resolved_place)?;
        Ok(MapBlockDatabaseData {
            database: db,
            view_name,
            view_config: view.config,
            place_property_id: resolved_place,
            points,
            extent,
        })
    }
}

#[cfg(test)]
#[path = "map_block_tests.rs"]
mod tests;
