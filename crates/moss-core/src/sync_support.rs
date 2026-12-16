//! Low-level hooks exposed for `moss-sync` so remote sync operations can apply
//! inside the same SQLite database and keep derived local indexes up to date.

use crate::{Page, Store, calculation, page_covers, search};
use rusqlite::{Connection, Result, Transaction};
use std::path::PathBuf;

impl Store {
    /// Borrow the underlying SQLite connection (used by `moss-sync`).
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Mutably borrow the underlying SQLite connection (used by `moss-sync`).
    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Return the directory containing the SQLite database file, if backed by disk.
    pub fn data_dir(&self) -> Option<PathBuf> {
        self.conn
            .path()
            .filter(|p| !p.is_empty())
            .and_then(|p| std::path::Path::new(p).parent())
            .map(PathBuf::from)
    }

    /// Return the cover-assets directory next to this database, if backed by disk.
    pub fn cover_assets_dir(&self) -> Option<PathBuf> {
        self.data_dir().map(|dir| dir.join("cover-assets"))
    }

    /// Save validated raw asset bytes into `cover-assets/` and return their SHA-256 digest.
    pub fn save_cover_asset_bytes(&self, bytes: &[u8]) -> Result<String> {
        page_covers::save_asset(&self.conn, bytes)
    }
}

/// Update the FTS5 index for a page, block, record, or transcript inside an active transaction.
pub fn index_search_entry(tx: &Transaction<'_>, key: &str, page: &Page, body: &str) -> Result<()> {
    search::index(tx, key, page, body)
}

/// Remove a key from the FTS5 index inside an active transaction.
pub fn remove_search_entry(tx: &Transaction<'_>, key: &str) -> Result<()> {
    search::remove(tx, key)
}

/// Look up a page by ID inside an active transaction.
pub fn get_page_tx(tx: &Transaction<'_>, page_id: &str) -> Result<Option<Page>> {
    search::page(tx, page_id)
}

/// Refresh derived formula and rollup values for a batch of record IDs inside an active transaction.
pub fn refresh_calculations_tx(tx: &Transaction<'_>, record_ids: &[String]) -> Result<()> {
    calculation::refresh(tx, record_ids)
}
