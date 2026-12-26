use crate::{
    Database, DatabaseView, FilterExpr, FilterOp, FilterRule, Property, PropertyKind, Store,
    ViewKind,
    store::{fast_parse_f64, filter_sql, invalid, scan_json_object},
};
use chrono::{Datelike, NaiveDate};
use rusqlite::{Result, params_from_iter, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAX_GROUPS: usize = 128;
const MAX_SAMPLES: usize = 40;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChartType {
    #[default]
    VerticalBar,
    HorizontalBar,
    Line,
    Donut,
    Number,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Aggregate {
    #[default]
    Count,
    Sum,
    Average,
    Min,
    Max,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DateBucket {
    Day,
    Week,
    #[default]
    Month,
    Quarter,
    Year,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ChartConfig {
    pub kind: ChartType,
    pub category_property_id: Option<String>,
    pub value_property_id: Option<String>,
    pub aggregation: Aggregate,
    pub date_bucket: DateBucket,
    pub series_property_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cumulative: bool,
}

impl ChartConfig {
    pub fn supports_cumulative(&self) -> bool {
        matches!(
            self.kind,
            ChartType::Line | ChartType::VerticalBar | ChartType::HorizontalBar
        ) && matches!(self.aggregation, Aggregate::Count | Aggregate::Sum)
    }
}

pub(crate) fn apply_cumulative(points: &mut [ChartPoint], config: &ChartConfig) -> Result<()> {
    if !config.cumulative || !config.supports_cumulative() {
        return Ok(());
    }
    let mut running: BTreeMap<Option<String>, f64> = BTreeMap::new();
    for point in points.iter_mut() {
        if point.category_key.is_none() {
            continue;
        }
        if let Some(value) = point.value {
            let acc = running.entry(point.series_key.clone()).or_insert(0.0);
            *acc += value;
            if !acc.is_finite() {
                return Err(invalid("Chart total is too large."));
            }
            point.value = Some(*acc);
        }
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq)]
pub struct ChartRecord {
    pub id: String,
    pub title: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint {
    pub category: String,
    pub series: Option<String>,
    pub category_key: Option<String>,
    pub series_key: Option<String>,
    pub value: Option<f64>,
    pub count: u64,
    pub records: Vec<ChartRecord>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ChartProjection {
    pub config: ChartConfig,
    pub points: Vec<ChartPoint>,
    pub total: u64,
    pub value_format: Option<crate::NumberFormatSpec>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPage {
    pub records: Vec<ChartRecord>,
    pub next: Option<String>,
}

#[derive(Default)]
struct Group {
    count: u64,
    numeric_count: u64,
    sum: f64,
    min: Option<f64>,
    max: Option<f64>,
    records: Vec<ChartRecord>,
}

#[derive(Default)]
struct InnerGroups {
    none: Option<Group>,
    some: BTreeMap<String, Group>,
}

#[derive(Default)]
struct GroupMap {
    none: InnerGroups,
    some: BTreeMap<String, InnerGroups>,
    len: usize,
}

impl GroupMap {
    #[inline]
    fn update_group(
        group: &mut Group,
        row: &rusqlite::Row<'_>,
        numeric_val: Option<f64>,
    ) -> Result<()> {
        group.count += 1;
        if group.records.len() < MAX_SAMPLES {
            group.records.push(ChartRecord {
                id: row.get(0)?,
                title: row.get(1)?,
            });
        }
        if let Some(n) = numeric_val {
            group.numeric_count += 1;
            group.sum += n;
            if !group.sum.is_finite() {
                return Err(invalid("Chart total is too large."));
            }
            group.min = Some(group.min.map_or(n, |m| m.min(n)));
            group.max = Some(group.max.map_or(n, |m| m.max(n)));
        }
        Ok(())
    }

    #[inline]
    fn add_inner(
        inner: &mut InnerGroups,
        len: &mut usize,
        series: Option<&str>,
        row: &rusqlite::Row<'_>,
        numeric_val: Option<f64>,
    ) -> Result<()> {
        match series {
            None => {
                if let Some(g) = inner.none.as_mut() {
                    return Self::update_group(g, row, numeric_val);
                }
                if *len >= MAX_GROUPS {
                    return Err(invalid(
                        "Too many chart groups. Add a filter or choose another property.",
                    ));
                }
                *len += 1;
                let g = inner.none.insert(Group::default());
                Self::update_group(g, row, numeric_val)
            }
            Some(s) => {
                if let Some(g) = inner.some.get_mut(s) {
                    return Self::update_group(g, row, numeric_val);
                }
                if *len >= MAX_GROUPS {
                    return Err(invalid(
                        "Too many chart groups. Add a filter or choose another property.",
                    ));
                }
                *len += 1;
                let g = inner.some.entry(s.to_owned()).or_default();
                Self::update_group(g, row, numeric_val)
            }
        }
    }

    #[inline]
    fn add(
        &mut self,
        axis: Option<&str>,
        series: Option<&str>,
        row: &rusqlite::Row<'_>,
        numeric_val: Option<f64>,
    ) -> Result<()> {
        match axis {
            None => Self::add_inner(&mut self.none, &mut self.len, series, row, numeric_val),
            Some(a) => {
                if let Some(inner) = self.some.get_mut(a) {
                    return Self::add_inner(inner, &mut self.len, series, row, numeric_val);
                }
                if self.len >= MAX_GROUPS {
                    return Err(invalid(
                        "Too many chart groups. Add a filter or choose another property.",
                    ));
                }
                let inner = self.some.entry(a.to_owned()).or_default();
                Self::add_inner(inner, &mut self.len, series, row, numeric_val)
            }
        }
    }

    fn into_points(self, config: &ChartConfig) -> Vec<ChartPoint> {
        let mut points = Vec::with_capacity(self.len.max(1));
        let mut push_point = |category: Option<String>, series: Option<String>, g: Group| {
            points.push(ChartPoint {
                category_key: category.clone(),
                series_key: series.clone(),
                category: category.unwrap_or_else(|| {
                    if config.kind == ChartType::Number {
                        "Total".into()
                    } else {
                        "(Empty)".into()
                    }
                }),
                series: if config.kind != ChartType::Number && config.series_property_id.is_some() {
                    Some(series.unwrap_or_else(|| "(Empty)".into()))
                } else {
                    series
                },
                value: match config.aggregation {
                    Aggregate::Count => Some(g.count as f64),
                    Aggregate::Sum => (g.numeric_count > 0).then_some(g.sum),
                    Aggregate::Average => {
                        (g.numeric_count > 0).then(|| g.sum / g.numeric_count as f64)
                    }
                    Aggregate::Min => g.min,
                    Aggregate::Max => g.max,
                },
                count: g.count,
                records: g.records,
            });
        };
        if let Some(g) = self.none.none {
            push_point(None, None, g);
        }
        for (s, g) in self.none.some {
            push_point(None, Some(s), g);
        }
        for (a, inner) in self.some {
            if let Some(g) = inner.none {
                push_point(Some(a.clone()), None, g);
            }
            for (s, g) in inner.some {
                push_point(Some(a.clone()), Some(s), g);
            }
        }
        points
    }
}

fn property<'a>(db: &'a crate::Database, id: &Option<String>) -> Result<Option<&'a Property>> {
    id.as_ref()
        .map(|id| {
            db.properties
                .iter()
                .find(|p| p.id == *id)
                .ok_or_else(|| invalid("Chart property is missing. Choose another property."))
        })
        .transpose()
}

#[inline]
fn parse_4digit_date(raw: &str) -> Option<(i32, u32, u32)> {
    let b = raw.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let digit = |i: usize| -> Option<u32> {
        let c = b[i].wrapping_sub(b'0');
        (c < 10).then_some(c as u32)
    };
    let y = (digit(0)? * 1000 + digit(1)? * 100 + digit(2)? * 10 + digit(3)?) as i32;
    let m = digit(5)? * 10 + digit(6)?;
    let d = digit(8)? * 10 + digit(9)?;
    let max_day = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => return None,
    };
    if d == 0 || d > max_day {
        return None;
    }
    Some((y, m, d))
}

#[inline]
fn format_date_bucket_fast(
    raw: &str,
    bucket: DateBucket,
    mut emit: impl FnMut(Option<&str>) -> Result<()>,
) -> Result<()> {
    if let Some((y, m, d)) = parse_4digit_date(raw) {
        return match bucket {
            DateBucket::Day => emit(Some(&raw[..10])),
            DateBucket::Month => emit(Some(&raw[..7])),
            DateBucket::Year => emit(Some(&raw[..4])),
            DateBucket::Quarter => {
                let mut buf = [0u8; 7];
                buf[..4].copy_from_slice(&raw.as_bytes()[..4]);
                buf[4] = b'-';
                buf[5] = b'Q';
                buf[6] = b'1' + ((m - 1) / 3) as u8;
                let s = std::str::from_utf8(&buf).unwrap();
                emit(Some(s))
            }
            DateBucket::Week => {
                let date = NaiveDate::from_ymd_opt(y, m, d)
                    .ok_or_else(|| invalid("Invalid date value."))?;
                let week = date.iso_week();
                let wy = week.year();
                let ww = week.week();
                if (1000..=9999).contains(&wy) {
                    let mut buf = [0u8; 8];
                    let wy = wy as u32;
                    buf[0] = b'0' + (wy / 1000) as u8;
                    buf[1] = b'0' + ((wy / 100) % 10) as u8;
                    buf[2] = b'0' + ((wy / 10) % 10) as u8;
                    buf[3] = b'0' + (wy % 10) as u8;
                    buf[4] = b'-';
                    buf[5] = b'W';
                    buf[6] = b'0' + (ww / 10) as u8;
                    buf[7] = b'0' + (ww % 10) as u8;
                    let s = std::str::from_utf8(&buf).unwrap();
                    emit(Some(s))
                } else {
                    let s = format!("{wy}-W{ww:02}");
                    emit(Some(&s))
                }
            }
        };
    }
    let date = NaiveDate::parse_from_str(raw.get(..10).unwrap_or(raw), "%Y-%m-%d")
        .map_err(|_| invalid("Invalid date value."))?;
    let s = match bucket {
        DateBucket::Day => date.to_string(),
        DateBucket::Week => {
            let week = date.iso_week();
            format!("{}-W{:02}", week.year(), week.week())
        }
        DateBucket::Month => format!("{}-{:02}", date.year(), date.month()),
        DateBucket::Quarter => format!("{}-Q{}", date.year(), (date.month0() / 3) + 1),
        DateBucket::Year => date.year().to_string(),
    };
    emit(Some(&s))
}

#[inline]
fn try_scan_simple_json_string_array<'a>(
    bytes: &'a [u8],
    mut emit: impl FnMut(&'a str) -> Result<()>,
) -> Result<Option<bool>> {
    if bytes.len() < 2 || bytes[0] != b'[' || bytes[bytes.len() - 1] != b']' {
        return Ok(None);
    }
    let end = bytes.len() - 1;
    if end == 1 {
        return Ok(Some(false));
    }
    let mut check = 1;
    let mut count = 0usize;
    loop {
        if check >= end || bytes[check] != b'"' {
            return Ok(None);
        }
        check += 1;
        let start = check;
        while check < end && bytes[check] != b'"' {
            if bytes[check] == b'\\' || bytes[check] < 0x20 {
                return Ok(None);
            }
            check += 1;
        }
        if check >= end {
            return Ok(None);
        }
        if check > start {
            count += 1;
        }
        check += 1;
        if check == end {
            break;
        }
        if bytes[check] != b',' {
            return Ok(None);
        }
        check += 1;
    }
    let s = std::str::from_utf8(bytes).map_err(|_| invalid("Invalid multi-select value."))?;
    let mut had_any = false;
    if count > 0 {
        let mut i = 1;
        loop {
            i += 1;
            let start = i;
            while bytes[i] != b'"' {
                i += 1;
            }
            if i > start {
                had_any = true;
                emit(&s[start..i])?;
            }
            i += 1;
            if i == end {
                break;
            }
            i += 1;
        }
    }
    Ok(Some(had_any))
}

#[inline]
fn visit_json_categories(
    row: &rusqlite::Row<'_>,
    raw_val: Option<&[u8]>,
    prop: &Property,
    bucket: DateBucket,
    mut emit: impl FnMut(Option<&str>) -> Result<()>,
) -> Result<()> {
    if prop.kind == PropertyKind::Title {
        let s = row.get_ref(1)?.as_str()?;
        return if s.is_empty() {
            emit(None)
        } else {
            emit(Some(s))
        };
    }
    let Some(bytes) = raw_val else {
        return emit(None);
    };
    if bytes == b"null" {
        return emit(None);
    }
    if prop.kind == PropertyKind::MultiSelect {
        if let Some(had_any) = try_scan_simple_json_string_array(bytes, |item| emit(Some(item)))? {
            if !had_any {
                emit(None)?;
            }
            return Ok(());
        }
        let parsed: Value =
            serde_json::from_slice(bytes).map_err(|_| invalid("Invalid multi-select value."))?;
        let items = parsed
            .as_array()
            .ok_or_else(|| invalid("Invalid multi-select value."))?;
        let mut had_any = false;
        for item in items {
            if let Some(s) = item.as_str().filter(|s| !s.is_empty()) {
                had_any = true;
                emit(Some(s))?;
            }
        }
        if !had_any {
            emit(None)?;
        }
        return Ok(());
    }
    if prop.kind == PropertyKind::Date {
        if bytes == b"\"\"" {
            return emit(None);
        }
        if bytes.len() >= 2 && bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"' {
            let inner = &bytes[1..bytes.len() - 1];
            if !inner.contains(&b'\\') {
                let s = std::str::from_utf8(inner).map_err(|_| invalid("Invalid date value."))?;
                return format_date_bucket_fast(s, bucket, emit);
            }
            let s: String =
                serde_json::from_slice(bytes).map_err(|_| invalid("Invalid date value."))?;
            return if s.is_empty() {
                emit(None)
            } else {
                format_date_bucket_fast(&s, bucket, emit)
            };
        }
        if bytes[0] == b'{' {
            let parsed: Value =
                serde_json::from_slice(bytes).map_err(|_| invalid("Invalid date value."))?;
            if crate::calculation_error(&parsed).is_some() {
                return Err(invalid("A calculated value has an error."));
            }
            let raw = parsed
                .get("start")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("Invalid date value."))?;
            return format_date_bucket_fast(raw, bucket, emit);
        }
        return Err(invalid("Invalid date value."));
    }
    match bytes[0] {
        b'"' => {
            if bytes.len() == 2 {
                return emit(None);
            }
            let inner = &bytes[1..bytes.len() - 1];
            if !inner.contains(&b'\\') {
                let s = std::str::from_utf8(inner)
                    .map_err(|_| invalid("This property cannot be used as a chart category."))?;
                return emit(Some(s));
            }
            let s: String = serde_json::from_slice(bytes)
                .map_err(|_| invalid("This property cannot be used as a chart category."))?;
            if s.is_empty() {
                emit(None)
            } else {
                emit(Some(&s))
            }
        }
        b't' if bytes == b"true" => emit(Some("true")),
        b'f' if bytes == b"false" => emit(Some("false")),
        b'-' | b'0'..=b'9' => {
            let s = std::str::from_utf8(bytes)
                .map_err(|_| invalid("This property cannot be used as a chart category."))?;
            emit(Some(s))
        }
        b'{' => {
            let parsed: Value = serde_json::from_slice(bytes)
                .map_err(|_| invalid("This property cannot be used as a chart category."))?;
            if crate::calculation_error(&parsed).is_some() {
                return Err(invalid("A calculated value has an error."));
            }
            Err(invalid("This property cannot be used as a chart category."))
        }
        _ => Err(invalid("This property cannot be used as a chart category.")),
    }
}

#[inline]
fn parse_numeric_json(raw_val: Option<&[u8]>) -> Result<Option<f64>> {
    let Some(bytes) = raw_val else {
        return Ok(None);
    };
    if bytes == b"null" {
        return Ok(None);
    }
    if bytes[0] == b'-' || bytes[0].is_ascii_digit() {
        if let Some(n) = fast_parse_f64(bytes) {
            if n.is_finite() {
                return Ok(Some(n));
            }
        }
    }
    Err(invalid("A chart value is not numeric."))
}

fn supported_category(p: &Property) -> bool {
    matches!(
        p.kind,
        PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Select
            | PropertyKind::MultiSelect
            | PropertyKind::Status
            | PropertyKind::Date
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
    )
}

impl Store {
    /// Fetch one bounded page of a category, in stable record-ID order.
    pub fn chart_records(
        &self,
        database_id: &str,
        view_id: &str,
        config: &ChartConfig,
        extra_filter: Option<&FilterExpr>,
        title_search: &str,
        category_key: Option<&str>,
        series_key: Option<&str>,
        after: Option<&str>,
    ) -> Result<ChartPage> {
        self.with_cached_db(database_id, |db, page_exists, page_deleted, page_is_db| {
            if !page_exists {
                return Err(invalid("Database page missing."));
            }
            if page_deleted || !page_is_db {
                return Err(invalid("Database is unavailable."));
            }
            let view = db
                .views
                .iter()
                .find(|v| v.id == view_id)
                .ok_or_else(|| invalid("View missing."))?;
            if view.kind != ViewKind::Chart {
                return Err(invalid("View is not a chart."));
            }
            let axis = if config.kind == ChartType::Number {
                None
            } else {
                property(db, &config.category_property_id)?
            };
            let series = if config.kind == ChartType::Number {
                None
            } else {
                property(db, &config.series_property_id)?
            };
            if config.kind != ChartType::Number && axis.is_none() {
                return Err(invalid("Choose a category property."));
            }
            if axis.is_some_and(|p| !supported_category(p))
                || series.is_some_and(|p| !supported_category(p))
            {
                return Err(invalid("Choose a supported category or series property."));
            }
            let axis_key = axis
                .filter(|p| p.kind != PropertyKind::Title)
                .map(|p| p.id.as_bytes());
            let series_key_bytes = series
                .filter(|p| p.kind != PropertyKind::Title)
                .map(|p| p.id.as_bytes());
            let needed = usize::from(axis_key.is_some()) + usize::from(series_key_bytes.is_some());
            let mut args = vec![SqlValue::Text(database_id.into())];
            let mut sql = String::from(if needed > 0 {
                "SELECT id, title, values_json FROM records WHERE database_id=? AND deleted_at IS NULL"
            } else {
                "SELECT id, title FROM records WHERE database_id=? AND deleted_at IS NULL"
            });
            for filter in [view.query.filter.as_ref(), extra_filter]
                .into_iter()
                .flatten()
            {
                sql.push_str(" AND ");
                sql.push_str(&filter_sql(filter, db, &mut args, 0)?);
            }
            if !title_search.is_empty() {
                let title = db
                    .properties
                    .iter()
                    .find(|p| p.kind == PropertyKind::Title)
                    .ok_or_else(|| invalid("Title property missing."))?;
                let search = FilterExpr::Rule(FilterRule {
                    property_id: title.id.clone(),
                    op: FilterOp::Contains,
                    value: json!(title_search),
                });
                sql.push_str(" AND ");
                sql.push_str(&filter_sql(&search, db, &mut args, 0)?);
            }
            if let Some(after) = after {
                sql.push_str(" AND id > ?");
                args.push(SqlValue::Text(after.into()));
            }
            sql.push_str(" ORDER BY id ASC");
            let mut stmt = self.conn.prepare_cached(&sql)?;
            let mut rows = stmt.query(params_from_iter(args))?;
            let mut records = Vec::with_capacity(MAX_SAMPLES);
            let mut has_more = false;
            while let Some(row) = rows.next()? {
                let mut axis_raw: Option<&[u8]> = None;
                let mut series_raw: Option<&[u8]> = None;
                let mut fallback_axis: Option<Vec<u8>> = None;
                let mut fallback_series: Option<Vec<u8>> = None;
                if needed > 0 {
                    let vbytes = row.get_ref(2)?.as_bytes()?;
                    let mut found = 0usize;
                    let scanned = scan_json_object(vbytes, |k, v| {
                        if let Some(ak) = axis_key {
                            if axis_raw.is_none() && k == ak {
                                axis_raw = Some(v);
                                found += 1;
                            }
                        }
                        if let Some(sk) = series_key_bytes {
                            if series_raw.is_none() && k == sk {
                                series_raw = Some(v);
                                found += 1;
                            }
                        }
                        found < needed
                    });
                    if !scanned {
                        let map: BTreeMap<String, Value> = serde_json::from_slice(vbytes)
                            .map_err(|_| invalid("Invalid record values."))?;
                        if let Some(p) = axis.filter(|p| p.kind != PropertyKind::Title) {
                            if let Some(v) = map.get(&p.id) {
                                fallback_axis = serde_json::to_vec(v).ok();
                            }
                        }
                        if let Some(p) = series.filter(|p| p.kind != PropertyKind::Title) {
                            if let Some(v) = map.get(&p.id) {
                                fallback_series = serde_json::to_vec(v).ok();
                            }
                        }
                        axis_raw = fallback_axis.as_deref();
                        series_raw = fallback_series.as_deref();
                    }
                }
                let axis_match = if let Some(p) = axis {
                    let mut matched = false;
                    visit_json_categories(row, axis_raw, p, config.date_bucket, |k| {
                        if k == category_key {
                            matched = true;
                        }
                        Ok(())
                    })?;
                    matched
                } else {
                    category_key.is_none()
                };
                if !axis_match {
                    continue;
                }
                let series_match = if let Some(p) = series {
                    let mut matched = false;
                    visit_json_categories(row, series_raw, p, config.date_bucket, |k| {
                        if k == series_key {
                            matched = true;
                        }
                        Ok(())
                    })?;
                    matched
                } else {
                    series_key.is_none()
                };
                if !series_match {
                    continue;
                }
                if records.len() == MAX_SAMPLES {
                    has_more = true;
                    break;
                }
                records.push(ChartRecord {
                    id: row.get(0)?,
                    title: row.get(1)?,
                });
            }
            let next = if has_more {
                records.last().map(|r| r.id.clone())
            } else {
                None
            };
            Ok(ChartPage { records, next })
        })?
        .ok_or_else(|| invalid("Database missing."))
    }

    /// Stream the full matching query into a bounded projection using a pre-loaded database and view.
    pub fn chart_projection_with_db(
        &self,
        db: &Database,
        view: &DatabaseView,
        config: &ChartConfig,
        extra_filter: Option<&FilterExpr>,
        title_search: &str,
    ) -> Result<ChartProjection> {
        if view.kind == ViewKind::Dashboard {
            return Err(invalid("A dashboard cannot be a chart source."));
        }
        let axis = if config.kind == ChartType::Number {
            None
        } else {
            property(db, &config.category_property_id)?
        };
        let series = if config.kind == ChartType::Number {
            None
        } else {
            property(db, &config.series_property_id)?
        };
        let value = if config.aggregation == Aggregate::Count {
            None
        } else {
            property(db, &config.value_property_id)?
        };
        if config.kind != ChartType::Number && axis.is_none() {
            return Err(invalid("Choose a category property."));
        }
        if axis.is_some_and(|p| !supported_category(p))
            || series.is_some_and(|p| !supported_category(p))
        {
            return Err(invalid("Choose a supported category or series property."));
        }
        if config.aggregation != Aggregate::Count
            && !value.is_some_and(|p| {
                matches!(
                    p.kind,
                    PropertyKind::Number | PropertyKind::Formula | PropertyKind::Rollup
                )
            })
        {
            return Err(invalid("Choose a numeric value property."));
        }
        let axis_key = axis
            .filter(|p| p.kind != PropertyKind::Title)
            .map(|p| p.id.as_bytes());
        let series_key = series
            .filter(|p| p.kind != PropertyKind::Title)
            .map(|p| p.id.as_bytes());
        let value_key = value.map(|p| p.id.as_bytes());
        let needed = usize::from(axis_key.is_some())
            + usize::from(series_key.is_some())
            + usize::from(value_key.is_some());

        let mut args = vec![SqlValue::Text(db.id.clone())];
        let mut sql = String::from(if needed > 0 {
            "SELECT id, title, values_json FROM records WHERE database_id=? AND deleted_at IS NULL"
        } else {
            "SELECT id, title FROM records WHERE database_id=? AND deleted_at IS NULL"
        });
        for filter in [view.query.filter.as_ref(), extra_filter]
            .into_iter()
            .flatten()
        {
            sql.push_str(" AND ");
            sql.push_str(&filter_sql(filter, db, &mut args, 0)?);
        }
        if !title_search.is_empty() {
            let title = db
                .properties
                .iter()
                .find(|p| p.kind == PropertyKind::Title)
                .ok_or_else(|| invalid("Title property missing."))?;
            let search = FilterExpr::Rule(FilterRule {
                property_id: title.id.clone(),
                op: FilterOp::Contains,
                value: json!(title_search),
            });
            sql.push_str(" AND ");
            sql.push_str(&filter_sql(&search, db, &mut args, 0)?);
        }
        sql.push_str(" ORDER BY id ASC");
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let mut rows = stmt.query(params_from_iter(args))?;
        let mut groups = GroupMap::default();
        let mut total = 0u64;
        let mut series_buf: Vec<Option<String>> = Vec::new();
        while let Some(row) = rows.next()? {
            let mut axis_raw: Option<&[u8]> = None;
            let mut series_raw: Option<&[u8]> = None;
            let mut value_raw: Option<&[u8]> = None;
            let mut fb_axis: Option<Vec<u8>> = None;
            let mut fb_series: Option<Vec<u8>> = None;
            let mut fb_value: Option<Vec<u8>> = None;
            if needed > 0 {
                let vbytes = row.get_ref(2)?.as_bytes()?;
                let mut found = 0usize;
                let scanned = scan_json_object(vbytes, |k, v| {
                    if let Some(ak) = axis_key {
                        if axis_raw.is_none() && k == ak {
                            axis_raw = Some(v);
                            found += 1;
                        }
                    }
                    if let Some(sk) = series_key {
                        if series_raw.is_none() && k == sk {
                            series_raw = Some(v);
                            found += 1;
                        }
                    }
                    if let Some(vk) = value_key {
                        if value_raw.is_none() && k == vk {
                            value_raw = Some(v);
                            found += 1;
                        }
                    }
                    found < needed
                });
                if !scanned {
                    let map: BTreeMap<String, Value> = serde_json::from_slice(vbytes)
                        .map_err(|_| invalid("Invalid record values."))?;
                    if let Some(p) = axis.filter(|p| p.kind != PropertyKind::Title) {
                        if let Some(v) = map.get(&p.id) {
                            fb_axis = serde_json::to_vec(v).ok();
                        }
                    }
                    if let Some(p) = series.filter(|p| p.kind != PropertyKind::Title) {
                        if let Some(v) = map.get(&p.id) {
                            fb_series = serde_json::to_vec(v).ok();
                        }
                    }
                    if let Some(p) = value {
                        if let Some(v) = map.get(&p.id) {
                            fb_value = serde_json::to_vec(v).ok();
                        }
                    }
                    axis_raw = fb_axis.as_deref();
                    series_raw = fb_series.as_deref();
                    value_raw = fb_value.as_deref();
                }
            }
            let numeric_val = if value.is_some() {
                parse_numeric_json(value_raw)?
            } else {
                None
            };
            total += 1;
            match (axis, series) {
                (None, None) => {
                    groups.add(None, None, row, numeric_val)?;
                }
                (Some(axis_prop), None) => {
                    visit_json_categories(row, axis_raw, axis_prop, config.date_bucket, |ak| {
                        groups.add(ak, None, row, numeric_val)
                    })?;
                }
                (None, Some(series_prop)) => {
                    visit_json_categories(
                        row,
                        series_raw,
                        series_prop,
                        config.date_bucket,
                        |sk| groups.add(None, sk, row, numeric_val),
                    )?;
                }
                (Some(axis_prop), Some(series_prop)) => {
                    series_buf.clear();
                    visit_json_categories(
                        row,
                        series_raw,
                        series_prop,
                        config.date_bucket,
                        |sk| {
                            series_buf.push(sk.map(str::to_owned));
                            Ok(())
                        },
                    )?;
                    visit_json_categories(row, axis_raw, axis_prop, config.date_bucket, |ak| {
                        for sk in &series_buf {
                            groups.add(ak, sk.as_deref(), row, numeric_val)?;
                        }
                        Ok(())
                    })?;
                }
            }
        }
        if groups.len == 0 && config.kind == ChartType::Number {
            groups.none.none = Some(Group::default());
            groups.len = 1;
        }
        let mut points = groups.into_points(config);
        apply_cumulative(&mut points, config)?;
        let value_format = value.and_then(|p| crate::NumberFormatSpec::from_config(&p.config));
        Ok(ChartProjection {
            config: config.clone(),
            points,
            total,
            value_format,
        })
    }

    /// Stream the full matching query into a bounded projection; paging does not affect it.
    pub fn chart_projection(
        &self,
        database_id: &str,
        view_id: &str,
        config: &ChartConfig,
        extra_filter: Option<&FilterExpr>,
        title_search: &str,
    ) -> Result<ChartProjection> {
        self.with_cached_db(database_id, |db, page_exists, page_deleted, page_is_db| {
            if !page_exists {
                return Err(invalid("Database page missing."));
            }
            if page_deleted || !page_is_db {
                return Err(invalid("Database is unavailable."));
            }
            let view = db
                .views
                .iter()
                .find(|v| v.id == view_id)
                .ok_or_else(|| invalid("View missing."))?;
            self.chart_projection_with_db(db, view, config, extra_filter, title_search)
        })?
        .ok_or_else(|| invalid("Database missing."))
    }
}
#[cfg(test)]
#[path = "chart_tests.rs"]
mod tests;
