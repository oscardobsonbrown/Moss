//! Local-first end-to-end encrypted sync engine shared by Moss macOS and iOS.

pub mod apply;
pub mod crypto;
pub mod engine;
pub mod hlc;
pub mod journal;
pub mod ops;
pub mod schema;
pub mod transport;

pub use apply::{ApplyStats, apply_remote_ops};
pub use crypto::{CryptoError, SyncKey};
pub use engine::{
    SyncCycleReport, SyncError, SyncWorker, SyncWorkerStatus, enable_sync, sync_once,
};
pub use hlc::{Hlc, HlcError};
pub use journal::{harvest_journal, seed_existing_store};
pub use ops::{PageField, RecordField, SyncEnvelope, SyncOp};
pub use schema::{
    SyncStateRow, configure_vault, install_schema, load_sync_state, set_capture_active,
};
pub use transport::{
    EncryptedBatch, EncryptedSnapshot, HttpRelayTransport, InMemoryTransport, PullPage, PushAck,
    RemoteBatch, SyncTransport, TransportError,
};

#[cfg(test)]
mod convergence_tests {
    use super::*;
    use moss_core::{Block, Database, PageKind, Property, PropertyKind, Store, new_id};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn pair_two_devices() -> (Store, Store, SyncKey, InMemoryTransport) {
        let key = SyncKey::generate();
        let relay = InMemoryTransport::new();
        let mut mac = Store::in_memory().unwrap();
        let mut iphone = Store::in_memory().unwrap();
        enable_sync(
            &mut mac,
            "vault-personal",
            "https://relay.test",
            &key,
            false,
        )
        .unwrap();
        enable_sync(
            &mut iphone,
            "vault-personal",
            "https://relay.test",
            &key,
            false,
        )
        .unwrap();
        (mac, iphone, key, relay)
    }

    #[test]
    fn mac_and_iphone_sync_pages_blocks_databases_records_and_prefs_with_field_merge() {
        let (mut mac, mut iphone, key, relay) = pair_two_devices();

        // Mac creates workspace, document page with blocks, database with properties & record, and prefs.
        let ws = mac.create_workspace("Personal", "🌿").unwrap();
        let page = mac
            .create_page(&ws.id, None, "Roadmap", "🗺️", PageKind::Document)
            .unwrap();
        let b1 = Block::paragraph(&page.id, "First line", 0);
        let b2 = Block::paragraph(&page.id, "Second line", 1);
        mac.save_blocks(&page.id, &[b1.clone(), b2.clone()])
            .unwrap();
        mac.set_workspace_pref(&ws.id, "favorites", &json!([page.id]))
            .unwrap();

        let db = Database {
            id: new_id(),
            page_id: String::new(),
            name: "Tasks".into(),
            properties: vec![
                Property {
                    id: "title".into(),
                    name: "Name".into(),
                    kind: PropertyKind::Title,
                    config: json!({}),
                },
                Property {
                    id: "status".into(),
                    name: "Status".into(),
                    kind: PropertyKind::Text,
                    config: json!({}),
                },
                Property {
                    id: "due".into(),
                    name: "Due".into(),
                    kind: PropertyKind::Text,
                    config: json!({}),
                },
            ],
            views: vec![],
        };
        let _db_page = mac
            .create_database_page(&ws.id, None, "Tasks", "", db.clone())
            .unwrap();
        let rec = mac
            .create_record(&db.id, "Ship sync", &BTreeMap::new())
            .unwrap();

        // Sync Mac -> Relay -> iPhone.
        let r1 = sync_once(&mut mac, &key, &relay).unwrap();
        assert!(r1.pushed_ops > 0);
        let r2 = sync_once(&mut iphone, &key, &relay).unwrap();
        assert!(r2.apply.applied > 0);

        // Verify iPhone received everything, including FTS search index!
        assert_eq!(iphone.get_page(&page.id).unwrap().unwrap().title, "Roadmap");
        assert_eq!(iphone.get_blocks(&page.id).unwrap().len(), 2);
        assert_eq!(
            iphone.get_workspace_pref(&ws.id, "favorites").unwrap(),
            Some(json!([page.id]))
        );
        assert!(!iphone.search("First", Some(&ws.id), 10).unwrap().is_empty());

        // NOW BOTH GO OFFLINE AND EDIT DIFFERENT FIELDS OF THE SAME PAGE & SAME RECORD!
        // Mac edits record "status" and page title; iPhone edits record "due" and page icon.
        mac.set_record_value_if_unchanged(&rec.id, "status", &json!(null), json!("Done"))
            .unwrap();
        mac.rename_page_if_unchanged(&page.id, "Roadmap", "Q4 Roadmap")
            .unwrap();

        iphone
            .set_record_value_if_unchanged(&rec.id, "due", &json!(null), json!("2026-12-20"))
            .unwrap();
        iphone
            .set_page_icon_if_unchanged(&ws.id, &page.id, "🗺️", "🚀")
            .unwrap();

        // Also concurrent block insertions on both devices while offline!
        let mut mac_blocks = mac.get_blocks(&page.id).unwrap();
        let mac_new = Block::paragraph(&page.id, "Mac inserted", 2);
        mac_blocks.push(mac_new.clone());
        mac.save_blocks(&page.id, &mac_blocks).unwrap();

        let mut ios_blocks = iphone.get_blocks(&page.id).unwrap();
        let ios_new = Block::paragraph(&page.id, "iPhone inserted", 2);
        ios_blocks.push(ios_new.clone());
        iphone.save_blocks(&page.id, &ios_blocks).unwrap();

        // Sync both back and forth until converged.
        sync_once(&mut mac, &key, &relay).unwrap();
        sync_once(&mut iphone, &key, &relay).unwrap();
        sync_once(&mut mac, &key, &relay).unwrap();

        // Both fields on the page survived!
        let mac_page = mac.get_page(&page.id).unwrap().unwrap();
        let ios_page = iphone.get_page(&page.id).unwrap().unwrap();
        assert_eq!(mac_page.title, "Q4 Roadmap");
        assert_eq!(mac_page.icon, "🚀");
        assert_eq!(ios_page.title, "Q4 Roadmap");
        assert_eq!(ios_page.icon, "🚀");

        // Both properties on the same database record survived!
        let mac_rec = mac.get_record(&rec.id).unwrap().unwrap();
        let ios_rec = iphone.get_record(&rec.id).unwrap().unwrap();
        assert_eq!(mac_rec.values.get("status"), Some(&json!("Done")));
        assert_eq!(mac_rec.values.get("due"), Some(&json!("2026-12-20")));
        assert_eq!(ios_rec.values.get("status"), Some(&json!("Done")));
        assert_eq!(ios_rec.values.get("due"), Some(&json!("2026-12-20")));

        // Both offline-inserted blocks survived in identical order on both devices!
        let mac_final_blocks = mac.get_blocks(&page.id).unwrap();
        let ios_final_blocks = iphone.get_blocks(&page.id).unwrap();
        assert_eq!(mac_final_blocks.len(), 4);
        assert_eq!(
            mac_final_blocks.iter().map(|b| &b.id).collect::<Vec<_>>(),
            ios_final_blocks.iter().map(|b| &b.id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn concurrent_same_block_offline_edit_converges_and_preserves_losing_text_in_conflicts() {
        let (mut mac, mut iphone, key, relay) = pair_two_devices();
        let ws = mac.create_workspace("Personal", "").unwrap();
        let page = mac
            .create_page(&ws.id, None, "Notes", "", PageKind::Document)
            .unwrap();
        let mut b = Block::paragraph(&page.id, "Buy milk", 0);
        mac.save_blocks(&page.id, &[b.clone()]).unwrap();

        sync_once(&mut mac, &key, &relay).unwrap();
        sync_once(&mut iphone, &key, &relay).unwrap();

        // Both devices edit the exact same paragraph offline.
        b.text = "Buy oat milk".into();
        mac.save_blocks(&page.id, &[b.clone()]).unwrap();
        harvest_journal(mac.connection_mut(), 100).unwrap();

        let mut b_ios = iphone.get_blocks(&page.id).unwrap()[0].clone();
        b_ios.text = "Buy milk and eggs".into();
        iphone.save_blocks(&page.id, &[b_ios]).unwrap();
        harvest_journal(iphone.connection_mut(), 100).unwrap();

        // Sync both ways.
        sync_once(&mut mac, &key, &relay).unwrap();
        let ios_report = sync_once(&mut iphone, &key, &relay).unwrap();
        let mac_report = sync_once(&mut mac, &key, &relay).unwrap();

        // Both converge to the exact same winning text.
        let mac_text = mac.get_blocks(&page.id).unwrap()[0].text.clone();
        let ios_text = iphone.get_blocks(&page.id).unwrap()[0].text.clone();
        assert_eq!(mac_text, ios_text);
        assert!(
            ios_report.apply.conflicts_recorded + mac_report.apply.conflicts_recorded >= 1,
            "losing offline text must be preserved in sync_conflicts"
        );
    }

    #[test]
    fn seed_existing_workspace_and_sync_blobs_across_disk_stores() {
        let root = std::env::temp_dir().join(format!("moss-sync-blob-{}", new_id()));
        let mac_dir = root.join("mac");
        let ios_dir = root.join("ios");
        std::fs::create_dir_all(&mac_dir).unwrap();
        std::fs::create_dir_all(&ios_dir).unwrap();

        let key = SyncKey::generate();
        let relay = InMemoryTransport::new();

        // Create pre-existing data on Mac BEFORE sync is enabled.
        let mut mac = Store::open(mac_dir.join("workspace.sqlite3")).unwrap();
        let ws = mac.create_workspace("Existing", "").unwrap();
        let page = mac
            .create_page(&ws.id, None, "With Cover", "", PageKind::Document)
            .unwrap();
        // Create a valid 1x1 PNG image and attach as cover.
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([20, 120, 220, 255]));
        let mut png_bytes = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
        let digest = mac.import_cover_image(&png_bytes).unwrap();
        mac.set_page_cover_if_unchanged(
            &ws.id,
            &page.id,
            &None,
            Some(moss_core::PageCover::Image {
                asset: digest.clone(),
                position: 0.5,
            }),
        )
        .unwrap();

        // Now turn sync on with seed_existing = true!
        let seeded = enable_sync(&mut mac, "vault-1", "https://relay.test", &key, true).unwrap();
        assert!(seeded >= 2);
        let mac_rep = sync_once(&mut mac, &key, &relay).unwrap();
        assert_eq!(mac_rep.blobs_uploaded, 1);

        // Fresh iPhone pairs and pulls everything, including the encrypted cover blob!
        let mut iphone = Store::open(ios_dir.join("moss.sqlite")).unwrap();
        enable_sync(&mut iphone, "vault-1", "https://relay.test", &key, false).unwrap();
        let ios_rep = sync_once(&mut iphone, &key, &relay).unwrap();
        assert_eq!(ios_rep.blobs_downloaded, 1);
        assert_eq!(iphone.read_cover_image(&digest).unwrap(), png_bytes);

        drop(mac);
        drop(iphone);
        let _ = std::fs::remove_dir_all(&root);
    }
}
