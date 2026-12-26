use crate::{
    Block, BlockKind, Database, DatabaseView, NumberFormat, NumberFormatSpec, PageKind,
    PropertyKind, RecordQuery, Store, ViewKind,
    chart::{Aggregate, ChartConfig, ChartPoint, ChartProjection, ChartType},
    simple_table::SimpleTable,
    store::invalid,
};
use rusqlite::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const DEFAULT_HEIGHT: u16 = 300;
pub const MIN_HEIGHT: u16 = 140;
pub const MAX_HEIGHT: u16 = 720;
pub const MAX_TITLE_BYTES: usize = 256;
const MAX_GROUPS: usize = 128;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GraphSource {
    Database {
        database_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view_id: Option<String>,
    },
    SimpleTable {
        block_id: String,
    },
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum GraphCardStyle {
    #[default]
    Card,
    Outline,
    Minimal,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum GraphPalette {
    #[default]
    Default,
    Blue,
    Emerald,
    Amber,
    Violet,
    Coral,
    Monochrome,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub struct GraphStyle {
    pub card: GraphCardStyle,
    pub palette: GraphPalette,
    pub show_title: bool,
    pub show_legend: bool,
    pub show_values: bool,
}

impl Default for GraphStyle {
    fn default() -> Self {
        Self {
            card: GraphCardStyle::Card,
            palette: GraphPalette::Default,
            show_title: true,
            show_legend: true,
            show_values: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GraphBlock {
    pub version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<GraphSource>,
    pub chart: ChartConfig,
    pub style: GraphStyle,
    pub height: u16,
}

impl Default for GraphBlock {
    fn default() -> Self {
        Self {
            version: 1,
            title: None,
            source: None,
            chart: ChartConfig::default(),
            style: GraphStyle::default(),
            height: DEFAULT_HEIGHT,
        }
    }
}

impl GraphBlock {
    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.version != 1 {
            return Err("Unsupported graph version.".into());
        }
        if !(MIN_HEIGHT..=MAX_HEIGHT).contains(&self.height) {
            return Err(format!(
                "Graph height must be between {MIN_HEIGHT} and {MAX_HEIGHT} pixels."
            ));
        }
        if self
            .title
            .as_ref()
            .is_some_and(|title| title.len() > MAX_TITLE_BYTES)
        {
            return Err("Graph title is too long.".into());
        }
        if let Some(source) = &self.source {
            match source {
                GraphSource::Database {
                    database_id,
                    view_id,
                } => {
                    if database_id.is_empty() {
                        return Err("Choose a database source.".into());
                    }
                    if view_id.as_deref().is_some_and(str::is_empty) {
                        return Err("Invalid database view.".into());
                    }
                }
                GraphSource::SimpleTable { block_id } => {
                    if block_id.is_empty() {
                        return Err("Choose a table source.".into());
                    }
                }
            }
        }
        Ok(())
    }

    pub fn read(block: &Block) -> std::result::Result<Self, String> {
        if block.kind != BlockKind::Graph {
            return Err("Block is not a graph.".into());
        }
        let graph = match block.config.get("graph") {
            None | Some(Value::Null) => Self::default(),
            Some(value) => serde_json::from_value(value.clone())
                .map_err(|_| "Graph settings are invalid.".to_owned())?,
        };
        graph.validate()?;
        Ok(graph)
    }

    pub fn write(&self, block: &mut Block) -> std::result::Result<(), String> {
        self.validate()?;
        if block.kind != BlockKind::Graph {
            return Err("Block is not a graph.".into());
        }
        if block.config.is_null() {
            block.config = json!({});
        }
        block
            .config
            .as_object_mut()
            .ok_or("Block settings are invalid.")?
            .insert(
                "graph".into(),
                serde_json::to_value(self).map_err(|_| "Graph settings are invalid.")?,
            );
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimpleTableColumn {
    pub id: String,
    pub index: usize,
    pub name: String,
    pub numeric: bool,
}

pub fn simple_table_column_id(index: usize) -> String {
    format!("col:{index}")
}

pub fn parse_simple_table_column_id(id: &str) -> Option<usize> {
    id.strip_prefix("col:")?.parse::<usize>().ok()
}

fn parse_cell_number(raw: &str) -> Option<(f64, Option<NumberFormatSpec>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut s = trimmed;
    let mut negative = false;
    if let Some(rest) = s.strip_prefix('-') {
        negative = true;
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix('+') {
        s = rest.trim_start();
    }
    let mut format: Option<NumberFormatSpec> = None;
    for sym in ["$", "€", "£", "¥"] {
        if let Some(rest) = s.strip_prefix(sym) {
            format = Some(NumberFormatSpec {
                format: NumberFormat::Currency,
                currency_symbol: sym.into(),
                decimals: None,
            });
            s = rest.trim_start();
            break;
        }
    }
    let is_percent = if format.is_none() {
        if let Some(rest) = s.strip_suffix('%') {
            s = rest.trim_end();
            true
        } else {
            false
        }
    } else {
        false
    };
    if s.is_empty() {
        return None;
    }
    let cleaned: String = s.chars().filter(|&c| c != ',' && c != '_').collect();
    let value = cleaned.parse::<f64>().ok()?;
    if !value.is_finite() {
        return None;
    }
    let signed = if negative { -value } else { value };
    if is_percent {
        Some((
            signed / 100.0,
            Some(NumberFormatSpec {
                format: NumberFormat::Percent,
                currency_symbol: "$".into(),
                decimals: None,
            }),
        ))
    } else {
        Some((signed, format))
    }
}

pub fn simple_table_columns(table: &SimpleTable) -> Vec<SimpleTableColumn> {
    let Some(first) = table.rows.first() else {
        return Vec::new();
    };
    let data_rows = if table.header_row && table.rows.len() > 1 {
        &table.rows[1..]
    } else {
        &table.rows[..]
    };
    (0..first.len())
        .map(|index| {
            let name = if table.header_row {
                let raw = first[index].trim();
                if raw.is_empty() {
                    format!("Column {}", index + 1)
                } else {
                    raw.to_owned()
                }
            } else {
                format!("Column {}", index + 1)
            };
            let numeric = data_rows
                .iter()
                .filter_map(|row| row.get(index))
                .any(|cell| parse_cell_number(cell).is_some());
            SimpleTableColumn {
                id: simple_table_column_id(index),
                index,
                name,
                numeric,
            }
        })
        .collect()
}

pub fn default_chart_for_simple_table(table: &SimpleTable) -> ChartConfig {
    let columns = simple_table_columns(table);
    let category_property_id = columns.first().map(|c| c.id.clone());
    let numeric_col = columns
        .iter()
        .skip(1)
        .find(|c| c.numeric)
        .or_else(|| columns.iter().find(|c| c.numeric));
    if let Some(val_col) = numeric_col {
        ChartConfig {
            kind: ChartType::VerticalBar,
            category_property_id,
            value_property_id: Some(val_col.id.clone()),
            aggregation: Aggregate::Sum,
            ..Default::default()
        }
    } else {
        ChartConfig {
            kind: ChartType::VerticalBar,
            category_property_id,
            aggregation: Aggregate::Count,
            ..Default::default()
        }
    }
}

pub fn default_chart_for_database(db: &Database, view: Option<&DatabaseView>) -> ChartConfig {
    if let Some(view) = view
        && view.kind == ViewKind::Chart
        && let Some(raw) = view.config.get("chart")
        && let Ok(parsed) = serde_json::from_value::<ChartConfig>(raw.clone())
    {
        return parsed;
    }
    let category = db
        .properties
        .iter()
        .find(|p| {
            matches!(
                p.kind,
                PropertyKind::Status | PropertyKind::Select | PropertyKind::Date
            )
        })
        .or_else(|| db.properties.iter().find(|p| p.kind == PropertyKind::Title))
        .map(|p| p.id.clone());
    ChartConfig {
        kind: ChartType::VerticalBar,
        category_property_id: category,
        aggregation: Aggregate::Count,
        ..Default::default()
    }
}

#[derive(Default)]
struct TableGroup {
    count: u64,
    numeric_count: u64,
    sum: f64,
    min: Option<f64>,
    max: Option<f64>,
}

pub fn simple_table_projection(
    table: &SimpleTable,
    config: &ChartConfig,
) -> std::result::Result<ChartProjection, String> {
    table.validate()?;
    let cols = table.rows.first().map_or(0, Vec::len);
    let cat_col = if config.kind == ChartType::Number {
        None
    } else {
        let id = config
            .category_property_id
            .as_deref()
            .ok_or("Choose a category column.")?;
        let idx = parse_simple_table_column_id(id)
            .filter(|&i| i < cols)
            .ok_or("Category column is missing. Choose another column.")?;
        Some(idx)
    };
    let series_col = if config.kind == ChartType::Number {
        None
    } else if let Some(id) = config.series_property_id.as_deref() {
        let idx = parse_simple_table_column_id(id)
            .filter(|&i| i < cols)
            .ok_or("Series column is missing. Choose another column.")?;
        Some(idx)
    } else {
        None
    };
    let val_col = if config.aggregation == Aggregate::Count {
        None
    } else {
        let id = config
            .value_property_id
            .as_deref()
            .ok_or("Choose a numeric value column.")?;
        let idx = parse_simple_table_column_id(id)
            .filter(|&i| i < cols)
            .ok_or("Value column is missing. Choose another column.")?;
        Some(idx)
    };

    let data_rows = if table.header_row && table.rows.len() > 1 {
        &table.rows[1..]
    } else if table.header_row {
        &[][..]
    } else {
        &table.rows[..]
    };

    let mut order: Vec<(Option<String>, Option<String>)> = Vec::new();
    let mut groups: BTreeMap<(Option<String>, Option<String>), TableGroup> = BTreeMap::new();
    let mut total = 0u64;
    let mut detected_format: Option<NumberFormatSpec> = None;

    for row in data_rows {
        let all_empty = row.iter().all(|cell| cell.trim().is_empty());
        if all_empty {
            continue;
        }
        let cat_key = cat_col.map(|i| row[i].trim()).filter(|s| !s.is_empty());
        let ser_key = series_col.map(|i| row[i].trim()).filter(|s| !s.is_empty());
        let numeric_val = if let Some(i) = val_col {
            let cell = row[i].trim();
            if cell.is_empty() {
                None
            } else {
                let (num, fmt) = parse_cell_number(cell)
                    .ok_or_else(|| format!("Table value \"{cell}\" is not numeric."))?;
                if detected_format.is_none() {
                    detected_format = fmt;
                }
                Some(num)
            }
        } else {
            None
        };
        let key = (cat_key.map(str::to_owned), ser_key.map(str::to_owned));
        if !groups.contains_key(&key) {
            if groups.len() >= MAX_GROUPS {
                return Err("Too many graph groups. Choose another column.".into());
            }
            order.push(key.clone());
        }
        let group = groups.entry(key).or_default();
        group.count += 1;
        if let Some(n) = numeric_val {
            group.numeric_count += 1;
            group.sum += n;
            if !group.sum.is_finite() {
                return Err("Graph total is too large.".into());
            }
            group.min = Some(group.min.map_or(n, |m| m.min(n)));
            group.max = Some(group.max.map_or(n, |m| m.max(n)));
        }
        total += 1;
    }

    if groups.is_empty() && config.kind == ChartType::Number {
        order.push((None, None));
        groups.insert((None, None), TableGroup::default());
    }

    let mut points: Vec<ChartPoint> = order
        .into_iter()
        .filter_map(|key| {
            let g = groups.remove(&key)?;
            let (cat, ser) = key;
            let value = match config.aggregation {
                Aggregate::Count => Some(g.count as f64),
                Aggregate::Sum => (g.numeric_count > 0).then_some(g.sum),
                Aggregate::Average => (g.numeric_count > 0).then(|| g.sum / g.numeric_count as f64),
                Aggregate::Min => g.min,
                Aggregate::Max => g.max,
            };
            Some(ChartPoint {
                category_key: cat.clone(),
                series_key: ser.clone(),
                category: cat.unwrap_or_else(|| {
                    if config.kind == ChartType::Number {
                        "Total".into()
                    } else {
                        "(Empty)".into()
                    }
                }),
                series: if config.kind != ChartType::Number && config.series_property_id.is_some() {
                    Some(ser.unwrap_or_else(|| "(Empty)".into()))
                } else {
                    ser
                },
                value,
                count: g.count,
                records: Vec::new(),
            })
        })
        .collect();
    crate::chart::apply_cumulative(&mut points, config).map_err(|e| e.to_string())?;

    Ok(ChartProjection {
        config: config.clone(),
        points,
        total,
        value_format: detected_format,
    })
}

pub struct GraphDatabaseProjection {
    pub database: Database,
    pub view_name: Option<String>,
    pub projection: ChartProjection,
}

impl Store {
    /// Compute a Graph block projection for a workspace database and optional saved view.
    pub fn graph_database_projection(
        &self,
        workspace_id: &str,
        database_id: &str,
        view_id: Option<&str>,
        config: &ChartConfig,
    ) -> Result<GraphDatabaseProjection> {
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
                    kind: ViewKind::Table,
                    query: RecordQuery::default(),
                    config: Value::Null,
                },
                None,
            )
        };
        let projection = self.chart_projection_with_db(&db, &view, config, None, "")?;
        Ok(GraphDatabaseProjection {
            database: db,
            view_name,
            projection,
        })
    }
}

#[cfg(test)]
#[path = "graph_tests.rs"]
mod tests;
