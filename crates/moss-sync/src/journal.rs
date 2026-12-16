//! Harvests local `sync_journal` entries into compact, field-level `sync_outbox` ops
//! and seeds existing local workspaces when sync is first enabled.

use crate::hlc::{Hlc, now_ms};
use crate::ops::{PageField, RecordField, SyncEnvelope, SyncOp};
use crate::schema::load_sync_state;
use moss_core::{Block, Database, Page, PropertyKind, Record, Workspace, new_id, now};
use rusqlite::{Connection, OptionalExtension, Result, Transaction, TransactionBehavior, params};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const DEFAULT_HARVEST_LIMIT: usize = 2000;

#[derive(Clone, Debug)]
struct JournalRow {
    seq: i64,
    tbl: String,
    op: String,
    row_id: String,
    old_json: Option<String>,
    new_json: Option<String>,
}

struct NetChange {
    tbl: String,
    first_seq: i64,
    first_old: Option<Value>,
    last_new: Option<Value>,
}

/// Drain up to `limit` rows from `sync_journal`, compute exact field-level `SyncOp` diffs,
/// update `sync_field_clock`, coalesce into `sync_outbox`, and track new `sync_blobs`.
/// Returns the number of ops emitted into `sync_outbox`.
pub fn harvest_journal(conn: &mut Connection, limit: usize) -> Result<usize> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rows = read_journal_batch(&tx, limit)?;
    if rows.is_empty() {
        return Ok(0);
    }
    let max_seq = rows.last().unwrap().seq;
    let state = load_sync_state(&tx)?;
    let mut clock = state.last_hlc.clone();
    let wall = now_ms();

    // Collapse multiple journal entries for the same (tbl, row_id) into a net change.
    let mut collapsed: HashMap<(String, String), NetChange> = HashMap::new();
    for row in rows {
        let old_val = row
            .old_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let new_val = row
            .new_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let key = (row.tbl.clone(), row.row_id.clone());
        match collapsed.get_mut(&key) {
            Some(entry) => {
                entry.last_new = new_val;
            }
            None => {
                let first_old = if row.op == "I" { None } else { old_val };
                collapsed.insert(
                    key,
                    NetChange {
                        tbl: row.tbl,
                        first_seq: row.seq,
                        first_old,
                        last_new: new_val,
                    },
                );
            }
        }
    }

    // Order net changes by causal table order, then original first_seq.
    let mut changes: Vec<NetChange> = collapsed.into_values().collect();
    changes.sort_by_key(|c| (table_priority(&c.tbl, c.last_new.is_none()), c.first_seq));

    let mut emitted = 0usize;
    for change in changes {
        let ops = diff_net_change(&tx, &change)?;
        for op in ops {
            enqueue_local_op(&tx, &state.device_id, &mut clock, wall, op)?;
            emitted += 1;
        }
    }

    tx.execute(
        "UPDATE sync_state SET last_hlc = ?1 WHERE id = 1",
        [clock.encode()],
    )?;
    tx.execute("DELETE FROM sync_journal WHERE seq <= ?1", [max_seq])?;
    tx.commit()?;
    Ok(emitted)
}

/// Enqueue full create/upsert ops for all existing local data so a pre-existing workspace
/// syncs cleanly when the user turns sync on for the first time.
pub fn seed_existing_store(conn: &mut Connection) -> Result<usize> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let state = load_sync_state(&tx)?;
    let mut clock = state.last_hlc.clone();
    let wall = now_ms();
    let mut emitted = 0usize;

    // 1. Workspaces
    let workspaces: Vec<Workspace> = {
        let mut stmt = tx.prepare("SELECT data FROM workspaces ORDER BY id")?;
        stmt.query_map([], |r| {
            let raw: String = r.get(0)?;
            Ok(serde_json::from_str::<Workspace>(&raw).ok())
        })?
        .filter_map(|r| r.transpose())
        .collect::<Result<Vec<_>>>()?
    };
    for ws in workspaces {
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::UpsertWorkspace {
                id: ws.id,
                name: ws.name,
                icon: ws.icon,
                created_at: ws.created_at,
            },
        )?;
        emitted += 1;
    }

    // 2. Pages (topologically ordered: parents before children)
    let pages: Vec<(Page, Option<String>)> = {
        let mut stmt = tx.prepare(
            "SELECT data, trash_root FROM pages ORDER BY CASE WHEN parent_id IS NULL THEN 0 ELSE 1 END, id",
        )?;
        stmt.query_map([], |r| {
            let raw: String = r.get(0)?;
            let trash_root: Option<String> = r.get(1)?;
            Ok(serde_json::from_str::<Page>(&raw)
                .ok()
                .map(|p| (p, trash_root)))
        })?
        .filter_map(|r| r.transpose())
        .collect::<Result<Vec<_>>>()?
    };
    let ordered_pages = topo_sort_pages(pages);
    let mut page_workspace: HashMap<String, String> = HashMap::new();
    for (p, trash_root) in ordered_pages {
        page_workspace.insert(p.id.clone(), p.workspace_id.clone());
        let cover = p
            .cover
            .as_ref()
            .map(|c| serde_json::to_value(c).unwrap_or(Value::Null));
        let settings = serde_json::to_value(p.settings).unwrap_or(Value::Null);
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::CreatePage {
                id: p.id,
                workspace_id: p.workspace_id,
                parent_id: p.parent_id,
                title: p.title,
                icon: p.icon,
                cover,
                kind: p.kind,
                created_at: p.created_at,
                sidebar_order: p.sidebar_order,
                updated_at: p.updated_at,
                deleted_at: p.deleted_at,
                trash_root,
                settings,
            },
        )?;
        emitted += 1;
    }

    // 3. Databases (+ properties + views)
    let dbs: Vec<Database> = {
        let mut stmt = tx.prepare("SELECT data FROM databases ORDER BY id")?;
        stmt.query_map([], |r| {
            let raw: String = r.get(0)?;
            Ok(serde_json::from_str::<Database>(&raw).ok())
        })?
        .filter_map(|r| r.transpose())
        .collect::<Result<Vec<_>>>()?
    };
    let mut db_workspace: HashMap<String, String> = HashMap::new();
    let mut db_computed_props: HashMap<String, HashSet<String>> = HashMap::new();
    for db in dbs {
        let ws_id = page_workspace.get(&db.page_id).cloned().unwrap_or_default();
        db_workspace.insert(db.id.clone(), ws_id.clone());
        let computed: HashSet<String> = db
            .properties
            .iter()
            .filter(|p| matches!(p.kind, PropertyKind::Formula | PropertyKind::Rollup))
            .map(|p| p.id.clone())
            .collect();
        db_computed_props.insert(db.id.clone(), computed);

        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::CreateDatabase {
                workspace_id: ws_id.clone(),
                id: db.id.clone(),
                page_id: db.page_id.clone(),
                name: db.name.clone(),
            },
        )?;
        emitted += 1;
        for (idx, prop) in db.properties.into_iter().enumerate() {
            enqueue_local_op(
                &tx,
                &state.device_id,
                &mut clock,
                wall,
                SyncOp::UpsertProperty {
                    workspace_id: ws_id.clone(),
                    database_id: db.id.clone(),
                    property: prop,
                    order_index: idx,
                },
            )?;
            emitted += 1;
        }
        for (idx, view) in db.views.into_iter().enumerate() {
            enqueue_local_op(
                &tx,
                &state.device_id,
                &mut clock,
                wall,
                SyncOp::UpsertView {
                    workspace_id: ws_id.clone(),
                    database_id: db.id.clone(),
                    view,
                    order_index: idx,
                },
            )?;
            emitted += 1;
        }
    }

    // 4. Records
    let records: Vec<(Record, Option<String>)> = {
        let mut stmt = tx.prepare(
            "SELECT r.data, tr.root_id FROM records r LEFT JOIN record_trash_roots tr ON tr.record_id = r.id ORDER BY r.id",
        )?;
        stmt.query_map([], |r| {
            let raw: String = r.get(0)?;
            let root_id: Option<String> = r.get(1)?;
            Ok(serde_json::from_str::<Record>(&raw)
                .ok()
                .map(|rec| (rec, root_id)))
        })?
        .filter_map(|r| r.transpose())
        .collect::<Result<Vec<_>>>()?
    };
    let mut rec_workspace: HashMap<String, String> = HashMap::new();
    for (rec, trash_root) in records {
        let ws_id = db_workspace
            .get(&rec.database_id)
            .cloned()
            .unwrap_or_default();
        rec_workspace.insert(rec.id.clone(), ws_id.clone());
        let computed = db_computed_props.get(&rec.database_id);
        let filtered_values: BTreeMap<String, Value> = rec
            .values
            .into_iter()
            .filter(|(k, _)| !computed.is_some_and(|set| set.contains(k)))
            .collect();
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::CreateRecord {
                workspace_id: ws_id,
                id: rec.id,
                database_id: rec.database_id,
                page_id: rec.page_id,
                title: rec.title,
                values: serde_json::to_value(filtered_values).unwrap_or(Value::Object(Map::new())),
                created_at: rec.created_at,
                updated_at: rec.updated_at,
                deleted_at: rec.deleted_at,
                trash_root,
            },
        )?;
        emitted += 1;
    }

    // 5. Blocks
    let blocks: Vec<(String, Block)> = {
        let mut stmt = tx.prepare("SELECT rank, data FROM blocks ORDER BY page_id, rank, id")?;
        stmt.query_map([], |r| {
            let rank: String = r.get(0)?;
            let raw: String = r.get(1)?;
            Ok(serde_json::from_str::<Block>(&raw).ok().map(|b| (rank, b)))
        })?
        .filter_map(|r| r.transpose())
        .collect::<Result<Vec<_>>>()?
    };
    for (rank, b) in blocks {
        let ws_id = page_workspace.get(&b.page_id).cloned().unwrap_or_default();
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::UpsertBlock {
                workspace_id: ws_id,
                id: b.id,
                page_id: b.page_id,
                kind: b.kind,
                text: b.text,
                checked: b.checked,
                depth: b.depth,
                sort_order: b.sort_order,
                rank,
                config: b.config,
            },
        )?;
        emitted += 1;
    }

    // 6. Board record order
    let orders: Vec<(String, String, Vec<u8>)> = {
        let mut stmt = tx.prepare(
            "SELECT view_id, record_id, rank FROM board_record_order ORDER BY view_id, record_id",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>>>()?
    };
    for (view_id, record_id, rank) in orders {
        let ws_id = rec_workspace.get(&record_id).cloned().unwrap_or_default();
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::SetBoardOrder {
                workspace_id: ws_id,
                view_id,
                record_id,
                rank,
            },
        )?;
        emitted += 1;
    }

    // 7. Comment threads & messages
    let threads: Vec<(String, String, String, String, i64, i64, String)> = {
        let mut stmt = tx.prepare(
            "SELECT id, workspace_id, page_id, anchor, resolved, orphaned, created_at FROM comment_threads ORDER BY id",
        )?;
        stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<Vec<_>>>()?
    };
    let mut thread_ws: HashMap<String, String> = HashMap::new();
    for (id, workspace_id, page_id, anchor_raw, resolved, orphaned, created_at) in threads {
        thread_ws.insert(id.clone(), workspace_id.clone());
        let anchor = serde_json::from_str(&anchor_raw).unwrap_or(Value::Null);
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::UpsertCommentThread {
                workspace_id,
                id,
                page_id,
                anchor,
                resolved: resolved != 0,
                orphaned: orphaned != 0,
                created_at,
            },
        )?;
        emitted += 1;
    }
    let messages: Vec<(String, String, String, String, Option<String>, String)> = {
        let mut stmt = tx.prepare(
            "SELECT id, thread_id, author, body, kind, created_at FROM comment_messages ORDER BY id",
        )?;
        stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<Result<Vec<_>>>()?
    };
    for (id, thread_id, author, body, kind, created_at) in messages {
        let workspace_id = thread_ws.get(&thread_id).cloned().unwrap_or_default();
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::UpsertCommentMessage {
                workspace_id,
                id,
                thread_id,
                author,
                body,
                kind,
                created_at,
            },
        )?;
        emitted += 1;
    }

    // 8. Recordings & transcript segments
    let recs: Vec<(String, String, String, String, i64, String, String, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT id, page_id, workspace_id, created_at, duration_ms, source, status, summary_applied FROM recordings ORDER BY id",
        )?;
        stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })?
        .collect::<Result<Vec<_>>>()?
    };
    let mut recording_ws: HashMap<String, String> = HashMap::new();
    for (id, page_id, workspace_id, created_at, duration_ms, source, status, summary_applied) in
        recs
    {
        recording_ws.insert(id.clone(), workspace_id.clone());
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::UpsertRecording {
                workspace_id,
                id,
                page_id,
                created_at,
                duration_ms,
                source,
                status,
                summary_applied: summary_applied != 0,
            },
        )?;
        emitted += 1;
    }
    let segs: Vec<(String, String, i64, i64, i64, i64, String)> = {
        let mut stmt = tx.prepare(
            "SELECT id, recording_id, sort_order, start_ms, end_ms, channel, text FROM transcript_segments ORDER BY recording_id, sort_order, id",
        )?;
        stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<Vec<_>>>()?
    };
    for (id, recording_id, sort_order, start_ms, end_ms, channel, text) in segs {
        let workspace_id = recording_ws.get(&recording_id).cloned().unwrap_or_default();
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::UpsertTranscriptSegment {
                workspace_id,
                id,
                recording_id,
                sort_order,
                start_ms,
                end_ms,
                channel,
                text,
            },
        )?;
        emitted += 1;
    }

    // 9. Workspace prefs
    let prefs: Vec<(String, String, String, String)> = {
        let mut stmt = tx.prepare(
            "SELECT workspace_id, key, value_json, updated_at FROM workspace_prefs ORDER BY workspace_id, key",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<Vec<_>>>()?
    };
    for (workspace_id, key, value_json, updated_at) in prefs {
        let value = serde_json::from_str(&value_json).unwrap_or(Value::Null);
        enqueue_local_op(
            &tx,
            &state.device_id,
            &mut clock,
            wall,
            SyncOp::SetWorkspacePref {
                workspace_id,
                key,
                value,
                updated_at,
            },
        )?;
        emitted += 1;
    }

    tx.execute(
        "UPDATE sync_state SET last_hlc = ?1 WHERE id = 1",
        [clock.encode()],
    )?;
    tx.commit()?;
    Ok(emitted)
}

fn topo_sort_pages(pages: Vec<(Page, Option<String>)>) -> Vec<(Page, Option<String>)> {
    let mut by_id: HashMap<String, (Page, Option<String>)> = pages
        .into_iter()
        .map(|item| (item.0.id.clone(), item))
        .collect();
    let mut remaining: Vec<String> = by_id.keys().cloned().collect();
    remaining.sort();
    let mut placed: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(by_id.len());
    while !by_id.is_empty() {
        let mut progressed = false;
        let keys: Vec<String> = remaining
            .iter()
            .filter(|id| by_id.contains_key(*id))
            .cloned()
            .collect();
        for id in keys {
            let ready = by_id[&id]
                .0
                .parent_id
                .as_ref()
                .is_none_or(|pid| placed.contains(pid) || !by_id.contains_key(pid));
            if ready {
                let item = by_id.remove(&id).unwrap();
                placed.insert(id);
                out.push(item);
                progressed = true;
            }
        }
        if !progressed {
            // Cycle guard: emit remaining arbitrarily.
            for (_, item) in by_id.drain() {
                out.push(item);
            }
        }
    }
    out
}

fn read_journal_batch(tx: &Transaction<'_>, limit: usize) -> Result<Vec<JournalRow>> {
    let mut stmt = tx.prepare_cached(
        "SELECT seq, tbl, op, row_id, old_json, new_json FROM sync_journal ORDER BY seq ASC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit as i64], |r| {
        Ok(JournalRow {
            seq: r.get(0)?,
            tbl: r.get(1)?,
            op: r.get(2)?,
            row_id: r.get(3)?,
            old_json: r.get(4)?,
            new_json: r.get(5)?,
        })
    })?;
    rows.collect()
}

fn table_priority(tbl: &str, is_delete: bool) -> u8 {
    let base = match tbl {
        "workspaces" => 1,
        "pages" => 2,
        "databases" => 3,
        "records" => 4,
        "record_trash_roots" => 5,
        "blocks" => 6,
        "board_record_order" => 7,
        "comment_threads" => 8,
        "comment_messages" => 9,
        "recordings" => 10,
        "transcript_segments" => 11,
        "workspace_prefs" => 12,
        _ => 20,
    };
    if is_delete { 40 - base } else { base }
}

fn diff_net_change(tx: &Transaction<'_>, change: &NetChange) -> Result<Vec<SyncOp>> {
    match (change.first_old.as_ref(), change.last_new.as_ref()) {
        (None, None) => Ok(Vec::new()),
        (old, new) => match change.tbl.as_str() {
            "workspaces" => diff_workspace(old, new),
            "pages" => diff_page(old, new),
            "blocks" => diff_block(tx, old, new),
            "databases" => diff_database(tx, old, new),
            "records" => diff_record(tx, old, new),
            "record_trash_roots" => diff_record_trash_root(tx, old, new),
            "board_record_order" => diff_board_order(tx, old, new),
            "comment_threads" => diff_comment_thread(old, new),
            "comment_messages" => diff_comment_message(tx, old, new),
            "recordings" => diff_recording(old, new),
            "transcript_segments" => diff_transcript_segment(tx, old, new),
            "workspace_prefs" => diff_workspace_pref(old, new),
            _ => Ok(Vec::new()),
        },
    }
}

fn diff_workspace(old: Option<&Value>, new: Option<&Value>) -> Result<Vec<SyncOp>> {
    match (old, new) {
        (_, Some(n)) => {
            if old == Some(n) {
                return Ok(Vec::new());
            }
            let Some(ws) = parse_inner_json::<Workspace>(n, "data") else {
                return Ok(Vec::new());
            };
            Ok(vec![SyncOp::UpsertWorkspace {
                id: ws.id,
                name: ws.name,
                icon: ws.icon,
                created_at: ws.created_at,
            }])
        }
        (Some(o), None) => {
            let id = str_field(o, "id").unwrap_or_default();
            if id.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![SyncOp::DeleteWorkspace { id }])
            }
        }
        (None, None) => Ok(Vec::new()),
    }
}

fn diff_page(old: Option<&Value>, new: Option<&Value>) -> Result<Vec<SyncOp>> {
    match (old, new) {
        (None, Some(n)) => {
            let Some(p) = parse_inner_json::<Page>(n, "data") else {
                return Ok(Vec::new());
            };
            let trash_root = str_field(n, "trash_root");
            Ok(vec![SyncOp::CreatePage {
                id: p.id,
                workspace_id: p.workspace_id,
                parent_id: p.parent_id,
                title: p.title,
                icon: p.icon,
                cover: p
                    .cover
                    .as_ref()
                    .map(|c| serde_json::to_value(c).unwrap_or(Value::Null)),
                kind: p.kind,
                created_at: p.created_at,
                sidebar_order: p.sidebar_order,
                updated_at: p.updated_at,
                deleted_at: p.deleted_at,
                trash_root,
                settings: serde_json::to_value(p.settings).unwrap_or(Value::Null),
            }])
        }
        (Some(o), Some(n)) => {
            let (Some(op), Some(np)) = (
                parse_inner_json::<Page>(o, "data"),
                parse_inner_json::<Page>(n, "data"),
            ) else {
                return Ok(Vec::new());
            };
            let old_tr = str_field(o, "trash_root");
            let new_tr = str_field(n, "trash_root");
            let mut ops = Vec::new();
            let mut push = |field: PageField, value: Value| {
                ops.push(SyncOp::SetPageField {
                    workspace_id: np.workspace_id.clone(),
                    page_id: np.id.clone(),
                    field,
                    value,
                });
            };
            if op.title != np.title {
                push(PageField::Title, Value::String(np.title.clone()));
            }
            if op.icon != np.icon {
                push(PageField::Icon, Value::String(np.icon.clone()));
            }
            if op.cover != np.cover {
                push(
                    PageField::Cover,
                    np.cover
                        .as_ref()
                        .map(|c| serde_json::to_value(c).unwrap_or(Value::Null))
                        .unwrap_or(Value::Null),
                );
            }
            if op.parent_id != np.parent_id {
                push(
                    PageField::ParentId,
                    np.parent_id
                        .clone()
                        .map(Value::String)
                        .unwrap_or(Value::Null),
                );
            }
            if op.sidebar_order != np.sidebar_order {
                push(
                    PageField::SidebarOrder,
                    np.sidebar_order
                        .clone()
                        .map(Value::String)
                        .unwrap_or(Value::Null),
                );
            }
            if op.settings != np.settings {
                push(
                    PageField::Settings,
                    serde_json::to_value(np.settings).unwrap_or(Value::Null),
                );
            }
            if op.kind != np.kind {
                push(
                    PageField::Kind,
                    serde_json::to_value(np.kind).unwrap_or(Value::Null),
                );
            }
            if op.deleted_at != np.deleted_at {
                push(
                    PageField::DeletedAt,
                    np.deleted_at
                        .clone()
                        .map(Value::String)
                        .unwrap_or(Value::Null),
                );
            }
            if old_tr != new_tr {
                push(
                    PageField::TrashRoot,
                    new_tr.map(Value::String).unwrap_or(Value::Null),
                );
            }
            drop(push);
            if !ops.is_empty() && op.updated_at != np.updated_at {
                ops.push(SyncOp::SetPageField {
                    workspace_id: np.workspace_id,
                    page_id: np.id,
                    field: PageField::UpdatedAt,
                    value: Value::String(np.updated_at),
                });
            }
            Ok(ops)
        }
        (Some(o), None) => {
            let page_id = str_field(o, "id").unwrap_or_default();
            let workspace_id = str_field(o, "workspace_id").unwrap_or_default();
            if page_id.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![SyncOp::PurgePage {
                    workspace_id,
                    page_id,
                }])
            }
        }
        (None, None) => Ok(Vec::new()),
    }
}

fn diff_block(
    tx: &Transaction<'_>,
    old: Option<&Value>,
    new: Option<&Value>,
) -> Result<Vec<SyncOp>> {
    match (old, new) {
        (None, Some(n)) => {
            let Some(b) = parse_inner_json::<Block>(n, "data") else {
                return Ok(Vec::new());
            };
            let rank = str_field(n, "rank").unwrap_or_default();
            let workspace_id = workspace_for_page(tx, &b.page_id)?;
            Ok(vec![SyncOp::UpsertBlock {
                workspace_id,
                id: b.id,
                page_id: b.page_id,
                kind: b.kind,
                text: b.text,
                checked: b.checked,
                depth: b.depth,
                sort_order: b.sort_order,
                rank,
                config: b.config,
            }])
        }
        (Some(o), Some(n)) => {
            let (Some(ob), Some(nb)) = (
                parse_inner_json::<Block>(o, "data"),
                parse_inner_json::<Block>(n, "data"),
            ) else {
                return Ok(Vec::new());
            };
            let old_rank = str_field(o, "rank").unwrap_or_default();
            let new_rank = str_field(n, "rank").unwrap_or_default();
            let content_same = ob.page_id == nb.page_id
                && ob.kind == nb.kind
                && ob.text == nb.text
                && ob.checked == nb.checked
                && ob.depth == nb.depth
                && ob.config == nb.config;
            if content_same && old_rank == new_rank {
                // Ignore pure sort_order shifts when fractional rank and content are identical.
                return Ok(Vec::new());
            }
            let workspace_id = workspace_for_page(tx, &nb.page_id)?;
            if content_same {
                Ok(vec![SyncOp::MoveBlock {
                    workspace_id,
                    id: nb.id,
                    page_id: nb.page_id,
                    sort_order: nb.sort_order,
                    rank: new_rank,
                }])
            } else {
                Ok(vec![SyncOp::UpsertBlock {
                    workspace_id,
                    id: nb.id,
                    page_id: nb.page_id,
                    kind: nb.kind,
                    text: nb.text,
                    checked: nb.checked,
                    depth: nb.depth,
                    sort_order: nb.sort_order,
                    rank: new_rank,
                    config: nb.config,
                }])
            }
        }
        (Some(o), None) => {
            let id = str_field(o, "id").unwrap_or_default();
            let page_id = str_field(o, "page_id").unwrap_or_default();
            if id.is_empty() {
                return Ok(Vec::new());
            }
            let workspace_id = workspace_for_page(tx, &page_id)?;
            Ok(vec![SyncOp::DeleteBlock {
                workspace_id,
                id,
                page_id,
            }])
        }
        (None, None) => Ok(Vec::new()),
    }
}

fn diff_database(
    tx: &Transaction<'_>,
    old: Option<&Value>,
    new: Option<&Value>,
) -> Result<Vec<SyncOp>> {
    match (old, new) {
        (None, Some(n)) => {
            let Some(db) = parse_inner_json::<Database>(n, "data") else {
                return Ok(Vec::new());
            };
            let ws_id = workspace_for_page(tx, &db.page_id)?;
            let mut ops = vec![SyncOp::CreateDatabase {
                workspace_id: ws_id.clone(),
                id: db.id.clone(),
                page_id: db.page_id.clone(),
                name: db.name.clone(),
            }];
            for (idx, prop) in db.properties.into_iter().enumerate() {
                ops.push(SyncOp::UpsertProperty {
                    workspace_id: ws_id.clone(),
                    database_id: db.id.clone(),
                    property: prop,
                    order_index: idx,
                });
            }
            for (idx, view) in db.views.into_iter().enumerate() {
                ops.push(SyncOp::UpsertView {
                    workspace_id: ws_id.clone(),
                    database_id: db.id.clone(),
                    view,
                    order_index: idx,
                });
            }
            Ok(ops)
        }
        (Some(o), Some(n)) => {
            let (Some(odb), Some(ndb)) = (
                parse_inner_json::<Database>(o, "data"),
                parse_inner_json::<Database>(n, "data"),
            ) else {
                return Ok(Vec::new());
            };
            let ws_id = workspace_for_page(tx, &ndb.page_id)?;
            let mut ops = Vec::new();
            if odb.name != ndb.name {
                ops.push(SyncOp::SetDatabaseName {
                    workspace_id: ws_id.clone(),
                    database_id: ndb.id.clone(),
                    name: ndb.name.clone(),
                });
            }
            // Diff properties by id and order_index.
            let old_props: HashMap<&str, (usize, &moss_core::Property)> = odb
                .properties
                .iter()
                .enumerate()
                .map(|(i, p)| (p.id.as_str(), (i, p)))
                .collect();
            let new_prop_ids: HashSet<&str> =
                ndb.properties.iter().map(|p| p.id.as_str()).collect();
            for (idx, prop) in ndb.properties.iter().enumerate() {
                let unchanged = old_props
                    .get(prop.id.as_str())
                    .is_some_and(|&(old_idx, old_p)| old_idx == idx && old_p == prop);
                if !unchanged {
                    ops.push(SyncOp::UpsertProperty {
                        workspace_id: ws_id.clone(),
                        database_id: ndb.id.clone(),
                        property: prop.clone(),
                        order_index: idx,
                    });
                }
            }
            for prop in &odb.properties {
                if !new_prop_ids.contains(prop.id.as_str()) {
                    ops.push(SyncOp::DeleteProperty {
                        workspace_id: ws_id.clone(),
                        database_id: ndb.id.clone(),
                        property_id: prop.id.clone(),
                    });
                }
            }

            // Diff views by id and order_index.
            let old_views: HashMap<&str, (usize, &moss_core::DatabaseView)> = odb
                .views
                .iter()
                .enumerate()
                .map(|(i, v)| (v.id.as_str(), (i, v)))
                .collect();
            let new_view_ids: HashSet<&str> = ndb.views.iter().map(|v| v.id.as_str()).collect();
            for (idx, view) in ndb.views.iter().enumerate() {
                let unchanged = old_views
                    .get(view.id.as_str())
                    .is_some_and(|&(old_idx, old_v)| old_idx == idx && old_v == view);
                if !unchanged {
                    ops.push(SyncOp::UpsertView {
                        workspace_id: ws_id.clone(),
                        database_id: ndb.id.clone(),
                        view: view.clone(),
                        order_index: idx,
                    });
                }
            }
            for view in &odb.views {
                if !new_view_ids.contains(view.id.as_str()) {
                    ops.push(SyncOp::DeleteView {
                        workspace_id: ws_id.clone(),
                        database_id: ndb.id.clone(),
                        view_id: view.id.clone(),
                    });
                }
            }
            Ok(ops)
        }
        (Some(o), None) => {
            let database_id = str_field(o, "id").unwrap_or_default();
            let page_id = str_field(o, "page_id").unwrap_or_default();
            let ws_id = workspace_for_page(tx, &page_id)?;
            if database_id.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![SyncOp::DeleteDatabase {
                    workspace_id: ws_id,
                    database_id,
                }])
            }
        }
        (None, None) => Ok(Vec::new()),
    }
}

fn diff_record(
    tx: &Transaction<'_>,
    old: Option<&Value>,
    new: Option<&Value>,
) -> Result<Vec<SyncOp>> {
    match (old, new) {
        (None, Some(n)) => {
            let Some(rec) = parse_inner_json::<Record>(n, "data") else {
                return Ok(Vec::new());
            };
            let ws_id = workspace_for_database(tx, &rec.database_id)?;
            let computed = computed_property_ids(tx, &rec.database_id)?;
            let filtered: BTreeMap<String, Value> = rec
                .values
                .into_iter()
                .filter(|(k, _)| !computed.contains(k))
                .collect();
            let trash_root: Option<String> = tx
                .query_row(
                    "SELECT root_id FROM record_trash_roots WHERE record_id=?1",
                    [&rec.id],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(vec![SyncOp::CreateRecord {
                workspace_id: ws_id,
                id: rec.id,
                database_id: rec.database_id,
                page_id: rec.page_id,
                title: rec.title,
                values: serde_json::to_value(filtered).unwrap_or(Value::Object(Map::new())),
                created_at: rec.created_at,
                updated_at: rec.updated_at,
                deleted_at: rec.deleted_at,
                trash_root,
            }])
        }
        (Some(o), Some(n)) => {
            let (Some(or), Some(nr)) = (
                parse_inner_json::<Record>(o, "data"),
                parse_inner_json::<Record>(n, "data"),
            ) else {
                return Ok(Vec::new());
            };
            let ws_id = workspace_for_database(tx, &nr.database_id)?;
            let computed = computed_property_ids(tx, &nr.database_id)?;
            let mut ops = Vec::new();
            if or.title != nr.title {
                ops.push(SyncOp::SetRecordField {
                    workspace_id: ws_id.clone(),
                    database_id: nr.database_id.clone(),
                    record_id: nr.id.clone(),
                    field: RecordField::Title,
                    value: Value::String(nr.title.clone()),
                });
            }
            if or.page_id != nr.page_id {
                ops.push(SyncOp::SetRecordField {
                    workspace_id: ws_id.clone(),
                    database_id: nr.database_id.clone(),
                    record_id: nr.id.clone(),
                    field: RecordField::PageId,
                    value: nr.page_id.clone().map(Value::String).unwrap_or(Value::Null),
                });
            }
            if or.deleted_at != nr.deleted_at {
                ops.push(SyncOp::SetRecordField {
                    workspace_id: ws_id.clone(),
                    database_id: nr.database_id.clone(),
                    record_id: nr.id.clone(),
                    field: RecordField::DeletedAt,
                    value: nr
                        .deleted_at
                        .clone()
                        .map(Value::String)
                        .unwrap_or(Value::Null),
                });
            }
            // Diff non-computed property values individually.
            let mut keys: HashSet<&str> = HashSet::new();
            for k in or.values.keys().chain(nr.values.keys()) {
                if !computed.contains(k) {
                    keys.insert(k.as_str());
                }
            }
            let mut sorted_keys: Vec<&str> = keys.into_iter().collect();
            sorted_keys.sort();
            for prop_id in sorted_keys {
                let ov = or.values.get(prop_id).unwrap_or(&Value::Null);
                let nv = nr.values.get(prop_id).unwrap_or(&Value::Null);
                if ov != nv {
                    ops.push(SyncOp::SetRecordValue {
                        workspace_id: ws_id.clone(),
                        database_id: nr.database_id.clone(),
                        record_id: nr.id.clone(),
                        property_id: prop_id.to_owned(),
                        value: nv.clone(),
                    });
                }
            }
            if !ops.is_empty() && or.updated_at != nr.updated_at {
                ops.push(SyncOp::SetRecordField {
                    workspace_id: ws_id,
                    database_id: nr.database_id,
                    record_id: nr.id,
                    field: RecordField::UpdatedAt,
                    value: Value::String(nr.updated_at),
                });
            }
            Ok(ops)
        }
        (Some(o), None) => {
            let record_id = str_field(o, "id").unwrap_or_default();
            let database_id = str_field(o, "database_id").unwrap_or_default();
            if record_id.is_empty() {
                return Ok(Vec::new());
            }
            let ws_id = workspace_for_database(tx, &database_id)?;
            Ok(vec![SyncOp::PurgeRecord {
                workspace_id: ws_id,
                database_id,
                record_id,
            }])
        }
        (None, None) => Ok(Vec::new()),
    }
}

fn diff_record_trash_root(
    tx: &Transaction<'_>,
    old: Option<&Value>,
    new: Option<&Value>,
) -> Result<Vec<SyncOp>> {
    if old == new {
        return Ok(Vec::new());
    }
    let rec_id = new
        .and_then(|v| str_field(v, "record_id"))
        .or_else(|| old.and_then(|v| str_field(v, "record_id")))
        .unwrap_or_default();
    if rec_id.is_empty() {
        return Ok(Vec::new());
    }
    let Some(database_id) = tx
        .query_row(
            "SELECT database_id FROM records WHERE id=?1",
            [&rec_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(Vec::new());
    };
    let ws_id = workspace_for_database(tx, &database_id)?;
    let root_val = new
        .and_then(|v| str_field(v, "root_id"))
        .map(Value::String)
        .unwrap_or(Value::Null);
    Ok(vec![SyncOp::SetRecordField {
        workspace_id: ws_id,
        database_id,
        record_id: rec_id,
        field: RecordField::TrashRoot,
        value: root_val,
    }])
}

fn diff_board_order(
    tx: &Transaction<'_>,
    old: Option<&Value>,
    new: Option<&Value>,
) -> Result<Vec<SyncOp>> {
    if old == new {
        return Ok(Vec::new());
    }
    match new {
        Some(n) => {
            let view_id = str_field(n, "view_id").unwrap_or_default();
            let record_id = str_field(n, "record_id").unwrap_or_default();
            let rank = str_field(n, "rank_hex")
                .and_then(|h| hex::decode(h).ok())
                .unwrap_or_default();
            let ws_id = workspace_for_record(tx, &record_id)?;
            Ok(vec![SyncOp::SetBoardOrder {
                workspace_id: ws_id,
                view_id,
                record_id,
                rank,
            }])
        }
        None => {
            let Some(o) = old else {
                return Ok(Vec::new());
            };
            let view_id = str_field(o, "view_id").unwrap_or_default();
            let record_id = str_field(o, "record_id").unwrap_or_default();
            let ws_id = workspace_for_record(tx, &record_id)?;
            Ok(vec![SyncOp::ClearBoardOrder {
                workspace_id: ws_id,
                view_id,
                record_id,
            }])
        }
    }
}

fn diff_comment_thread(old: Option<&Value>, new: Option<&Value>) -> Result<Vec<SyncOp>> {
    if old == new {
        return Ok(Vec::new());
    }
    match new {
        Some(n) => {
            let id = str_field(n, "id").unwrap_or_default();
            let workspace_id = str_field(n, "workspace_id").unwrap_or_default();
            let page_id = str_field(n, "page_id").unwrap_or_default();
            let anchor = str_field(n, "anchor")
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or(Value::Null);
            let resolved = n.get("resolved").and_then(Value::as_i64).unwrap_or(0) != 0;
            let orphaned = n.get("orphaned").and_then(Value::as_i64).unwrap_or(0) != 0;
            let created_at = str_field(n, "created_at").unwrap_or_default();
            Ok(vec![SyncOp::UpsertCommentThread {
                workspace_id,
                id,
                page_id,
                anchor,
                resolved,
                orphaned,
                created_at,
            }])
        }
        None => {
            let Some(o) = old else {
                return Ok(Vec::new());
            };
            Ok(vec![SyncOp::DeleteCommentThread {
                workspace_id: str_field(o, "workspace_id").unwrap_or_default(),
                id: str_field(o, "id").unwrap_or_default(),
            }])
        }
    }
}

fn diff_comment_message(
    tx: &Transaction<'_>,
    old: Option<&Value>,
    new: Option<&Value>,
) -> Result<Vec<SyncOp>> {
    if old == new {
        return Ok(Vec::new());
    }
    match new {
        Some(n) => {
            let id = str_field(n, "id").unwrap_or_default();
            let thread_id = str_field(n, "thread_id").unwrap_or_default();
            let workspace_id = workspace_for_comment_thread(tx, &thread_id)?;
            Ok(vec![SyncOp::UpsertCommentMessage {
                workspace_id,
                id,
                thread_id,
                author: str_field(n, "author").unwrap_or_default(),
                body: str_field(n, "body").unwrap_or_default(),
                kind: str_field(n, "kind"),
                created_at: str_field(n, "created_at").unwrap_or_default(),
            }])
        }
        None => {
            let Some(o) = old else {
                return Ok(Vec::new());
            };
            let id = str_field(o, "id").unwrap_or_default();
            let thread_id = str_field(o, "thread_id").unwrap_or_default();
            let workspace_id = workspace_for_comment_thread(tx, &thread_id)?;
            Ok(vec![SyncOp::DeleteCommentMessage {
                workspace_id,
                id,
                thread_id,
            }])
        }
    }
}

fn diff_recording(old: Option<&Value>, new: Option<&Value>) -> Result<Vec<SyncOp>> {
    if old == new {
        return Ok(Vec::new());
    }
    match new {
        Some(n) => Ok(vec![SyncOp::UpsertRecording {
            workspace_id: str_field(n, "workspace_id").unwrap_or_default(),
            id: str_field(n, "id").unwrap_or_default(),
            page_id: str_field(n, "page_id").unwrap_or_default(),
            created_at: str_field(n, "created_at").unwrap_or_default(),
            duration_ms: n.get("duration_ms").and_then(Value::as_i64).unwrap_or(0),
            source: str_field(n, "source").unwrap_or_else(|| "mic_and_system".into()),
            status: str_field(n, "status").unwrap_or_else(|| "saved".into()),
            summary_applied: n
                .get("summary_applied")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                != 0,
        }]),
        None => {
            let Some(o) = old else {
                return Ok(Vec::new());
            };
            Ok(vec![SyncOp::DeleteRecording {
                workspace_id: str_field(o, "workspace_id").unwrap_or_default(),
                id: str_field(o, "id").unwrap_or_default(),
            }])
        }
    }
}

fn diff_transcript_segment(
    tx: &Transaction<'_>,
    old: Option<&Value>,
    new: Option<&Value>,
) -> Result<Vec<SyncOp>> {
    if old == new {
        return Ok(Vec::new());
    }
    match new {
        Some(n) => {
            let recording_id = str_field(n, "recording_id").unwrap_or_default();
            let workspace_id = workspace_for_recording(tx, &recording_id)?;
            Ok(vec![SyncOp::UpsertTranscriptSegment {
                workspace_id,
                id: str_field(n, "id").unwrap_or_default(),
                recording_id,
                sort_order: n.get("sort_order").and_then(Value::as_i64).unwrap_or(0),
                start_ms: n.get("start_ms").and_then(Value::as_i64).unwrap_or(0),
                end_ms: n.get("end_ms").and_then(Value::as_i64).unwrap_or(0),
                channel: n.get("channel").and_then(Value::as_i64).unwrap_or(0),
                text: str_field(n, "text").unwrap_or_default(),
            }])
        }
        None => {
            let Some(o) = old else {
                return Ok(Vec::new());
            };
            let recording_id = str_field(o, "recording_id").unwrap_or_default();
            let workspace_id = workspace_for_recording(tx, &recording_id)?;
            Ok(vec![SyncOp::DeleteTranscriptSegment {
                workspace_id,
                id: str_field(o, "id").unwrap_or_default(),
                recording_id,
            }])
        }
    }
}

fn diff_workspace_pref(old: Option<&Value>, new: Option<&Value>) -> Result<Vec<SyncOp>> {
    if old == new {
        return Ok(Vec::new());
    }
    match new {
        Some(n) => {
            let value = str_field(n, "value_json")
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or(Value::Null);
            Ok(vec![SyncOp::SetWorkspacePref {
                workspace_id: str_field(n, "workspace_id").unwrap_or_default(),
                key: str_field(n, "key").unwrap_or_default(),
                value,
                updated_at: str_field(n, "updated_at").unwrap_or_else(now),
            }])
        }
        None => {
            let Some(o) = old else {
                return Ok(Vec::new());
            };
            Ok(vec![SyncOp::DeleteWorkspacePref {
                workspace_id: str_field(o, "workspace_id").unwrap_or_default(),
                key: str_field(o, "key").unwrap_or_default(),
            }])
        }
    }
}

fn enqueue_local_op(
    tx: &Transaction<'_>,
    device_id: &str,
    clock: &mut Hlc,
    wall: u64,
    op: SyncOp,
) -> Result<()> {
    let hlc = clock.tick(wall);
    let hlc_str = hlc.encode();
    let (entity_kind, entity_id, field_key) = op.field_clock_key();
    let entity_key = op.outbox_entity_key();
    let workspace_id = op.workspace_id().to_owned();
    let tombstone = matches!(
        op,
        SyncOp::DeleteWorkspace { .. }
            | SyncOp::PurgePage { .. }
            | SyncOp::DeleteBlock { .. }
            | SyncOp::DeleteDatabase { .. }
            | SyncOp::DeleteProperty { .. }
            | SyncOp::DeleteView { .. }
            | SyncOp::PurgeRecord { .. }
            | SyncOp::ClearBoardOrder { .. }
            | SyncOp::DeleteCommentThread { .. }
            | SyncOp::DeleteCommentMessage { .. }
            | SyncOp::DeleteRecording { .. }
            | SyncOp::DeleteTranscriptSegment { .. }
            | SyncOp::DeleteWorkspacePref { .. }
    );

    // Read the prior HLC before this edit so receivers can distinguish causal updates from concurrent conflicts.
    let prior_hlc: Option<String> = tx
        .query_row(
            "SELECT hlc FROM sync_field_clock WHERE entity_kind=?1 AND entity_id=?2 AND field_key=?3",
            params![entity_kind, entity_id, field_key],
            |r| r.get(0),
        )
        .optional()?;
    // If coalescing an unsent local outbox edit, preserve its original base_hlc.
    let base_hlc: Option<String> = tx
        .query_row(
            "SELECT payload FROM sync_outbox WHERE entity_key=?1 ORDER BY local_seq ASC LIMIT 1",
            [&entity_key],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .optional()?
        .and_then(|bytes| serde_json::from_slice::<SyncEnvelope>(&bytes).ok())
        .map(|prev| prev.base_hlc)
        .unwrap_or(prior_hlc);

    tx.execute(
        "INSERT INTO sync_field_clock(entity_kind, entity_id, field_key, hlc, tombstone)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(entity_kind, entity_id, field_key) DO UPDATE
           SET hlc = excluded.hlc, tombstone = excluded.tombstone
           WHERE excluded.hlc >= sync_field_clock.hlc",
        params![
            entity_kind,
            entity_id,
            field_key,
            hlc_str,
            i64::from(tombstone)
        ],
    )?;

    // Register referenced cover/icon/image assets for background blob upload.
    for digest in op.referenced_assets() {
        tx.execute(
            "INSERT OR IGNORE INTO sync_blobs(digest, size_bytes, state, updated_at)
             VALUES (?1, 0, 'local_only', ?2)",
            params![digest, now()],
        )?;
    }

    let envelope = SyncEnvelope {
        op_id: new_id(),
        hlc,
        device_id: device_id.to_owned(),
        base_hlc,
        op,
    };
    let payload = serde_json::to_vec(&envelope)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

    // Coalesce repeated unsent writes to the same field/entity before upload.
    tx.execute(
        "DELETE FROM sync_outbox WHERE entity_key = ?1",
        [&entity_key],
    )?;
    tx.execute(
        "INSERT INTO sync_outbox(op_id, workspace_id, entity_key, hlc, payload)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![envelope.op_id, workspace_id, entity_key, hlc_str, payload],
    )?;
    Ok(())
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(ToOwned::to_owned)
}

fn parse_inner_json<T: serde::de::DeserializeOwned>(v: &Value, key: &str) -> Option<T> {
    v.get(key)
        .and_then(Value::as_str)
        .and_then(|s| serde_json::from_str(s).ok())
}

fn workspace_for_page(tx: &Transaction<'_>, page_id: &str) -> Result<String> {
    Ok(tx
        .query_row(
            "SELECT workspace_id FROM pages WHERE id=?1",
            [page_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

fn workspace_for_database(tx: &Transaction<'_>, database_id: &str) -> Result<String> {
    Ok(tx
        .query_row(
            "SELECT p.workspace_id FROM databases d JOIN pages p ON p.id=d.page_id WHERE d.id=?1",
            [database_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

fn workspace_for_record(tx: &Transaction<'_>, record_id: &str) -> Result<String> {
    Ok(tx
        .query_row(
            "SELECT p.workspace_id FROM records r JOIN databases d ON d.id=r.database_id JOIN pages p ON p.id=d.page_id WHERE r.id=?1",
            [record_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

fn workspace_for_comment_thread(tx: &Transaction<'_>, thread_id: &str) -> Result<String> {
    Ok(tx
        .query_row(
            "SELECT workspace_id FROM comment_threads WHERE id=?1",
            [thread_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

fn workspace_for_recording(tx: &Transaction<'_>, recording_id: &str) -> Result<String> {
    Ok(tx
        .query_row(
            "SELECT workspace_id FROM recordings WHERE id=?1",
            [recording_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

fn computed_property_ids(tx: &Transaction<'_>, database_id: &str) -> Result<HashSet<String>> {
    let raw: Option<String> = tx
        .query_row(
            "SELECT data FROM databases WHERE id=?1",
            [database_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(raw) = raw else {
        return Ok(HashSet::new());
    };
    let Ok(db) = serde_json::from_str::<Database>(&raw) else {
        return Ok(HashSet::new());
    };
    Ok(db
        .properties
        .into_iter()
        .filter(|p| matches!(p.kind, PropertyKind::Formula | PropertyKind::Rollup))
        .map(|p| p.id)
        .collect())
}
