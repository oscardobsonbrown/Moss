//! Workspace-scoped preferences stored in SQLite so they can sync across devices.
//!
//! Examples: Favorites, custom sidebar sections, local people list, database templates,
//! local automations, and locked page IDs. Device-local UI state (window bounds, open tabs,
//! theme, sidebar width) stays in local preference files.

use crate::{
    Store, now,
    store::{decode_str, encode, invalid},
};
use rusqlite::{Connection, OptionalExtension, Result, TransactionBehavior, params};
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) fn install_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS workspace_prefs (
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            key TEXT NOT NULL,
            value_json TEXT NOT NULL CHECK(json_valid(value_json)),
            updated_at TEXT NOT NULL,
            PRIMARY KEY (workspace_id, key)
        );",
    )
}

impl Store {
    /// Read one workspace-scoped preference value.
    pub fn get_workspace_pref(&self, workspace_id: &str, key: &str) -> Result<Option<Value>> {
        if workspace_id.trim().is_empty() || key.trim().is_empty() {
            return Err(invalid("empty workspace_id or preference key"));
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT value_json FROM workspace_prefs WHERE workspace_id=?1 AND key=?2",
        )?;
        stmt.query_row(params![workspace_id, key], |r| {
            decode_str(r.get_ref(0)?.as_str()?)
        })
        .optional()
    }

    /// List all workspace-scoped preferences for one workspace.
    pub fn list_workspace_prefs(&self, workspace_id: &str) -> Result<BTreeMap<String, Value>> {
        if workspace_id.trim().is_empty() {
            return Err(invalid("empty workspace_id"));
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT key, value_json FROM workspace_prefs WHERE workspace_id=?1 ORDER BY key",
        )?;
        let rows = stmt.query_map([workspace_id], |r| {
            let key: String = r.get(0)?;
            let val: Value = decode_str(r.get_ref(1)?.as_str()?)?;
            Ok((key, val))
        })?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (k, v) = row?;
            out.insert(k, v);
        }
        Ok(out)
    }

    /// Upsert a workspace-scoped preference atomically.
    pub fn set_workspace_pref(
        &mut self,
        workspace_id: &str,
        key: &str,
        value: &Value,
    ) -> Result<()> {
        if workspace_id.trim().is_empty() || key.trim().is_empty() {
            return Err(invalid("empty workspace_id or preference key"));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx
            .query_row(
                "SELECT 1 FROM workspaces WHERE id=?1",
                [workspace_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !exists {
            return Err(invalid("workspace does not exist"));
        }
        let raw = encode(value)?;
        tx.execute(
            "INSERT INTO workspace_prefs(workspace_id, key, value_json, updated_at)
             VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(workspace_id, key) DO UPDATE
               SET value_json=excluded.value_json, updated_at=excluded.updated_at",
            params![workspace_id, key, raw, now()],
        )?;
        tx.commit()
    }

    /// Remove a workspace-scoped preference if present.
    pub fn delete_workspace_pref(&mut self, workspace_id: &str, key: &str) -> Result<bool> {
        if workspace_id.trim().is_empty() || key.trim().is_empty() {
            return Err(invalid("empty workspace_id or preference key"));
        }
        let changed = self.conn.execute(
            "DELETE FROM workspace_prefs WHERE workspace_id=?1 AND key=?2",
            params![workspace_id, key],
        )?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn workspace_prefs_crud_and_cascade_on_workspace_delete() {
        let mut store = Store::in_memory().unwrap();
        let ws1 = store.create_workspace("One", "").unwrap();
        let ws2 = store.create_workspace("Two", "").unwrap();

        assert_eq!(
            store.get_workspace_pref(&ws1.id, "favorites").unwrap(),
            None
        );
        store
            .set_workspace_pref(&ws1.id, "favorites", &json!(["p1", "p2"]))
            .unwrap();
        store
            .set_workspace_pref(&ws1.id, "people", &json!([{"id":"u1","name":"Oscar"}]))
            .unwrap();
        assert_eq!(
            store.get_workspace_pref(&ws1.id, "favorites").unwrap(),
            Some(json!(["p1", "p2"]))
        );

        let all = store.list_workspace_prefs(&ws1.id).unwrap();
        assert_eq!(all.len(), 2);
        assert!(store.delete_workspace_pref(&ws1.id, "people").unwrap());
        assert!(!store.delete_workspace_pref(&ws1.id, "people").unwrap());

        // Deleting ws1 cascades its prefs without touching ws2.
        store
            .set_workspace_pref(&ws2.id, "favorites", &json!(["p9"]))
            .unwrap();
        store.delete_workspace(&ws1.id).unwrap();
        assert!(store.list_workspace_prefs(&ws1.id).unwrap().is_empty());
        assert_eq!(
            store.get_workspace_pref(&ws2.id, "favorites").unwrap(),
            Some(json!(["p9"]))
        );
    }
}
