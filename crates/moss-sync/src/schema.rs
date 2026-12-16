//! Local SQLite sync metadata tables and gated mutation-capture triggers.
//!
//! Triggers fire ONLY when `sync_capture_guard.active = 1`. When sync is disabled
//! or while remote operations are being applied, triggers short-circuit immediately.

use crate::hlc::{Hlc, new_device_id};
use rusqlite::{Connection, OptionalExtension, Result, params};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncStateRow {
    pub device_id: String,
    pub vault_id: Option<String>,
    pub relay_url: Option<String>,
    pub enabled: bool,
    pub last_hlc: Hlc,
    pub last_server_seq: i64,
    pub last_snapshot_seq: i64,
    pub key_fingerprint: Option<String>,
}

/// Install all sync tables and gated capture triggers idempotently.
pub fn install_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_state (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            device_id TEXT NOT NULL,
            vault_id TEXT,
            relay_url TEXT,
            enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
            last_hlc TEXT NOT NULL,
            last_server_seq INTEGER NOT NULL DEFAULT 0,
            last_snapshot_seq INTEGER NOT NULL DEFAULT 0,
            key_fingerprint TEXT
        );

        CREATE TABLE IF NOT EXISTS sync_capture_guard (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            active INTEGER NOT NULL DEFAULT 0 CHECK (active IN (0, 1))
        );
        INSERT OR IGNORE INTO sync_capture_guard(id, active) VALUES (1, 0);

        CREATE TABLE IF NOT EXISTS sync_journal (
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            tbl TEXT NOT NULL,
            op TEXT NOT NULL CHECK (op IN ('I', 'U', 'D')),
            row_id TEXT NOT NULL,
            old_json TEXT,
            new_json TEXT
        );

        CREATE TABLE IF NOT EXISTS sync_field_clock (
            entity_kind TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            field_key TEXT NOT NULL,
            hlc TEXT NOT NULL,
            tombstone INTEGER NOT NULL DEFAULT 0 CHECK (tombstone IN (0, 1)),
            PRIMARY KEY (entity_kind, entity_id, field_key)
        );

        CREATE TABLE IF NOT EXISTS sync_outbox (
            local_seq INTEGER PRIMARY KEY AUTOINCREMENT,
            op_id TEXT NOT NULL UNIQUE,
            workspace_id TEXT NOT NULL,
            entity_key TEXT NOT NULL,
            hlc TEXT NOT NULL,
            payload BLOB NOT NULL
        );
        CREATE INDEX IF NOT EXISTS sync_outbox_entity ON sync_outbox(entity_key, local_seq);

        CREATE TABLE IF NOT EXISTS sync_blobs (
            digest TEXT PRIMARY KEY,
            size_bytes INTEGER NOT NULL DEFAULT 0,
            state TEXT NOT NULL CHECK (state IN ('local_only', 'uploading', 'synced', 'missing', 'downloading', 'error')),
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS sync_conflicts (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            page_id TEXT NOT NULL,
            block_id TEXT NOT NULL,
            losing_hlc TEXT NOT NULL,
            winning_hlc TEXT NOT NULL,
            losing_text TEXT NOT NULL,
            created_at TEXT NOT NULL,
            resolved INTEGER NOT NULL DEFAULT 0 CHECK (resolved IN (0, 1))
        );
        CREATE INDEX IF NOT EXISTS sync_conflicts_page ON sync_conflicts(workspace_id, page_id, resolved);",
    )?;

    // Ensure singleton sync_state row exists.
    let exists: Option<i64> = conn
        .query_row("SELECT 1 FROM sync_state WHERE id = 1", [], |r| r.get(0))
        .optional()?;
    if exists.is_none() {
        let dev_id = new_device_id();
        let zero = Hlc::zero(&dev_id).encode();
        conn.execute(
            "INSERT INTO sync_state(id, device_id, enabled, last_hlc, last_server_seq, last_snapshot_seq)
             VALUES (1, ?1, 0, ?2, 0, 0)",
            params![dev_id, zero],
        )?;
    }

    install_capture_triggers(conn)?;
    Ok(())
}

/// Enable or disable local capture triggers (e.g. off when sync is disabled or applying remote ops).
pub fn set_capture_active(conn: &Connection, active: bool) -> Result<()> {
    conn.execute(
        "UPDATE sync_capture_guard SET active = ?1 WHERE id = 1",
        [i64::from(active)],
    )?;
    Ok(())
}

/// Read the singleton `sync_state` row.
pub fn load_sync_state(conn: &Connection) -> Result<SyncStateRow> {
    conn.query_row(
        "SELECT device_id, vault_id, relay_url, enabled, last_hlc, last_server_seq, last_snapshot_seq, key_fingerprint
         FROM sync_state WHERE id = 1",
        [],
        |r| {
            let device_id: String = r.get(0)?;
            let last_hlc_raw: String = r.get(4)?;
            let last_hlc = last_hlc_raw
                .parse::<Hlc>()
                .unwrap_or_else(|_| Hlc::zero(&device_id));
            Ok(SyncStateRow {
                device_id,
                vault_id: r.get(1)?,
                relay_url: r.get(2)?,
                enabled: r.get::<_, i64>(3)? != 0,
                last_hlc,
                last_server_seq: r.get(5)?,
                last_snapshot_seq: r.get(6)?,
                key_fingerprint: r.get(7)?,
            })
        },
    )
}

/// Configure and activate sync metadata for a paired vault.
pub fn configure_vault(
    conn: &Connection,
    vault_id: &str,
    relay_url: &str,
    key_fingerprint: &str,
    enabled: bool,
) -> Result<()> {
    conn.execute(
        "UPDATE sync_state
         SET vault_id = ?1, relay_url = ?2, key_fingerprint = ?3, enabled = ?4
         WHERE id = 1",
        params![vault_id, relay_url, key_fingerprint, i64::from(enabled)],
    )?;
    set_capture_active(conn, enabled)?;
    Ok(())
}

fn install_capture_triggers(conn: &Connection) -> Result<()> {
    let guard = "WHEN (SELECT active FROM sync_capture_guard WHERE id = 1) = 1";
    let sql = format!(
        r#"
        -- workspaces
        CREATE TRIGGER IF NOT EXISTS moss_sync_workspaces_i AFTER INSERT ON workspaces {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('workspaces', 'I', NEW.id, NULL, json_object('id', NEW.id, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_workspaces_u AFTER UPDATE ON workspaces {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('workspaces', 'U', NEW.id,
                   json_object('id', OLD.id, 'data', OLD.data),
                   json_object('id', NEW.id, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_workspaces_d AFTER DELETE ON workspaces {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('workspaces', 'D', OLD.id, json_object('id', OLD.id, 'data', OLD.data), NULL);
        END;

        -- pages
        CREATE TRIGGER IF NOT EXISTS moss_sync_pages_i AFTER INSERT ON pages {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('pages', 'I', NEW.id, NULL,
                   json_object('id', NEW.id, 'workspace_id', NEW.workspace_id, 'parent_id', NEW.parent_id,
                               'deleted_at', NEW.deleted_at, 'trash_root', NEW.trash_root, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_pages_u AFTER UPDATE ON pages {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('pages', 'U', NEW.id,
                   json_object('id', OLD.id, 'workspace_id', OLD.workspace_id, 'parent_id', OLD.parent_id,
                               'deleted_at', OLD.deleted_at, 'trash_root', OLD.trash_root, 'data', OLD.data),
                   json_object('id', NEW.id, 'workspace_id', NEW.workspace_id, 'parent_id', NEW.parent_id,
                               'deleted_at', NEW.deleted_at, 'trash_root', NEW.trash_root, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_pages_d AFTER DELETE ON pages {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('pages', 'D', OLD.id,
                   json_object('id', OLD.id, 'workspace_id', OLD.workspace_id, 'parent_id', OLD.parent_id,
                               'deleted_at', OLD.deleted_at, 'trash_root', OLD.trash_root, 'data', OLD.data),
                   NULL);
        END;

        -- blocks
        CREATE TRIGGER IF NOT EXISTS moss_sync_blocks_i AFTER INSERT ON blocks {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('blocks', 'I', NEW.id, NULL,
                   json_object('id', NEW.id, 'page_id', NEW.page_id, 'sort_order', NEW.sort_order,
                               'rank', NEW.rank, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_blocks_u AFTER UPDATE ON blocks {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('blocks', 'U', NEW.id,
                   json_object('id', OLD.id, 'page_id', OLD.page_id, 'sort_order', OLD.sort_order,
                               'rank', OLD.rank, 'data', OLD.data),
                   json_object('id', NEW.id, 'page_id', NEW.page_id, 'sort_order', NEW.sort_order,
                               'rank', NEW.rank, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_blocks_d AFTER DELETE ON blocks {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('blocks', 'D', OLD.id,
                   json_object('id', OLD.id, 'page_id', OLD.page_id, 'sort_order', OLD.sort_order,
                               'rank', OLD.rank, 'data', OLD.data),
                   NULL);
        END;

        -- databases
        CREATE TRIGGER IF NOT EXISTS moss_sync_databases_i AFTER INSERT ON databases {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('databases', 'I', NEW.id, NULL,
                   json_object('id', NEW.id, 'page_id', NEW.page_id, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_databases_u AFTER UPDATE ON databases {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('databases', 'U', NEW.id,
                   json_object('id', OLD.id, 'page_id', OLD.page_id, 'data', OLD.data),
                   json_object('id', NEW.id, 'page_id', NEW.page_id, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_databases_d AFTER DELETE ON databases {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('databases', 'D', OLD.id,
                   json_object('id', OLD.id, 'page_id', OLD.page_id, 'data', OLD.data),
                   NULL);
        END;

        -- records
        CREATE TRIGGER IF NOT EXISTS moss_sync_records_i AFTER INSERT ON records {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('records', 'I', NEW.id, NULL,
                   json_object('id', NEW.id, 'database_id', NEW.database_id, 'page_id', NEW.page_id,
                               'title', NEW.title, 'values_json', NEW.values_json,
                               'deleted_at', NEW.deleted_at, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_records_u AFTER UPDATE ON records {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('records', 'U', NEW.id,
                   json_object('id', OLD.id, 'database_id', OLD.database_id, 'page_id', OLD.page_id,
                               'title', OLD.title, 'values_json', OLD.values_json,
                               'deleted_at', OLD.deleted_at, 'data', OLD.data),
                   json_object('id', NEW.id, 'database_id', NEW.database_id, 'page_id', NEW.page_id,
                               'title', NEW.title, 'values_json', NEW.values_json,
                               'deleted_at', NEW.deleted_at, 'data', NEW.data));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_records_d AFTER DELETE ON records {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('records', 'D', OLD.id,
                   json_object('id', OLD.id, 'database_id', OLD.database_id, 'page_id', OLD.page_id,
                               'title', OLD.title, 'values_json', OLD.values_json,
                               'deleted_at', OLD.deleted_at, 'data', OLD.data),
                   NULL);
        END;

        -- record_trash_roots
        CREATE TRIGGER IF NOT EXISTS moss_sync_record_trash_roots_i AFTER INSERT ON record_trash_roots {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('record_trash_roots', 'I', NEW.record_id, NULL,
                   json_object('record_id', NEW.record_id, 'root_id', NEW.root_id));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_record_trash_roots_u AFTER UPDATE ON record_trash_roots {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('record_trash_roots', 'U', NEW.record_id,
                   json_object('record_id', OLD.record_id, 'root_id', OLD.root_id),
                   json_object('record_id', NEW.record_id, 'root_id', NEW.root_id));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_record_trash_roots_d AFTER DELETE ON record_trash_roots {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('record_trash_roots', 'D', OLD.record_id,
                   json_object('record_id', OLD.record_id, 'root_id', OLD.root_id),
                   NULL);
        END;

        -- board_record_order
        CREATE TRIGGER IF NOT EXISTS moss_sync_board_order_i AFTER INSERT ON board_record_order {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('board_record_order', 'I', NEW.view_id || ':' || NEW.record_id, NULL,
                   json_object('view_id', NEW.view_id, 'record_id', NEW.record_id, 'rank_hex', hex(NEW.rank)));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_board_order_u AFTER UPDATE ON board_record_order {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('board_record_order', 'U', NEW.view_id || ':' || NEW.record_id,
                   json_object('view_id', OLD.view_id, 'record_id', OLD.record_id, 'rank_hex', hex(OLD.rank)),
                   json_object('view_id', NEW.view_id, 'record_id', NEW.record_id, 'rank_hex', hex(NEW.rank)));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_board_order_d AFTER DELETE ON board_record_order {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('board_record_order', 'D', OLD.view_id || ':' || OLD.record_id,
                   json_object('view_id', OLD.view_id, 'record_id', OLD.record_id, 'rank_hex', hex(OLD.rank)),
                   NULL);
        END;

        -- comment_threads
        CREATE TRIGGER IF NOT EXISTS moss_sync_comment_threads_i AFTER INSERT ON comment_threads {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('comment_threads', 'I', NEW.id, NULL,
                   json_object('id', NEW.id, 'workspace_id', NEW.workspace_id, 'page_id', NEW.page_id,
                               'anchor', NEW.anchor, 'resolved', NEW.resolved, 'orphaned', NEW.orphaned,
                               'created_at', NEW.created_at));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_comment_threads_u AFTER UPDATE ON comment_threads {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('comment_threads', 'U', NEW.id,
                   json_object('id', OLD.id, 'workspace_id', OLD.workspace_id, 'page_id', OLD.page_id,
                               'anchor', OLD.anchor, 'resolved', OLD.resolved, 'orphaned', OLD.orphaned,
                               'created_at', OLD.created_at),
                   json_object('id', NEW.id, 'workspace_id', NEW.workspace_id, 'page_id', NEW.page_id,
                               'anchor', NEW.anchor, 'resolved', NEW.resolved, 'orphaned', NEW.orphaned,
                               'created_at', NEW.created_at));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_comment_threads_d AFTER DELETE ON comment_threads {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('comment_threads', 'D', OLD.id,
                   json_object('id', OLD.id, 'workspace_id', OLD.workspace_id, 'page_id', OLD.page_id,
                               'anchor', OLD.anchor, 'resolved', OLD.resolved, 'orphaned', OLD.orphaned,
                               'created_at', OLD.created_at),
                   NULL);
        END;

        -- comment_messages
        CREATE TRIGGER IF NOT EXISTS moss_sync_comment_messages_i AFTER INSERT ON comment_messages {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('comment_messages', 'I', NEW.id, NULL,
                   json_object('id', NEW.id, 'thread_id', NEW.thread_id, 'author', NEW.author,
                               'body', NEW.body, 'kind', NEW.kind, 'created_at', NEW.created_at));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_comment_messages_u AFTER UPDATE ON comment_messages {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('comment_messages', 'U', NEW.id,
                   json_object('id', OLD.id, 'thread_id', OLD.thread_id, 'author', OLD.author,
                               'body', OLD.body, 'kind', OLD.kind, 'created_at', OLD.created_at),
                   json_object('id', NEW.id, 'thread_id', NEW.thread_id, 'author', NEW.author,
                               'body', NEW.body, 'kind', NEW.kind, 'created_at', NEW.created_at));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_comment_messages_d AFTER DELETE ON comment_messages {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('comment_messages', 'D', OLD.id,
                   json_object('id', OLD.id, 'thread_id', OLD.thread_id, 'author', OLD.author,
                               'body', OLD.body, 'kind', OLD.kind, 'created_at', OLD.created_at),
                   NULL);
        END;

        -- recordings
        CREATE TRIGGER IF NOT EXISTS moss_sync_recordings_i AFTER INSERT ON recordings {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('recordings', 'I', NEW.id, NULL,
                   json_object('id', NEW.id, 'page_id', NEW.page_id, 'workspace_id', NEW.workspace_id,
                               'created_at', NEW.created_at, 'duration_ms', NEW.duration_ms,
                               'source', NEW.source, 'status', NEW.status, 'summary_applied', NEW.summary_applied));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_recordings_u AFTER UPDATE ON recordings {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('recordings', 'U', NEW.id,
                   json_object('id', OLD.id, 'page_id', OLD.page_id, 'workspace_id', OLD.workspace_id,
                               'created_at', OLD.created_at, 'duration_ms', OLD.duration_ms,
                               'source', OLD.source, 'status', OLD.status, 'summary_applied', OLD.summary_applied),
                   json_object('id', NEW.id, 'page_id', NEW.page_id, 'workspace_id', NEW.workspace_id,
                               'created_at', NEW.created_at, 'duration_ms', NEW.duration_ms,
                               'source', NEW.source, 'status', NEW.status, 'summary_applied', NEW.summary_applied));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_recordings_d AFTER DELETE ON recordings {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('recordings', 'D', OLD.id,
                   json_object('id', OLD.id, 'page_id', OLD.page_id, 'workspace_id', OLD.workspace_id,
                               'created_at', OLD.created_at, 'duration_ms', OLD.duration_ms,
                               'source', OLD.source, 'status', OLD.status, 'summary_applied', OLD.summary_applied),
                   NULL);
        END;

        -- transcript_segments
        CREATE TRIGGER IF NOT EXISTS moss_sync_transcript_segments_i AFTER INSERT ON transcript_segments {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('transcript_segments', 'I', NEW.id, NULL,
                   json_object('id', NEW.id, 'recording_id', NEW.recording_id, 'sort_order', NEW.sort_order,
                               'start_ms', NEW.start_ms, 'end_ms', NEW.end_ms,
                               'channel', NEW.channel, 'text', NEW.text));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_transcript_segments_u AFTER UPDATE ON transcript_segments {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('transcript_segments', 'U', NEW.id,
                   json_object('id', OLD.id, 'recording_id', OLD.recording_id, 'sort_order', OLD.sort_order,
                               'start_ms', OLD.start_ms, 'end_ms', OLD.end_ms,
                               'channel', OLD.channel, 'text', OLD.text),
                   json_object('id', NEW.id, 'recording_id', NEW.recording_id, 'sort_order', NEW.sort_order,
                               'start_ms', NEW.start_ms, 'end_ms', NEW.end_ms,
                               'channel', NEW.channel, 'text', NEW.text));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_transcript_segments_d AFTER DELETE ON transcript_segments {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('transcript_segments', 'D', OLD.id,
                   json_object('id', OLD.id, 'recording_id', OLD.recording_id, 'sort_order', OLD.sort_order,
                               'start_ms', OLD.start_ms, 'end_ms', OLD.end_ms,
                               'channel', OLD.channel, 'text', OLD.text),
                   NULL);
        END;

        -- workspace_prefs
        CREATE TRIGGER IF NOT EXISTS moss_sync_workspace_prefs_i AFTER INSERT ON workspace_prefs {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('workspace_prefs', 'I', NEW.workspace_id || ':' || NEW.key, NULL,
                   json_object('workspace_id', NEW.workspace_id, 'key', NEW.key,
                               'value_json', NEW.value_json, 'updated_at', NEW.updated_at));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_workspace_prefs_u AFTER UPDATE ON workspace_prefs {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('workspace_prefs', 'U', NEW.workspace_id || ':' || NEW.key,
                   json_object('workspace_id', OLD.workspace_id, 'key', OLD.key,
                               'value_json', OLD.value_json, 'updated_at', OLD.updated_at),
                   json_object('workspace_id', NEW.workspace_id, 'key', NEW.key,
                               'value_json', NEW.value_json, 'updated_at', NEW.updated_at));
        END;
        CREATE TRIGGER IF NOT EXISTS moss_sync_workspace_prefs_d AFTER DELETE ON workspace_prefs {guard}
        BEGIN
            INSERT INTO sync_journal(tbl, op, row_id, old_json, new_json)
            VALUES('workspace_prefs', 'D', OLD.workspace_id || ':' || OLD.key,
                   json_object('workspace_id', OLD.workspace_id, 'key', OLD.key,
                               'value_json', OLD.value_json, 'updated_at', OLD.updated_at),
                   NULL);
        END;
        "#
    );
    conn.execute_batch(&sql)
}
