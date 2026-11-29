use crate::{Property, PropertyKind, Record, Store, store::invalid};
use chrono::Local;
use rusqlite::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ButtonConfig {
    pub label: String,
    pub action: ButtonAction,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ButtonAction {
    SetProperty {
        property_id: String,
        value: Value,
    },
    ToggleCheckbox {
        property_id: String,
    },
    CreateRecord {
        target_database_id: String,
        #[serde(default)]
        title_template: Option<String>,
        #[serde(default)]
        values: BTreeMap<String, Value>,
    },
    FetchQuote {
        ticker_property_id: String,
        price_property_id: String,
        #[serde(default)]
        updated_property_id: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ButtonOutcome {
    UpdatedRecord {
        record_id: String,
        summary: String,
    },
    CreatedRecord {
        database_id: String,
        record_id: String,
        summary: String,
    },
    FetchQuote {
        database_id: String,
        record_id: String,
        ticker: String,
        price_property_id: String,
        updated_property_id: Option<String>,
    },
}

impl ButtonConfig {
    pub fn read(prop: &Property) -> Option<Self> {
        if prop.kind != PropertyKind::Button {
            return None;
        }
        serde_json::from_value(prop.config.clone()).ok()
    }

    pub fn label(prop: &Property) -> String {
        prop.config
            .get("label")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&prop.name)
            .to_owned()
    }
}

fn record_prop_value(record: &Record, db: &crate::Database, prop_id: &str) -> Value {
    if db
        .properties
        .iter()
        .any(|p| p.id == prop_id && p.kind == PropertyKind::Title)
    {
        json!(record.title)
    } else {
        record.values.get(prop_id).cloned().unwrap_or(Value::Null)
    }
}

fn resolve_template_value(
    spec: &Value,
    record: &Record,
    db: &crate::Database,
    today: &str,
) -> Value {
    if let Some(obj) = spec.as_object() {
        if let Some(r) = obj.get("$ref").and_then(Value::as_str) {
            return match r {
                "record_id" => json!([record.id]),
                "record_id_scalar" => json!(record.id),
                "title" => json!(record.title),
                "today" => json!(today),
                _ => Value::Null,
            };
        }
        if let Some(prop_id) = obj.get("$prop").and_then(Value::as_str) {
            return record_prop_value(record, db, prop_id);
        }
    }
    spec.clone()
}

impl Store {
    /// Execute a declarative `PropertyKind::Button` action on a record.
    pub fn execute_button(
        &mut self,
        database_id: &str,
        record_id: &str,
        property_id: &str,
    ) -> Result<ButtonOutcome> {
        let db = self
            .get_database(database_id)?
            .ok_or_else(|| invalid("Database missing."))?;
        let prop = db
            .properties
            .iter()
            .find(|p| p.id == property_id && p.kind == PropertyKind::Button)
            .ok_or_else(|| invalid("Button property missing."))?
            .clone();
        let cfg =
            ButtonConfig::read(&prop).ok_or_else(|| invalid("Button action is not configured."))?;
        let record = self
            .get_record(record_id)?
            .filter(|r| r.database_id == database_id && r.deleted_at.is_none())
            .ok_or_else(|| invalid("Record missing."))?;

        match cfg.action {
            ButtonAction::SetProperty {
                property_id: target_prop,
                value,
            } => {
                let expected = record
                    .values
                    .get(&target_prop)
                    .cloned()
                    .unwrap_or(Value::Null);
                self.set_record_value_if_unchanged(record_id, &target_prop, &expected, value)?;
                Ok(ButtonOutcome::UpdatedRecord {
                    record_id: record_id.to_owned(),
                    summary: format!("Ran \"{}\"", cfg.label),
                })
            }
            ButtonAction::ToggleCheckbox {
                property_id: target_prop,
            } => {
                let expected = record
                    .values
                    .get(&target_prop)
                    .cloned()
                    .unwrap_or(Value::Null);
                let current = expected.as_bool().unwrap_or(false);
                self.set_record_value_if_unchanged(
                    record_id,
                    &target_prop,
                    &expected,
                    json!(!current),
                )?;
                Ok(ButtonOutcome::UpdatedRecord {
                    record_id: record_id.to_owned(),
                    summary: format!("Toggled \"{}\"", cfg.label),
                })
            }
            ButtonAction::CreateRecord {
                target_database_id,
                title_template,
                values,
            } => {
                let today = Local::now().format("%Y-%m-%d").to_string();
                let title = title_template
                    .unwrap_or_else(|| "{title} · {today}".into())
                    .replace("{title}", &record.title)
                    .replace("{today}", &today);
                let mut resolved = BTreeMap::new();
                for (k, v) in &values {
                    let val = resolve_template_value(v, &record, &db, &today);
                    if !val.is_null() {
                        resolved.insert(k.clone(), val);
                    }
                }
                let created = self.create_record(&target_database_id, &title, &resolved)?;
                Ok(ButtonOutcome::CreatedRecord {
                    database_id: target_database_id,
                    record_id: created.id,
                    summary: format!("Created \"{title}\""),
                })
            }
            ButtonAction::FetchQuote {
                ticker_property_id,
                price_property_id,
                updated_property_id,
            } => {
                let ticker = record_prop_value(&record, &db, &ticker_property_id)
                    .as_str()
                    .unwrap_or("")
                    .trim()
                    .to_uppercase();
                if ticker.is_empty() {
                    return Err(invalid("Ticker is empty on this record."));
                }
                Ok(ButtonOutcome::FetchQuote {
                    database_id: database_id.to_owned(),
                    record_id: record_id.to_owned(),
                    ticker,
                    price_property_id,
                    updated_property_id,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Database, DatabaseView, RecordQuery, ViewKind, new_id};

    #[test]
    fn button_creates_linked_snapshot_and_toggles_checkbox() {
        let mut s = Store::in_memory().unwrap();
        let w = s.create_workspace("Test", "").unwrap();

        let snap_db_id = new_id();
        let snap_date_id = new_id();
        let snap_bal_id = new_id();
        let snap_db = Database {
            id: snap_db_id.clone(),
            page_id: String::new(),
            name: "Snapshots".into(),
            properties: vec![
                Property {
                    id: new_id(),
                    name: "Entry".into(),
                    kind: PropertyKind::Title,
                    config: json!({}),
                },
                Property {
                    id: snap_date_id.clone(),
                    name: "Date".into(),
                    kind: PropertyKind::Date,
                    config: json!({}),
                },
                Property {
                    id: snap_bal_id.clone(),
                    name: "Balance".into(),
                    kind: PropertyKind::Number,
                    config: json!({"number_format": "currency"}),
                },
            ],
            views: vec![DatabaseView {
                id: new_id(),
                name: "Table".into(),
                kind: ViewKind::Table,
                query: RecordQuery::default(),
                config: json!({}),
            }],
        };
        s.create_database_page(&w.id, None, "Snapshots", "", snap_db)
            .unwrap();

        let acct_db_id = new_id();
        let bal_id = new_id();
        let cleared_id = new_id();
        let snap_btn_id = new_id();
        let toggle_btn_id = new_id();
        let acct_db = Database {
            id: acct_db_id.clone(),
            page_id: String::new(),
            name: "Accounts".into(),
            properties: vec![
                Property {
                    id: new_id(),
                    name: "Name".into(),
                    kind: PropertyKind::Title,
                    config: json!({}),
                },
                Property {
                    id: bal_id.clone(),
                    name: "Balance".into(),
                    kind: PropertyKind::Number,
                    config: json!({"number_format": "currency"}),
                },
                Property {
                    id: cleared_id.clone(),
                    name: "Cleared".into(),
                    kind: PropertyKind::Checkbox,
                    config: json!({}),
                },
                Property {
                    id: snap_btn_id.clone(),
                    name: "Snapshot".into(),
                    kind: PropertyKind::Button,
                    config: json!({
                        "label": "Snapshot",
                        "action": {
                            "kind": "create_record",
                            "target_database_id": snap_db_id,
                            "title_template": "{title} · {today}",
                            "values": {
                                snap_date_id.clone(): {"$ref": "today"},
                                snap_bal_id.clone(): {"$prop": bal_id.clone()}
                            }
                        }
                    }),
                },
                Property {
                    id: toggle_btn_id.clone(),
                    name: "Toggle".into(),
                    kind: PropertyKind::Button,
                    config: json!({
                        "label": "Mark cleared",
                        "action": {
                            "kind": "toggle_checkbox",
                            "property_id": cleared_id.clone()
                        }
                    }),
                },
            ],
            views: vec![DatabaseView {
                id: new_id(),
                name: "Table".into(),
                kind: ViewKind::Table,
                query: RecordQuery::default(),
                config: json!({}),
            }],
        };
        s.create_database_page(&w.id, None, "Accounts", "", acct_db)
            .unwrap();
        let rec = s
            .create_record(
                &acct_db_id,
                "Checking",
                &BTreeMap::from([(bal_id, json!(14250.0))]),
            )
            .unwrap();

        let out = s
            .execute_button(&acct_db_id, &rec.id, &snap_btn_id)
            .unwrap();
        assert!(matches!(out, ButtonOutcome::CreatedRecord { .. }));
        let snaps = s
            .query_records(&snap_db_id, &RecordQuery::default())
            .unwrap();
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].values.get(&snap_bal_id), Some(&json!(14250.0)));

        s.execute_button(&acct_db_id, &rec.id, &toggle_btn_id)
            .unwrap();
        let refreshed = s.get_record(&rec.id).unwrap().unwrap();
        assert_eq!(refreshed.values.get(&cleared_id), Some(&json!(true)));
    }
}
