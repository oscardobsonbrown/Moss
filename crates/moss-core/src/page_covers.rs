use crate::{
    Page, PageCover, PageKind, Store, now, search,
    store::{encode, invalid},
};
use rusqlite::{OptionalExtension, Result, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const MAX_IMAGE_BYTES: usize = 12 * 1024 * 1024;
fn io_error(error: impl std::fmt::Display) -> rusqlite::Error {
    invalid(&format!("cover asset: {error}"))
}

/// Validated PNG, JPEG, or WebP image bytes ready for content-addressed storage.
#[derive(Clone, Debug)]
pub struct ValidatedImage {
    bytes: Vec<u8>,
    digest: String,
}
impl ValidatedImage {
    /// Read and validate a local image file (PNG, JPEG, or WebP, up to 12 MiB and 8192x8192).
    pub fn from_file(path: impl AsRef<Path>) -> std::result::Result<Self, String> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err("Image file_path cannot be empty".into());
        }
        if !path.is_absolute() {
            return Err("Image file_path must be an absolute path".into());
        }
        let meta = std::fs::metadata(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "Image file not found".to_string(),
            std::io::ErrorKind::PermissionDenied => "Image file is not readable".to_string(),
            _ => format!("Cannot read image file: {e}"),
        })?;
        if !meta.is_file() {
            return Err("Image file_path must point to a regular file".into());
        }
        if meta.len() == 0 {
            return Err("Image file is empty".into());
        }
        if meta.len() > MAX_IMAGE_BYTES as u64 {
            return Err("Image exceeds 12 MiB limit".into());
        }
        let file = std::fs::File::open(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "Image file not found".to_string(),
            std::io::ErrorKind::PermissionDenied => "Image file is not readable".to_string(),
            _ => format!("Cannot open image file: {e}"),
        })?;
        let opened_meta = file
            .metadata()
            .map_err(|e| format!("Cannot inspect image file: {e}"))?;
        if !opened_meta.is_file() {
            return Err("Image file_path must point to a regular file".into());
        }
        use std::io::Read;
        let mut bytes = Vec::new();
        file.take((MAX_IMAGE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Cannot read image file: {e}"))?;
        Self::from_bytes(bytes)
    }

    /// Validate raw PNG, JPEG, or WebP bytes (up to 12 MiB and 8192x8192).
    pub fn from_bytes(bytes: Vec<u8>) -> std::result::Result<Self, String> {
        if bytes.is_empty() {
            return Err("Image file is empty".into());
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err("Image exceeds 12 MiB limit".into());
        }
        match image::guess_format(&bytes) {
            Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP) => {}
            _ => {
                return Err("Unsupported image format; expected PNG, JPEG, or WebP".into());
            }
        }
        if decode_image(&bytes).is_none() {
            return Err(
                "Invalid or corrupt image file (or exceeds 8192x8192 dimension limit)".into(),
            );
        }
        let digest = format!("{:x}", Sha256::digest(&bytes));
        Ok(Self { bytes, digest })
    }

    pub(crate) fn from_prevalidated(bytes: Vec<u8>) -> Self {
        let digest = format!("{:x}", Sha256::digest(&bytes));
        Self { bytes, digest }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }
}
fn valid_color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(crate) fn valid_cover(cover: &PageCover) -> bool {
    match cover {
        PageCover::Color { color } => valid_color(color),
        PageCover::Gradient { start, end } => valid_color(start) && valid_color(end),
        PageCover::Image {
            asset,
            position,
            position_x,
            fit: _,
        } => {
            valid_digest(asset)
                && position.is_finite()
                && (0. ..=1.).contains(position)
                && position_x.is_finite()
                && (0. ..=1.).contains(position_x)
        }
    }
}
pub(crate) fn decode_image(bytes: &[u8]) -> Option<image::DynamicImage> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let format = match image::guess_format(bytes) {
        Ok(
            format
            @ (image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP),
        ) => format,
        _ => return None,
    };
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}
pub(crate) fn validate_image(bytes: &[u8]) -> bool {
    decode_image(bytes).is_some()
}

fn asset_directory(conn: &rusqlite::Connection) -> Result<PathBuf> {
    let db = conn
        .path()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| invalid("cover images require a disk workspace"))?;
    Ok(Path::new(db)
        .parent()
        .ok_or_else(|| invalid("workspace path missing"))?
        .join("cover-assets"))
}
pub(crate) fn asset_path(conn: &rusqlite::Connection, digest: &str) -> Result<PathBuf> {
    if !valid_digest(digest) {
        return Err(invalid("invalid cover asset"));
    }
    Ok(asset_directory(conn)?.join(digest))
}

/// Read a managed cover image directly from the workspace directory, verifying its SHA-256
/// digest and format header without full pixel decoding (the renderer decodes once).
pub fn read_cover_image_bytes(data_dir: &Path, digest: &str) -> Result<Vec<u8>> {
    if !valid_digest(digest) {
        return Err(invalid("invalid cover asset"));
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(data_dir.join("cover-assets").join(digest))
        .map_err(io_error)?
        .take((MAX_IMAGE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return Err(invalid("cover asset exceeds size limit"));
    }
    match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP) => {}
        _ => return Err(invalid("unsupported cover asset format")),
    }
    if format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err(invalid("cover asset checksum mismatch"));
    }
    Ok(bytes)
}
pub(crate) fn write_asset(
    conn: &rusqlite::Connection,
    bytes: &[u8],
    digest: &str,
) -> Result<String> {
    let path = asset_path(conn, digest)?;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(io_error)?;
    if path.exists() {
        use std::io::Read;
        let mut existing = Vec::new();
        std::fs::File::open(&path)
            .map_err(io_error)?
            .take((MAX_IMAGE_BYTES + 1) as u64)
            .read_to_end(&mut existing)
            .map_err(io_error)?;
        if existing != bytes {
            return Err(invalid("cover asset checksum mismatch"));
        }
    } else {
        let temporary = path.with_extension(format!("{}.tmp", crate::new_id()));
        std::fs::write(&temporary, bytes).map_err(io_error)?;
        if let Err(error) = std::fs::rename(&temporary, &path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(io_error(error));
        }
    }
    Ok(digest.to_owned())
}
pub(crate) fn save_asset(conn: &rusqlite::Connection, bytes: &[u8]) -> Result<String> {
    if !validate_image(bytes) {
        return Err(invalid(
            "cover must be a PNG, JPEG, or WebP image up to 12 MiB",
        ));
    }
    let digest = format!("{:x}", Sha256::digest(bytes));
    write_asset(conn, bytes, &digest)
}
impl Store {
    /// Import a local image into the managed cover asset directory.
    pub fn import_cover_image(&self, bytes: &[u8]) -> Result<String> {
        save_asset(&self.conn, bytes)
    }
    /// Store a pre-validated image into the managed asset directory without re-decoding.
    pub fn store_validated_image(&self, image: &ValidatedImage) -> Result<String> {
        write_asset(&self.conn, &image.bytes, &image.digest)
    }
    /// Read a managed image, checking its content hash before use.
    pub fn read_cover_image(&self, digest: &str) -> Result<Vec<u8>> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(asset_path(&self.conn, digest)?)
            .map_err(io_error)?
            .take((MAX_IMAGE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if !validate_image(&bytes) || format!("{:x}", Sha256::digest(&bytes)) != digest {
            return Err(invalid("cover asset checksum mismatch"));
        }
        Ok(bytes)
    }
    /// Change a cover without replacing newer page metadata.
    pub fn set_page_cover_if_unchanged(
        &mut self,
        workspace_id: &str,
        page_id: &str,
        expected: &Option<PageCover>,
        cover: Option<PageCover>,
    ) -> Result<Page> {
        if let Some(cover) = &cover {
            if !valid_cover(cover) {
                return Err(invalid("invalid page cover"));
            }
            if let PageCover::Image { asset, .. } = cover {
                self.read_cover_image(asset)?;
            }
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut page = search::page(&tx, page_id)?.ok_or_else(|| invalid("page missing"))?;
        if page.workspace_id != workspace_id || page.deleted_at.is_some() {
            return Err(invalid("page is not live in this workspace"));
        }
        if page.kind == PageKind::Record {
            let owner: Option<String> = tx.query_row("SELECT d.page_id FROM records r JOIN databases d ON d.id=r.database_id JOIN pages p ON p.id=d.page_id WHERE r.page_id=?1 AND r.deleted_at IS NULL AND p.deleted_at IS NULL AND p.workspace_id=?2", params![page_id, workspace_id], |r| r.get(0)).optional()?;
            if owner.is_none() || owner.as_deref() != page.parent_id.as_deref() {
                return Err(invalid("record page is not linked to a live database"));
            }
        }
        if &page.cover != expected {
            return Err(invalid("cover changed in another editor"));
        }
        page.cover = cover;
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
    use crate::{PageKind, new_id};
    #[test]
    fn atomic_cover_updates_preserve_other_page_data_and_reject_stale_changes() {
        let mut store = Store::in_memory().unwrap();
        let workspace = store.create_workspace("Covers", "").unwrap();
        let other = store.create_workspace("Other", "").unwrap();
        let page = store
            .create_page(&workspace.id, None, "Title", "", PageKind::Document)
            .unwrap();
        let color = Some(PageCover::Color {
            color: "#123456".into(),
        });
        let saved = store
            .set_page_cover_if_unchanged(&workspace.id, &page.id, &None, color.clone())
            .unwrap();
        assert_eq!(saved.title, "Title");
        assert!(
            store
                .set_page_cover_if_unchanged(&workspace.id, &page.id, &None, None)
                .is_err()
        );
        assert!(
            store
                .set_page_cover_if_unchanged(&other.id, &page.id, &color, None)
                .is_err()
        );
        assert!(
            store
                .set_page_cover_if_unchanged(
                    &workspace.id,
                    &page.id,
                    &color,
                    Some(PageCover::Gradient {
                        start: "bad".into(),
                        end: "#ffffff".into()
                    })
                )
                .is_err()
        );
        assert_eq!(store.get_page(&page.id).unwrap().unwrap().cover, color);
        assert!(
            store
                .set_page_cover_if_unchanged(&workspace.id, &page.id, &color, None)
                .is_ok()
        );
    }
    #[test]
    fn image_blocks_round_trip_with_their_managed_asset() {
        let path = std::env::temp_dir().join(format!("moss-image-block-{}", new_id()));
        std::fs::create_dir_all(&path).unwrap();
        let mut store = Store::open(path.join("source.sqlite3")).unwrap();
        let workspace = store.create_workspace("Images", "").unwrap();
        let page = store
            .create_page(&workspace.id, None, "Pictures", "", PageKind::Document)
            .unwrap();
        let mut output = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(3, 2)
            .write_to(&mut output, image::ImageFormat::Png)
            .unwrap();
        let png = output.into_inner();
        let asset = store.import_cover_image(&png).unwrap();
        let mut block = crate::Block::paragraph(&page.id, "", 0);
        block.kind = crate::BlockKind::Image;
        block.config = serde_json::json!({"asset": asset});
        store.save_blocks(&page.id, &[block]).unwrap();
        let archive = store.export_workspace(&workspace.id).unwrap();
        let destination = path.join("destination");
        std::fs::create_dir_all(&destination).unwrap();
        let mut imported = Store::open(destination.join("workspace.sqlite3")).unwrap();
        let workspace = imported.import_workspace(&archive).unwrap();
        let page = imported.list_pages(&workspace.id).unwrap().remove(0);
        let block = imported.get_blocks(&page.id).unwrap().remove(0);
        assert_eq!(block.kind, crate::BlockKind::Image);
        let digest = block.config["asset"].as_str().unwrap();
        assert_eq!(imported.read_cover_image(digest).unwrap(), png);
        drop(imported);
        drop(store);
        std::fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn cover_images_round_trip_with_archive_and_are_content_addressed() {
        let path = std::env::temp_dir().join(format!("moss-cover-{}", new_id()));
        std::fs::create_dir_all(&path).unwrap();
        let mut store = Store::open(path.join("workspace.sqlite3")).unwrap();
        let workspace = store.create_workspace("Covers", "").unwrap();
        let page = store
            .create_page(&workspace.id, None, "Title", "", PageKind::Document)
            .unwrap();
        let mut output = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 2)
            .write_to(&mut output, image::ImageFormat::Png)
            .unwrap();
        let png = output.into_inner();
        let digest = store.import_cover_image(&png).unwrap();
        assert_eq!(store.import_cover_image(&png).unwrap(), digest);
        assert!(store.import_cover_image(b"not an image").is_err());
        let cover = Some(PageCover::Image {
            asset: digest.clone(),
            position: 0.4,
            position_x: 0.25,
            fit: crate::CoverFit::Contain,
        });
        store
            .set_page_cover_if_unchanged(&workspace.id, &page.id, &None, cover.clone())
            .unwrap();
        let archive = store.export_workspace(&workspace.id).unwrap();
        let destination = path.join("destination");
        std::fs::create_dir_all(&destination).unwrap();
        let mut imported = Store::open(destination.join("workspace.sqlite3")).unwrap();
        let new_workspace = imported.import_workspace(&archive).unwrap();
        let pages = imported.list_pages(&new_workspace.id).unwrap();
        assert_eq!(pages[0].cover, cover);
        assert_eq!(imported.read_cover_image(&digest).unwrap(), png);
        assert_eq!(read_cover_image_bytes(&destination, &digest).unwrap(), png);
        drop(imported);
        drop(store);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn legacy_cover_json_defaults_fit_to_cover_and_omits_default_fields() {
        let digest = "a".repeat(64);
        let legacy = serde_json::json!({
            "kind": "image",
            "asset": digest,
            "position": 0.5
        });
        let parsed: PageCover = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(
            parsed,
            PageCover::Image {
                asset: digest.clone(),
                position: 0.5,
                position_x: 0.5,
                fit: crate::CoverFit::Cover,
            }
        );
        // Default fit and position_x are omitted to preserve backward-compatible JSON and archive checksums.
        assert_eq!(serde_json::to_value(&parsed).unwrap(), legacy);

        let custom = PageCover::Image {
            asset: digest.clone(),
            position: 0.2,
            position_x: 0.8,
            fit: crate::CoverFit::Contain,
        };
        let encoded = serde_json::to_value(&custom).unwrap();
        assert_eq!(encoded["fit"], "contain");
        assert!((encoded["position_x"].as_f64().unwrap() - 0.8).abs() < 1e-6);
        assert_eq!(
            serde_json::from_value::<PageCover>(encoded).unwrap(),
            custom
        );

        assert!(!valid_cover(&PageCover::Image {
            asset: digest,
            position: 0.5,
            position_x: 1.5,
            fit: crate::CoverFit::Cover,
        }));
    }
    #[test]
    fn validated_image_accepts_png_jpeg_webp_and_rejects_invalid_inputs() {
        let dir = std::env::temp_dir().join(format!("moss-validated-img-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(dir.join("workspace.sqlite3")).unwrap();

        let img = image::DynamicImage::new_rgb8(4, 3);
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut jpeg = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut jpeg),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
        let mut webp = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut webp),
            image::ImageFormat::WebP,
        )
        .unwrap();

        let png_path = dir.join("photo.bin");
        let jpeg_path = dir.join("item.jpg");
        let webp_path = dir.join("item.webp");
        std::fs::write(&png_path, &png).unwrap();
        std::fs::write(&jpeg_path, &jpeg).unwrap();
        std::fs::write(&webp_path, &webp).unwrap();

        for (path, raw) in [(&png_path, &png), (&jpeg_path, &jpeg), (&webp_path, &webp)] {
            let validated = ValidatedImage::from_file(path).unwrap();
            assert_eq!(validated.len(), raw.len());
            assert!(!validated.is_empty());
            assert_eq!(validated.bytes(), raw.as_slice());
            let digest = store.store_validated_image(&validated).unwrap();
            assert_eq!(digest, validated.digest());
            assert_eq!(store.store_validated_image(&validated).unwrap(), digest);
            assert_eq!(store.read_cover_image(&digest).unwrap(), *raw);
        }

        assert!(ValidatedImage::from_file("relative.png").is_err());
        assert!(ValidatedImage::from_file(dir.join("missing.png")).is_err());
        assert!(ValidatedImage::from_file(&dir).is_err());

        let empty_path = dir.join("empty.png");
        std::fs::write(&empty_path, []).unwrap();
        assert!(ValidatedImage::from_file(&empty_path).is_err());

        let spoofed_path = dir.join("spoofed.png");
        std::fs::write(&spoofed_path, b"not actually a png").unwrap();
        assert!(ValidatedImage::from_file(&spoofed_path).is_err());

        let corrupt_jpeg = dir.join("corrupt.jpg");
        std::fs::write(&corrupt_jpeg, [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]).unwrap();
        assert!(ValidatedImage::from_file(&corrupt_jpeg).is_err());

        let oversized_path = dir.join("huge.png");
        let oversized = vec![0u8; MAX_IMAGE_BYTES + 1];
        std::fs::write(&oversized_path, oversized).unwrap();
        assert!(ValidatedImage::from_file(&oversized_path).is_err());

        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }
}
