//! Idempotent, deterministic LWW application of remote `SyncEnvelope`s into `moss-core`.
//!
//! Runs with `sync_capture_guard.active = 0` inside bounded `IMMEDIATE` transactions
//! (chunks of at most `MAX_APPLY_CHUNK` ops) so local UI reads/writes stay fast.

use crate::hlc::now_ms;
use crate::ops::{PageField, RecordField, SyncEnvelope, SyncOp};
use crate::schema::{load_sync_state, set_capture_active};
use moss_core::{
    Block, Database, Page, PageCover, PageKind, PageSettings, Record, Store, Workspace, new_id,
    now, sync_support,
};
use rusqlite::{OptionalExtension, Result, Transaction, TransactionBehavior, params};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

pub const MAX_APPLY_CHUNK: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplyStats {
    pub applied: usize,
    pub skipped_stale: usize,
    pub skipped_self: usize,
    pub conflicts_recorded: usize,
    pub missing_blobs_queued: usize,
}

/// Apply a batch of remote envelopes into `store`, updating local FTS5 and derived formulas.
pub fn apply_remote_ops(store: &mut Store, envelopes: &[SyncEnvelope]) -> Result<ApplyStats> {
    let mut stats = ApplyStats::default();
    if envelopes.is_empty() {
        return Ok(stats);
    }

    let assets_dir = store.cover_assets_dir();
    let conn = store.connection_mut();
    let was_active: bool = conn
        .query_row(
            "SELECT active FROM sync_capture_guard WHERE id = 1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        != 0;

    let result = (|| -> Result<()> {
        for chunk in envelopes.chunks(MAX_APPLY_CHUNK) {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            set_capture_active(&tx, false)?;
            let state = load_sync_state(&tx)?;
            let mut clock = state.last_hlc.clone();
            let wall = now_ms();

            let mut touched_pages: HashSet<String> = HashSet::new();
            let mut touched_blocks: HashSet<String> = HashSet::new();
            let mut touched_records: HashSet<String> = HashSet::new();
            let mut touched_transcripts: HashSet<String> = HashSet::new();

            for env in chunk {
                if env.device_id == state.device_id {
                    stats.skipped_self += 1;
                    continue;
                }
                let _ = clock.receive(&env.hlc, wall);

                let (entity_kind, entity_id, field_key) = env.op.field_clock_key();
                let incoming_hlc = env.hlc.encode();

                // Check entity-level tombstone first so deleted entities cannot be resurrected by stale field edits.
                if field_key != "*" {
                    let parent_tomb: Option<(String, i64)> = tx
                        .query_row(
                            "SELECT hlc, tombstone FROM sync_field_clock
                             WHERE entity_kind=?1 AND entity_id=?2 AND field_key='*'",
                            params![entity_kind, entity_id],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .optional()?;
                    if let Some((tomb_hlc, is_tomb)) = parent_tomb {
                        if is_tomb != 0 && incoming_hlc <= tomb_hlc {
                            stats.skipped_stale += 1;
                            continue;
                        }
                    }
                }

                // Check per-field clock.
                let existing_clock: Option<(String, i64)> = tx
                    .query_row(
                        "SELECT hlc, tombstone FROM sync_field_clock
                         WHERE entity_kind=?1 AND entity_id=?2 AND field_key=?3",
                        params![entity_kind, entity_id, field_key],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;

                if let Some((cur_hlc, _)) = &existing_clock {
                    if incoming_hlc <= *cur_hlc {
                        // Even when a concurrent remote block text loses, preserve it in sync_conflicts.
                        if let SyncOp::UpsertBlock {
                            workspace_id,
                            id,
                            page_id,
                            text,
                            ..
                        } = &env.op
                        {
                            if record_block_conflict_if_concurrent(
                                &tx,
                                &state.device_id,
                                workspace_id,
                                page_id,
                                id,
                                cur_hlc,
                                &incoming_hlc,
                                env.base_hlc.as_deref(),
                                text,
                                false,
                            )? {
                                stats.conflicts_recorded += 1;
                            }
                        }
                        stats.skipped_stale += 1;
                        continue;
                    }
                }

                // If remote block edit wins over an existing local block edit with different text,
                // save the local text into sync_conflicts before overwriting.
                if let (
                    Some((cur_hlc, _)),
                    SyncOp::UpsertBlock {
                        workspace_id,
                        id,
                        page_id,
                        text,
                        ..
                    },
                ) = (&existing_clock, &env.op)
                {
                    if record_block_conflict_if_concurrent(
                        &tx,
                        &state.device_id,
                        workspace_id,
                        page_id,
                        id,
                        &incoming_hlc,
                        cur_hlc,
                        env.base_hlc.as_deref(),
                        text,
                        true,
                    )? {
                        stats.conflicts_recorded += 1;
                    }
                }

                let applied = apply_single_op(
                    &tx,
                    &env.op,
                    &mut touched_pages,
                    &mut touched_blocks,
                    &mut touched_records,
                    &mut touched_transcripts,
                )?;
                if !applied {
                    stats.skipped_stale += 1;
                    continue;
                }

                let is_tombstone = matches!(
                    env.op,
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
                tx.execute(
                    "INSERT INTO sync_field_clock(entity_kind, entity_id, field_key, hlc, tombstone)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(entity_kind, entity_id, field_key) DO UPDATE
                       SET hlc = excluded.hlc, tombstone = excluded.tombstone",
                    params![
                        entity_kind,
                        entity_id,
                        field_key,
                        incoming_hlc,
                        i64::from(is_tombstone)
                    ],
                )?;

                // Track any missing image assets referenced by this remote op.
                for digest in env.op.referenced_assets() {
                    let exists_on_disk = assets_dir
                        .as_ref()
                        .is_some_and(|dir| dir.join(&digest).is_file());
                    if !exists_on_disk {
                        let inserted = tx.execute(
                            "INSERT OR IGNORE INTO sync_blobs(digest, size_bytes, state, updated_at)
                             VALUES (?1, 0, 'missing', ?2)",
                            params![digest, now()],
                        )?;
                        if inserted > 0 {
                            stats.missing_blobs_queued += 1;
                        }
                    }
                }

                stats.applied += 1;
            }

            // Refresh local FTS5 and derived formula/rollup values for touched entities.
            refresh_derived_local_state(
                &tx,
                &touched_pages,
                &touched_blocks,
                &touched_records,
                &touched_transcripts,
            )?;

            tx.execute(
                "UPDATE sync_state SET last_hlc = ?1 WHERE id = 1",
                [clock.encode()],
            )?;
            set_capture_active(&tx, was_active)?;
            tx.commit()?;
        }
        Ok(())
    })();

    if result.is_err() {
        let _ = set_capture_active(conn, was_active);
    }
    result?;
    Ok(stats)
}

#[allow(clippy::too_many_arguments)]
fn record_block_conflict_if_concurrent(
    tx: &Transaction<'_>,
    local_device_id: &str,
    workspace_id: &str,
    page_id: &str,
    block_id: &str,
    winning_hlc: &str,
    losing_hlc: &str,
    remote_base_hlc: Option<&str>,
    remote_text: &str,
    remote_won: bool,
) -> Result<bool> {
    // Only record a conflict when the local device authored one side, texts differ,
    // and the remote edit did NOT causally build on top of the local HLC.
    let current_block: Option<Block> = tx
        .query_row("SELECT data FROM blocks WHERE id=?1", [block_id], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .and_then(|raw| serde_json::from_str(&raw).ok());
    let Some(local_block) = current_block else {
        return Ok(false);
    };
    if local_block.text == remote_text {
        return Ok(false);
    }
    let local_side_hlc = if remote_won { losing_hlc } else { winning_hlc };
    let local_authored = local_side_hlc.ends_with(local_device_id);
    if !local_authored {
        return Ok(false);
    }
    // If remote_base_hlc matches our local HLC, remote saw our edit first (clean fast-forward).
    if remote_base_hlc == Some(local_side_hlc) {
        return Ok(false);
    }

    let losing_text = if remote_won {
        local_block.text.as_str()
    } else {
        remote_text
    };
    tx.execute(
        "INSERT INTO sync_conflicts(id, workspace_id, page_id, block_id, losing_hlc, winning_hlc, losing_text, created_at, resolved)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
        params![
            new_id(),
            workspace_id,
            page_id,
            block_id,
            losing_hlc,
            winning_hlc,
            losing_text,
            now(),
        ],
    )?;
    Ok(true)
}

fn apply_single_op(
    tx: &Transaction<'_>,
    op: &SyncOp,
    touched_pages: &mut HashSet<String>,
    touched_blocks: &mut HashSet<String>,
    touched_records: &mut HashSet<String>,
    touched_transcripts: &mut HashSet<String>,
) -> Result<bool> {
    match op {
        SyncOp::UpsertWorkspace {
            id,
            name,
            icon,
            created_at,
        } => {
            let ws = Workspace {
                id: id.clone(),
                name: name.clone(),
                icon: icon.clone(),
                created_at: created_at.clone(),
            };
            let raw = encode_json(&ws)?;
            tx.execute(
                "INSERT INTO workspaces(id, data) VALUES (?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET data = excluded.data",
                params![id, raw],
            )?;
            Ok(true)
        }
        SyncOp::DeleteWorkspace { id } => {
            tx.execute("DELETE FROM workspaces WHERE id=?1", [id])?;
            Ok(true)
        }
        SyncOp::CreatePage {
            id,
            workspace_id,
            parent_id,
            title,
            icon,
            cover,
            kind,
            created_at,
            sidebar_order,
            updated_at,
            deleted_at,
            trash_root,
            settings,
        } => {
            if !exists(tx, "workspaces", "id", workspace_id)? {
                return Ok(false);
            }
            let valid_parent = match parent_id {
                Some(pid) if exists(tx, "pages", "id", pid)? => Some(pid.clone()),
                _ => None,
            };
            let cover_parsed: Option<PageCover> = cover
                .as_ref()
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            let settings_parsed: PageSettings =
                serde_json::from_value(settings.clone()).unwrap_or_default();
            let page = Page {
                id: id.clone(),
                workspace_id: workspace_id.clone(),
                parent_id: valid_parent.clone(),
                title: title.clone(),
                icon: icon.clone(),
                cover: cover_parsed,
                kind: *kind,
                created_at: created_at.clone(),
                sidebar_order: sidebar_order.clone(),
                updated_at: updated_at.clone(),
                deleted_at: deleted_at.clone(),
                settings: settings_parsed,
            };
            let raw = encode_json(&page)?;
            tx.execute(
                "INSERT INTO pages(id, workspace_id, parent_id, deleted_at, trash_root, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO NOTHING",
                params![id, workspace_id, valid_parent, deleted_at, trash_root, raw],
            )?;
            touched_pages.insert(id.clone());
            Ok(true)
        }
        SyncOp::SetPageField {
            page_id,
            field,
            value,
            ..
        } => {
            let row: Option<(String, Option<String>)> = tx
                .query_row(
                    "SELECT data, trash_root FROM pages WHERE id=?1",
                    [page_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((raw, mut trash_root)) = row else {
                return Ok(false);
            };
            let mut page: Page = decode_json(&raw)?;
            match field {
                PageField::Title => {
                    if let Some(s) = value.as_str() {
                        page.title = s.to_owned();
                    }
                }
                PageField::Icon => {
                    if let Some(s) = value.as_str() {
                        page.icon = s.to_owned();
                    }
                }
                PageField::Cover => {
                    page.cover = if value.is_null() {
                        None
                    } else {
                        serde_json::from_value(value.clone()).ok()
                    };
                }
                PageField::ParentId => {
                    let next_parent = value.as_str().map(ToOwned::to_owned);
                    if let Some(pid) = &next_parent {
                        if pid == page_id || !exists(tx, "pages", "id", pid)? {
                            return Ok(false);
                        }
                    }
                    page.parent_id = next_parent;
                }
                PageField::SidebarOrder => {
                    page.sidebar_order = value.as_str().map(ToOwned::to_owned);
                }
                PageField::Settings => {
                    if let Ok(s) = serde_json::from_value(value.clone()) {
                        page.settings = s;
                    }
                }
                PageField::Kind => {
                    if let Ok(k) = serde_json::from_value::<PageKind>(value.clone()) {
                        page.kind = k;
                    }
                }
                PageField::DeletedAt => {
                    page.deleted_at = value.as_str().map(ToOwned::to_owned);
                }
                PageField::TrashRoot => {
                    trash_root = value.as_str().map(ToOwned::to_owned);
                }
                PageField::UpdatedAt => {
                    if let Some(s) = value.as_str() {
                        page.updated_at = s.to_owned();
                    }
                }
            }
            tx.execute(
                "UPDATE pages SET parent_id=?1, deleted_at=?2, trash_root=?3, data=?4 WHERE id=?5",
                params![
                    page.parent_id,
                    page.deleted_at,
                    trash_root,
                    encode_json(&page)?,
                    page_id
                ],
            )?;
            touched_pages.insert(page_id.clone());
            Ok(true)
        }
        SyncOp::PurgePage { page_id, .. } => {
            tx.execute("DELETE FROM pages WHERE id=?1", [page_id])?;
            Ok(true)
        }
        SyncOp::UpsertBlock {
            id,
            page_id,
            kind,
            text,
            checked,
            depth,
            sort_order,
            rank,
            config,
            ..
        } => {
            if !exists(tx, "pages", "id", page_id)? {
                return Ok(false);
            }
            let block = Block {
                id: id.clone(),
                page_id: page_id.clone(),
                kind: *kind,
                text: text.clone(),
                checked: *checked,
                depth: *depth,
                sort_order: *sort_order,
                config: config.clone(),
            };
            let effective_rank = if moss_core::block_rank::is_valid_rank(rank) {
                rank.clone()
            } else {
                moss_core::block_rank::between(None, None)
            };
            let raw = encode_json(&block)?;
            tx.execute(
                "INSERT INTO blocks(id, page_id, sort_order, rank, data)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET
                   page_id = excluded.page_id,
                   sort_order = excluded.sort_order,
                   rank = excluded.rank,
                   data = excluded.data",
                params![id, page_id, sort_order, effective_rank, raw],
            )?;
            touched_blocks.insert(id.clone());
            Ok(true)
        }
        SyncOp::MoveBlock {
            id,
            page_id,
            sort_order,
            rank,
            ..
        } => {
            let existing: Option<String> = tx
                .query_row("SELECT data FROM blocks WHERE id=?1", [id], |r| r.get(0))
                .optional()?;
            let Some(raw) = existing else {
                return Ok(false);
            };
            let mut block: Block = decode_json(&raw)?;
            block.page_id = page_id.clone();
            block.sort_order = *sort_order;
            tx.execute(
                "UPDATE blocks SET page_id=?1, sort_order=?2, rank=?3, data=?4 WHERE id=?5",
                params![page_id, sort_order, rank, encode_json(&block)?, id],
            )?;
            Ok(true)
        }
        SyncOp::DeleteBlock { id, .. } => {
            tx.execute("DELETE FROM blocks WHERE id=?1", [id])?;
            Ok(true)
        }
        SyncOp::CreateDatabase {
            id, page_id, name, ..
        } => {
            if !exists(tx, "pages", "id", page_id)? {
                return Ok(false);
            }
            let db = Database {
                id: id.clone(),
                page_id: page_id.clone(),
                name: name.clone(),
                properties: Vec::new(),
                views: Vec::new(),
            };
            tx.execute(
                "INSERT INTO databases(id, page_id, data) VALUES (?1, ?2, ?3)
                 ON CONFLICT(id) DO NOTHING",
                params![id, page_id, encode_json(&db)?],
            )?;
            Ok(true)
        }
        SyncOp::SetDatabaseName {
            database_id, name, ..
        } => {
            let Some(mut db) = load_database(tx, database_id)? else {
                return Ok(false);
            };
            db.name = name.clone();
            save_database_raw(tx, &db)?;
            Ok(true)
        }
        SyncOp::UpsertProperty {
            database_id,
            property,
            order_index,
            ..
        } => {
            let Some(mut db) = load_database(tx, database_id)? else {
                return Ok(false);
            };
            if let Some(pos) = db.properties.iter().position(|p| p.id == property.id) {
                db.properties.remove(pos);
            }
            let insert_at = (*order_index).min(db.properties.len());
            db.properties.insert(insert_at, property.clone());
            save_database_raw(tx, &db)?;
            Ok(true)
        }
        SyncOp::DeleteProperty {
            database_id,
            property_id,
            ..
        } => {
            let Some(mut db) = load_database(tx, database_id)? else {
                return Ok(false);
            };
            db.properties.retain(|p| p.id != *property_id);
            save_database_raw(tx, &db)?;
            Ok(true)
        }
        SyncOp::UpsertView {
            database_id,
            view,
            order_index,
            ..
        } => {
            let Some(mut db) = load_database(tx, database_id)? else {
                return Ok(false);
            };
            if let Some(pos) = db.views.iter().position(|v| v.id == view.id) {
                db.views.remove(pos);
            }
            let insert_at = (*order_index).min(db.views.len());
            db.views.insert(insert_at, view.clone());
            save_database_raw(tx, &db)?;
            Ok(true)
        }
        SyncOp::DeleteView {
            database_id,
            view_id,
            ..
        } => {
            let Some(mut db) = load_database(tx, database_id)? else {
                return Ok(false);
            };
            db.views.retain(|v| v.id != *view_id);
            save_database_raw(tx, &db)?;
            Ok(true)
        }
        SyncOp::DeleteDatabase { database_id, .. } => {
            tx.execute("DELETE FROM databases WHERE id=?1", [database_id])?;
            Ok(true)
        }
        SyncOp::CreateRecord {
            id,
            database_id,
            page_id,
            title,
            values,
            created_at,
            updated_at,
            deleted_at,
            trash_root,
            ..
        } => {
            if !exists(tx, "databases", "id", database_id)? {
                return Ok(false);
            }
            let valid_page = match page_id {
                Some(pid) if exists(tx, "pages", "id", pid)? => Some(pid.clone()),
                _ => None,
            };
            let values_map: BTreeMap<String, Value> =
                serde_json::from_value(values.clone()).unwrap_or_default();
            let rec = Record {
                id: id.clone(),
                database_id: database_id.clone(),
                page_id: valid_page.clone(),
                title: title.clone(),
                values: values_map,
                created_at: created_at.clone(),
                updated_at: updated_at.clone(),
                deleted_at: deleted_at.clone(),
            };
            let values_json = encode_json(&rec.values)?;
            tx.execute(
                "INSERT INTO records(id, database_id, page_id, title, values_json, deleted_at, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO NOTHING",
                params![
                    rec.id,
                    rec.database_id,
                    valid_page,
                    rec.title,
                    values_json,
                    rec.deleted_at,
                    encode_json(&rec)?
                ],
            )?;
            if let Some(root_id) = trash_root {
                tx.execute(
                    "INSERT INTO record_trash_roots(record_id, root_id) VALUES (?1, ?2)
                     ON CONFLICT(record_id) DO UPDATE SET root_id = excluded.root_id",
                    params![rec.id, root_id],
                )?;
            }
            touched_records.insert(id.clone());
            Ok(true)
        }
        SyncOp::SetRecordField {
            record_id,
            field,
            value,
            ..
        } => {
            let raw: Option<String> = tx
                .query_row("SELECT data FROM records WHERE id=?1", [record_id], |r| {
                    r.get(0)
                })
                .optional()?;
            let Some(raw) = raw else {
                return Ok(false);
            };
            let mut rec: Record = decode_json(&raw)?;
            match field {
                RecordField::Title => {
                    if let Some(s) = value.as_str() {
                        rec.title = s.to_owned();
                    }
                }
                RecordField::PageId => {
                    let next = value.as_str().map(ToOwned::to_owned);
                    if let Some(pid) = &next {
                        if !exists(tx, "pages", "id", pid)? {
                            return Ok(false);
                        }
                    }
                    rec.page_id = next;
                }
                RecordField::DeletedAt => {
                    rec.deleted_at = value.as_str().map(ToOwned::to_owned);
                }
                RecordField::TrashRoot => {
                    if let Some(root_id) = value.as_str() {
                        tx.execute(
                            "INSERT INTO record_trash_roots(record_id, root_id) VALUES (?1, ?2)
                             ON CONFLICT(record_id) DO UPDATE SET root_id = excluded.root_id",
                            params![record_id, root_id],
                        )?;
                    } else {
                        tx.execute(
                            "DELETE FROM record_trash_roots WHERE record_id=?1",
                            [record_id],
                        )?;
                    }
                    return Ok(true);
                }
                RecordField::UpdatedAt => {
                    if let Some(s) = value.as_str() {
                        rec.updated_at = s.to_owned();
                    }
                }
            }
            tx.execute(
                "UPDATE records SET page_id=?1, title=?2, deleted_at=?3, data=?4 WHERE id=?5",
                params![
                    rec.page_id,
                    rec.title,
                    rec.deleted_at,
                    encode_json(&rec)?,
                    record_id
                ],
            )?;
            touched_records.insert(record_id.clone());
            Ok(true)
        }
        SyncOp::SetRecordValue {
            record_id,
            property_id,
            value,
            ..
        } => {
            let raw: Option<String> = tx
                .query_row("SELECT data FROM records WHERE id=?1", [record_id], |r| {
                    r.get(0)
                })
                .optional()?;
            let Some(raw) = raw else {
                return Ok(false);
            };
            let mut rec: Record = decode_json(&raw)?;
            if value.is_null() {
                rec.values.remove(property_id);
            } else {
                rec.values.insert(property_id.clone(), value.clone());
            }
            let values_json = encode_json(&rec.values)?;
            tx.execute(
                "UPDATE records SET values_json=?1, data=?2 WHERE id=?3",
                params![values_json, encode_json(&rec)?, record_id],
            )?;
            touched_records.insert(record_id.clone());
            Ok(true)
        }
        SyncOp::PurgeRecord { record_id, .. } => {
            tx.execute("DELETE FROM records WHERE id=?1", [record_id])?;
            Ok(true)
        }
        SyncOp::SetBoardOrder {
            view_id,
            record_id,
            rank,
            ..
        } => {
            if !exists(tx, "records", "id", record_id)? {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO board_record_order(view_id, record_id, rank) VALUES (?1, ?2, ?3)
                 ON CONFLICT(view_id, record_id) DO UPDATE SET rank = excluded.rank",
                params![view_id, record_id, rank],
            )?;
            Ok(true)
        }
        SyncOp::ClearBoardOrder {
            view_id, record_id, ..
        } => {
            tx.execute(
                "DELETE FROM board_record_order WHERE view_id=?1 AND record_id=?2",
                params![view_id, record_id],
            )?;
            Ok(true)
        }
        SyncOp::UpsertCommentThread {
            workspace_id,
            id,
            page_id,
            anchor,
            resolved,
            orphaned,
            created_at,
        } => {
            if !exists(tx, "pages", "id", page_id)? {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO comment_threads(id, workspace_id, page_id, anchor, resolved, orphaned, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET
                   anchor = excluded.anchor,
                   resolved = excluded.resolved,
                   orphaned = excluded.orphaned",
                params![
                    id,
                    workspace_id,
                    page_id,
                    encode_json(anchor)?,
                    i64::from(*resolved),
                    i64::from(*orphaned),
                    created_at
                ],
            )?;
            Ok(true)
        }
        SyncOp::DeleteCommentThread { id, .. } => {
            tx.execute("DELETE FROM comment_threads WHERE id=?1", [id])?;
            Ok(true)
        }
        SyncOp::UpsertCommentMessage {
            id,
            thread_id,
            author,
            body,
            kind,
            created_at,
            ..
        } => {
            if !exists(tx, "comment_threads", "id", thread_id)? {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO comment_messages(id, thread_id, author, body, kind, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET
                   author = excluded.author,
                   body = excluded.body,
                   kind = excluded.kind",
                params![id, thread_id, author, body, kind, created_at],
            )?;
            Ok(true)
        }
        SyncOp::DeleteCommentMessage { id, .. } => {
            tx.execute("DELETE FROM comment_messages WHERE id=?1", [id])?;
            Ok(true)
        }
        SyncOp::UpsertRecording {
            workspace_id,
            id,
            page_id,
            created_at,
            duration_ms,
            source,
            status,
            summary_applied,
        } => {
            if !exists(tx, "pages", "id", page_id)? {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO recordings(id, page_id, workspace_id, created_at, duration_ms, source, status, summary_applied)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                   duration_ms = excluded.duration_ms,
                   source = excluded.source,
                   status = excluded.status,
                   summary_applied = excluded.summary_applied",
                params![
                    id,
                    page_id,
                    workspace_id,
                    created_at,
                    duration_ms,
                    source,
                    status,
                    i64::from(*summary_applied)
                ],
            )?;
            Ok(true)
        }
        SyncOp::DeleteRecording { id, .. } => {
            tx.execute("DELETE FROM recordings WHERE id=?1", [id])?;
            Ok(true)
        }
        SyncOp::UpsertTranscriptSegment {
            id,
            recording_id,
            sort_order,
            start_ms,
            end_ms,
            channel,
            text,
            ..
        } => {
            if !exists(tx, "recordings", "id", recording_id)? {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO transcript_segments(id, recording_id, sort_order, start_ms, end_ms, channel, text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET
                   sort_order = excluded.sort_order,
                   start_ms = excluded.start_ms,
                   end_ms = excluded.end_ms,
                   channel = excluded.channel,
                   text = excluded.text",
                params![id, recording_id, sort_order, start_ms, end_ms, channel, text],
            )?;
            touched_transcripts.insert(id.clone());
            Ok(true)
        }
        SyncOp::DeleteTranscriptSegment { id, .. } => {
            tx.execute("DELETE FROM transcript_segments WHERE id=?1", [id])?;
            Ok(true)
        }
        SyncOp::SetWorkspacePref {
            workspace_id,
            key,
            value,
            updated_at,
        } => {
            if !exists(tx, "workspaces", "id", workspace_id)? {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO workspace_prefs(workspace_id, key, value_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(workspace_id, key) DO UPDATE SET
                   value_json = excluded.value_json,
                   updated_at = excluded.updated_at",
                params![workspace_id, key, encode_json(value)?, updated_at],
            )?;
            Ok(true)
        }
        SyncOp::DeleteWorkspacePref { workspace_id, key } => {
            tx.execute(
                "DELETE FROM workspace_prefs WHERE workspace_id=?1 AND key=?2",
                params![workspace_id, key],
            )?;
            Ok(true)
        }
    }
}

fn refresh_derived_local_state(
    tx: &Transaction<'_>,
    touched_pages: &HashSet<String>,
    touched_blocks: &HashSet<String>,
    touched_records: &HashSet<String>,
    touched_transcripts: &HashSet<String>,
) -> Result<()> {
    for page_id in touched_pages {
        if let Some(page) = sync_support::get_page_tx(tx, page_id)? {
            if page.deleted_at.is_none() {
                sync_support::index_search_entry(
                    tx,
                    &format!("page:{page_id}"),
                    &page,
                    &page.title,
                )?;
            } else {
                sync_support::remove_search_entry(tx, &format!("page:{page_id}"))?;
            }
        }
    }
    for block_id in touched_blocks {
        let row: Option<(String, String)> = tx
            .query_row(
                "SELECT page_id, data FROM blocks WHERE id=?1",
                [block_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((page_id, raw)) = row {
            if let (Ok(block), Some(page)) = (
                serde_json::from_str::<Block>(&raw),
                sync_support::get_page_tx(tx, &page_id)?,
            ) {
                if page.deleted_at.is_none() {
                    sync_support::index_search_entry(
                        tx,
                        &format!("block:{block_id}"),
                        &page,
                        &format!("{} {}", block.text, block.config),
                    )?;
                }
            }
        }
    }
    let mut calc_ids = Vec::new();
    for record_id in touched_records {
        let row: Option<(String, Option<String>, String, String, Option<String>)> = tx
            .query_row(
                "SELECT database_id, page_id, title, values_json, deleted_at FROM records WHERE id=?1",
                [record_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        if let Some((db_id, page_id, title, values_json, deleted_at)) = row {
            if deleted_at.is_none() {
                let target_page_id = match page_id {
                    Some(pid) => Some(pid),
                    None => tx
                        .query_row("SELECT page_id FROM databases WHERE id=?1", [&db_id], |r| {
                            r.get::<_, String>(0)
                        })
                        .optional()?,
                };
                if let Some(pid) = target_page_id {
                    if let Some(page) = sync_support::get_page_tx(tx, &pid)? {
                        sync_support::index_search_entry(
                            tx,
                            &format!("record:{record_id}"),
                            &page,
                            &format!("{title} {values_json}"),
                        )?;
                    }
                }
                calc_ids.push(record_id.clone());
            } else {
                sync_support::remove_search_entry(tx, &format!("record:{record_id}"))?;
            }
        }
    }
    if !calc_ids.is_empty() {
        calc_ids.sort();
        let _ = sync_support::refresh_calculations_tx(tx, &calc_ids);
    }
    for seg_id in touched_transcripts {
        let row: Option<(String, String)> = tx
            .query_row(
                "SELECT r.page_id, s.text FROM transcript_segments s JOIN recordings r ON r.id=s.recording_id WHERE s.id=?1",
                [seg_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((page_id, text)) = row {
            if let Some(page) = sync_support::get_page_tx(tx, &page_id)? {
                if page.deleted_at.is_none() {
                    sync_support::index_search_entry(
                        tx,
                        &format!("transcript:{seg_id}"),
                        &page,
                        &text,
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn exists(tx: &Transaction<'_>, tbl: &str, col: &str, id: &str) -> Result<bool> {
    let sql = format!("SELECT 1 FROM {tbl} WHERE {col}=?1 LIMIT 1");
    Ok(tx.query_row(&sql, [id], |_| Ok(())).optional()?.is_some())
}

fn load_database(tx: &Transaction<'_>, database_id: &str) -> Result<Option<Database>> {
    tx.query_row(
        "SELECT data FROM databases WHERE id=?1",
        [database_id],
        |r| r.get::<_, String>(0),
    )
    .optional()?
    .map(|raw| decode_json(&raw))
    .transpose()
}

fn save_database_raw(tx: &Transaction<'_>, db: &Database) -> Result<()> {
    tx.execute(
        "UPDATE databases SET data=?1 WHERE id=?2",
        params![encode_json(db)?, db.id],
    )?;
    Ok(())
}

fn encode_json<T: serde::Serialize>(val: &T) -> Result<String> {
    serde_json::to_string(val).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

fn decode_json<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T> {
    serde_json::from_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

/// Ensure unused Map import stays clean if needed later.
#[allow(dead_code)]
fn _empty_obj() -> Value {
    Value::Object(Map::new())
}
