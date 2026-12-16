//! Pluggable cloud sync transport trait, deterministic in-memory test relay,
//! and synchronous HTTPS relay client (`HttpRelayTransport`) shared by macOS and iOS.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("network request failed: {0}")]
    Network(String),
    #[error("relay returned HTTP {status}: {body}")]
    HttpStatus { status: u16, body: String },
    #[error("invalid relay response: {0}")]
    InvalidResponse(String),
    #[error("unauthorized")]
    Unauthorized,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EncryptedBatch {
    pub batch_id: String,
    pub device_id: String,
    /// Sealed (zstd + XChaCha20-Poly1305) `Vec<SyncEnvelope>` bytes.
    pub ciphertext: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteBatch {
    pub server_seq: i64,
    pub batch_id: String,
    pub device_id: String,
    pub ciphertext: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PushAck {
    pub server_seq: i64,
    pub duplicate: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PullPage {
    pub batches: Vec<RemoteBatch>,
    pub latest_seq: i64,
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EncryptedSnapshot {
    pub snapshot_seq: i64,
    pub ciphertext: Vec<u8>,
}

/// Pluggable transport abstraction.
///
/// First implementation: `HttpRelayTransport` (Cloudflare Workers + Durable Objects + R2).
/// Future implementation: Apple CloudKit (`CKSyncEngine`) can implement this exact trait.
pub trait SyncTransport: Send + Sync {
    fn push_batch(&self, batch: &EncryptedBatch) -> Result<PushAck, TransportError>;
    fn pull_batches(&self, after_seq: i64, limit: usize) -> Result<PullPage, TransportError>;
    /// Given a list of SHA-256 digests, return the subset that are NOT yet stored on the relay.
    fn missing_blobs(&self, digests: &[String]) -> Result<Vec<String>, TransportError>;
    fn upload_blob(&self, digest: &str, ciphertext: &[u8]) -> Result<(), TransportError>;
    fn download_blob(&self, digest: &str) -> Result<Option<Vec<u8>>, TransportError>;
    fn upload_snapshot(&self, snapshot: &EncryptedSnapshot) -> Result<(), TransportError>;
    fn fetch_latest_snapshot(&self) -> Result<Option<EncryptedSnapshot>, TransportError>;
}

/// Thread-safe in-memory relay for deterministic multi-device tests.
#[derive(Clone, Default)]
pub struct InMemoryTransport {
    inner: Arc<Mutex<InMemoryState>>,
}

#[derive(Default)]
struct InMemoryState {
    next_seq: i64,
    batches: Vec<RemoteBatch>,
    seen_batch_ids: HashMap<String, i64>,
    blobs: HashMap<String, Vec<u8>>,
    snapshot: Option<EncryptedSnapshot>,
}

impl InMemoryTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn batch_count(&self) -> usize {
        self.inner.lock().unwrap().batches.len()
    }

    pub fn blob_digests(&self) -> HashSet<String> {
        self.inner.lock().unwrap().blobs.keys().cloned().collect()
    }
}

impl SyncTransport for InMemoryTransport {
    fn push_batch(&self, batch: &EncryptedBatch) -> Result<PushAck, TransportError> {
        let mut st = self.inner.lock().unwrap();
        if let Some(&seq) = st.seen_batch_ids.get(&batch.batch_id) {
            return Ok(PushAck {
                server_seq: seq,
                duplicate: true,
            });
        }
        st.next_seq += 1;
        let seq = st.next_seq;
        st.seen_batch_ids.insert(batch.batch_id.clone(), seq);
        st.batches.push(RemoteBatch {
            server_seq: seq,
            batch_id: batch.batch_id.clone(),
            device_id: batch.device_id.clone(),
            ciphertext: batch.ciphertext.clone(),
        });
        Ok(PushAck {
            server_seq: seq,
            duplicate: false,
        })
    }

    fn pull_batches(&self, after_seq: i64, limit: usize) -> Result<PullPage, TransportError> {
        let st = self.inner.lock().unwrap();
        let matching: Vec<RemoteBatch> = st
            .batches
            .iter()
            .filter(|b| b.server_seq > after_seq)
            .cloned()
            .collect();
        let has_more = matching.len() > limit;
        let batches = matching.into_iter().take(limit).collect();
        Ok(PullPage {
            batches,
            latest_seq: st.next_seq,
            has_more,
        })
    }

    fn missing_blobs(&self, digests: &[String]) -> Result<Vec<String>, TransportError> {
        let st = self.inner.lock().unwrap();
        Ok(digests
            .iter()
            .filter(|d| !st.blobs.contains_key(*d))
            .cloned()
            .collect())
    }

    fn upload_blob(&self, digest: &str, ciphertext: &[u8]) -> Result<(), TransportError> {
        let mut st = self.inner.lock().unwrap();
        st.blobs.insert(digest.to_owned(), ciphertext.to_vec());
        Ok(())
    }

    fn download_blob(&self, digest: &str) -> Result<Option<Vec<u8>>, TransportError> {
        let st = self.inner.lock().unwrap();
        Ok(st.blobs.get(digest).cloned())
    }

    fn upload_snapshot(&self, snapshot: &EncryptedSnapshot) -> Result<(), TransportError> {
        let mut st = self.inner.lock().unwrap();
        st.snapshot = Some(snapshot.clone());
        Ok(())
    }

    fn fetch_latest_snapshot(&self) -> Result<Option<EncryptedSnapshot>, TransportError> {
        let st = self.inner.lock().unwrap();
        Ok(st.snapshot.clone())
    }
}

/// Synchronous HTTPS relay client targeting the Moss Cloudflare Worker (or self-hosted relay).
pub struct HttpRelayTransport {
    base_url: String,
    vault_id: String,
    bearer_token: String,
    agent: ureq::Agent,
}

impl HttpRelayTransport {
    pub fn new(
        base_url: impl Into<String>,
        vault_id: impl Into<String>,
        bearer_token: impl Into<String>,
    ) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build();
        Self {
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            vault_id: vault_id.into(),
            bearer_token: bearer_token.into(),
            agent: ureq::Agent::new_with_config(config),
        }
    }

    fn auth_header(&self) -> String {
        format!("Bearer {}", self.bearer_token)
    }

    fn vault_url(&self, suffix: &str) -> String {
        format!("{}/v1/vaults/{}{suffix}", self.base_url, self.vault_id)
    }
}

#[derive(Serialize)]
struct WirePushRequest<'a> {
    batch_id: &'a str,
    device_id: &'a str,
    ciphertext_b64: String,
}

#[derive(Deserialize)]
struct WireRemoteBatch {
    server_seq: i64,
    batch_id: String,
    device_id: String,
    ciphertext_b64: String,
}

#[derive(Deserialize)]
struct WirePullResponse {
    batches: Vec<WireRemoteBatch>,
    latest_seq: i64,
    has_more: bool,
}

#[derive(Serialize)]
struct WireBlobCheckRequest<'a> {
    digests: &'a [String],
}

#[derive(Deserialize)]
struct WireBlobCheckResponse {
    missing: Vec<String>,
}

impl SyncTransport for HttpRelayTransport {
    fn push_batch(&self, batch: &EncryptedBatch) -> Result<PushAck, TransportError> {
        let body = WirePushRequest {
            batch_id: &batch.batch_id,
            device_id: &batch.device_id,
            ciphertext_b64: STANDARD.encode(&batch.ciphertext),
        };
        let mut resp = self
            .agent
            .post(&self.vault_url("/ops"))
            .header("Authorization", &self.auth_header())
            .send_json(&body)
            .map_err(|e| TransportError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if status == 401 || status == 403 {
            return Err(TransportError::Unauthorized);
        }
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(TransportError::HttpStatus { status, body: text });
        }
        resp.body_mut()
            .read_json::<PushAck>()
            .map_err(|e| TransportError::InvalidResponse(e.to_string()))
    }

    fn pull_batches(&self, after_seq: i64, limit: usize) -> Result<PullPage, TransportError> {
        let url = self.vault_url(&format!("/ops?after={after_seq}&limit={limit}"));
        let mut resp = self
            .agent
            .get(&url)
            .header("Authorization", &self.auth_header())
            .call()
            .map_err(|e| TransportError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if status == 401 || status == 403 {
            return Err(TransportError::Unauthorized);
        }
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(TransportError::HttpStatus { status, body: text });
        }
        let wire = resp
            .body_mut()
            .read_json::<WirePullResponse>()
            .map_err(|e| TransportError::InvalidResponse(e.to_string()))?;
        let mut batches = Vec::with_capacity(wire.batches.len());
        for wb in wire.batches {
            let ciphertext = STANDARD
                .decode(&wb.ciphertext_b64)
                .map_err(|e| TransportError::InvalidResponse(e.to_string()))?;
            batches.push(RemoteBatch {
                server_seq: wb.server_seq,
                batch_id: wb.batch_id,
                device_id: wb.device_id,
                ciphertext,
            });
        }
        Ok(PullPage {
            batches,
            latest_seq: wire.latest_seq,
            has_more: wire.has_more,
        })
    }

    fn missing_blobs(&self, digests: &[String]) -> Result<Vec<String>, TransportError> {
        if digests.is_empty() {
            return Ok(Vec::new());
        }
        let mut resp = self
            .agent
            .post(&self.vault_url("/blobs/check"))
            .header("Authorization", &self.auth_header())
            .send_json(&WireBlobCheckRequest { digests })
            .map_err(|e| TransportError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if status == 401 || status == 403 {
            return Err(TransportError::Unauthorized);
        }
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(TransportError::HttpStatus { status, body: text });
        }
        let parsed = resp
            .body_mut()
            .read_json::<WireBlobCheckResponse>()
            .map_err(|e| TransportError::InvalidResponse(e.to_string()))?;
        Ok(parsed.missing)
    }

    fn upload_blob(&self, digest: &str, ciphertext: &[u8]) -> Result<(), TransportError> {
        let mut resp = self
            .agent
            .put(&self.vault_url(&format!("/blobs/{digest}")))
            .header("Authorization", &self.auth_header())
            .header("Content-Type", "application/octet-stream")
            .send(ciphertext)
            .map_err(|e| TransportError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if status == 401 || status == 403 {
            return Err(TransportError::Unauthorized);
        }
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(TransportError::HttpStatus { status, body: text });
        }
        Ok(())
    }

    fn download_blob(&self, digest: &str) -> Result<Option<Vec<u8>>, TransportError> {
        let mut resp = self
            .agent
            .get(&self.vault_url(&format!("/blobs/{digest}")))
            .header("Authorization", &self.auth_header())
            .call()
            .map_err(|e| TransportError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if status == 404 {
            return Ok(None);
        }
        if status == 401 || status == 403 {
            return Err(TransportError::Unauthorized);
        }
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(TransportError::HttpStatus { status, body: text });
        }
        let bytes = resp
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| TransportError::InvalidResponse(e.to_string()))?;
        Ok(Some(bytes))
    }

    fn upload_snapshot(&self, snapshot: &EncryptedSnapshot) -> Result<(), TransportError> {
        let mut resp = self
            .agent
            .put(&self.vault_url(&format!("/snapshots/latest?seq={}", snapshot.snapshot_seq)))
            .header("Authorization", &self.auth_header())
            .header("Content-Type", "application/octet-stream")
            .send(snapshot.ciphertext.as_slice())
            .map_err(|e| TransportError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if status == 401 || status == 403 {
            return Err(TransportError::Unauthorized);
        }
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(TransportError::HttpStatus { status, body: text });
        }
        Ok(())
    }

    fn fetch_latest_snapshot(&self) -> Result<Option<EncryptedSnapshot>, TransportError> {
        let mut resp = self
            .agent
            .get(&self.vault_url("/snapshots/latest"))
            .header("Authorization", &self.auth_header())
            .call()
            .map_err(|e| TransportError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if status == 404 {
            return Ok(None);
        }
        if status == 401 || status == 403 {
            return Err(TransportError::Unauthorized);
        }
        if !(200..300).contains(&status) {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(TransportError::HttpStatus { status, body: text });
        }
        let seq = resp
            .headers()
            .get("x-moss-snapshot-seq")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<i64>().ok())
            .ok_or_else(|| {
                TransportError::InvalidResponse("missing x-moss-snapshot-seq header".into())
            })?;
        let bytes = resp
            .body_mut()
            .with_config()
            .limit(256 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| TransportError::InvalidResponse(e.to_string()))?;
        Ok(Some(EncryptedSnapshot {
            snapshot_seq: seq,
            ciphertext: bytes,
        }))
    }
}
