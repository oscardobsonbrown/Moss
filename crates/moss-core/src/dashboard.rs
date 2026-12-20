use crate::{
    Database, FilterExpr, PageKind, RecordQuery, Store, ViewKind,
    properties::with_database,
    search,
    store::{decode, invalid},
};
use rusqlite::{OptionalExtension, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DashboardConfig {
    pub widgets: Vec<DashboardWidget>,
    pub global_filters: Vec<DashboardFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_filter_expr: Option<DashboardFilterExpr>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DashboardWidget {
    pub id: String,
    pub database_id: String,
    pub view_id: String,
    pub width: u8,
    pub height: u16,
    #[serde(default)]
    pub query: Option<RecordQuery>,
    #[serde(default)]
    pub layout: Value,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DashboardFilter {
    pub property_name: String,
    pub property_kind: crate::PropertyKind,
    pub op: crate::FilterOp,
    pub value: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum DashboardFilterExpr {
    Rule(DashboardFilter),
    All(Vec<DashboardFilterExpr>),
    Any(Vec<DashboardFilterExpr>),
}
#[inline]
fn resolve_rule(filter: &DashboardFilter, props: &[crate::Property]) -> Option<FilterExpr> {
    let kind = filter.property_kind;
    let name = filter.property_name.as_str();
    let mut iter = props.iter();
    while let Some(p) = iter.next() {
        if p.kind == kind && p.name == name {
            for other in iter {
                if other.kind == kind && other.name == name {
                    return None;
                }
            }
            return Some(FilterExpr::Rule(crate::FilterRule {
                property_id: p.id.clone(),
                op: filter.op,
                value: filter.value.clone(),
            }));
        }
    }
    None
}

fn resolve_expr_slice(
    items: &[DashboardFilterExpr],
    props: &[crate::Property],
    is_all: bool,
) -> Option<FilterExpr> {
    match items {
        [] => None,
        [only] => resolve_expr(only, props),
        [a, b] => match (resolve_expr(a, props), resolve_expr(b, props)) {
            (Some(x), Some(y)) => {
                let v = vec![x, y];
                Some(if is_all {
                    FilterExpr::All(v)
                } else {
                    FilterExpr::Any(v)
                })
            }
            (Some(x), None) | (None, Some(x)) => Some(x),
            (None, None) => None,
        },
        _ => {
            let mut first: Option<FilterExpr> = None;
            let mut parts: Option<Vec<FilterExpr>> = None;
            for item in items {
                let Some(resolved) = resolve_expr(item, props) else {
                    continue;
                };
                if let Some(vec) = &mut parts {
                    vec.push(resolved);
                } else if let Some(prev) = first.take() {
                    let mut vec = Vec::with_capacity(items.len());
                    vec.push(prev);
                    vec.push(resolved);
                    parts = Some(vec);
                } else {
                    first = Some(resolved);
                }
            }
            if let Some(vec) = parts {
                Some(if is_all {
                    FilterExpr::All(vec)
                } else {
                    FilterExpr::Any(vec)
                })
            } else {
                first
            }
        }
    }
}

#[inline]
fn resolve_expr(expr: &DashboardFilterExpr, props: &[crate::Property]) -> Option<FilterExpr> {
    match expr {
        DashboardFilterExpr::Rule(filter) => resolve_rule(filter, props),
        DashboardFilterExpr::All(items) => resolve_expr_slice(items, props, true),
        DashboardFilterExpr::Any(items) => resolve_expr_slice(items, props, false),
    }
}

impl DashboardFilterExpr {
    pub fn rule_count(&self) -> usize {
        match self {
            Self::Rule(_) => 1,
            Self::All(items) | Self::Any(items) => items.iter().map(Self::rule_count).sum(),
        }
    }
    #[inline]
    fn resolve_for(&self, db: &Database) -> Option<FilterExpr> {
        resolve_expr(self, &db.properties)
    }
}
impl DashboardConfig {
    pub fn read(config: &Value) -> std::result::Result<Self, String> {
        match config.get("dashboard") {
            None | Some(Value::Null) => Ok(Self::default()),
            Some(value) => serde_json::from_value(value.clone()).map_err(|e| e.to_string()),
        }
    }
    pub fn effective_global_filter(&self) -> Option<DashboardFilterExpr> {
        if let Some(expr) = &self.global_filter_expr {
            return Some(expr.clone());
        }
        if self.global_filters.is_empty() {
            return None;
        }
        if self.global_filters.len() == 1 {
            return Some(DashboardFilterExpr::Rule(self.global_filters[0].clone()));
        }
        Some(DashboardFilterExpr::All(
            self.global_filters
                .iter()
                .cloned()
                .map(DashboardFilterExpr::Rule)
                .collect(),
        ))
    }
    pub fn global_filter_count(&self) -> usize {
        if let Some(expr) = &self.global_filter_expr {
            expr.rule_count()
        } else {
            self.global_filters.len()
        }
    }
    #[inline]
    pub fn filter_for(&self, db: &Database) -> Option<FilterExpr> {
        if let Some(expr) = &self.global_filter_expr {
            return expr.resolve_for(db);
        }
        let props = db.properties.as_slice();
        match self.global_filters.as_slice() {
            [] => None,
            [only] => resolve_rule(only, props),
            many => {
                let mut first: Option<FilterExpr> = None;
                let mut parts: Option<Vec<FilterExpr>> = None;
                for filter in many {
                    let Some(resolved) = resolve_rule(filter, props) else {
                        continue;
                    };
                    if let Some(vec) = &mut parts {
                        vec.push(resolved);
                    } else if let Some(prev) = first.take() {
                        let mut vec = Vec::with_capacity(many.len());
                        vec.push(prev);
                        vec.push(resolved);
                        parts = Some(vec);
                    } else {
                        first = Some(resolved);
                    }
                }
                if let Some(vec) = parts {
                    Some(FilterExpr::All(vec))
                } else {
                    first
                }
            }
        }
    }
}
impl Store {
    pub fn save_dashboard(
        &mut self,
        database_id: &str,
        view_id: &str,
        expected: &DashboardConfig,
        next: &DashboardConfig,
    ) -> Result<Database> {
        if next.widgets.len() > 12 {
            return Err(invalid("Dashboard supports at most 12 widgets"));
        }
        let mut ids = HashSet::new();
        for widget in &next.widgets {
            if widget.id.is_empty()
                || !ids.insert(&widget.id)
                || !(1..=4).contains(&widget.width)
                || !(120..=1200).contains(&widget.height)
            {
                return Err(invalid("Invalid dashboard widget"));
            }
        }
        with_database(self, database_id, |tx, db, owner| {
            let index = db
                .views
                .iter()
                .position(|v| v.id == view_id && v.kind == ViewKind::Dashboard)
                .ok_or_else(|| invalid("Dashboard view missing or changed"))?;
            let current =
                DashboardConfig::read(&db.views[index].config).map_err(|e| invalid(&e))?;
            if &current != expected {
                return Err(invalid("Dashboard changed in another editor"));
            }
            let existing_targets: HashSet<(&str, &str, &str)> = current
                .widgets
                .iter()
                .map(|w| (w.id.as_str(), w.database_id.as_str(), w.view_id.as_str()))
                .collect();
            for widget in &next.widgets {
                if existing_targets.contains(&(
                    widget.id.as_str(),
                    widget.database_id.as_str(),
                    widget.view_id.as_str(),
                )) {
                    continue;
                }
                let source = if widget.database_id == db.id {
                    db.clone()
                } else {
                    let raw: String = tx
                        .query_row(
                            "SELECT data FROM databases WHERE id=?1",
                            [&widget.database_id],
                            |row| row.get(0),
                        )
                        .optional()?
                        .ok_or_else(|| invalid("Widget database missing"))?;
                    decode(raw)?
                };
                let page = search::page(tx, &source.page_id)?
                    .ok_or_else(|| invalid("Widget page missing"))?;
                if page.workspace_id != owner.workspace_id
                    || page.deleted_at.is_some()
                    || page.kind != PageKind::Database
                {
                    return Err(invalid("Widget source is not available in this workspace"));
                }
                if !source
                    .views
                    .iter()
                    .any(|v| v.id == widget.view_id && v.kind != ViewKind::Dashboard)
                {
                    return Err(invalid("Widget view missing or recursive"));
                }
            }
            let config = db.views[index]
                .config
                .as_object_mut()
                .ok_or_else(|| invalid("Invalid view config"))?;
            config.insert(
                "dashboard".into(),
                serde_json::to_value(next).map_err(|e| invalid(&e.to_string()))?,
            );
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DatabaseView, Property, PropertyKind, RecordQuery, Workspace, new_id};
    use serde_json::json;
    fn database(s: &mut Store, w: &Workspace) -> Database {
        let db = Database {
            id: new_id(),
            page_id: String::new(),
            name: "Tasks".into(),
            properties: vec![Property {
                id: new_id(),
                name: "Name".into(),
                kind: PropertyKind::Title,
                config: json!({}),
            }],
            views: vec![
                DatabaseView {
                    id: new_id(),
                    name: "Table".into(),
                    kind: ViewKind::Table,
                    query: RecordQuery::default(),
                    config: json!({}),
                },
                DatabaseView {
                    id: new_id(),
                    name: "Dashboard".into(),
                    kind: ViewKind::Dashboard,
                    query: RecordQuery::default(),
                    config: json!({"unrelated": 42}),
                },
            ],
        };
        let page = s
            .create_database_page(&w.id, None, "Tasks", "", db)
            .unwrap();
        s.get_database_by_page(&page.id).unwrap().unwrap()
    }
    fn widget(db: &Database) -> DashboardWidget {
        DashboardWidget {
            id: new_id(),
            database_id: db.id.clone(),
            view_id: db.views[0].id.clone(),
            width: 2,
            height: 300,
            query: None,
            layout: Value::Null,
            extra: Default::default(),
        }
    }
    #[test]
    fn save_checks_stale_config_and_source_without_losing_other_fields() {
        let mut s = Store::in_memory().unwrap();
        let w = s.create_workspace("A", "").unwrap();
        let other = s.create_workspace("B", "").unwrap();
        let db = database(&mut s, &w);
        let foreign = database(&mut s, &other);
        let empty = DashboardConfig::default();
        let mut next = empty.clone();
        next.widgets.push(widget(&db));
        let saved = s
            .save_dashboard(&db.id, &db.views[1].id, &empty, &next)
            .unwrap();
        assert_eq!(saved.views[1].config["unrelated"], 42);
        assert_eq!(DashboardConfig::read(&saved.views[1].config).unwrap(), next);
        assert!(
            s.save_dashboard(&db.id, &db.views[1].id, &empty, &empty)
                .is_err()
        );
        let mut invalid = next.clone();
        invalid.widgets.push(widget(&foreign));
        assert!(
            s.save_dashboard(&db.id, &db.views[1].id, &next, &invalid)
                .is_err()
        );
        let mut recursive = next.clone();
        recursive.widgets[0].view_id = db.views[1].id.clone();
        assert!(
            s.save_dashboard(&db.id, &db.views[1].id, &next, &recursive)
                .is_err()
        );
        assert_eq!(
            DashboardConfig::read(&s.get_database(&db.id).unwrap().unwrap().views[1].config)
                .unwrap(),
            next
        );
    }

    #[test]
    fn save_allows_editing_when_existing_widgets_have_trashed_sources() {
        let mut s = Store::in_memory().unwrap();
        let w = s.create_workspace("A", "").unwrap();
        let dash_db = database(&mut s, &w);
        let source_a = database(&mut s, &w);
        let source_b = database(&mut s, &w);
        let source_c = database(&mut s, &w);

        let initial = DashboardConfig {
            widgets: vec![widget(&source_a), widget(&source_b)],
            ..Default::default()
        };
        s.save_dashboard(
            &dash_db.id,
            &dash_db.views[1].id,
            &DashboardConfig::default(),
            &initial,
        )
        .unwrap();

        // Trash both source_a and source_b so both existing widgets become unavailable.
        s.delete_page(&source_a.page_id).unwrap();
        s.delete_page(&source_b.page_id).unwrap();

        // Adding a new valid widget must still succeed while broken widgets remain.
        let mut with_c = initial.clone();
        with_c.widgets.push(widget(&source_c));
        s.save_dashboard(&dash_db.id, &dash_db.views[1].id, &initial, &with_c)
            .unwrap();

        // Removing one broken widget while another broken widget remains must also succeed.
        let mut removed_a = with_c.clone();
        removed_a.widgets.remove(0);
        s.save_dashboard(&dash_db.id, &dash_db.views[1].id, &with_c, &removed_a)
            .unwrap();

        // Adding a brand-new widget pointing to a trashed database must still be rejected.
        let mut add_trashed = removed_a.clone();
        add_trashed.widgets.push(widget(&source_a));
        assert!(
            s.save_dashboard(&dash_db.id, &dash_db.views[1].id, &removed_a, &add_trashed)
                .is_err()
        );
    }
}
