use moss_core::{
    Database, DatabaseView, Property, PropertyKind, Record, RecordQuery, Store, ViewKind,
    format_number_value, property_options, resolved_option_color,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize)]
pub struct FormattedCell {
    pub property_id: String,
    pub property_name: String,
    pub kind: PropertyKind,
    pub display: String,
    pub raw: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub chips: Vec<FormattedChip>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FormattedChip {
    pub label: String,
    pub color: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MobileRecordRow {
    pub id: String,
    pub database_id: String,
    pub page_id: Option<String>,
    pub title: String,
    pub has_body: bool,
    pub created_at: String,
    pub updated_at: String,
    pub values: BTreeMap<String, Value>,
    pub cells: BTreeMap<String, FormattedCell>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BoardColumnPayload {
    pub key: String,
    pub title: String,
    pub color: String,
    pub count: usize,
    pub record_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CalendarEventPayload {
    pub record_id: String,
    pub title: String,
    pub date: String,
    pub end_date: Option<String>,
    pub color: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TimelineItemPayload {
    pub record_id: String,
    pub title: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub status_label: Option<String>,
    pub color: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChartPointPayload {
    pub label: String,
    pub value: f64,
    pub formatted_value: String,
    pub color: String,
    pub count: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct MapPinPayload {
    pub record_id: String,
    pub title: String,
    pub address: String,
    pub lat: f64,
    pub lng: f64,
    pub subtitle: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DashboardMetricPayload {
    pub label: String,
    pub value: String,
    pub subtitle: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DatabaseViewData {
    pub database: Database,
    pub active_view: DatabaseView,
    pub visible_property_ids: Vec<String>,
    pub total_count: usize,
    pub records: Vec<MobileRecordRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board_columns: Option<Vec<BoardColumnPayload>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board_group_property_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar_events: Option<Vec<CalendarEventPayload>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeline_items: Option<Vec<TimelineItemPayload>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_points: Option<Vec<ChartPointPayload>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_pins: Option<Vec<MapPinPayload>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dashboard_metrics: Option<Vec<DashboardMetricPayload>>,
    pub elapsed_ms: f64,
}

pub fn build_database_view_data(
    store: &Store,
    database_id: &str,
    view_id: Option<&str>,
    search_text: &str,
    offset: u64,
    limit: u32,
) -> Result<DatabaseViewData, String> {
    let started = std::time::Instant::now();
    let db = store
        .get_database(database_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Database not found.".to_string())?;

    let active_view = view_id
        .and_then(|vid| db.views.iter().find(|v| v.id == vid))
        .or_else(|| db.views.first())
        .cloned()
        .ok_or_else(|| "Database has no views.".to_string())?;

    // Resolve visible property ordering from view.config["visible_properties"]
    let visible_property_ids = resolve_visible_properties(&db, &active_view);

    // Fetch filtered & sorted records via moss-core
    let mut query = active_view.query.clone();
    query.limit = limit.clamp(1, 500);
    query.offset = offset;
    let all_matching = store
        .query_records(
            &db.id,
            &RecordQuery {
                limit: 500,
                offset: 0,
                ..active_view.query.clone()
            },
        )
        .map_err(|e| e.to_string())?;

    let needle = search_text.trim().to_lowercase();
    let filtered: Vec<Record> = if needle.is_empty() {
        all_matching
    } else {
        all_matching
            .into_iter()
            .filter(|rec| record_matches_search(rec, &db, &needle))
            .collect()
    };

    let total_count = filtered.len();
    let page_slice: Vec<Record> = filtered
        .iter()
        .skip(offset as usize)
        .take(query.limit as usize)
        .cloned()
        .collect();

    // Preload relation titles if any relation properties exist
    let relation_titles = load_relation_titles(store, &db, &page_slice);

    let rows: Vec<MobileRecordRow> = page_slice
        .iter()
        .map(|rec| format_record_row(store, &db, rec, &relation_titles))
        .collect();

    // Build view-specific projection payloads
    let mut board_columns = None;
    let mut board_group_property_id = None;
    let mut calendar_events = None;
    let mut timeline_items = None;
    let mut chart_points = None;
    let mut chart_type = None;
    let mut map_pins = None;
    let mut dashboard_metrics = None;

    match active_view.kind {
        ViewKind::Board => {
            let (prop_id, cols) = build_board_columns(&db, &active_view, &rows);
            board_group_property_id = prop_id;
            board_columns = Some(cols);
        }
        ViewKind::Calendar => {
            calendar_events = Some(build_calendar_events(&db, &active_view, &rows));
        }
        ViewKind::Timeline => {
            timeline_items = Some(build_timeline_items(&db, &active_view, &rows));
        }
        ViewKind::Chart => {
            let (kind, pts) = build_chart_points(&db, &active_view, &rows);
            chart_type = Some(kind);
            chart_points = Some(pts);
        }
        ViewKind::Map => {
            map_pins = Some(build_map_pins(&db, &active_view, &rows));
        }
        ViewKind::Dashboard => {
            let (kind, pts) = build_chart_points(&db, &active_view, &rows);
            chart_type = Some(kind);
            chart_points = Some(pts);
            dashboard_metrics = Some(build_dashboard_metrics(&db, &rows));
        }
        ViewKind::Table | ViewKind::Gallery | ViewKind::List | ViewKind::Feed => {}
    }

    Ok(DatabaseViewData {
        database: db,
        active_view,
        visible_property_ids,
        total_count,
        records: rows,
        board_columns,
        board_group_property_id,
        calendar_events,
        timeline_items,
        chart_points,
        chart_type,
        map_pins,
        dashboard_metrics,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

pub fn resolve_visible_properties(db: &Database, view: &DatabaseView) -> Vec<String> {
    if let Some(arr) = view
        .config
        .get("visible_properties")
        .and_then(Value::as_array)
    {
        let ids: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .filter(|id| db.properties.iter().any(|p| p.id == *id))
            .map(ToOwned::to_owned)
            .collect();
        if !ids.is_empty() {
            return ids;
        }
    }
    db.properties
        .iter()
        .filter(|p| p.kind != PropertyKind::Title)
        .take(5)
        .map(|p| p.id.clone())
        .collect()
}

fn record_matches_search(rec: &Record, db: &Database, needle: &str) -> bool {
    if rec.title.to_lowercase().contains(needle) {
        return true;
    }
    for prop in &db.properties {
        if let Some(val) = rec.values.get(&prop.id) {
            if value_to_plain_text(prop, val)
                .to_lowercase()
                .contains(needle)
            {
                return true;
            }
        }
    }
    false
}

fn load_relation_titles(
    store: &Store,
    db: &Database,
    records: &[Record],
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let rel_props: Vec<&Property> = db
        .properties
        .iter()
        .filter(|p| p.kind == PropertyKind::Relation)
        .collect();
    if rel_props.is_empty() {
        return map;
    }
    for rec in records {
        for prop in &rel_props {
            if let Some(arr) = rec.values.get(&prop.id).and_then(Value::as_array) {
                for id_val in arr {
                    if let Some(id) = id_val.as_str() {
                        if !map.contains_key(id) {
                            if let Ok(Some(target)) = store.get_record(id) {
                                map.insert(id.to_owned(), target.title);
                            }
                        }
                    }
                }
            }
        }
    }
    map
}

pub fn format_record_row(
    store: &Store,
    db: &Database,
    rec: &Record,
    relation_titles: &BTreeMap<String, String>,
) -> MobileRecordRow {
    let mut cells = BTreeMap::new();
    for prop in &db.properties {
        let raw = if prop.kind == PropertyKind::Title {
            json!(rec.title)
        } else {
            rec.values.get(&prop.id).cloned().unwrap_or(Value::Null)
        };
        let cell = format_cell(prop, &raw, rec, relation_titles);
        cells.insert(prop.id.clone(), cell);
    }
    let has_body = rec
        .page_id
        .as_deref()
        .and_then(|pid| store.get_blocks(pid).ok())
        .is_some_and(|blocks| moss_core::blocks_have_content(&blocks));

    MobileRecordRow {
        id: rec.id.clone(),
        database_id: rec.database_id.clone(),
        page_id: rec.page_id.clone(),
        title: rec.title.clone(),
        has_body,
        created_at: rec.created_at.clone(),
        updated_at: rec.updated_at.clone(),
        values: rec.values.clone(),
        cells,
    }
}

fn format_cell(
    prop: &Property,
    raw: &Value,
    rec: &Record,
    relation_titles: &BTreeMap<String, String>,
) -> FormattedCell {
    let mut color = None;
    let mut chips = Vec::new();
    let display = match prop.kind {
        PropertyKind::Title => rec.title.clone(),
        PropertyKind::Number => format_number_value(prop, raw)
            .unwrap_or_else(|| raw.as_f64().map(|n| format!("{n}")).unwrap_or_default()),
        PropertyKind::Select | PropertyKind::Status => {
            if let Some(name) = raw.as_str().filter(|s| !s.is_empty()) {
                let c = resolved_option_color(prop, name).to_owned();
                color = Some(c.clone());
                chips.push(FormattedChip {
                    label: name.to_owned(),
                    color: c,
                });
                name.to_owned()
            } else {
                String::new()
            }
        }
        PropertyKind::MultiSelect => {
            let mut names = Vec::new();
            if let Some(arr) = raw.as_array() {
                for item in arr {
                    if let Some(name) = item.as_str().filter(|s| !s.is_empty()) {
                        let c = resolved_option_color(prop, name).to_owned();
                        chips.push(FormattedChip {
                            label: name.to_owned(),
                            color: c,
                        });
                        names.push(name.to_owned());
                    }
                }
            }
            names.join(", ")
        }
        PropertyKind::Date => format_date_display(raw),
        PropertyKind::Checkbox => {
            if raw.as_bool().unwrap_or(false) {
                "Checked".into()
            } else {
                "Unchecked".into()
            }
        }
        PropertyKind::Person => {
            if let Some(arr) = raw.as_array() {
                arr.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                raw.as_str().unwrap_or("").to_owned()
            }
        }
        PropertyKind::Relation => {
            if let Some(arr) = raw.as_array() {
                let mut labels = Vec::new();
                for item in arr {
                    if let Some(id) = item.as_str() {
                        let title = relation_titles
                            .get(id)
                            .cloned()
                            .unwrap_or_else(|| "Linked item".into());
                        chips.push(FormattedChip {
                            label: title.clone(),
                            color: "gray".into(),
                        });
                        labels.push(title);
                    }
                }
                labels.join(", ")
            } else {
                String::new()
            }
        }
        PropertyKind::Place => {
            if let Some(obj) = raw.as_object() {
                obj.get("name")
                    .or_else(|| obj.get("address"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned()
            } else {
                raw.as_str().unwrap_or("").to_owned()
            }
        }
        PropertyKind::Button => moss_core::ButtonConfig::label(prop),
        PropertyKind::CreatedTime => format_iso_date(&rec.created_at),
        PropertyKind::EditedTime => format_iso_date(&rec.updated_at),
        PropertyKind::UniqueId => raw
            .as_str()
            .map(ToOwned::to_owned)
            .or_else(|| raw.as_i64().map(|n| format!("ID-{n}")))
            .unwrap_or_else(|| rec.id.chars().take(6).collect()),
        _ => value_to_plain_text(prop, raw),
    };

    FormattedCell {
        property_id: prop.id.clone(),
        property_name: prop.name.clone(),
        kind: prop.kind,
        display,
        raw: raw.clone(),
        color,
        chips,
    }
}

fn value_to_plain_text(prop: &Property, raw: &Value) -> String {
    if let Some(formatted) = format_number_value(prop, raw) {
        return formatted;
    }
    match raw {
        Value::Null => String::new(),
        Value::Bool(b) => if *b { "Yes" } else { "No" }.into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(|v| v.as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(obj) => obj
            .get("name")
            .or_else(|| obj.get("start"))
            .or_else(|| obj.get("address"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    }
}

fn format_date_display(raw: &Value) -> String {
    let iso = if let Some(s) = raw.as_str() {
        s
    } else if let Some(s) = raw.get("start").and_then(Value::as_str) {
        s
    } else {
        return String::new();
    };
    format_iso_date(iso)
}

fn format_iso_date(iso: &str) -> String {
    let date_part = iso.split('T').next().unwrap_or(iso);
    let parts: Vec<&str> = date_part.split('-').collect();
    if parts.len() == 3 {
        if let (Ok(y), Ok(m), Ok(d)) = (
            parts[0].parse::<i32>(),
            parts[1].parse::<u32>(),
            parts[2].parse::<u32>(),
        ) {
            let month = match m {
                1 => "January",
                2 => "February",
                3 => "March",
                4 => "April",
                5 => "May",
                6 => "June",
                7 => "July",
                8 => "August",
                9 => "September",
                10 => "October",
                11 => "November",
                12 => "December",
                _ => return date_part.to_owned(),
            };
            return format!("{month} {d}, {y}");
        }
    }
    date_part.to_owned()
}

fn extract_iso_day(raw: &Value) -> Option<String> {
    let s = raw
        .as_str()
        .or_else(|| raw.get("start").and_then(Value::as_str))?;
    let day = s.split('T').next().unwrap_or(s).trim();
    if day.len() >= 10 {
        Some(day[..10].to_owned())
    } else {
        None
    }
}

fn build_board_columns(
    db: &Database,
    view: &DatabaseView,
    rows: &[MobileRecordRow],
) -> (Option<String>, Vec<BoardColumnPayload>) {
    let group_prop = view
        .query
        .group_by
        .as_deref()
        .and_then(|id| db.properties.iter().find(|p| p.id == id))
        .or_else(|| {
            db.properties
                .iter()
                .find(|p| matches!(p.kind, PropertyKind::Status | PropertyKind::Select))
        });

    let Some(prop) = group_prop else {
        return (
            None,
            vec![BoardColumnPayload {
                key: "__all__".into(),
                title: "All Items".into(),
                color: "gray".into(),
                count: rows.len(),
                record_ids: rows.iter().map(|r| r.id.clone()).collect(),
            }],
        );
    };

    let mut cols: Vec<BoardColumnPayload> = Vec::new();
    for opt in property_options(prop) {
        cols.push(BoardColumnPayload {
            key: opt.name.clone(),
            title: opt.name.clone(),
            color: resolved_option_color(prop, &opt.name).to_owned(),
            count: 0,
            record_ids: Vec::new(),
        });
    }
    let mut unassigned = Vec::new();

    for row in rows {
        let key = row
            .values
            .get(&prop.id)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(k) = key {
            if let Some(col) = cols.iter_mut().find(|c| c.key == k) {
                col.record_ids.push(row.id.clone());
                col.count += 1;
            } else {
                cols.push(BoardColumnPayload {
                    key: k.to_owned(),
                    title: k.to_owned(),
                    color: resolved_option_color(prop, k).to_owned(),
                    count: 1,
                    record_ids: vec![row.id.clone()],
                });
            }
        } else {
            unassigned.push(row.id.clone());
        }
    }

    if !unassigned.is_empty() || cols.is_empty() {
        cols.push(BoardColumnPayload {
            key: "".into(),
            title: format!("No {}", prop.name),
            color: "gray".into(),
            count: unassigned.len(),
            record_ids: unassigned,
        });
    }

    (Some(prop.id.clone()), cols)
}

fn build_calendar_events(
    db: &Database,
    view: &DatabaseView,
    rows: &[MobileRecordRow],
) -> Vec<CalendarEventPayload> {
    let date_prop = view
        .config
        .get("date_property_id")
        .and_then(Value::as_str)
        .and_then(|id| db.properties.iter().find(|p| p.id == id))
        .or_else(|| db.properties.iter().find(|p| p.kind == PropertyKind::Date));

    let color_prop = db
        .properties
        .iter()
        .find(|p| matches!(p.kind, PropertyKind::Status | PropertyKind::Select));

    let Some(dp) = date_prop else {
        return Vec::new();
    };

    let mut events = Vec::new();
    for row in rows {
        if let Some(raw) = row.values.get(&dp.id) {
            if let Some(day) = extract_iso_day(raw) {
                let end_date = raw
                    .get("end")
                    .and_then(Value::as_str)
                    .map(|s| s.split('T').next().unwrap_or(s).to_owned());
                let color = color_prop
                    .and_then(|cp| row.cells.get(&cp.id))
                    .and_then(|c| c.color.clone())
                    .unwrap_or_else(|| "blue".into());
                events.push(CalendarEventPayload {
                    record_id: row.id.clone(),
                    title: row.title.clone(),
                    date: day,
                    end_date,
                    color,
                });
            }
        }
    }
    events
}

fn build_timeline_items(
    db: &Database,
    view: &DatabaseView,
    rows: &[MobileRecordRow],
) -> Vec<TimelineItemPayload> {
    let date_props: Vec<&Property> = db
        .properties
        .iter()
        .filter(|p| p.kind == PropertyKind::Date)
        .collect();
    let start_prop = view
        .config
        .get("start_date_property_id")
        .and_then(Value::as_str)
        .and_then(|id| db.properties.iter().find(|p| p.id == id))
        .or_else(|| date_props.first().copied());
    let end_prop = view
        .config
        .get("end_date_property_id")
        .and_then(Value::as_str)
        .and_then(|id| db.properties.iter().find(|p| p.id == id))
        .or_else(|| date_props.get(1).copied());
    let status_prop = db
        .properties
        .iter()
        .find(|p| matches!(p.kind, PropertyKind::Status | PropertyKind::Select));

    rows.iter()
        .map(|row| {
            let start_date = start_prop
                .and_then(|p| row.values.get(&p.id))
                .and_then(extract_iso_day);
            let end_date = end_prop
                .and_then(|p| row.values.get(&p.id))
                .and_then(extract_iso_day)
                .or_else(|| start_date.clone());
            let (status_label, color) = status_prop
                .and_then(|p| row.cells.get(&p.id))
                .map(|c| {
                    (
                        if c.display.is_empty() {
                            None
                        } else {
                            Some(c.display.clone())
                        },
                        c.color.clone().unwrap_or_else(|| "blue".into()),
                    )
                })
                .unwrap_or((None, "blue".into()));
            TimelineItemPayload {
                record_id: row.id.clone(),
                title: row.title.clone(),
                start_date,
                end_date,
                status_label,
                color,
            }
        })
        .collect()
}

fn build_chart_points(
    db: &Database,
    view: &DatabaseView,
    rows: &[MobileRecordRow],
) -> (String, Vec<ChartPointPayload>) {
    let chart_type = view
        .config
        .get("chart_type")
        .and_then(Value::as_str)
        .unwrap_or("vertical_bar")
        .to_owned();

    let x_prop = view
        .config
        .get("x_property_id")
        .or_else(|| view.config.get("group_property_id"))
        .and_then(Value::as_str)
        .and_then(|id| db.properties.iter().find(|p| p.id == id))
        .or_else(|| {
            db.properties
                .iter()
                .find(|p| matches!(p.kind, PropertyKind::Select | PropertyKind::Status))
        });

    let y_prop = view
        .config
        .get("y_property_id")
        .or_else(|| view.config.get("metric_property_id"))
        .and_then(Value::as_str)
        .and_then(|id| db.properties.iter().find(|p| p.id == id))
        .or_else(|| {
            db.properties
                .iter()
                .find(|p| p.kind == PropertyKind::Number)
        });

    let mut buckets: BTreeMap<String, (f64, usize, String)> = BTreeMap::new();
    for row in rows {
        let (label, color) = x_prop
            .and_then(|p| row.cells.get(&p.id))
            .map(|c| {
                let lbl = if c.display.is_empty() {
                    "Other".into()
                } else {
                    c.display.clone()
                };
                (lbl, c.color.clone().unwrap_or_else(|| "blue".into()))
            })
            .unwrap_or_else(|| ("All".into(), "blue".into()));

        let amount = y_prop
            .and_then(|p| row.values.get(&p.id))
            .and_then(Value::as_f64)
            .unwrap_or(1.0);

        let entry = buckets.entry(label).or_insert((0.0, 0, color));
        entry.0 += amount;
        entry.1 += 1;
    }

    let mut points: Vec<ChartPointPayload> = buckets
        .into_iter()
        .map(|(label, (sum, count, color))| {
            let formatted_value = y_prop
                .and_then(|p| format_number_value(p, &json!(sum)))
                .unwrap_or_else(|| format!("{sum:.0}"));
            ChartPointPayload {
                label,
                value: sum,
                formatted_value,
                color,
                count,
            }
        })
        .collect();
    points.sort_by(|a, b| b.value.total_cmp(&a.value));
    (chart_type, points)
}

fn build_map_pins(
    db: &Database,
    view: &DatabaseView,
    rows: &[MobileRecordRow],
) -> Vec<MapPinPayload> {
    let place_prop = view
        .config
        .get("place_property_id")
        .and_then(Value::as_str)
        .and_then(|id| db.properties.iter().find(|p| p.id == id))
        .or_else(|| db.properties.iter().find(|p| p.kind == PropertyKind::Place));

    let subtitle_prop = db.properties.iter().find(|p| {
        matches!(
            p.kind,
            PropertyKind::Number | PropertyKind::Select | PropertyKind::Status
        )
    });

    let Some(pp) = place_prop else {
        return Vec::new();
    };

    let mut pins = Vec::new();
    for row in rows {
        if let Some(obj) = row.values.get(&pp.id).and_then(Value::as_object) {
            if let (Some(lat), Some(lng)) = (
                obj.get("lat").and_then(Value::as_f64),
                obj.get("lng").and_then(Value::as_f64),
            ) {
                let address = obj
                    .get("address")
                    .or_else(|| obj.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let subtitle = subtitle_prop
                    .and_then(|sp| row.cells.get(&sp.id))
                    .map(|c| c.display.clone())
                    .unwrap_or_default();
                pins.push(MapPinPayload {
                    record_id: row.id.clone(),
                    title: row.title.clone(),
                    address,
                    lat,
                    lng,
                    subtitle,
                });
            }
        }
    }
    pins
}

fn build_dashboard_metrics(db: &Database, rows: &[MobileRecordRow]) -> Vec<DashboardMetricPayload> {
    let mut metrics = vec![DashboardMetricPayload {
        label: "Total Items".into(),
        value: rows.len().to_string(),
        subtitle: db.name.clone(),
    }];

    if let Some(num_prop) = db
        .properties
        .iter()
        .find(|p| p.kind == PropertyKind::Number)
    {
        let values: Vec<f64> = rows
            .iter()
            .filter_map(|r| r.values.get(&num_prop.id).and_then(Value::as_f64))
            .collect();
        let sum: f64 = values.iter().sum();
        let avg = if values.is_empty() {
            0.0
        } else {
            sum / values.len() as f64
        };
        let sum_str =
            format_number_value(num_prop, &json!(sum)).unwrap_or_else(|| format!("{sum:.0}"));
        let avg_str =
            format_number_value(num_prop, &json!(avg)).unwrap_or_else(|| format!("{avg:.0}"));
        metrics.push(DashboardMetricPayload {
            label: format!("Total {}", num_prop.name),
            value: sum_str,
            subtitle: format!("Across {} items", values.len()),
        });
        metrics.push(DashboardMetricPayload {
            label: format!("Average {}", num_prop.name),
            value: avg_str,
            subtitle: "Mean value".into(),
        });
    }

    if let Some(status_prop) = db
        .properties
        .iter()
        .find(|p| p.kind == PropertyKind::Status)
    {
        let active_count = rows
            .iter()
            .filter(|r| {
                r.values
                    .get(&status_prop.id)
                    .and_then(Value::as_str)
                    .is_some_and(|s| s != "Archived" && s != "Done" && s != "Purchased")
            })
            .count();
        metrics.push(DashboardMetricPayload {
            label: "Active".into(),
            value: active_count.to_string(),
            subtitle: format!("By {}", status_prop.name),
        });
    }

    metrics
}
