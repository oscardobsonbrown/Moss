//! End-to-end integration tests exercising `HttpRelayTransport`, `SyncWorker`
//! background threads, real SQLite WAL files, bearer auth, comments, recordings,
//! and database schema/view merges over real TCP HTTP.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use moss_core::{
    Block, Database, DatabaseView, PageKind, Property, PropertyKind, RecordQuery, Store, ViewKind,
    new_id,
};
use moss_sync::{
    EncryptedSnapshot, HttpRelayTransport, SyncKey, SyncTransport, SyncWorker, TransportError,
    enable_sync, sync_once,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Default)]
struct MockRelayState {
    token: Option<String>,
    next_seq: i64,
    batches: Vec<(i64, String, String, String)>,
    seen_batch_ids: HashMap<String, i64>,
    blobs: HashMap<String, Vec<u8>>,
    snapshot: Option<(i64, Vec<u8>)>,
}

struct MockHttpRelay {
    url: String,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockHttpRelay {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let state = Arc::new(Mutex::new(MockRelayState::default()));

        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let st = Arc::clone(&state);
                        thread::spawn(move || {
                            let _ = handle_conn(stream, st);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            url: format!("http://{addr}"),
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for MockHttpRelay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn handle_conn(mut stream: TcpStream, state: Arc<Mutex<MockRelayState>>) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);

    let mut req_line = String::new();
    if reader.read_line(&mut req_line)? == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(());
    }
    let method = parts[0];
    let target = parts[1];

    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; content_len];
    if content_len > 0 {
        reader.read_exact(&mut body)?;
    }

    // Auth check (trust-on-first-use, matching Cloudflare Durable Object).
    let auth = headers
        .get("authorization")
        .and_then(|h| h.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or("");
    {
        let mut st = state.lock().unwrap();
        match &st.token {
            None if auth.len() >= 16 => st.token = Some(auth.to_owned()),
            Some(expected) if expected == auth => {}
            _ => {
                return write_resp(
                    &mut stream,
                    401,
                    "application/json",
                    &[],
                    br#"{"error":"unauthorized"}"#,
                );
            }
        }
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let subpath = path
        .strip_prefix("/v1/vaults/")
        .and_then(|rest| rest.find('/').map(|i| &rest[i..]))
        .unwrap_or("");

    let mut st = state.lock().unwrap();
    match (method, subpath) {
        ("POST", "/ops") => {
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let batch_id = v["batch_id"].as_str().unwrap_or("").to_owned();
            let device_id = v["device_id"].as_str().unwrap_or("").to_owned();
            let ciphertext_b64 = v["ciphertext_b64"].as_str().unwrap_or("").to_owned();
            if let Some(&seq) = st.seen_batch_ids.get(&batch_id) {
                let resp =
                    serde_json::to_vec(&json!({"server_seq": seq, "duplicate": true})).unwrap();
                return write_resp(&mut stream, 200, "application/json", &[], &resp);
            }
            st.next_seq += 1;
            let seq = st.next_seq;
            st.seen_batch_ids.insert(batch_id.clone(), seq);
            st.batches.push((seq, batch_id, device_id, ciphertext_b64));
            let resp = serde_json::to_vec(&json!({"server_seq": seq, "duplicate": false})).unwrap();
            write_resp(&mut stream, 200, "application/json", &[], &resp)
        }
        ("GET", "/ops") => {
            let after: i64 = query_param(query, "after")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let limit: usize = query_param(query, "limit")
                .and_then(|s| s.parse().ok())
                .unwrap_or(50);
            let matching: Vec<Value> = st
                .batches
                .iter()
                .filter(|(seq, ..)| *seq > after)
                .map(|(seq, bid, did, ct)| {
                    json!({
                        "server_seq": seq,
                        "batch_id": bid,
                        "device_id": did,
                        "ciphertext_b64": ct,
                    })
                })
                .collect();
            let has_more = matching.len() > limit;
            let batches: Vec<Value> = matching.into_iter().take(limit).collect();
            let resp = serde_json::to_vec(&json!({
                "batches": batches,
                "latest_seq": st.next_seq,
                "has_more": has_more,
            }))
            .unwrap();
            write_resp(&mut stream, 200, "application/json", &[], &resp)
        }
        ("POST", "/blobs/check") => {
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let missing: Vec<String> = v["digests"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|d| !st.blobs.contains_key(*d))
                .map(ToOwned::to_owned)
                .collect();
            let resp = serde_json::to_vec(&json!({"missing": missing})).unwrap();
            write_resp(&mut stream, 200, "application/json", &[], &resp)
        }
        ("PUT", p) if p.starts_with("/blobs/") => {
            let digest = &p["/blobs/".len()..];
            st.blobs.insert(digest.to_owned(), body);
            write_resp(&mut stream, 200, "application/json", &[], br#"{"ok":true}"#)
        }
        ("GET", p) if p.starts_with("/blobs/") => {
            let digest = &p["/blobs/".len()..];
            if let Some(bytes) = st.blobs.get(digest) {
                write_resp(&mut stream, 200, "application/octet-stream", &[], bytes)
            } else {
                write_resp(
                    &mut stream,
                    404,
                    "application/json",
                    &[],
                    br#"{"error":"not found"}"#,
                )
            }
        }
        ("PUT", "/snapshots/latest") => {
            let seq: i64 = query_param(query, "seq")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            st.snapshot = Some((seq, body));
            write_resp(&mut stream, 200, "application/json", &[], br#"{"ok":true}"#)
        }
        ("GET", "/snapshots/latest") => {
            if let Some((seq, bytes)) = &st.snapshot {
                let hdr = format!("{seq}");
                write_resp(
                    &mut stream,
                    200,
                    "application/octet-stream",
                    &[("x-moss-snapshot-seq", hdr.as_str())],
                    bytes,
                )
            } else {
                write_resp(
                    &mut stream,
                    404,
                    "application/json",
                    &[],
                    br#"{"error":"not found"}"#,
                )
            }
        }
        _ => write_resp(
            &mut stream,
            404,
            "application/json",
            &[],
            br#"{"error":"not found"}"#,
        ),
    }
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

fn write_resp(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Error",
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    )?;
    for (k, v) in extra_headers {
        write!(stream, "{k}: {v}\r\n")?;
    }
    write!(stream, "\r\n")?;
    stream.write_all(body)?;
    stream.flush()
}

#[test]
fn http_relay_transport_and_background_workers_sync_mac_and_iphone_wal_databases() {
    let relay = MockHttpRelay::start();
    let key = SyncKey::generate();
    let vault_id = "vault-integration-1";
    let token = key.relay_bearer_token(vault_id);

    let root = std::env::temp_dir().join(format!("moss-sync-http-{}", new_id()));
    let mac_db = root.join("mac/workspace.sqlite3");
    let ios_db = root.join("ios/moss.sqlite");
    std::fs::create_dir_all(mac_db.parent().unwrap()).unwrap();
    std::fs::create_dir_all(ios_db.parent().unwrap()).unwrap();

    // Open & enable sync on Mac and iPhone stores.
    let mut mac = Store::open(&mac_db).unwrap();
    let mut iphone = Store::open(&ios_db).unwrap();
    enable_sync(&mut mac, vault_id, &relay.url, &key, false).unwrap();
    enable_sync(&mut iphone, vault_id, &relay.url, &key, false).unwrap();

    // Verify wrong bearer token is rejected after vault registers.
    let mac_transport = Arc::new(HttpRelayTransport::new(&relay.url, vault_id, &token));
    let ios_transport = Arc::new(HttpRelayTransport::new(&relay.url, vault_id, &token));
    let bad_transport = HttpRelayTransport::new(&relay.url, vault_id, "wrong-token-1234567890");

    // Start background sync workers on separate WAL connections (just like desktop & iOS apps).
    let ios_wakes = Arc::new(AtomicUsize::new(0));
    let ios_wakes_cb = Arc::clone(&ios_wakes);
    let mac_worker = SyncWorker::spawn(
        mac_db.clone(),
        key.clone(),
        mac_transport.clone(),
        Duration::from_millis(50),
        |_| {},
    );
    let ios_worker = SyncWorker::spawn(
        ios_db.clone(),
        key.clone(),
        ios_transport.clone(),
        Duration::from_millis(50),
        move |_| {
            ios_wakes_cb.fetch_add(1, Ordering::Relaxed);
        },
    );

    // Mac writes a workspace, page, blocks, and database while background worker runs.
    let ws = mac.create_workspace("Work", "💼").unwrap();
    let page = mac
        .create_page(&ws.id, None, "Sync Spec", "📄", PageKind::Document)
        .unwrap();
    let block = Block::paragraph(&page.id, "Live over HTTP relay!", 0);
    mac.save_blocks(&page.id, &[block]).unwrap();
    mac_worker.wake();

    // Wait up to 3 seconds for iPhone worker to pull & commit via WAL and fire wake callback.
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(p) = iphone.get_page(&page.id).unwrap() {
            if p.title == "Sync Spec" && !iphone.get_blocks(&page.id).unwrap().is_empty() {
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for iPhone WAL sync"
        );
        thread::sleep(Duration::from_millis(25));
    }
    assert!(ios_wakes.load(Ordering::Relaxed) >= 1);
    assert_eq!(
        iphone.get_blocks(&page.id).unwrap()[0].text,
        "Live over HTTP relay!"
    );

    // Unauthorized client must get TransportError::Unauthorized.
    assert!(matches!(
        bad_transport.pull_batches(0, 10),
        Err(TransportError::Unauthorized)
    ));

    // Verify snapshot upload/download round trip over HTTP.
    let snap_bytes = key
        .seal(vault_id, "snapshot", "42", b"snapshot-body")
        .unwrap();
    mac_transport
        .upload_snapshot(&EncryptedSnapshot {
            snapshot_seq: 42,
            ciphertext: snap_bytes.clone(),
        })
        .unwrap();
    let fetched = ios_transport.fetch_latest_snapshot().unwrap().unwrap();
    assert_eq!(fetched.snapshot_seq, 42);
    assert_eq!(
        key.open(vault_id, "snapshot", "42", &fetched.ciphertext, 1024)
            .unwrap(),
        b"snapshot-body"
    );

    // Stop workers cleanly before removing temp dir.
    drop(mac_worker);
    drop(ios_worker);

    // Also test concurrent database schema + view merge:
    // Mac adds a new property while iPhone adds a new view offline on the same database.
    let db = Database {
        id: new_id(),
        page_id: String::new(),
        name: "CRM".into(),
        properties: vec![Property {
            id: "title".into(),
            name: "Name".into(),
            kind: PropertyKind::Title,
            config: json!({}),
        }],
        views: vec![DatabaseView {
            id: "v-table".into(),
            name: "Table".into(),
            kind: ViewKind::Table,
            query: RecordQuery::default(),
            config: json!({}),
        }],
    };
    mac.create_database_page(&ws.id, None, "CRM", "", db.clone())
        .unwrap();
    sync_once(&mut mac, &key, mac_transport.as_ref()).unwrap();
    sync_once(&mut iphone, &key, ios_transport.as_ref()).unwrap();

    // Offline divergence: Mac adds "Stage" property, iPhone adds "Board" view.
    let mut mac_db_def = mac.get_database(&db.id).unwrap().unwrap();
    mac_db_def.properties.push(Property {
        id: "stage".into(),
        name: "Stage".into(),
        kind: PropertyKind::Text,
        config: json!({}),
    });
    mac.save_database(&mac_db_def).unwrap();

    let mut ios_db_def = iphone.get_database(&db.id).unwrap().unwrap();
    ios_db_def.views.push(DatabaseView {
        id: "v-board".into(),
        name: "Board".into(),
        kind: ViewKind::Board,
        query: RecordQuery::default(),
        config: json!({}),
    });
    iphone.save_database(&ios_db_def).unwrap();

    // Sync both ways -> BOTH the new property AND the new view survive on both devices!
    sync_once(&mut mac, &key, mac_transport.as_ref()).unwrap();
    sync_once(&mut iphone, &key, ios_transport.as_ref()).unwrap();
    sync_once(&mut mac, &key, mac_transport.as_ref()).unwrap();

    let mac_merged = mac.get_database(&db.id).unwrap().unwrap();
    let ios_merged = iphone.get_database(&db.id).unwrap().unwrap();
    assert!(mac_merged.properties.iter().any(|p| p.id == "stage"));
    assert!(mac_merged.views.iter().any(|v| v.id == "v-board"));
    assert!(ios_merged.properties.iter().any(|p| p.id == "stage"));
    assert!(ios_merged.views.iter().any(|v| v.id == "v-board"));

    // Verify STANDARD import used (suppress unused warning if needed).
    let _ = STANDARD.encode(b"ok");

    drop(mac);
    drop(iphone);
    let _ = std::fs::remove_dir_all(&root);
}

/// Live end-to-end smoke test against a real deployed Cloudflare Worker relay.
/// Run with:
/// `MOSS_LIVE_RELAY_URL=https://moss-sync-relay.oscardobsonbrown.workers.dev cargo test -p moss-sync --test http_relay_integration live_cloudflare_relay_smoke_test -- --ignored --nocapture`
#[test]
#[ignore = "Hits a live remote Cloudflare relay URL via MOSS_LIVE_RELAY_URL"]
fn live_cloudflare_relay_smoke_test() {
    let relay_url = std::env::var("MOSS_LIVE_RELAY_URL")
        .expect("set MOSS_LIVE_RELAY_URL to run live relay smoke test");
    let key = SyncKey::generate();
    let vault_id = format!("smoke-{}", new_id());
    let token = key.relay_bearer_token(&vault_id);

    let root = std::env::temp_dir().join(format!("moss-live-smoke-{}", new_id()));
    let mac_db = root.join("mac/workspace.sqlite3");
    let ios_db = root.join("ios/moss.sqlite");
    std::fs::create_dir_all(mac_db.parent().unwrap()).unwrap();
    std::fs::create_dir_all(ios_db.parent().unwrap()).unwrap();

    let mut mac = Store::open(&mac_db).unwrap();
    let mut iphone = Store::open(&ios_db).unwrap();
    enable_sync(&mut mac, &vault_id, &relay_url, &key, false).unwrap();
    enable_sync(&mut iphone, &vault_id, &relay_url, &key, false).unwrap();

    let mac_tx = HttpRelayTransport::new(&relay_url, &vault_id, &token);
    let ios_tx = HttpRelayTransport::new(&relay_url, &vault_id, &token);
    let bad_tx = HttpRelayTransport::new(&relay_url, &vault_id, "invalid-token-0000000000000000");

    // Mac creates a workspace, page, block, and encrypted PNG cover blob.
    let ws = mac.create_workspace("Cloudflare Smoke", "☁️").unwrap();
    let page = mac
        .create_page(&ws.id, None, "Hello iPhone", "📱", PageKind::Document)
        .unwrap();
    mac.save_blocks(
        &page.id,
        &[Block::paragraph(
            &page.id,
            "Encrypted through Cloudflare DO + R2!",
            0,
        )],
    )
    .unwrap();

    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([45, 160, 240, 255]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let digest = mac.import_cover_image(&png).unwrap();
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

    let push_rep = sync_once(&mut mac, &key, &mac_tx).unwrap();
    assert!(
        push_rep.pushed_ops >= 3,
        "expected >=3 ops pushed, got {push_rep:?}"
    );
    assert_eq!(push_rep.blobs_uploaded, 1, "expected 1 R2 blob uploaded");

    // Unauthorized token must be rejected with 401.
    assert!(matches!(
        bad_tx.pull_batches(0, 10),
        Err(TransportError::Unauthorized)
    ));

    // iPhone pulls ops from Durable Object + encrypted PNG cover from R2!
    let pull_rep = sync_once(&mut iphone, &key, &ios_tx).unwrap();
    assert!(
        pull_rep.apply.applied >= 3,
        "expected >=3 ops applied, got {pull_rep:?}"
    );
    assert_eq!(
        pull_rep.blobs_downloaded, 1,
        "expected 1 R2 blob downloaded"
    );
    assert_eq!(
        iphone.get_page(&page.id).unwrap().unwrap().title,
        "Hello iPhone"
    );
    assert_eq!(
        iphone.get_blocks(&page.id).unwrap()[0].text,
        "Encrypted through Cloudflare DO + R2!"
    );
    assert_eq!(iphone.read_cover_image(&digest).unwrap(), png);

    // iPhone edits title and pushes back -> Mac pulls update!
    iphone
        .rename_page_if_unchanged(&page.id, "Hello iPhone", "Hello Mac")
        .unwrap();
    sync_once(&mut iphone, &key, &ios_tx).unwrap();
    let mac_pull = sync_once(&mut mac, &key, &mac_tx).unwrap();
    assert!(mac_pull.apply.applied >= 1);
    assert_eq!(mac.get_page(&page.id).unwrap().unwrap().title, "Hello Mac");

    drop(mac);
    drop(iphone);
    let _ = std::fs::remove_dir_all(&root);
}
