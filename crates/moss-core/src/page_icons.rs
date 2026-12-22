use crate::{
    Page, PageKind, Store, now,
    page_covers::{self, ValidatedImage},
    search,
    store::{encode, invalid},
};
use image::GenericImageView;
use regex::Regex;
use rusqlite::{OptionalExtension, Result, TransactionBehavior, params};
use std::{path::Path, sync::OnceLock};

/// Prefix for managed custom image icons stored as SHA-256 asset digests.
pub const CUSTOM_ICON_PREFIX: &str = "asset:";

/// Extract the managed image asset digest when `icon` is a custom uploaded icon.
pub fn custom_icon_asset(icon: &str) -> Option<&str> {
    icon.strip_prefix(CUSTOM_ICON_PREFIX)
        .filter(|digest| page_covers::valid_digest(digest))
}

/// Format a managed image asset digest as an icon string.
pub fn format_custom_icon(digest: &str) -> String {
    format!("{CUSTOM_ICON_PREFIX}{digest}")
}

// Accept one pictographic grapheme, a flag, a keycap, or a managed custom image asset.
// The limit bounds malformed sequences while allowing multi-person ZWJ emoji.
fn valid_icon(icon: &str) -> bool {
    if icon.is_empty() || custom_icon_asset(icon).is_some() {
        return true;
    }
    if icon.len() > 64 {
        return false;
    }
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            Regex::new(concat!(
                r"\A(?:",
                r"\p{Extended_Pictographic}\x{FE0F}?[\x{1F3FB}-\x{1F3FF}]?",
                r"(?:\x{200D}\p{Extended_Pictographic}\x{FE0F}?[\x{1F3FB}-\x{1F3FF}]?)*",
                r"|\p{Regional_Indicator}{2}",
                r"|[0-9#*]\x{FE0F}?\x{20E3}",
                r"|\x{1F3F4}[\x{E0020}-\x{E007E}]+\x{E007F}",
                r")\z"
            ))
            .expect("valid icon expression")
        })
        .is_match(icon)
}

fn prepare_icon_bytes(bytes: &[u8]) -> std::result::Result<ValidatedImage, String> {
    let decoded = page_covers::decode_image(bytes)
        .ok_or_else(|| "icon must be a PNG, JPEG, or WebP image up to 12 MiB".to_string())?;
    let (w, h) = decoded.dimensions();
    if w.min(h) <= 280 && w.max(h) <= 560 {
        return Ok(ValidatedImage::from_prevalidated(bytes.to_vec()));
    }
    let scale = (280. / w.min(h).max(1) as f32).min(560. / w.max(h).max(1) as f32);
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let resized = decoded.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3);
    let mut out = std::io::Cursor::new(Vec::new());
    resized
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| format!("icon encode failed: {e}"))?;
    Ok(ValidatedImage::from_prevalidated(out.into_inner()))
}

/// Read, validate, and proportionally resize a local image file off-thread for use as a custom icon.
pub fn prepare_icon_image_from_file(
    path: impl AsRef<Path>,
) -> std::result::Result<ValidatedImage, String> {
    let validated = ValidatedImage::from_file(path)?;
    prepare_icon_bytes(validated.bytes())
}

impl Store {
    /// Import a local image for use as a custom page or workspace icon.
    /// Large images are resized proportionally while preserving transparency.
    pub fn import_icon_image(&self, bytes: &[u8]) -> Result<(String, Vec<u8>)> {
        let prepared = prepare_icon_bytes(bytes).map_err(|e| invalid(&e))?;
        let digest = self.store_validated_image(&prepared)?;
        Ok((digest, prepared.bytes().to_vec()))
    }

    /// List recently used custom icon digests in a workspace (live pages and workspace icon).
    pub fn list_custom_icon_assets(&self, workspace_id: &str, limit: usize) -> Result<Vec<String>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT json_extract(data, '$.icon') AS icon \
             FROM pages \
             WHERE json_extract(data, '$.workspace_id') = ?1 \
               AND json_extract(data, '$.deleted_at') IS NULL \
               AND json_extract(data, '$.icon') LIKE 'asset:%' \
             ORDER BY json_extract(data, '$.updated_at') DESC \
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![workspace_id, limit as i64], |r| {
            r.get::<_, String>(0)
        })?;
        for row in rows {
            let icon = row?;
            if let Some(asset) = custom_icon_asset(&icon) {
                if seen.insert(asset.to_owned()) {
                    out.push(asset.to_owned());
                }
            }
        }
        if out.len() < limit {
            let ws_icon: Option<String> = self
                .conn
                .query_row(
                    "SELECT json_extract(data, '$.icon') FROM workspaces WHERE id=?1",
                    [workspace_id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if let Some(asset) = ws_icon.as_deref().and_then(custom_icon_asset) {
                if seen.insert(asset.to_owned()) {
                    out.push(asset.to_owned());
                }
            }
        }
        Ok(out)
    }

    /// Change one page icon while preserving newer changes to other fields.
    pub fn set_page_icon_if_unchanged(
        &mut self,
        workspace_id: &str,
        page_id: &str,
        expected_icon: &str,
        new_icon: &str,
    ) -> Result<Page> {
        if !valid_icon(new_icon) {
            return Err(invalid(
                "icon must be one emoji, an uploaded image, or empty",
            ));
        }
        if let Some(asset) = custom_icon_asset(new_icon) {
            self.read_cover_image(asset)?;
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut page = search::page(&tx, page_id)?.ok_or_else(|| invalid("page missing"))?;
        if page.workspace_id != workspace_id || page.deleted_at.is_some() {
            return Err(invalid("page is not live in this workspace"));
        }
        if page.kind == PageKind::Record {
            let owner: Option<String> = tx.query_row(
                "SELECT d.page_id FROM records r JOIN databases d ON d.id=r.database_id JOIN pages p ON p.id=d.page_id WHERE r.page_id=?1 AND r.deleted_at IS NULL AND p.deleted_at IS NULL AND p.workspace_id=?2",
                params![page_id, workspace_id], |r| r.get(0),
            ).optional()?;
            if owner.as_deref() != page.parent_id.as_deref() || owner.is_none() {
                return Err(invalid("record page is not linked to a live database"));
            }
        }
        if page.icon != expected_icon {
            return Err(invalid("icon changed in another editor"));
        }
        page.icon = new_icon.to_owned();
        page.updated_at = now();
        tx.execute(
            "UPDATE pages SET data=?1 WHERE id=?2",
            params![encode(&page)?, page.id],
        )?;
        tx.commit()?;
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Block, Database, DatabaseView, PageFont, Property, PropertyKind, ViewKind, new_id,
    };
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn emoji_validation_accepts_single_sequences_and_rejects_text() {
        for value in [
            "",
            "📄",
            "👍🏽",
            "👩🏽‍💻",
            "👨‍👩‍👧‍👦",
            "🇦🇺",
            "1️⃣",
            "❤️",
            "🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
        ] {
            assert!(valid_icon(value), "expected {value:?}");
        }
        for value in [
            "hello",
            "https://example.com/icon",
            "📄📄",
            "🇦",
            "a\n",
            "😀\u{200d}a",
            "123",
            "👩\u{200d}",
        ] {
            assert!(!valid_icon(value), "unexpected {value:?}");
        }
        assert!(!valid_icon(&"👩‍".repeat(30)));
    }

    #[test]
    fn update_preserves_latest_page_data_and_rejects_conflicts() {
        let mut s = Store::in_memory().unwrap();
        let w = s.create_workspace("Workspace", "").unwrap();
        let other = s.create_workspace("Other", "").unwrap();
        let mut page = s
            .create_page(&w.id, None, "Before", "📄", PageKind::Document)
            .unwrap();
        let body = Block::paragraph(&page.id, "retained", 0);
        s.save_blocks(&page.id, std::slice::from_ref(&body))
            .unwrap();
        page.title = "Latest title".into();
        page.settings.font = PageFont::Mono;
        s.update_page(&page).unwrap();
        let updated = s
            .set_page_icon_if_unchanged(&w.id, &page.id, "📄", "👩🏽‍💻")
            .unwrap();
        assert_eq!(updated.title, "Latest title");
        assert_eq!(updated.settings.font, PageFont::Mono);
        assert_eq!(s.get_blocks(&page.id).unwrap()[0].id, body.id);
        assert!(
            s.set_page_icon_if_unchanged(&w.id, &page.id, "📄", "✅")
                .is_err()
        );
        assert!(
            s.set_page_icon_if_unchanged(&other.id, &page.id, "👩🏽‍💻", "✅")
                .is_err()
        );
        assert!(
            s.set_page_icon_if_unchanged(&w.id, &page.id, "👩🏽‍💻", "abc")
                .is_err()
        );
        assert_eq!(s.get_page(&page.id).unwrap().unwrap().icon, "👩🏽‍💻");
        assert_eq!(
            s.set_page_icon_if_unchanged(&w.id, &page.id, "👩🏽‍💻", "")
                .unwrap()
                .icon,
            ""
        );
        s.delete_page(&page.id).unwrap();
        assert!(
            s.set_page_icon_if_unchanged(&w.id, &page.id, "", "✅")
                .is_err()
        );
    }

    #[test]
    fn linked_record_page_uses_same_guard_and_rejects_trash() {
        let mut s = Store::in_memory().unwrap();
        let w = s.create_workspace("Workspace", "").unwrap();
        let db = Database {
            id: new_id(),
            page_id: String::new(),
            name: "Tasks".into(),
            properties: vec![Property {
                id: "title".into(),
                name: "Name".into(),
                kind: PropertyKind::Title,
                config: json!({}),
            }],
            views: vec![DatabaseView {
                id: new_id(),
                name: "Table".into(),
                kind: ViewKind::Table,
                query: Default::default(),
                config: json!({}),
            }],
        };
        s.create_database_page(&w.id, None, "Tasks", "", db.clone())
            .unwrap();
        let record = s.create_record(&db.id, "Task", &BTreeMap::new()).unwrap();
        let page = s.ensure_record_page(&record.id).unwrap();
        let saved = s
            .set_page_icon_if_unchanged(&w.id, &page.id, "", "🚀")
            .unwrap();
        assert_eq!(saved.icon, "🚀");
        assert_eq!(s.get_record(&record.id).unwrap().unwrap().title, "Task");
        s.delete_record(&record.id).unwrap();
        assert!(
            s.set_page_icon_if_unchanged(&w.id, &page.id, "🚀", "✅")
                .is_err()
        );
    }

    #[test]
    fn custom_icon_import_validates_downscales_and_round_trips_archive() {
        let path = std::env::temp_dir().join(format!("moss-custom-icon-{}", new_id()));
        std::fs::create_dir_all(&path).unwrap();
        let mut store = Store::open(path.join("source.sqlite3")).unwrap();
        let ws = store.create_workspace("Icons", "").unwrap();
        let page = store
            .create_page(&ws.id, None, "Logo page", "", PageKind::Document)
            .unwrap();

        let mut small_png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(32, 32)
            .write_to(&mut small_png, image::ImageFormat::Png)
            .unwrap();
        let small_png = small_png.into_inner();
        let (small_digest, saved_bytes) = store.import_icon_image(&small_png).unwrap();
        assert_eq!(saved_bytes, small_png);
        let small_icon = format_custom_icon(&small_digest);
        assert_eq!(custom_icon_asset(&small_icon), Some(small_digest.as_str()));
        assert!(valid_icon(&small_icon));
        assert!(!valid_icon("asset:not-a-digest"));
        assert!(store.import_icon_image(b"not an image").is_err());

        // Missing digest on disk must be rejected even though the syntax is valid.
        let missing = format_custom_icon(&"0".repeat(64));
        assert!(
            store
                .set_page_icon_if_unchanged(&ws.id, &page.id, "", &missing)
                .is_err()
        );
        assert!(store.update_workspace(&ws.id, "Icons", &missing).is_err());

        // Large image is downscaled proportionally so the shorter side fits within 280 px.
        let mut large_png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(600, 400)
            .write_to(&mut large_png, image::ImageFormat::Png)
            .unwrap();
        let (large_digest, resized_bytes) =
            store.import_icon_image(&large_png.into_inner()).unwrap();
        let decoded = image::load_from_memory(&resized_bytes).unwrap();
        assert_eq!(decoded.dimensions(), (420, 280));
        let large_icon = format_custom_icon(&large_digest);

        let updated = store
            .set_page_icon_if_unchanged(&ws.id, &page.id, "", &small_icon)
            .unwrap();
        assert_eq!(updated.icon, small_icon);
        let updated_ws = store
            .update_workspace(&ws.id, "Icons", &large_icon)
            .unwrap();
        assert_eq!(updated_ws.icon, large_icon);

        let listed = store.list_custom_icon_assets(&ws.id, 10).unwrap();
        assert_eq!(listed, vec![small_digest.clone(), large_digest.clone()]);

        // Archive export and import preserve both custom page and workspace icons.
        let archive = store.export_workspace(&ws.id).unwrap();
        let dest = path.join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        let mut imported = Store::open(dest.join("workspace.sqlite3")).unwrap();
        let imported_ws = imported.import_workspace(&archive).unwrap();
        assert_eq!(imported_ws.icon, large_icon);
        let imported_pages = imported.list_pages(&imported_ws.id).unwrap();
        assert_eq!(imported_pages[0].icon, small_icon);
        assert_eq!(imported.read_cover_image(&small_digest).unwrap(), small_png);
        assert_eq!(
            imported.read_cover_image(&large_digest).unwrap(),
            resized_bytes
        );

        drop(imported);
        drop(store);
        let _ = std::fs::remove_dir_all(path);
    }
}
