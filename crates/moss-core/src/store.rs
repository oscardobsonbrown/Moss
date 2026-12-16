use crate::{
    Block, Database, FilterExpr, FilterOp, Page, PageKind, Record, RecordQuery, SearchHit,
    Workspace, new_id, now,
};
use crate::{schema, search};
use rusqlite::{
    Connection, OptionalExtension, Result, params, params_from_iter, types::Value as SqlValue,
};
use serde::{Serialize, de::DeserializeOwned};
use std::path::Path;

struct CachedDb {
    conn_handle: usize,
    database_id: String,
    change_count: u64,
    data_version: i64,
    db: Database,
    page_exists: bool,
    page_deleted: bool,
    page_is_database: bool,
}

thread_local! {
    static DB_CACHE: std::cell::RefCell<Option<CachedDb>> = const { std::cell::RefCell::new(None) };
}

fn clear_db_cache() {
    DB_CACHE.with(|c| {
        if let Ok(mut b) = c.try_borrow_mut() {
            *b = None;
        }
    });
}

pub struct Store {
    pub(crate) conn: Connection,
    pub(crate) history_actor: Option<crate::history::HistoryActor>,
    pub(crate) history_coalesce: bool,
}

impl Drop for Store {
    fn drop(&mut self) {
        clear_db_cache();
    }
}

pub(crate) fn invalid(message: &str) -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(message.to_owned())
}
pub(crate) fn encode<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}
pub(crate) fn decode_str<T: DeserializeOwned>(raw: &str) -> Result<T> {
    serde_json::from_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}
pub(crate) fn decode<T: DeserializeOwned>(raw: String) -> Result<T> {
    decode_str(&raw)
}
fn collect_json<T: DeserializeOwned>(
    stmt: &mut rusqlite::Statement<'_>,
    args: impl rusqlite::Params,
) -> Result<Vec<T>> {
    let mut rows = stmt.query(args)?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let raw = row.get_ref(0)?.as_str()?;
        out.push(decode_str(raw)?);
    }
    Ok(out)
}
fn nonempty(s: &str) -> Result<()> {
    if s.trim().is_empty() {
        Err(invalid("empty identifier or name"))
    } else {
        Ok(())
    }
}

fn validate_database_definition(db: &Database) -> Result<()> {
    nonempty(&db.id)?;
    let mut ids = std::collections::HashSet::new();
    for prop in &db.properties {
        nonempty(&prop.id)?;
        nonempty(&prop.name)?;
        if !ids.insert(&prop.id) {
            return Err(invalid("duplicate property"));
        }
    }
    let mut views = std::collections::HashSet::new();
    for view in &db.views {
        nonempty(&view.id)?;
        if !views.insert(&view.id) {
            return Err(invalid("duplicate view"));
        }
    }
    Ok(())
}

impl Store {
    /// Return a handle that can interrupt a running SQLite operation on this connection.
    pub fn interrupt_handle(&self) -> rusqlite::InterruptHandle {
        self.conn.get_interrupt_handle()
    }
    /// Count writes issued by this connection, including writes later rolled back.
    pub fn local_change_count(&self) -> u64 {
        self.conn.total_changes()
    }
    /// Detect commits made by other SQLite connections.
    pub fn external_data_version(&self) -> Result<i64> {
        self.conn
            .pragma_query_value(None, "data_version", |row| row.get(0))
    }
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        clear_db_cache();
        let conn = Connection::open(path)?;
        schema::init(&conn)?;
        Ok(Self {
            conn,
            history_actor: None,
            history_coalesce: true,
        })
    }
    /// Open an existing store for reads without schema changes or cleanup writes.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self> {
        clear_db_cache();
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.pragma_update(None, "query_only", true)?;
        Ok(Self {
            conn,
            history_actor: None,
            history_coalesce: true,
        })
    }
    pub fn in_memory() -> Result<Self> {
        clear_db_cache();
        let conn = Connection::open_in_memory()?;
        schema::init(&conn)?;
        Ok(Self {
            conn,
            history_actor: None,
            history_coalesce: true,
        })
    }
    pub(crate) fn with_cached_db<T>(
        &self,
        database_id: &str,
        f: impl FnOnce(&Database, bool, bool, bool) -> Result<T>,
    ) -> Result<Option<T>> {
        let conn_handle = unsafe { self.conn.handle() } as usize;
        let changes = self.conn.total_changes();
        let is_in_memory = self.conn.path().is_none_or(str::is_empty);
        let dv = if is_in_memory {
            0
        } else {
            self.external_data_version()?
        };
        let mut f = Some(f);
        let cached_res = DB_CACHE.with(|cell| {
            let borrow = cell.borrow();
            if let Some(c) = borrow.as_ref() {
                if c.conn_handle == conn_handle
                    && c.database_id == database_id
                    && c.change_count == changes
                    && c.data_version == dv
                {
                    let func = f.take().unwrap();
                    return Some(func(
                        &c.db,
                        c.page_exists,
                        c.page_deleted,
                        c.page_is_database,
                    ));
                }
            }
            None
        });
        if let Some(res) = cached_res {
            return res.map(Some);
        }
        let loaded = {
            let mut stmt = self.conn.prepare_cached(
                "SELECT d.data, p.id, p.deleted_at, json_extract(p.data,'$.kind') FROM databases d LEFT JOIN pages p ON p.id=d.page_id WHERE d.id=?1",
            )?;
            stmt.query_row([database_id], |r| {
                let db: Database = decode_str(r.get_ref(0)?.as_str()?)?;
                let page_exists = r.get_ref(1)?.as_str_or_null()?.is_some();
                let page_deleted = r.get_ref(2)?.as_str_or_null()?.is_some();
                let page_is_database = r.get_ref(3)?.as_str_or_null()? == Some("database");
                Ok(CachedDb {
                    conn_handle,
                    database_id: database_id.to_owned(),
                    change_count: changes,
                    data_version: dv,
                    db,
                    page_exists,
                    page_deleted,
                    page_is_database,
                })
            })
            .optional()?
        };
        let Some(entry) = loaded else {
            return Ok(None);
        };
        DB_CACHE.with(|cell| {
            *cell.borrow_mut() = Some(entry);
            let borrow = cell.borrow();
            let c = borrow.as_ref().unwrap();
            let func = f.take().unwrap();
            func(&c.db, c.page_exists, c.page_deleted, c.page_is_database).map(Some)
        })
    }
    pub fn list_workspaces(&self) -> Result<Vec<Workspace>> {
        collect_json(
            &mut self
                .conn
                .prepare("SELECT data FROM workspaces ORDER BY json_extract(data,'$.name'), id")?,
            [],
        )
    }
    pub fn create_workspace(&mut self, name: &str, icon: &str) -> Result<Workspace> {
        nonempty(name)?;
        if icon.starts_with(crate::CUSTOM_ICON_PREFIX) {
            let asset =
                crate::custom_icon_asset(icon).ok_or_else(|| invalid("invalid workspace icon"))?;
            self.read_cover_image(asset)?;
        }
        let w = Workspace {
            id: new_id(),
            name: name.into(),
            icon: icon.into(),
            created_at: now(),
        };
        self.conn.execute(
            "INSERT INTO workspaces(id,data) VALUES(?1,?2)",
            params![w.id, encode(&w)?],
        )?;
        Ok(w)
    }
    pub fn update_workspace(&mut self, id: &str, name: &str, icon: &str) -> Result<Workspace> {
        nonempty(id)?;
        let trimmed = name.trim();
        nonempty(trimmed)?;
        if icon.starts_with(crate::CUSTOM_ICON_PREFIX) {
            let asset =
                crate::custom_icon_asset(icon).ok_or_else(|| invalid("invalid workspace icon"))?;
            self.read_cover_image(asset)?;
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let existing: Workspace = tx
            .query_row("SELECT data FROM workspaces WHERE id=?1", [id], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
            .map(decode)
            .transpose()?
            .ok_or_else(|| invalid("workspace does not exist"))?;
        let updated = Workspace {
            id: existing.id,
            name: trimmed.into(),
            icon: icon.into(),
            created_at: existing.created_at,
        };
        tx.execute(
            "UPDATE workspaces SET data=?2 WHERE id=?1",
            params![updated.id, encode(&updated)?],
        )?;
        tx.commit()?;
        Ok(updated)
    }
    pub fn workspace_counts(&self, workspace_id: &str) -> Result<(u64, u64)> {
        nonempty(workspace_id)?;
        let (pages, databases): (i64, i64) = self.conn.query_row(
            "SELECT \
                COUNT(CASE WHEN json_extract(data,'$.kind') <> 'record' THEN 1 END), \
                COUNT(CASE WHEN json_extract(data,'$.kind') = 'database' THEN 1 END) \
             FROM pages WHERE workspace_id=?1",
            [workspace_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((pages.max(0) as u64, databases.max(0) as u64))
    }
    pub fn delete_workspace(&mut self, id: &str) -> Result<()> {
        nonempty(id)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let exists: bool = tx
            .query_row("SELECT 1 FROM workspaces WHERE id=?1", [id], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists {
            return Err(invalid("workspace does not exist"));
        }
        let total: i64 = tx.query_row("SELECT COUNT(*) FROM workspaces", [], |row| row.get(0))?;
        if total <= 1 {
            return Err(invalid("cannot delete the last workspace"));
        }

        let mut candidate_assets = std::collections::BTreeSet::new();
        {
            let mut stmt = tx.prepare(
                "SELECT json_extract(data,'$.cover.asset') FROM pages \
                 WHERE workspace_id=?1 AND json_extract(data,'$.cover.kind')='image'",
            )?;
            for digest in stmt.query_map([id], |row| row.get::<_, Option<String>>(0))? {
                if let Some(digest) = digest? {
                    candidate_assets.insert(digest);
                }
            }
        }
        {
            let mut stmt = tx.prepare(
                "SELECT json_extract(b.data,'$.config.asset') FROM blocks b \
                 JOIN pages p ON p.id=b.page_id \
                 WHERE p.workspace_id=?1 AND json_extract(b.data,'$.kind')='image'",
            )?;
            for digest in stmt.query_map([id], |row| row.get::<_, Option<String>>(0))? {
                if let Some(digest) = digest? {
                    candidate_assets.insert(digest);
                }
            }
        }
        {
            let mut stmt = tx.prepare(
                "SELECT json_extract(before_json,'$.config.asset'), json_extract(after_json,'$.config.asset') \
                 FROM change_history WHERE workspace_id=?1 AND entity_kind='block'",
            )?;
            for pair in stmt.query_map([id], |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                ))
            })? {
                let (before, after) = pair?;
                if let Some(digest) = before {
                    candidate_assets.insert(digest);
                }
                if let Some(digest) = after {
                    candidate_assets.insert(digest);
                }
            }
        }

        tx.execute("DELETE FROM workspaces WHERE id=?1", [id])?;
        tx.execute("DELETE FROM search_fts WHERE workspace_id=?1", [id])?;

        let mut removable_assets = Vec::new();
        if !candidate_assets.is_empty() {
            let mut still_in_pages = tx.prepare(
                "SELECT 1 FROM pages WHERE json_extract(data,'$.cover.kind')='image' \
                 AND json_extract(data,'$.cover.asset')=?1 LIMIT 1",
            )?;
            let mut still_in_blocks = tx.prepare(
                "SELECT 1 FROM blocks WHERE json_extract(data,'$.kind')='image' \
                 AND json_extract(data,'$.config.asset')=?1 LIMIT 1",
            )?;
            let mut still_in_history = tx.prepare(
                "SELECT 1 FROM change_history WHERE entity_kind='block' \
                 AND (json_extract(before_json,'$.config.asset')=?1 \
                      OR json_extract(after_json,'$.config.asset')=?1) LIMIT 1",
            )?;
            for digest in candidate_assets {
                if !crate::page_covers::valid_digest(&digest) {
                    continue;
                }
                let referenced = still_in_pages
                    .query_row([&digest], |_| Ok(()))
                    .optional()?
                    .is_some()
                    || still_in_blocks
                        .query_row([&digest], |_| Ok(()))
                        .optional()?
                        .is_some()
                    || still_in_history
                        .query_row([&digest], |_| Ok(()))
                        .optional()?
                        .is_some();
                if !referenced {
                    removable_assets.push(digest);
                }
            }
        }

        tx.commit()?;
        clear_db_cache();

        for digest in removable_assets {
            if let Ok(path) = crate::page_covers::asset_path(&self.conn, &digest) {
                let _ = std::fs::remove_file(path);
            }
        }
        Ok(())
    }
    pub fn list_pages(&self, workspace_id: &str) -> Result<Vec<Page>> {
        collect_json(&mut self.conn.prepare("SELECT data FROM pages WHERE workspace_id=?1 AND deleted_at IS NULL AND json_extract(data,'$.kind') <> 'record' ORDER BY json_extract(data,'$.created_at'),id")?, [workspace_id])
    }
    pub fn get_page(&self, id: &str) -> Result<Option<Page>> {
        search::page(&self.conn, id)
    }
    pub fn create_page(
        &mut self,
        workspace_id: &str,
        parent_id: Option<&str>,
        title: &str,
        icon: &str,
        kind: PageKind,
    ) -> Result<Page> {
        nonempty(workspace_id)?;
        let t = now();
        let page = Page {
            id: new_id(),
            workspace_id: workspace_id.into(),
            parent_id: parent_id.map(str::to_owned),
            title: title.into(),
            icon: icon.into(),
            kind,
            cover: None,
            created_at: t.clone(),
            sidebar_order: None,
            updated_at: t,
            deleted_at: None,
            settings: Default::default(),
        };
        self.validate_page(&page, false)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO pages(id,workspace_id,parent_id,deleted_at,data) VALUES(?1,?2,?3,NULL,?4)",
            params![page.id, page.workspace_id, page.parent_id, encode(&page)?],
        )?;
        search::index(&tx, &format!("page:{}", page.id), &page, &page.title)?;
        tx.commit()?;
        Ok(page)
    }
    /// Create a page and its database definition together. The input page_id must be empty.
    pub fn create_database_page(
        &mut self,
        workspace_id: &str,
        parent_id: Option<&str>,
        title: &str,
        icon: &str,
        mut definition: Database,
    ) -> Result<Page> {
        if !definition.page_id.is_empty() {
            return Err(invalid("new database definition already has a page"));
        }
        validate_database_definition(&definition)?;
        let stamp = now();
        let page = Page {
            id: new_id(),
            workspace_id: workspace_id.into(),
            parent_id: parent_id.map(str::to_owned),
            title: title.into(),
            icon: icon.into(),
            kind: PageKind::Database,
            cover: None,
            created_at: stamp.clone(),
            sidebar_order: None,
            updated_at: stamp,
            deleted_at: None,
            settings: Default::default(),
        };
        self.validate_page(&page, false)?;
        definition.page_id = page.id.clone();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(id) = parent_id {
            let parent = search::page(&tx, id)?.ok_or_else(|| invalid("parent missing"))?;
            if parent.deleted_at.is_some() || parent.workspace_id != workspace_id {
                return Err(invalid("invalid parent"));
            }
        }
        tx.execute(
            "INSERT INTO pages(id,workspace_id,parent_id,deleted_at,data) VALUES(?1,?2,?3,NULL,?4)",
            params![page.id, page.workspace_id, page.parent_id, encode(&page)?],
        )?;
        tx.execute(
            "INSERT INTO databases(id,page_id,data) VALUES(?1,?2,?3)",
            params![definition.id, definition.page_id, encode(&definition)?],
        )?;
        for property in definition
            .properties
            .iter()
            .filter(|p| p.kind == crate::PropertyKind::Relation)
        {
            crate::relations::validate_relation_value(
                &tx,
                property,
                &serde_json::json!([]),
                &page.workspace_id,
            )?;
        }
        if definition.properties.iter().any(|p| {
            matches!(
                p.kind,
                crate::PropertyKind::Formula | crate::PropertyKind::Rollup
            )
        }) {
            crate::advanced_properties::graph(&tx, &page.workspace_id, &definition, None)?;
        }
        search::index(&tx, &format!("page:{}", page.id), &page, &page.title)?;
        tx.commit()?;
        Ok(page)
    }
    /// Convert a live empty document into a database without changing its identity.
    pub fn create_database_on_page(
        &mut self,
        page_id: &str,
        mut definition: Database,
    ) -> Result<Page> {
        if !definition.page_id.is_empty() {
            return Err(invalid("new database definition already has a page"));
        }
        validate_database_definition(&definition)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut page = search::page(&tx, page_id)?.ok_or_else(|| invalid("page missing"))?;
        if page.deleted_at.is_some() || page.kind != PageKind::Document {
            return Err(invalid("page is not a live document"));
        }
        let has_blocks: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM blocks WHERE page_id=?1)",
            [page_id],
            |row| row.get(0),
        )?;
        if has_blocks {
            return Err(invalid("document has content"));
        }
        definition.page_id = page.id.clone();
        definition.name = if page.title.is_empty() {
            "Untitled database".into()
        } else {
            page.title.clone()
        };
        page.kind = PageKind::Database;
        page.icon = "▦".into();
        page.updated_at = now();
        tx.execute(
            "UPDATE pages SET data=?1 WHERE id=?2",
            params![encode(&page)?, page.id],
        )?;
        tx.execute(
            "INSERT INTO databases(id,page_id,data) VALUES(?1,?2,?3)",
            params![definition.id, definition.page_id, encode(&definition)?],
        )?;
        for property in definition
            .properties
            .iter()
            .filter(|p| p.kind == crate::PropertyKind::Relation)
        {
            crate::relations::validate_relation_value(
                &tx,
                property,
                &serde_json::json!([]),
                &page.workspace_id,
            )?;
        }
        if definition.properties.iter().any(|p| {
            matches!(
                p.kind,
                crate::PropertyKind::Formula | crate::PropertyKind::Rollup
            )
        }) {
            crate::advanced_properties::graph(&tx, &page.workspace_id, &definition, None)?;
        }
        search::index(&tx, &format!("page:{}", page.id), &page, &page.title)?;
        tx.commit()?;
        Ok(page)
    }
    fn validate_page(&self, page: &Page, existing: bool) -> Result<()> {
        nonempty(&page.id)?;
        nonempty(&page.workspace_id)?;
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM workspaces WHERE id=?1)",
            [&page.workspace_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(invalid("workspace does not exist"));
        }
        if let Some(parent) = &page.parent_id {
            let p = search::page(&self.conn, parent)?
                .ok_or_else(|| invalid("parent does not exist"))?;
            if p.workspace_id != page.workspace_id || p.deleted_at.is_some() || parent == &page.id {
                return Err(invalid("invalid parent"));
            }
            let cycle:bool=self.conn.query_row("WITH RECURSIVE parents(id,parent_id) AS (SELECT id,parent_id FROM pages WHERE id=?1 UNION ALL SELECT p.id,p.parent_id FROM pages p JOIN parents x ON p.id=x.parent_id) SELECT EXISTS(SELECT 1 FROM parents WHERE id=?2)",params![parent,page.id],|r|r.get(0))?;
            if cycle {
                return Err(invalid("parent cycle"));
            }
        }
        if existing {
            let old = search::page(&self.conn, &page.id)?
                .ok_or_else(|| invalid("page does not exist"))?;
            if old.kind == PageKind::Record
                && (old.title != page.title || old.parent_id != page.parent_id)
            {
                return Err(invalid(
                    "record title or parent must be changed through the record API",
                ));
            }
            if old.workspace_id != page.workspace_id
                || old.kind != page.kind
                || old.created_at != page.created_at
                || old.deleted_at != page.deleted_at
            {
                return Err(invalid("immutable page fields changed"));
            }
        }
        Ok(())
    }
    pub fn update_page(&mut self, page: &Page) -> Result<()> {
        self.validate_page(page, true)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let current = search::page(&tx, &page.id)?.ok_or_else(|| invalid("page does not exist"))?;
        let mut page = page.clone();
        page.sidebar_order = if page.parent_id == current.parent_id {
            current.sidebar_order
        } else {
            None
        };
        tx.execute(
            "UPDATE pages SET parent_id=?1,data=?2 WHERE id=?3",
            params![page.parent_id, encode(&page)?, page.id],
        )?;
        search::index(&tx, &format!("page:{}", page.id), &page, &page.title)?;
        tx.commit()
    }
    pub fn get_blocks(&self, page_id: &str) -> Result<Vec<Block>> {
        collect_json(
            &mut self
                .conn
                .prepare("SELECT data FROM blocks WHERE page_id=?1 ORDER BY rank,sort_order,id")?,
            [page_id],
        )
    }
    /// Replace blocks exactly as provided, including explicit image-asset changes.
    /// Editors with potentially stale image state must use `save_editor_blocks`.
    pub fn save_blocks(&mut self, page_id: &str, blocks: &[Block]) -> Result<()> {
        self.write_blocks(page_id, blocks, false, None).map(|_| ())
    }
    /// Save text and layout edits while keeping current assets for existing image blocks.
    /// Use the guarded image attachment methods to replace or clear an image.
    pub fn save_editor_blocks(&mut self, page_id: &str, blocks: &[Block]) -> Result<Vec<Block>> {
        self.write_blocks(page_id, blocks, true, None)
    }
    /// Save an editor snapshot only when the stored blocks still match its base.
    pub fn save_editor_blocks_if_unchanged(
        &mut self,
        page_id: &str,
        expected: &[Block],
        blocks: &[Block],
    ) -> Result<Vec<Block>> {
        self.write_blocks(page_id, blocks, true, Some(expected))
    }
    /// Update a task without rewriting or reindexing the page's other blocks.
    pub fn set_todo_checked(&mut self, page_id: &str, block_id: &str, checked: bool) -> Result<()> {
        nonempty(page_id)?;
        nonempty(block_id)?;
        let actor = self.history_actor.clone();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let page = search::page(&tx, page_id)?.ok_or_else(|| invalid("page does not exist"))?;
        let before: Option<String> = tx.query_row("SELECT data FROM blocks WHERE id=?1 AND page_id=?2 AND json_extract(data,'$.kind')='todo' AND EXISTS(SELECT 1 FROM pages WHERE id=?2 AND deleted_at IS NULL)", params![block_id, page_id], |row| row.get(0)).optional()?;
        let before: serde_json::Value =
            decode(before.ok_or_else(|| invalid("task or page is not available"))?)?;
        let changed = tx.execute(
            "UPDATE blocks SET data=json_set(data,'$.checked',json(?3)) WHERE id=?1 AND page_id=?2 AND json_extract(data,'$.kind')='todo' AND EXISTS(SELECT 1 FROM pages WHERE id=?2 AND deleted_at IS NULL)",
            params![block_id, page_id, if checked { "true" } else { "false" }],
        )?;
        if changed != 1 {
            return Err(invalid("task or page is not available"));
        }
        let after: serde_json::Value = decode(tx.query_row(
            "SELECT data FROM blocks WHERE id=?1",
            [block_id],
            |row| row.get(0),
        )?)?;
        crate::history::record_change(
            &tx,
            &page,
            "block",
            block_id,
            None,
            Some(&before),
            Some(&after),
            actor.as_ref(),
        )?;
        tx.commit()
    }
    fn write_blocks(
        &mut self,
        page_id: &str,
        blocks: &[Block],
        preserve_images: bool,
        expected: Option<&[Block]>,
    ) -> Result<Vec<Block>> {
        let mut ids = std::collections::HashSet::new();
        for b in blocks {
            nonempty(&b.id)?;
            if b.page_id != page_id || !ids.insert(&b.id) {
                return Err(invalid("invalid or duplicate block"));
            }
        }
        let actor = self.history_actor.clone();
        let coalesce = self.history_coalesce;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let page = search::page(&tx, page_id)?.ok_or_else(|| invalid("page does not exist"))?;
        if page.deleted_at.is_some() {
            return Err(invalid("page is in trash"));
        }
        if let Some(expected) = expected {
            let current: Vec<Block> = collect_json(
                &mut tx.prepare(
                    "SELECT data FROM blocks WHERE page_id=?1 ORDER BY rank,sort_order,id",
                )?,
                [page_id],
            )?;
            let mut base = expected.to_vec();
            let mut current = current;
            if preserve_images {
                for block in base
                    .iter_mut()
                    .chain(current.iter_mut())
                    .filter(|b| b.kind == crate::BlockKind::Image)
                {
                    if let Some(config) = block.config.as_object_mut() {
                        config.remove("asset");
                    }
                }
            }
            if current != base {
                return Err(invalid(
                    "page changed in another editor; reload before saving",
                ));
            }
        }
        let mut saved = blocks.to_vec();
        if preserve_images && saved.iter().any(|b| b.kind == crate::BlockKind::Image) {
            let mut statement = tx.prepare(
                "SELECT data FROM blocks WHERE page_id=?1 AND json_extract(data,'$.kind')='image'",
            )?;
            let existing = statement
                .query_map([page_id], |row| decode::<Block>(row.get(0)?))?
                .collect::<Result<Vec<_>>>()?;
            let existing: std::collections::HashMap<_, _> = existing
                .into_iter()
                .map(|block| (block.id.clone(), block))
                .collect();
            for block in saved
                .iter_mut()
                .filter(|b| b.kind == crate::BlockKind::Image)
            {
                if let Some(previous) = existing.get(&block.id) {
                    if block.config.is_null() {
                        block.config = serde_json::json!({});
                    }
                    let config = block
                        .config
                        .as_object_mut()
                        .ok_or_else(|| invalid("invalid image block settings"))?;
                    match previous.config.get("asset") {
                        Some(asset) => {
                            config.insert("asset".into(), asset.clone());
                        }
                        None => {
                            config.remove("asset");
                        }
                    }
                }
            }
        }
        crate::history::record_block_changes(&tx, &page, &saved, actor.as_ref(), coalesce)?;
        crate::comments::update_block_anchors(&tx, page_id, &saved)?;
        // Load existing rows so unchanged blocks keep their fractional ranks and avoid redundant writes.
        let mut existing_rows: std::collections::HashMap<String, (i64, String, String)> =
            std::collections::HashMap::new();
        {
            let mut stmt =
                tx.prepare("SELECT id, sort_order, rank, data FROM blocks WHERE page_id=?1")?;
            let rows = stmt.query_map([page_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            for row in rows {
                let (id, sort_order, rank, data) = row?;
                existing_rows.insert(id, (sort_order, rank, data));
            }
        }
        // Compute order consistent with (sort_order, id) while preserving existing fractional ranks.
        let mut order_indices: Vec<usize> = (0..saved.len()).collect();
        order_indices.sort_by(|&a, &b| {
            saved[a]
                .sort_order
                .cmp(&saved[b].sort_order)
                .then_with(|| saved[a].id.cmp(&saved[b].id))
        });
        let ordered_ids: Vec<String> = order_indices
            .iter()
            .map(|&idx| saved[idx].id.clone())
            .collect();
        let existing_ranks: std::collections::HashMap<String, String> = existing_rows
            .iter()
            .map(|(id, (_, rank, _))| (id.clone(), rank.clone()))
            .collect();
        let assigned_ranks = crate::block_rank::assign_ranks(&existing_ranks, &ordered_ids);
        let rank_by_id: std::collections::HashMap<&str, &str> = ordered_ids
            .iter()
            .zip(assigned_ranks.iter())
            .map(|(id, rank)| (id.as_str(), rank.as_str()))
            .collect();

        let keep_ids: std::collections::HashSet<&str> =
            saved.iter().map(|b| b.id.as_str()).collect();
        for old_id in existing_rows.keys() {
            if !keep_ids.contains(old_id.as_str()) {
                tx.execute("DELETE FROM blocks WHERE id=?1", [old_id])?;
            }
        }
        for b in &saved {
            let new_rank = rank_by_id[b.id.as_str()];
            let encoded = encode(b)?;
            match existing_rows.get(&b.id) {
                Some((old_sort, old_rank, old_data))
                    if *old_sort == b.sort_order
                        && old_rank == new_rank
                        && *old_data == encoded =>
                {
                    // Identical row: skip SQL write and FTS churn.
                }
                Some(_) => {
                    tx.execute(
                        "UPDATE blocks SET sort_order=?1, rank=?2, data=?3 WHERE id=?4",
                        params![b.sort_order, new_rank, encoded, b.id],
                    )?;
                    search::index(
                        &tx,
                        &format!("block:{}", b.id),
                        &page,
                        &format!("{} {}", b.text, b.config),
                    )?;
                }
                None => {
                    tx.execute(
                        "INSERT INTO blocks(id,page_id,sort_order,rank,data) VALUES(?1,?2,?3,?4,?5)",
                        params![b.id, page_id, b.sort_order, new_rank, encoded],
                    )?;
                    search::index(
                        &tx,
                        &format!("block:{}", b.id),
                        &page,
                        &format!("{} {}", b.text, b.config),
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(saved)
    }
    pub fn get_database(&self, id: &str) -> Result<Option<Database>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT data FROM databases WHERE id=?1")?;
        stmt.query_row([id], |r| decode_str(r.get_ref(0)?.as_str()?))
            .optional()
    }
    pub fn get_database_by_page(&self, page_id: &str) -> Result<Option<Database>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT data FROM databases WHERE page_id=?1")?;
        stmt.query_row([page_id], |r| decode_str(r.get_ref(0)?.as_str()?))
            .optional()
    }
    pub fn save_database(&mut self, db: &Database) -> Result<()> {
        validate_database_definition(db)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let page =
            search::page(&tx, &db.page_id)?.ok_or_else(|| invalid("database page missing"))?;
        if page.kind != PageKind::Database || page.deleted_at.is_some() {
            return Err(invalid("invalid database page"));
        }
        let old: Option<String> = tx
            .query_row("SELECT data FROM databases WHERE id=?1", [&db.id], |row| {
                row.get(0)
            })
            .optional()?;
        let old: Option<Database> = old.map(decode).transpose()?;
        if old.as_ref().is_some_and(|old| old.page_id != db.page_id) {
            return Err(invalid("database page changed"));
        }
        if let Some(old) = &old {
            for previous in &old.properties {
                if let Some(next) = db.properties.iter().find(|p| p.id == previous.id) {
                    if previous.kind != next.kind {
                        return Err(invalid("changing property type requires a migration"));
                    }
                    if previous.kind == crate::PropertyKind::Relation
                        && previous.config.get("target_database_id")
                            != next.config.get("target_database_id")
                    {
                        let has_values: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM records r, json_each(r.values_json) v WHERE r.database_id=?1 AND v.key=?2 AND v.value IS NOT NULL AND v.value <> '[]')", params![db.id, previous.id], |row| row.get(0))?;
                        if has_values {
                            return Err(invalid(
                                "clear relation values before changing its target",
                            ));
                        }
                    }
                }
            }
        }
        let schema_changed = old
            .as_ref()
            .is_none_or(|old| old.properties != db.properties);
        let removed: Vec<_> = old
            .as_ref()
            .into_iter()
            .flat_map(|old| &old.properties)
            .filter(|old| !db.properties.iter().any(|p| p.id == old.id))
            .collect();
        if removed
            .iter()
            .any(|property| property.kind == crate::PropertyKind::Title)
        {
            return Err(invalid("title property cannot be deleted"));
        }
        let mut updated = db.clone();
        for property in &removed {
            for view in &mut updated.views {
                crate::properties::prune_view(view, &property.id);
            }
        }
        tx.execute("INSERT INTO databases(id,page_id,data) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![updated.id, updated.page_id, encode(&updated)?])?;
        if schema_changed {
            for property in updated
                .properties
                .iter()
                .filter(|p| p.kind == crate::PropertyKind::Relation)
            {
                let unchanged = old
                    .as_ref()
                    .and_then(|old| old.properties.iter().find(|p| p.id == property.id))
                    .is_some_and(|old| old.config == property.config);
                if unchanged {
                    continue;
                }
                crate::properties::validate_relation_target(
                    &tx,
                    &page.workspace_id,
                    &property.config,
                )?;
            }
            crate::advanced_properties::graph(&tx, &page.workspace_id, &updated, None)?;
            let mut after = String::new();
            loop {
                let ids: Vec<String> = {
                    let mut q = tx.prepare("SELECT id FROM records WHERE database_id=?1 AND id>?2 ORDER BY id LIMIT 256")?;
                    let rows = q.query_map(params![db.id, after], |row| row.get(0))?;
                    rows.collect::<Result<Vec<_>>>()?
                };
                if ids.is_empty() {
                    break;
                }
                after = ids.last().unwrap().clone();
                if !removed.is_empty() {
                    for id in &ids {
                        let raw: String =
                            tx.query_row("SELECT data FROM records WHERE id=?1", [id], |row| {
                                row.get(0)
                            })?;
                        let mut record: Record = decode(raw)?;
                        let mut changed = false;
                        for property in &removed {
                            changed |= record.values.remove(&property.id).is_some();
                        }
                        if changed {
                            let values = encode(&record.values)?;
                            tx.execute(
                                "UPDATE records SET values_json=?1,data=?2 WHERE id=?3",
                                params![values, encode(&record)?, record.id],
                            )?;
                            if record.deleted_at.is_none() {
                                let target = search::page(
                                    &tx,
                                    record.page_id.as_deref().unwrap_or(&db.page_id),
                                )?
                                .ok_or_else(|| invalid("record page missing"))?;
                                search::index(
                                    &tx,
                                    &format!("record:{}", record.id),
                                    &target,
                                    &format!("{} {values}", record.title),
                                )?;
                            }
                        }
                    }
                }
                crate::calculation::refresh(&tx, &ids)?;
            }
        }
        tx.commit()
    }
    pub fn save_record(&mut self, record: &Record) -> Result<()> {
        nonempty(&record.id)?;
        let actor = self.history_actor.clone();
        let coalesce = self.history_coalesce;
        let db = self
            .get_database(&record.database_id)?
            .ok_or_else(|| invalid("database missing"))?;
        if record
            .values
            .keys()
            .any(|key| !db.properties.iter().any(|p| &p.id == key))
        {
            return Err(invalid("unknown record property"));
        }
        for timestamp in [&record.created_at, &record.updated_at]
            .into_iter()
            .chain(record.deleted_at.iter())
        {
            chrono::DateTime::parse_from_rfc3339(timestamp)
                .map_err(|_| invalid("invalid record timestamp"))?;
        }
        let owner = search::page(&self.conn, &db.page_id)?
            .ok_or_else(|| invalid("database page missing"))?;
        if owner.deleted_at.is_some() {
            return Err(invalid("database in trash"));
        }
        if let Some(pid) = &record.page_id {
            let p = search::page(&self.conn, pid)?.ok_or_else(|| invalid("record page missing"))?;
            if p.workspace_id != owner.workspace_id
                || p.kind != PageKind::Record
                || p.parent_id.as_deref() != Some(owner.id.as_str())
                || p.deleted_at.is_some()
            {
                return Err(invalid("invalid record page"));
            }
            if p.title != record.title {
                return Err(invalid("use rename_record to change a linked record title"));
            }
        }
        let old: Option<(String, Option<String>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT database_id,page_id,deleted_at FROM records WHERE id=?1",
                [&record.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((id, pid, deleted_at)) = old {
            if id != record.database_id || pid != record.page_id || deleted_at != record.deleted_at
            {
                return Err(invalid("record owner changed"));
            }
        } else if record.page_id.is_some() {
            return Err(invalid("link record pages with ensure_record_page"));
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT data FROM records WHERE id=?1",
                [&record.id],
                |row| row.get(0),
            )
            .optional()?;
        let previous: Option<Record> = previous.map(decode).transpose()?;
        for property in db
            .properties
            .iter()
            .filter(|p| p.kind == crate::PropertyKind::Relation)
        {
            let value = record
                .values
                .get(&property.id)
                .unwrap_or(&serde_json::Value::Null);
            let old = previous
                .as_ref()
                .and_then(|r| r.values.get(&property.id))
                .unwrap_or(&serde_json::Value::Null);
            if value != old {
                crate::relations::validate_relation_value(
                    &tx,
                    property,
                    value,
                    &owner.workspace_id,
                )?;
            }
        }
        if let Some(previous) = &previous {
            crate::history::record_change(
                &tx,
                &owner,
                "record_title",
                &record.id,
                None,
                Some(&serde_json::json!(previous.title)),
                Some(&serde_json::json!(record.title)),
                actor.as_ref(),
            )?;
            for property in &db.properties {
                if matches!(
                    property.kind,
                    crate::PropertyKind::Formula
                        | crate::PropertyKind::Rollup
                        | crate::PropertyKind::Title
                ) {
                    continue;
                }
                let before = previous
                    .values
                    .get(&property.id)
                    .unwrap_or(&serde_json::Value::Null);
                let after = record
                    .values
                    .get(&property.id)
                    .unwrap_or(&serde_json::Value::Null);
                if property.kind == crate::PropertyKind::Relation {
                    crate::history::record_change(
                        &tx,
                        &owner,
                        "relation",
                        &record.id,
                        Some(&property.id),
                        Some(before),
                        Some(after),
                        actor.as_ref(),
                    )?;
                } else {
                    crate::history::record_text_change(
                        &tx,
                        &owner,
                        "record",
                        &record.id,
                        &property.id,
                        before,
                        after,
                        actor.as_ref(),
                        coalesce
                            && matches!(
                                property.kind,
                                crate::PropertyKind::Text
                                    | crate::PropertyKind::Url
                                    | crate::PropertyKind::Email
                                    | crate::PropertyKind::Phone
                            ),
                    )?;
                }
            }
        } else {
            crate::history::record_change(
                &tx,
                &owner,
                "record_created",
                &record.id,
                None,
                None,
                Some(&serde_json::json!(record.title)),
                actor.as_ref(),
            )?;
        }
        tx.execute("INSERT INTO records(id,database_id,page_id,title,values_json,deleted_at,data) VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(id) DO UPDATE SET title=excluded.title,values_json=excluded.values_json,deleted_at=excluded.deleted_at,data=excluded.data",params![record.id,record.database_id,record.page_id,record.title,encode(&record.values)?,record.deleted_at,encode(record)?])?;
        let target = if let Some(pid) = &record.page_id {
            search::page(&tx, pid)?.ok_or_else(|| invalid("record page missing"))?
        } else {
            owner
        };
        search::remove(&tx, &format!("record:{}", record.id))?;
        if record.deleted_at.is_none() {
            search::index(
                &tx,
                &format!("record:{}", record.id),
                &target,
                &format!("{} {}", record.title, encode(&record.values)?),
            )?;
        }
        crate::calculation::refresh(&tx, std::slice::from_ref(&record.id))?;
        tx.commit()
    }
    pub fn query_records(&self, database_id: &str, query: &RecordQuery) -> Result<Vec<Record>> {
        self.with_cached_db(database_id, |db, page_exists, page_deleted, _| {
            if !page_exists {
                return Err(invalid("database page missing"));
            }
            if page_deleted {
                return Err(invalid("database in trash"));
            }
            if query.sorts.len() > 8 {
                return Err(invalid("too many sort rules"));
            }
            let offset = usize::try_from(
                i64::try_from(query.offset).map_err(|_| invalid("offset too large"))?,
            )
            .map_err(|_| invalid("offset too large"))?;
            let limit = query.limit.min(1000) as usize;

            if query.sorts.is_empty() && query.group_by.is_none() {
                if let Some(f) = &query.filter {
                    if let Some(plan) = compile_rust_filter(f, db)? {
                        if limit == 0 {
                            return Ok(Vec::new());
                        }
                        let mut out = Vec::with_capacity(limit.min(128));
                        let mut skipped = 0usize;
                        let mut stmt = self.conn.prepare_cached(
                            "SELECT data FROM records WHERE database_id=?1 AND deleted_at IS NULL ORDER BY id ASC",
                        )?;
                        let mut rows = stmt.query([database_id])?;
                        let db_id_bytes = database_id.as_bytes();
                        while let Some(row) = rows.next()? {
                            let raw = row.get_ref(0)?.as_bytes()?;
                            if let Some(hdr) = parse_record_header(raw, db_id_bytes) {
                                let title_str = if plan.uses_title {
                                    match std::str::from_utf8(
                                        &raw[hdr.title_start..hdr.title_end],
                                    ) {
                                        Ok(s) => s,
                                        Err(_) => {
                                            let rec: Record = serde_json::from_slice(raw)
                                                .map_err(|e| {
                                                    rusqlite::Error::FromSqlConversionFailure(
                                                        0,
                                                        rusqlite::types::Type::Text,
                                                        Box::new(e),
                                                    )
                                                })?;
                                            let vj = encode(&rec.values)?;
                                            if !plan.eval_row(&rec.title, vj.as_bytes()) {
                                                continue;
                                            }
                                            if skipped < offset {
                                                skipped += 1;
                                                continue;
                                            }
                                            out.push(rec);
                                            if out.len() >= limit {
                                                break;
                                            }
                                            continue;
                                        }
                                    }
                                } else {
                                    ""
                                };
                                if !plan.eval_row_prefix(title_str, &raw[hdr.values_brace..]) {
                                    continue;
                                }
                                if skipped < offset {
                                    skipped += 1;
                                    continue;
                                }
                                let rec = match std::str::from_utf8(raw)
                                    .ok()
                                    .and_then(|s| fast_decode_record_from_header(s, &hdr, database_id))
                                {
                                    Some(r) => r,
                                    None => serde_json::from_slice(raw).map_err(|e| {
                                        rusqlite::Error::FromSqlConversionFailure(
                                            0,
                                            rusqlite::types::Type::Text,
                                            Box::new(e),
                                        )
                                    })?,
                                };
                                out.push(rec);
                                if out.len() >= limit {
                                    break;
                                }
                            } else {
                                let rec: Record = serde_json::from_slice(raw).map_err(|e| {
                                    rusqlite::Error::FromSqlConversionFailure(
                                        0,
                                        rusqlite::types::Type::Text,
                                        Box::new(e),
                                    )
                                })?;
                                let vj = encode(&rec.values)?;
                                if !plan.eval_row(&rec.title, vj.as_bytes()) {
                                    continue;
                                }
                                if skipped < offset {
                                    skipped += 1;
                                    continue;
                                }
                                out.push(rec);
                                if out.len() >= limit {
                                    break;
                                }
                            }
                        }
                        return Ok(out);
                    }
                } else {
                    if limit == 0 {
                        return Ok(Vec::new());
                    }
                    let mut stmt = self.conn.prepare_cached(
                        "SELECT data FROM records WHERE database_id=?1 AND deleted_at IS NULL ORDER BY id ASC LIMIT ?2 OFFSET ?3",
                    )?;
                    let mut rows = stmt.query(params![database_id, limit as i64, offset as i64])?;
                    let mut out = Vec::with_capacity(limit.min(128));
                    while let Some(row) = rows.next()? {
                        out.push(decode_record_str(row.get_ref(0)?.as_str()?)?);
                    }
                    return Ok(out);
                }
            }

            let mut args = vec![SqlValue::Text(database_id.into())];
            let mut sql = String::from(
                "SELECT data FROM records WHERE database_id=? AND deleted_at IS NULL",
            );
            if let Some(f) = &query.filter {
                sql.push_str(" AND ");
                sql.push_str(&filter_sql(f, db, &mut args, 0)?);
            }
            sql.push_str(" ORDER BY ");
            if let Some(group) = &query.group_by {
                sql.push_str(&property_expr(group, db, &mut args)?);
                sql.push_str(" ASC NULLS LAST, ");
            }
            for sort in &query.sorts {
                sql.push_str(&property_expr(&sort.property_id, db, &mut args)?);
                sql.push_str(if sort.descending {
                    " DESC NULLS LAST, "
                } else {
                    " ASC NULLS LAST, "
                });
            }
            sql.push_str("id ASC LIMIT ? OFFSET ?");
            args.push(SqlValue::Integer(limit as i64));
            args.push(SqlValue::Integer(offset as i64));
            let mut stmt = self.conn.prepare_cached(&sql)?;
            let mut rows = stmt.query(params_from_iter(args))?;
            let mut out = Vec::with_capacity(limit.min(128));
            while let Some(row) = rows.next()? {
                out.push(decode_record_str(row.get_ref(0)?.as_str()?)?);
            }
            Ok(out)
        })?
        .ok_or_else(|| invalid("database missing"))
    }
    /// Find the record linked to a page. Duplicate links are reported as invalid data.
    pub fn get_record_by_page(&self, page_id: &str) -> Result<Option<Record>> {
        let mut records: Vec<Record> = collect_json(
            &mut *self
                .conn
                .prepare_cached("SELECT data FROM records WHERE page_id=?1 LIMIT 2")?,
            [page_id],
        )?;
        if records.len() > 1 {
            return Err(invalid("multiple records linked to page"));
        }
        Ok(records.pop())
    }
    pub fn get_record(&self, id: &str) -> Result<Option<Record>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT data FROM records WHERE id=?1")?;
        stmt.query_row([id], |r| decode_str(r.get_ref(0)?.as_str()?))
            .optional()
    }
    pub fn list_trash(&self, workspace_id: &str) -> Result<Vec<Page>> {
        collect_json(&mut self.conn.prepare("SELECT data FROM pages WHERE workspace_id=?1 AND deleted_at IS NOT NULL AND id=trash_root ORDER BY deleted_at DESC")?,[workspace_id])
    }
    pub fn search(
        &self,
        query: &str,
        workspace: Option<&str>,
        limit: u32,
    ) -> Result<Vec<SearchHit>> {
        search::search(&self.conn, query, workspace, limit)
    }
}

pub(crate) fn is_safe_json_path_key(id: &str) -> bool {
    !id.bytes().any(|b| b == b'"' || b == b'\\' || b < 0x20)
}

pub(crate) fn json_prop_path(id: &str) -> String {
    let mut s = String::with_capacity(id.len() + 4);
    s.push_str("$.\"");
    s.push_str(id);
    s.push('"');
    s
}

pub(crate) fn json_prop_subpath(id: &str, field: &str) -> String {
    let mut s = String::with_capacity(id.len() + field.len() + 5);
    s.push_str("$.\"");
    s.push_str(id);
    s.push_str("\".");
    s.push_str(field);
    s
}

/// Iterate top-level (key_bytes, val_bytes) of a compact JSON object without allocating.
/// Returns `false` if the input contains whitespace/escapes in keys or malformed syntax,
/// signaling the caller to fall back to `serde_json`.
#[inline]
pub(crate) fn scan_json_object<'a>(
    bytes: &'a [u8],
    mut on_field: impl FnMut(&'a [u8], &'a [u8]) -> bool,
) -> bool {
    let len = bytes.len();
    if len < 2 || bytes[0] != b'{' || bytes[len - 1] != b'}' {
        return false;
    }
    let end = len - 1;
    let mut i = 1;
    if i == end {
        return true;
    }
    loop {
        if i >= end || bytes[i] != b'"' {
            return false;
        }
        i += 1;
        let key_start = i;
        while i < end {
            let b = bytes[i];
            if b == b'"' {
                break;
            }
            if b == b'\\' {
                return false;
            }
            i += 1;
        }
        if i >= end {
            return false;
        }
        let key = &bytes[key_start..i];
        i += 1;
        if i >= end || bytes[i] != b':' {
            return false;
        }
        i += 1;
        if i >= end {
            return false;
        }
        let val_start = i;
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < end {
                    let b = bytes[i];
                    if b == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            b'[' | b'{' => {
                let mut depth = 1u32;
                i += 1;
                while i < end && depth > 0 {
                    match bytes[i] {
                        b'"' => {
                            i += 1;
                            while i < end {
                                let b = bytes[i];
                                if b == b'\\' {
                                    i += 2;
                                    continue;
                                }
                                if b == b'"' {
                                    i += 1;
                                    break;
                                }
                                i += 1;
                            }
                            continue;
                        }
                        b'[' | b'{' => depth += 1,
                        b']' | b'}' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                if depth != 0 {
                    return false;
                }
            }
            _ => {
                while i < end && bytes[i] != b',' {
                    i += 1;
                }
            }
        }
        let val = &bytes[val_start..i];
        if !on_field(key, val) {
            return true;
        }
        if i == end {
            return true;
        }
        if bytes[i] != b',' {
            return false;
        }
        i += 1;
    }
}

/// Scan top-level (key, val) fields of a compact JSON object starting at `bytes[0] == b'{'`.
/// Stops at the matching closing `}` or when `on_field` returns `false`.
#[inline]
fn scan_json_object_prefix<'a>(
    bytes: &'a [u8],
    mut on_field: impl FnMut(&'a [u8], &'a [u8]) -> bool,
) -> bool {
    let len = bytes.len();
    if len < 2 || bytes[0] != b'{' {
        return false;
    }
    let mut i = 1;
    if bytes[i] == b'}' {
        return true;
    }
    loop {
        if i >= len || bytes[i] != b'"' {
            return false;
        }
        i += 1;
        let key_start = i;
        while i < len {
            let b = bytes[i];
            if (b == b'"') | (b == b'\\') {
                if b == b'"' {
                    break;
                }
                return false;
            }
            i += 1;
        }
        if i >= len {
            return false;
        }
        let key = &bytes[key_start..i];
        i += 1;
        if i >= len || bytes[i] != b':' {
            return false;
        }
        i += 1;
        if i >= len {
            return false;
        }
        let val_start = i;
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < len {
                    let b = bytes[i];
                    if b == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            b'[' | b'{' => {
                let mut depth = 1u32;
                i += 1;
                while i < len && depth > 0 {
                    match bytes[i] {
                        b'"' => {
                            i += 1;
                            while i < len {
                                let b = bytes[i];
                                if b == b'\\' {
                                    i += 2;
                                    continue;
                                }
                                if b == b'"' {
                                    i += 1;
                                    break;
                                }
                                i += 1;
                            }
                            continue;
                        }
                        b'[' | b'{' => depth += 1,
                        b']' | b'}' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                if depth != 0 {
                    return false;
                }
            }
            _ => {
                while i < len && bytes[i] != b',' && bytes[i] != b'}' {
                    i += 1;
                }
            }
        }
        let val = &bytes[val_start..i];
        if !on_field(key, val) {
            return true;
        }
        if i >= len {
            return false;
        }
        match bytes[i] {
            b'}' => return true,
            b',' => i += 1,
            _ => return false,
        }
    }
}

struct RecordHeader {
    id_start: usize,
    id_end: usize,
    page_id: Option<(usize, usize)>,
    title_start: usize,
    title_end: usize,
    values_brace: usize,
}

#[inline]
fn skip_plain_quoted(bytes: &[u8], i: &mut usize) -> Option<(usize, usize)> {
    let p = *i;
    if p >= bytes.len() || bytes[p] != b'"' {
        return None;
    }
    let start = p + 1;
    let mut cur = start;
    let len = bytes.len();
    while cur < len {
        let b = bytes[cur];
        if (b == b'"') | (b == b'\\') {
            if b == b'"' {
                *i = cur + 1;
                return Some((start, cur));
            }
            return None;
        }
        cur += 1;
    }
    None
}

#[inline]
fn parse_record_header(bytes: &[u8], db_id_bytes: &[u8]) -> Option<RecordHeader> {
    let mut i = 0usize;
    if !take_prefix(bytes, &mut i, b"{\"id\":") {
        return None;
    }
    let (id_start, id_end) = skip_plain_quoted(bytes, &mut i)?;
    if !take_prefix(bytes, &mut i, b",\"database_id\":\"") {
        return None;
    }
    if !take_prefix(bytes, &mut i, db_id_bytes) {
        return None;
    }
    if !take_prefix(bytes, &mut i, b"\",\"page_id\":") {
        return None;
    }
    let page_id = if take_prefix(bytes, &mut i, b"null") {
        None
    } else {
        Some(skip_plain_quoted(bytes, &mut i)?)
    };
    if !take_prefix(bytes, &mut i, b",\"title\":") {
        return None;
    }
    let (title_start, title_end) = skip_plain_quoted(bytes, &mut i)?;
    if !take_prefix(bytes, &mut i, b",\"values\":") {
        return None;
    }
    if i >= bytes.len() || bytes[i] != b'{' {
        return None;
    }
    Some(RecordHeader {
        id_start,
        id_end,
        page_id,
        title_start,
        title_end,
        values_brace: i,
    })
}

#[inline]
fn fast_decode_record_from_header(
    s: &str,
    hdr: &RecordHeader,
    database_id: &str,
) -> Option<Record> {
    let bytes = s.as_bytes();
    let mut i = hdr.values_brace + 1;
    let mut values = std::collections::BTreeMap::new();
    if i < bytes.len() && bytes[i] == b'}' {
        i += 1;
    } else {
        loop {
            let k = take_plain_str(s, bytes, &mut i)?;
            if i >= bytes.len() || bytes[i] != b':' {
                return None;
            }
            i += 1;
            let v = parse_value_single_pass(s, bytes, &mut i)?;
            values.insert(k.to_owned(), v);
            if i >= bytes.len() {
                return None;
            }
            match bytes[i] {
                b',' => i += 1,
                b'}' => {
                    i += 1;
                    break;
                }
                _ => return None,
            }
        }
    }
    if !take_prefix(bytes, &mut i, b",\"created_at\":") {
        return None;
    }
    let created_at = take_plain_str(s, bytes, &mut i)?;
    if !take_prefix(bytes, &mut i, b",\"updated_at\":") {
        return None;
    }
    let updated_at = if bytes[i..].starts_with(b"\"")
        && bytes[i + 1..].starts_with(created_at.as_bytes())
        && bytes.get(i + 1 + created_at.len()) == Some(&b'"')
    {
        i += 2 + created_at.len();
        created_at
    } else {
        take_plain_str(s, bytes, &mut i)?
    };
    if !take_prefix(bytes, &mut i, b",\"deleted_at\":") {
        return None;
    }
    let deleted_at = if take_prefix(bytes, &mut i, b"null") {
        None
    } else {
        Some(take_plain_str(s, bytes, &mut i)?.to_owned())
    };
    if i + 1 != bytes.len() || bytes[i] != b'}' {
        return None;
    }
    Some(Record {
        id: s[hdr.id_start..hdr.id_end].to_owned(),
        database_id: database_id.to_owned(),
        page_id: hdr.page_id.map(|(a, b)| s[a..b].to_owned()),
        title: s[hdr.title_start..hdr.title_end].to_owned(),
        values,
        created_at: created_at.to_owned(),
        updated_at: updated_at.to_owned(),
        deleted_at,
    })
}

/// Fast ASCII decimal float parser for common finite numbers without scientific notation.
/// Exact (100% bit-for-bit identical to `str::parse::<f64>()`) for up to 15 significant digits;
/// falls back to `str::parse::<f64>()` otherwise.
#[inline]
pub(crate) fn fast_parse_f64(bytes: &[u8]) -> Option<f64> {
    if bytes.is_empty() {
        return None;
    }
    let mut i = 0;
    let neg = bytes[0] == b'-';
    if neg {
        i = 1;
        if i >= bytes.len() {
            return None;
        }
    }
    let mut mantissa: u64 = 0;
    let mut digits = 0u32;
    let mut frac_digits = 0usize;
    let mut seen_dot = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            digits += 1;
            if digits > 15 {
                return std::str::from_utf8(bytes).ok()?.parse::<f64>().ok();
            }
            mantissa = mantissa * 10 + (b - b'0') as u64;
            if seen_dot {
                frac_digits += 1;
            }
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
        } else {
            return std::str::from_utf8(bytes).ok()?.parse::<f64>().ok();
        }
        i += 1;
    }
    if digits == 0 {
        return None;
    }
    const POW10: [f64; 16] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
    ];
    let mut val = mantissa as f64;
    if frac_digits > 0 {
        val /= POW10[frac_digits];
    }
    if neg {
        val = -val;
    }
    Some(val)
}

#[inline]
fn unquoted_plain_str(bytes: &[u8]) -> Option<&str> {
    if bytes.len() < 2 || bytes[0] != b'"' || bytes[bytes.len() - 1] != b'"' {
        return None;
    }
    let inner = &bytes[1..bytes.len() - 1];
    if inner.contains(&b'\\') {
        return None;
    }
    std::str::from_utf8(inner).ok()
}

#[inline]
fn take_plain_str<'a>(s: &'a str, bytes: &[u8], i: &mut usize) -> Option<&'a str> {
    let p = *i;
    if p >= bytes.len() || bytes[p] != b'"' {
        return None;
    }
    let start = p + 1;
    let mut cur = start;
    let len = bytes.len();
    while cur < len {
        let b = bytes[cur];
        if (b == b'"') | (b == b'\\') {
            if b == b'"' {
                *i = cur + 1;
                return Some(&s[start..cur]);
            }
            return None;
        }
        cur += 1;
    }
    None
}

#[inline]
fn take_prefix(bytes: &[u8], i: &mut usize, prefix: &[u8]) -> bool {
    if bytes[*i..].starts_with(prefix) {
        *i += prefix.len();
        true
    } else {
        false
    }
}

#[inline]
fn parse_value_single_pass(s: &str, bytes: &[u8], i: &mut usize) -> Option<serde_json::Value> {
    let p = *i;
    if p >= bytes.len() {
        return None;
    }
    match bytes[p] {
        b'"' => {
            let str_slice = take_plain_str(s, bytes, i)?;
            Some(serde_json::Value::String(str_slice.to_owned()))
        }
        b't' => {
            if take_prefix(bytes, i, b"true") {
                Some(serde_json::Value::Bool(true))
            } else {
                None
            }
        }
        b'f' => {
            if take_prefix(bytes, i, b"false") {
                Some(serde_json::Value::Bool(false))
            } else {
                None
            }
        }
        b'n' => {
            if take_prefix(bytes, i, b"null") {
                Some(serde_json::Value::Null)
            } else {
                None
            }
        }
        b'[' => {
            *i = p + 1;
            if *i < bytes.len() && bytes[*i] == b']' {
                *i += 1;
                return Some(serde_json::Value::Array(Vec::new()));
            }
            let mut items = Vec::with_capacity(3);
            loop {
                let item = take_plain_str(s, bytes, i)?;
                items.push(serde_json::Value::String(item.to_owned()));
                let cur = *i;
                if cur >= bytes.len() {
                    return None;
                }
                match bytes[cur] {
                    b',' => *i = cur + 1,
                    b']' => {
                        *i = cur + 1;
                        return Some(serde_json::Value::Array(items));
                    }
                    _ => return None,
                }
            }
        }
        b'-' | b'0'..=b'9' => {
            let start = p;
            let mut cur = p;
            let mut has_dot = false;
            let mut has_exp = false;
            for &b in &bytes[start..] {
                match b {
                    b',' | b'}' | b']' => break,
                    b'.' => has_dot = true,
                    b'e' | b'E' => has_exp = true,
                    _ => {}
                }
                cur += 1;
            }
            *i = cur;
            let slice = &bytes[start..cur];
            if !has_dot && !has_exp {
                let n = s[start..cur].parse::<i64>().ok()?;
                Some(serde_json::Value::Number(serde_json::Number::from(n)))
            } else {
                let f = fast_parse_f64(slice)?;
                Some(serde_json::Value::Number(serde_json::Number::from_f64(f)?))
            }
        }
        _ => None,
    }
}

/// Single-pass sequential parser for the canonical compact `Record` JSON layout.
/// Returns `None` on any non-canonical layout, escape sequence, or nested object so the
/// caller falls back transparently to `serde_json::from_str`.
#[inline]
fn fast_decode_record_str(s: &str) -> Option<Record> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    if !take_prefix(bytes, &mut i, b"{\"id\":") {
        return None;
    }
    let id = take_plain_str(s, bytes, &mut i)?;
    if !take_prefix(bytes, &mut i, b",\"database_id\":") {
        return None;
    }
    let database_id = take_plain_str(s, bytes, &mut i)?;
    if !take_prefix(bytes, &mut i, b",\"page_id\":") {
        return None;
    }
    let page_id = if take_prefix(bytes, &mut i, b"null") {
        None
    } else {
        Some(take_plain_str(s, bytes, &mut i)?.to_owned())
    };
    if !take_prefix(bytes, &mut i, b",\"title\":") {
        return None;
    }
    let title = take_plain_str(s, bytes, &mut i)?;
    if !take_prefix(bytes, &mut i, b",\"values\":{") {
        return None;
    }
    let mut values = std::collections::BTreeMap::new();
    if i < bytes.len() && bytes[i] == b'}' {
        i += 1;
    } else {
        loop {
            let k = take_plain_str(s, bytes, &mut i)?;
            if i >= bytes.len() || bytes[i] != b':' {
                return None;
            }
            i += 1;
            let v = parse_value_single_pass(s, bytes, &mut i)?;
            values.insert(k.to_owned(), v);
            if i >= bytes.len() {
                return None;
            }
            match bytes[i] {
                b',' => i += 1,
                b'}' => {
                    i += 1;
                    break;
                }
                _ => return None,
            }
        }
    }
    if !take_prefix(bytes, &mut i, b",\"created_at\":") {
        return None;
    }
    let created_at = take_plain_str(s, bytes, &mut i)?;
    if !take_prefix(bytes, &mut i, b",\"updated_at\":") {
        return None;
    }
    let updated_at = take_plain_str(s, bytes, &mut i)?;
    if !take_prefix(bytes, &mut i, b",\"deleted_at\":") {
        return None;
    }
    let deleted_at = if take_prefix(bytes, &mut i, b"null") {
        None
    } else {
        Some(take_plain_str(s, bytes, &mut i)?.to_owned())
    };
    if i + 1 != bytes.len() || bytes[i] != b'}' {
        return None;
    }
    Some(Record {
        id: id.to_owned(),
        database_id: database_id.to_owned(),
        page_id,
        title: title.to_owned(),
        values,
        created_at: created_at.to_owned(),
        updated_at: updated_at.to_owned(),
        deleted_at,
    })
}

#[inline]
fn decode_record_str(raw: &str) -> Result<Record> {
    if let Some(rec) = fast_decode_record_str(raw) {
        return Ok(rec);
    }
    decode_str(raw)
}

#[derive(Clone, Copy)]
enum CmpOp {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
}

enum SmallBytesList<'a> {
    Inline([&'a [u8]; 4], u8),
    Heap(Vec<&'a [u8]>),
}

impl<'a> SmallBytesList<'a> {
    #[inline]
    fn as_slice(&self) -> &[&'a [u8]] {
        match self {
            Self::Inline(arr, len) => &arr[..*len as usize],
            Self::Heap(v) => v.as_slice(),
        }
    }
    fn from_value_array(items: &'a [serde_json::Value]) -> Option<Self> {
        let mut arr: [&'a [u8]; 4] = [&[]; 4];
        let mut len = 0usize;
        let mut heap: Option<Vec<&'a [u8]>> = None;
        for v in items {
            let Some(s) = v.as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let b = s.as_bytes();
            if let Some(vec) = &mut heap {
                vec.push(b);
            } else if len < 4 {
                arr[len] = b;
                len += 1;
            } else {
                let mut vec = Vec::with_capacity(items.len());
                vec.extend_from_slice(&arr);
                vec.push(b);
                heap = Some(vec);
            }
        }
        if let Some(vec) = heap {
            Some(Self::Heap(vec))
        } else if len > 0 {
            Some(Self::Inline(arr, len as u8))
        } else {
            None
        }
    }
}

enum RustFilterNode<'a> {
    Const(bool),
    All(Vec<RustFilterNode<'a>>),
    Any(Vec<RustFilterNode<'a>>),
    MultiSelectAny {
        slot: usize,
        tags: SmallBytesList<'a>,
        neg: bool,
    },
    SelectAny {
        slot: usize,
        choices: SmallBytesList<'a>,
        neg: bool,
    },
    DateCompare {
        slot: usize,
        date_only: bool,
        op: CmpOp,
        target: &'a [u8],
    },
    NumCompare {
        slot: usize,
        is_calc: bool,
        op: CmpOp,
        target: f64,
    },
    StrCompare {
        slot: usize,
        is_title: bool,
        is_calc: bool,
        op: CmpOp,
        target: &'a [u8],
    },
    BoolCompare {
        slot: usize,
        is_calc: bool,
        op: CmpOp,
        target: i64,
    },
    NullCompare {
        slot: usize,
        is_title: bool,
        is_calc: bool,
        is_eq: bool,
    },
    IsEmpty {
        slot: usize,
        is_title: bool,
        is_calc: bool,
        neg: bool,
    },
}

struct CompiledFilter<'a> {
    keys: [&'a [u8]; 8],
    key_count: usize,
    uses_title: bool,
    root: RustFilterNode<'a>,
}

fn cmp_ord(ord: std::cmp::Ordering, op: CmpOp) -> bool {
    match op {
        CmpOp::Eq => ord == std::cmp::Ordering::Equal,
        CmpOp::Ne => ord != std::cmp::Ordering::Equal,
        CmpOp::Gt => ord == std::cmp::Ordering::Greater,
        CmpOp::Ge => ord != std::cmp::Ordering::Less,
        CmpOp::Lt => ord == std::cmp::Ordering::Less,
        CmpOp::Le => ord != std::cmp::Ordering::Greater,
    }
}

fn json_obj_has_moss_error(bytes: &[u8]) -> bool {
    let mut found = false;
    let scanned = scan_json_object(bytes, |k, _| {
        if k == b"_moss_error" {
            found = true;
            return false;
        }
        true
    });
    if scanned {
        found
    } else {
        serde_json::from_slice::<serde_json::Value>(bytes)
            .ok()
            .is_some_and(|v| v.get("_moss_error").is_some())
    }
}

#[inline]
fn eval_multiselect_any(raw: Option<&[u8]>, tags: &[&[u8]], neg: bool) -> bool {
    let Some(bytes) = raw else {
        return neg;
    };
    if bytes.len() < 2 || bytes[0] != b'[' || bytes[bytes.len() - 1] != b']' {
        return neg;
    }
    let end = bytes.len() - 1;
    if end == 1 {
        return neg;
    }
    let mut i = 1;
    loop {
        if i >= end || bytes[i] != b'"' {
            break;
        }
        i += 1;
        let start = i;
        let mut escaped = false;
        while i < end && bytes[i] != b'"' {
            if bytes[i] == b'\\' {
                escaped = true;
                break;
            }
            i += 1;
        }
        if escaped || i >= end {
            break;
        }
        let item = &bytes[start..i];
        if tags.contains(&item) {
            return !neg;
        }
        i += 1;
        if i == end {
            return neg;
        }
        if bytes[i] != b',' {
            break;
        }
        i += 1;
    }
    if let Ok(serde_json::Value::Array(arr)) = serde_json::from_slice::<serde_json::Value>(bytes) {
        let hit = arr
            .iter()
            .any(|v| v.as_str().is_some_and(|s| tags.contains(&s.as_bytes())));
        return if neg { !hit } else { hit };
    }
    neg
}

impl<'a> CompiledFilter<'a> {
    #[inline]
    fn eval_row_prefix(&self, title: &str, values_prefix: &[u8]) -> bool {
        let mut slots: [Option<&[u8]>; 8] = [None; 8];
        let n = self.key_count;
        if n > 0 {
            let mut found = 0usize;
            let keys = &self.keys;
            let scanned = scan_json_object_prefix(values_prefix, |k, v| {
                let klen = k.len();
                let k0 = if klen > 0 { k[0] } else { 0 };
                for idx in 0..n {
                    let target = keys[idx];
                    if slots[idx].is_none()
                        && target.len() == klen
                        && (klen == 0 || target[0] == k0)
                        && target == k
                    {
                        slots[idx] = Some(v);
                        found += 1;
                        break;
                    }
                }
                found < n
            });
            if !scanned {
                return self.eval_row(title, values_prefix);
            }
        }
        eval_node(&self.root, title, &slots)
    }

    #[inline]
    fn eval_row(&self, title: &str, values_bytes: &[u8]) -> bool {
        let mut slots: [Option<&[u8]>; 8] = [None; 8];
        let n = self.key_count;
        if n > 0 {
            let mut found = 0usize;
            let keys = &self.keys;
            let scanned = scan_json_object(values_bytes, |k, v| {
                let klen = k.len();
                let k0 = if klen > 0 { k[0] } else { 0 };
                for idx in 0..n {
                    let target = keys[idx];
                    if slots[idx].is_none()
                        && target.len() == klen
                        && (klen == 0 || target[0] == k0)
                        && target == k
                    {
                        slots[idx] = Some(v);
                        found += 1;
                        break;
                    }
                }
                found < n
            });
            if !scanned {
                if let Ok(map) = serde_json::from_slice::<
                    std::collections::BTreeMap<String, serde_json::Value>,
                >(values_bytes)
                {
                    let mut owned: [Option<Vec<u8>>; 8] = Default::default();
                    for idx in 0..n {
                        if let Ok(k) = std::str::from_utf8(self.keys[idx]) {
                            if let Some(v) = map.get(k) {
                                owned[idx] = serde_json::to_vec(v).ok();
                            }
                        }
                    }
                    let mut tmp: [Option<&[u8]>; 8] = [None; 8];
                    for idx in 0..n {
                        tmp[idx] = owned[idx].as_deref();
                    }
                    return eval_node(&self.root, title, &tmp);
                }
            }
        }
        eval_node(&self.root, title, &slots)
    }
}

#[inline]
fn eval_node(node: &RustFilterNode<'_>, title: &str, slots: &[Option<&[u8]>; 8]) -> bool {
    match node {
        RustFilterNode::Const(b) => *b,
        RustFilterNode::All(items) => items.iter().all(|c| eval_node(c, title, slots)),
        RustFilterNode::Any(items) => items.iter().any(|c| eval_node(c, title, slots)),
        RustFilterNode::MultiSelectAny { slot, tags, neg } => {
            eval_multiselect_any(slots[*slot], tags.as_slice(), *neg)
        }
        RustFilterNode::SelectAny { slot, choices, neg } => {
            let choices = choices.as_slice();
            let hit = match slots[*slot] {
                None | Some(b"null") => false,
                Some(b) => {
                    if let Some(s) = unquoted_plain_str(b) {
                        choices.contains(&s.as_bytes())
                    } else if b[0] == b'"' {
                        serde_json::from_slice::<String>(b)
                            .ok()
                            .is_some_and(|s| choices.contains(&s.as_bytes()))
                    } else {
                        false
                    }
                }
            };
            if *neg { !hit } else { hit }
        }
        RustFilterNode::DateCompare {
            slot,
            date_only,
            op,
            target,
        } => {
            let owned_str;
            let val: Option<&[u8]> = match slots[*slot] {
                None | Some(b"null") => None,
                Some(b) if b[0] == b'"' => {
                    if let Some(s) = unquoted_plain_str(b) {
                        Some(s.as_bytes())
                    } else {
                        owned_str = serde_json::from_slice::<String>(b).ok();
                        owned_str.as_deref().map(str::as_bytes)
                    }
                }
                Some(b) if b[0] == b'{' => {
                    let mut start_raw = None;
                    let scanned = scan_json_object(b, |k, v| {
                        if k == b"start" {
                            start_raw = Some(v);
                            return false;
                        }
                        true
                    });
                    if scanned {
                        match start_raw {
                            Some(sb) if sb[0] == b'"' => {
                                if let Some(s) = unquoted_plain_str(sb) {
                                    Some(s.as_bytes())
                                } else {
                                    owned_str = serde_json::from_slice::<String>(sb).ok();
                                    owned_str.as_deref().map(str::as_bytes)
                                }
                            }
                            _ => None,
                        }
                    } else {
                        owned_str = serde_json::from_slice::<serde_json::Value>(b)
                            .ok()
                            .and_then(|v| v.get("start")?.as_str().map(str::to_owned));
                        owned_str.as_deref().map(str::as_bytes)
                    }
                }
                Some(b) => Some(b),
            };
            let Some(mut bytes) = val else {
                return matches!(op, CmpOp::Ne);
            };
            if *date_only && bytes.len() > 10 && bytes.is_ascii() {
                bytes = &bytes[..10];
            } else if *date_only && !bytes.is_ascii() {
                if let Ok(s) = std::str::from_utf8(bytes) {
                    if let Some((idx, _)) = s.char_indices().nth(10) {
                        bytes = &bytes[..idx];
                    }
                }
            }
            cmp_ord(bytes.cmp(*target), *op)
        }
        RustFilterNode::NumCompare {
            slot,
            is_calc,
            op,
            target,
        } => {
            let Some(b) = slots[*slot] else {
                return matches!(op, CmpOp::Ne);
            };
            if b == b"null" {
                return matches!(op, CmpOp::Ne);
            }
            if *is_calc && b[0] == b'{' && json_obj_has_moss_error(b) {
                return matches!(op, CmpOp::Ne);
            }
            let num = if b[0] == b'-' || b[0].is_ascii_digit() {
                fast_parse_f64(b)
            } else if b == b"true" {
                Some(1.0)
            } else if b == b"false" {
                Some(0.0)
            } else {
                None
            };
            match num {
                Some(v) => match op {
                    CmpOp::Eq => v == *target,
                    CmpOp::Ne => v != *target,
                    CmpOp::Gt => v > *target,
                    CmpOp::Ge => v >= *target,
                    CmpOp::Lt => v < *target,
                    CmpOp::Le => v <= *target,
                },
                None => matches!(op, CmpOp::Ne | CmpOp::Gt | CmpOp::Ge),
            }
        }
        RustFilterNode::StrCompare {
            slot,
            is_title,
            is_calc,
            op,
            target,
        } => {
            if *is_title {
                return cmp_ord(title.as_bytes().cmp(*target), *op);
            }
            let Some(b) = slots[*slot] else {
                return matches!(op, CmpOp::Ne);
            };
            if b == b"null" {
                return matches!(op, CmpOp::Ne);
            }
            if *is_calc && b[0] == b'{' && json_obj_has_moss_error(b) {
                return matches!(op, CmpOp::Ne);
            }
            if b[0] == b'"' {
                if let Some(s) = unquoted_plain_str(b) {
                    return cmp_ord(s.as_bytes().cmp(*target), *op);
                }
                if let Ok(s) = serde_json::from_slice::<String>(b) {
                    return cmp_ord(s.as_bytes().cmp(*target), *op);
                }
            }
            if b[0] == b'-' || b[0].is_ascii_digit() || b == b"true" || b == b"false" {
                return matches!(op, CmpOp::Ne | CmpOp::Lt | CmpOp::Le);
            }
            cmp_ord(b.cmp(*target), *op)
        }
        RustFilterNode::BoolCompare {
            slot,
            is_calc,
            op,
            target,
        } => {
            let Some(b) = slots[*slot] else {
                return matches!(op, CmpOp::Ne);
            };
            if b == b"null" {
                return matches!(op, CmpOp::Ne);
            }
            if *is_calc && b[0] == b'{' && json_obj_has_moss_error(b) {
                return matches!(op, CmpOp::Ne);
            }
            let v = if b == b"true" {
                Some(1.0)
            } else if b == b"false" {
                Some(0.0)
            } else if b[0] == b'-' || b[0].is_ascii_digit() {
                fast_parse_f64(b)
            } else {
                None
            };
            match v {
                Some(n) => {
                    let t = *target as f64;
                    match op {
                        CmpOp::Eq => n == t,
                        CmpOp::Ne => n != t,
                        CmpOp::Gt => n > t,
                        CmpOp::Ge => n >= t,
                        CmpOp::Lt => n < t,
                        CmpOp::Le => n <= t,
                    }
                }
                None => matches!(op, CmpOp::Ne | CmpOp::Gt | CmpOp::Ge),
            }
        }
        RustFilterNode::NullCompare {
            slot,
            is_title,
            is_calc,
            is_eq,
        } => {
            let is_null = if *is_title {
                false
            } else {
                match slots[*slot] {
                    None | Some(b"null") => true,
                    Some(b) if *is_calc && b[0] == b'{' => json_obj_has_moss_error(b),
                    _ => false,
                }
            };
            if *is_eq { is_null } else { !is_null }
        }
        RustFilterNode::IsEmpty {
            slot,
            is_title,
            is_calc,
            neg,
        } => {
            let empty = if *is_title {
                title.is_empty()
            } else {
                match slots[*slot] {
                    None | Some(b"null") | Some(b"\"\"") => true,
                    Some(b) if *is_calc && b[0] == b'{' => json_obj_has_moss_error(b),
                    _ => false,
                }
            };
            if *neg { !empty } else { empty }
        }
    }
}

fn compile_rust_filter<'a>(
    f: &'a FilterExpr,
    db: &'a Database,
) -> Result<Option<CompiledFilter<'a>>> {
    let mut keys: [&'a [u8]; 8] = [&[]; 8];
    let mut key_count = 0usize;
    let mut uses_title = false;
    let Some(root) = compile_rust_node(f, db, &mut keys, &mut key_count, &mut uses_title, 0)?
    else {
        return Ok(None);
    };
    Ok(Some(CompiledFilter {
        keys,
        key_count,
        uses_title,
        root,
    }))
}

fn intern_slot<'a>(
    keys: &mut [&'a [u8]; 8],
    key_count: &mut usize,
    prop_id: &'a str,
) -> Option<usize> {
    if !is_safe_json_path_key(prop_id) {
        return None;
    }
    let bytes = prop_id.as_bytes();
    for idx in 0..*key_count {
        if keys[idx] == bytes {
            return Some(idx);
        }
    }
    if *key_count >= 8 {
        return None;
    }
    let slot = *key_count;
    keys[slot] = bytes;
    *key_count += 1;
    Some(slot)
}

fn compile_rust_node<'a>(
    f: &'a FilterExpr,
    db: &'a Database,
    keys: &mut [&'a [u8]; 8],
    key_count: &mut usize,
    uses_title: &mut bool,
    depth: usize,
) -> Result<Option<RustFilterNode<'a>>> {
    if depth > 12 {
        return Err(invalid("filter too deep"));
    }
    match f {
        FilterExpr::All(items) | FilterExpr::Any(items) => {
            if items.len() > 100 {
                return Err(invalid("too many filters"));
            }
            if items.is_empty() {
                return Ok(Some(RustFilterNode::Const(matches!(f, FilterExpr::All(_)))));
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Some(node) =
                    compile_rust_node(item, db, keys, key_count, uses_title, depth + 1)?
                else {
                    return Ok(None);
                };
                out.push(node);
            }
            Ok(Some(if matches!(f, FilterExpr::All(_)) {
                RustFilterNode::All(out)
            } else {
                RustFilterNode::Any(out)
            }))
        }
        FilterExpr::Rule(rule) => {
            let prop = db
                .properties
                .iter()
                .find(|p| p.id == rule.property_id)
                .ok_or_else(|| invalid("unknown property"))?;
            let is_title = prop.kind == crate::PropertyKind::Title;
            let is_calc = matches!(
                prop.kind,
                crate::PropertyKind::Formula | crate::PropertyKind::Rollup
            );
            if prop.kind == crate::PropertyKind::MultiSelect
                && matches!(
                    rule.op,
                    FilterOp::Eq | FilterOp::Ne | FilterOp::Contains | FilterOp::NotContains
                )
            {
                let neg = matches!(rule.op, FilterOp::Ne | FilterOp::NotContains);
                if let Some(tag) = rule.value.as_str() {
                    let Some(slot) = intern_slot(keys, key_count, &prop.id) else {
                        return Ok(None);
                    };
                    return Ok(Some(RustFilterNode::MultiSelectAny {
                        slot,
                        tags: SmallBytesList::Inline([tag.as_bytes(), &[], &[], &[]], 1),
                        neg,
                    }));
                }
                if let Some(items) = rule.value.as_array() {
                    if let Some(tags) = SmallBytesList::from_value_array(items) {
                        let Some(slot) = intern_slot(keys, key_count, &prop.id) else {
                            return Ok(None);
                        };
                        return Ok(Some(RustFilterNode::MultiSelectAny { slot, tags, neg }));
                    }
                }
            }
            if matches!(
                prop.kind,
                crate::PropertyKind::Select | crate::PropertyKind::Status
            ) && matches!(rule.op, FilterOp::Eq | FilterOp::Ne)
            {
                if let Some(items) = rule.value.as_array() {
                    if let Some(choices) = SmallBytesList::from_value_array(items) {
                        let Some(slot) = intern_slot(keys, key_count, &prop.id) else {
                            return Ok(None);
                        };
                        return Ok(Some(RustFilterNode::SelectAny {
                            slot,
                            choices,
                            neg: rule.op == FilterOp::Ne,
                        }));
                    }
                }
            }
            match rule.op {
                FilterOp::IsEmpty | FilterOp::IsNotEmpty => {
                    let slot = if is_title {
                        *uses_title = true;
                        0
                    } else {
                        let Some(s) = intern_slot(keys, key_count, &prop.id) else {
                            return Ok(None);
                        };
                        s
                    };
                    return Ok(Some(RustFilterNode::IsEmpty {
                        slot,
                        is_title,
                        is_calc,
                        neg: rule.op == FilterOp::IsNotEmpty,
                    }));
                }
                FilterOp::Contains | FilterOp::NotContains => return Ok(None),
                _ => {}
            }
            let op = match rule.op {
                FilterOp::Eq => CmpOp::Eq,
                FilterOp::Ne => CmpOp::Ne,
                FilterOp::Gt => CmpOp::Gt,
                FilterOp::Ge => CmpOp::Ge,
                FilterOp::Lt => CmpOp::Lt,
                FilterOp::Le => CmpOp::Le,
                _ => unreachable!(),
            };
            let slot = if is_title {
                *uses_title = true;
                0
            } else {
                let Some(s) = intern_slot(keys, key_count, &prop.id) else {
                    return Ok(None);
                };
                s
            };
            match &rule.value {
                serde_json::Value::Null => {
                    if matches!(op, CmpOp::Eq | CmpOp::Ne) {
                        Ok(Some(RustFilterNode::NullCompare {
                            slot,
                            is_title,
                            is_calc,
                            is_eq: matches!(op, CmpOp::Eq),
                        }))
                    } else {
                        Ok(None)
                    }
                }
                serde_json::Value::Bool(b) => {
                    if is_title || prop.kind == crate::PropertyKind::Date {
                        return Ok(None);
                    }
                    Ok(Some(RustFilterNode::BoolCompare {
                        slot,
                        is_calc,
                        op,
                        target: *b as i64,
                    }))
                }
                serde_json::Value::Number(n) => {
                    if is_title || prop.kind == crate::PropertyKind::Date {
                        return Ok(None);
                    }
                    let target = n.as_f64().ok_or_else(|| invalid("invalid number"))?;
                    Ok(Some(RustFilterNode::NumCompare {
                        slot,
                        is_calc,
                        op,
                        target,
                    }))
                }
                serde_json::Value::String(s) => {
                    if prop.kind == crate::PropertyKind::Date {
                        let date_only = s.len() == 10
                            && s.as_bytes()[4] == b'-'
                            && s.as_bytes()[7] == b'-'
                            && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok();
                        Ok(Some(RustFilterNode::DateCompare {
                            slot,
                            date_only,
                            op,
                            target: s.as_bytes(),
                        }))
                    } else {
                        Ok(Some(RustFilterNode::StrCompare {
                            slot,
                            is_title,
                            is_calc,
                            op,
                            target: s.as_bytes(),
                        }))
                    }
                }
                _ => Ok(None),
            }
        }
    }
}

fn property_expr_for(prop: &crate::Property, args: &mut Vec<SqlValue>) -> String {
    if prop.kind == crate::PropertyKind::Title {
        return "title".into();
    }
    if is_safe_json_path_key(&prop.id) {
        let path = json_prop_path(&prop.id);
        if prop.kind == crate::PropertyKind::Date {
            let start_path = json_prop_subpath(&prop.id, "start");
            args.push(SqlValue::Text(path.clone()));
            args.push(SqlValue::Text(start_path));
            args.push(SqlValue::Text(path));
            "CASE WHEN json_type(records.values_json,?)='object' THEN json_extract(records.values_json,?) ELSE json_extract(records.values_json,?) END".into()
        } else if matches!(
            prop.kind,
            crate::PropertyKind::Formula | crate::PropertyKind::Rollup
        ) {
            let err_path = json_prop_subpath(&prop.id, "_moss_error");
            args.push(SqlValue::Text(err_path));
            args.push(SqlValue::Text(path));
            "CASE WHEN json_type(records.values_json,?) IS NOT NULL THEN NULL ELSE json_extract(records.values_json,?) END".into()
        } else {
            args.push(SqlValue::Text(path));
            "json_extract(records.values_json,?)".into()
        }
    } else {
        args.push(SqlValue::Text(prop.id.clone()));
        if prop.kind == crate::PropertyKind::Date {
            "(SELECT CASE WHEN type='object' THEN json_extract(value,'$.start') ELSE value END FROM json_each(records.values_json) WHERE key=? LIMIT 1)".into()
        } else if matches!(
            prop.kind,
            crate::PropertyKind::Formula | crate::PropertyKind::Rollup
        ) {
            "(SELECT CASE WHEN type='object' THEN CASE WHEN json_type(value,'$._moss_error') IS NOT NULL THEN NULL ELSE value END ELSE value END FROM json_each(records.values_json) WHERE key=? LIMIT 1)".into()
        } else {
            "(SELECT value FROM json_each(records.values_json) WHERE key=? LIMIT 1)".into()
        }
    }
}

pub(crate) fn property_expr(id: &str, db: &Database, args: &mut Vec<SqlValue>) -> Result<String> {
    let prop = db
        .properties
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| invalid("unknown property"))?;
    Ok(property_expr_for(prop, args))
}
pub(crate) fn filter_sql(
    f: &FilterExpr,
    db: &Database,
    args: &mut Vec<SqlValue>,
    depth: usize,
) -> Result<String> {
    if depth > 12 {
        return Err(invalid("filter too deep"));
    }
    match f {
        FilterExpr::All(items) | FilterExpr::Any(items) => {
            if items.len() > 100 {
                return Err(invalid("too many filters"));
            }
            if items.is_empty() {
                return Ok(if matches!(f, FilterExpr::All(_)) {
                    "1"
                } else {
                    "0"
                }
                .into());
            }
            let parts: Vec<String> = items
                .iter()
                .map(|x| filter_sql(x, db, args, depth + 1))
                .collect::<Result<_>>()?;
            Ok(format!(
                "({})",
                parts.join(if matches!(f, FilterExpr::All(_)) {
                    " AND "
                } else {
                    " OR "
                })
            ))
        }
        FilterExpr::Rule(rule) => {
            let prop = db
                .properties
                .iter()
                .find(|p| p.id == rule.property_id)
                .ok_or_else(|| invalid("unknown property"))?;
            if prop.kind == crate::PropertyKind::MultiSelect
                && matches!(
                    rule.op,
                    FilterOp::Eq | FilterOp::Ne | FilterOp::Contains | FilterOp::NotContains
                )
            {
                let neg = matches!(rule.op, FilterOp::Ne | FilterOp::NotContains);
                let safe_path = is_safe_json_path_key(&prop.id).then(|| json_prop_path(&prop.id));
                if let Some(tag) = rule.value.as_str() {
                    if let Some(path) = safe_path {
                        args.push(SqlValue::Text(path.clone()));
                        args.push(SqlValue::Text(path));
                        args.push(SqlValue::Text(tag.to_owned()));
                        return Ok(if neg {
                            "(json_type(records.values_json,?) IS NOT 'array' OR NOT EXISTS (SELECT 1 FROM json_each(records.values_json,?) item WHERE item.value=?))".into()
                        } else {
                            "(json_type(records.values_json,?)='array' AND EXISTS (SELECT 1 FROM json_each(records.values_json,?) item WHERE item.value=?))".into()
                        });
                    }
                    args.push(SqlValue::Text(rule.property_id.clone()));
                    args.push(SqlValue::Text(tag.to_owned()));
                    return Ok(format!(
                        "{}EXISTS (SELECT 1 FROM json_each(records.values_json) p, json_each(p.value) item WHERE p.key=? AND p.type='array' AND item.value=?)",
                        if neg { "NOT " } else { "" }
                    ));
                }
                if let Some(items) = rule.value.as_array() {
                    let tags: Vec<&str> = items
                        .iter()
                        .filter_map(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !tags.is_empty() {
                        let placeholders = vec!["?"; tags.len()].join(", ");
                        if let Some(path) = safe_path {
                            args.push(SqlValue::Text(path.clone()));
                            args.push(SqlValue::Text(path));
                            for tag in &tags {
                                args.push(SqlValue::Text((*tag).to_owned()));
                            }
                            return Ok(if neg {
                                format!(
                                    "(json_type(records.values_json,?) IS NOT 'array' OR NOT EXISTS (SELECT 1 FROM json_each(records.values_json,?) item WHERE item.value IN ({placeholders})))"
                                )
                            } else {
                                format!(
                                    "(json_type(records.values_json,?)='array' AND EXISTS (SELECT 1 FROM json_each(records.values_json,?) item WHERE item.value IN ({placeholders})))"
                                )
                            });
                        }
                        args.push(SqlValue::Text(rule.property_id.clone()));
                        for tag in &tags {
                            args.push(SqlValue::Text((*tag).to_owned()));
                        }
                        return Ok(format!(
                            "{}EXISTS (SELECT 1 FROM json_each(records.values_json) p, json_each(p.value) item WHERE p.key=? AND p.type='array' AND item.value IN ({placeholders}))",
                            if neg { "NOT " } else { "" }
                        ));
                    }
                }
            }
            if matches!(
                prop.kind,
                crate::PropertyKind::Select | crate::PropertyKind::Status
            ) && matches!(rule.op, FilterOp::Eq | FilterOp::Ne)
            {
                if let Some(items) = rule.value.as_array() {
                    let choices: Vec<&str> = items
                        .iter()
                        .filter_map(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !choices.is_empty() {
                        let e = property_expr_for(prop, args);
                        for choice in &choices {
                            args.push(SqlValue::Text((*choice).to_owned()));
                        }
                        let placeholders = vec!["?"; choices.len()].join(", ");
                        return Ok(if rule.op == FilterOp::Ne {
                            format!("(COALESCE({e} NOT IN ({placeholders}), 1))")
                        } else {
                            format!("({e} IN ({placeholders}))")
                        });
                    }
                }
            }
            let mut e = property_expr_for(prop, args);
            let date_only = prop.kind == crate::PropertyKind::Date
                && rule.value.as_str().is_some_and(|v| {
                    v.len() == 10
                        && v.as_bytes()[4] == b'-'
                        && v.as_bytes()[7] == b'-'
                        && chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").is_ok()
                })
                && matches!(
                    rule.op,
                    FilterOp::Eq
                        | FilterOp::Ne
                        | FilterOp::Gt
                        | FilterOp::Ge
                        | FilterOp::Lt
                        | FilterOp::Le
                );
            if date_only {
                e = format!("substr({e},1,10)");
            }
            match rule.op {
                FilterOp::IsEmpty => Ok(format!("(COALESCE({e}, '')='')")),
                FilterOp::IsNotEmpty => Ok(format!("(COALESCE({e}, '')<>'')")),
                op => {
                    let v = match &rule.value {
                        serde_json::Value::Null => SqlValue::Null,
                        serde_json::Value::Bool(b) => SqlValue::Integer(*b as i64),
                        serde_json::Value::Number(n) => n
                            .as_i64()
                            .map(SqlValue::Integer)
                            .or_else(|| n.as_f64().map(SqlValue::Real))
                            .ok_or_else(|| invalid("invalid number"))?,
                        serde_json::Value::String(s) => SqlValue::Text(s.clone()),
                        _ => SqlValue::Text(encode(&rule.value)?),
                    };
                    args.push(v);
                    let operator = match op {
                        FilterOp::Eq => "IS",
                        FilterOp::Ne => "IS NOT",
                        FilterOp::Gt => ">",
                        FilterOp::Ge => ">=",
                        FilterOp::Lt => "<",
                        FilterOp::Le => "<=",
                        FilterOp::Contains => "LIKE",
                        FilterOp::NotContains => "NOT LIKE",
                        _ => unreachable!(),
                    };
                    if matches!(op, FilterOp::Contains | FilterOp::NotContains) {
                        let last = args.last_mut().unwrap();
                        if let SqlValue::Text(s) = last {
                            *s = format!(
                                "%{}%",
                                s.replace('\\', "\\\\")
                                    .replace('%', "\\%")
                                    .replace('_', "\\_")
                            );
                        }
                    }
                    Ok(format!(
                        "({e} {operator} ?{})",
                        if matches!(op, FilterOp::Contains | FilterOp::NotContains) {
                            " ESCAPE '\\'"
                        } else {
                            ""
                        }
                    ))
                }
            }
        }
    }
}

#[cfg(test)]
mod query_regression_tests {
    use super::*;
    use crate::{Database, FilterRule, Property, PropertyKind, SortRule};
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn missing_values_sort_last_in_both_directions_and_null_filters_work() {
        let mut store = Store::in_memory().unwrap();
        let workspace = store.create_workspace("Test", "").unwrap();
        let page = store
            .create_page(&workspace.id, None, "Records", "", PageKind::Database)
            .unwrap();
        let db = Database {
            id: new_id(),
            page_id: page.id,
            name: "Records".into(),
            properties: vec![Property {
                id: "rank".into(),
                name: "Rank".into(),
                kind: PropertyKind::Number,
                config: json!({}),
            }],
            views: vec![],
        };
        store.save_database(&db).unwrap();
        for (name, rank) in [("low", Some(1)), ("high", Some(2)), ("missing", None)] {
            let mut values = BTreeMap::new();
            if let Some(rank) = rank {
                values.insert("rank".into(), json!(rank));
            }
            let t = now();
            store
                .save_record(&Record {
                    id: new_id(),
                    database_id: db.id.clone(),
                    page_id: None,
                    title: name.into(),
                    values,
                    created_at: t.clone(),
                    updated_at: t,
                    deleted_at: None,
                })
                .unwrap();
        }
        for (descending, expected) in [
            (false, vec!["low", "high", "missing"]),
            (true, vec!["high", "low", "missing"]),
        ] {
            let q = RecordQuery {
                sorts: vec![SortRule {
                    property_id: "rank".into(),
                    descending,
                }],
                ..RecordQuery::default()
            };
            let names: Vec<String> = store
                .query_records(&db.id, &q)
                .unwrap()
                .into_iter()
                .map(|r| r.title)
                .collect();
            assert_eq!(names, expected);
            let first = RecordQuery {
                limit: 1,
                ..q.clone()
            };
            let second = RecordQuery {
                limit: 1,
                offset: 1,
                ..q
            };
            assert_eq!(
                store.query_records(&db.id, &first).unwrap()[0].title,
                expected[0]
            );
            assert_eq!(
                store.query_records(&db.id, &second).unwrap()[0].title,
                expected[1]
            );
        }
        let q = RecordQuery {
            filter: Some(FilterExpr::Rule(FilterRule {
                property_id: "rank".into(),
                op: FilterOp::Eq,
                value: json!(null),
            })),
            ..RecordQuery::default()
        };
        assert_eq!(store.query_records(&db.id, &q).unwrap()[0].title, "missing");
    }
}
