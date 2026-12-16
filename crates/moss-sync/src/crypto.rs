//! End-to-end encryption (HKDF-SHA256 + XChaCha20-Poly1305) and zstd compression.
//!
//! The master `SyncKey` (32 random bytes) stays on the user's devices (macOS/iOS Keychain).
//! Two independent subkeys are derived:
//! - `auth_key`: authenticates HTTP/WebSocket requests to the relay (HMAC-SHA256).
//! - `enc_key`: encrypts op batches, blobs, and snapshots before upload. Never sent to the relay.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

const ENVELOPE_VERSION: u8 = 1;
const NONCE_LEN: usize = 24;
const ZSTD_LEVEL: i32 = 3;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("invalid sync key: {0}")]
    InvalidKey(String),
    #[error("compression failed: {0}")]
    Compression(String),
    #[error("decompression failed: {0}")]
    Decompression(String),
    #[error("encryption failed")]
    Encrypt,
    #[error("decryption failed (wrong key or tampered ciphertext)")]
    Decrypt,
    #[error("invalid pairing URI: {0}")]
    InvalidPairingUri(String),
}

/// 256-bit master sync key for a single-user vault.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncKey {
    bytes: [u8; 32],
}

impl std::fmt::Debug for SyncKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SyncKey(fingerprint={})", self.fingerprint())
    }
}

impl SyncKey {
    /// Generate a fresh random 256-bit key using the OS CSPRNG.
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).expect("OS CSPRNG unavailable");
        Self { bytes }
    }

    /// Encode as a compact URL-safe base64 recovery string (43 chars).
    pub fn to_recovery_string(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.bytes)
    }

    /// Parse a recovery string back into a `SyncKey`.
    pub fn from_recovery_string(raw: &str) -> Result<Self, CryptoError> {
        let decoded = URL_SAFE_NO_PAD
            .decode(raw.trim())
            .map_err(|e| CryptoError::InvalidKey(e.to_string()))?;
        let bytes: [u8; 32] = decoded
            .try_into()
            .map_err(|_| CryptoError::InvalidKey("expected 32-byte key".into()))?;
        Ok(Self { bytes })
    }

    /// Short non-secret fingerprint for UI verification and `sync_state.key_fingerprint`.
    pub fn fingerprint(&self) -> String {
        let digest = Sha256::digest(self.bytes);
        hex::encode(&digest[..8])
    }

    /// Derive the 32-byte encryption subkey for `vault_id`. Never leaves the device.
    pub fn derive_enc_key(&self, vault_id: &str) -> [u8; 32] {
        let hk = Hkdf::<Sha256>::new(Some(vault_id.as_bytes()), &self.bytes);
        let mut okm = [0u8; 32];
        hk.expand(b"moss-sync-v1-enc", &mut okm)
            .expect("32-byte HKDF output is valid");
        okm
    }

    /// Derive the 32-byte relay authentication subkey for `vault_id`.
    pub fn derive_auth_key(&self, vault_id: &str) -> [u8; 32] {
        let hk = Hkdf::<Sha256>::new(Some(vault_id.as_bytes()), &self.bytes);
        let mut okm = [0u8; 32];
        hk.expand(b"moss-sync-v1-auth", &mut okm)
            .expect("32-byte HKDF output is valid");
        okm
    }

    /// Static bearer token derived from `auth_key` (distinct from `enc_key`).
    pub fn relay_bearer_token(&self, vault_id: &str) -> String {
        let auth_key = self.derive_auth_key(vault_id);
        let mut mac =
            <HmacSha256 as Mac>::new_from_slice(&auth_key).expect("HMAC accepts 32 bytes");
        mac.update(b"moss-relay-bearer-v1:");
        mac.update(vault_id.as_bytes());
        URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    }

    /// Build a pairing URI suitable for rendering as a QR code on Mac and scanning on iPhone.
    pub fn pairing_uri(&self, relay_url: &str, vault_id: &str) -> String {
        format!(
            "moss-sync://v1?relay={}&vault={}&key={}",
            URL_SAFE_NO_PAD.encode(relay_url.trim()),
            vault_id.trim(),
            self.to_recovery_string()
        )
    }

    /// Parse a `moss-sync://v1?...` pairing URI scanned from QR code or pasted manually.
    pub fn parse_pairing_uri(uri: &str) -> Result<(String, String, Self), CryptoError> {
        let rest = uri.trim().strip_prefix("moss-sync://v1?").ok_or_else(|| {
            CryptoError::InvalidPairingUri("missing moss-sync://v1? prefix".into())
        })?;
        let mut relay = None;
        let mut vault = None;
        let mut key = None;
        for pair in rest.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                match k {
                    "relay" => {
                        let bytes = URL_SAFE_NO_PAD
                            .decode(v)
                            .map_err(|e| CryptoError::InvalidPairingUri(e.to_string()))?;
                        let s = String::from_utf8(bytes)
                            .map_err(|e| CryptoError::InvalidPairingUri(e.to_string()))?;
                        relay = Some(s);
                    }
                    "vault" => vault = Some(v.to_owned()),
                    "key" => key = Some(Self::from_recovery_string(v)?),
                    _ => {}
                }
            }
        }
        match (relay, vault, key) {
            (Some(r), Some(v), Some(k)) if !r.is_empty() && !v.is_empty() => Ok((r, v, k)),
            _ => Err(CryptoError::InvalidPairingUri(
                "missing relay, vault, or key parameter".into(),
            )),
        }
    }

    /// Compress with zstd and encrypt with XChaCha20-Poly1305, binding AAD to `(vault_id, purpose, item_id)`.
    pub fn seal(
        &self,
        vault_id: &str,
        purpose: &str,
        item_id: &str,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        let compressed = zstd::bulk::compress(plaintext, ZSTD_LEVEL)
            .map_err(|e| CryptoError::Compression(e.to_string()))?;
        let enc_key = self.derive_enc_key(vault_id);
        let cipher = XChaCha20Poly1305::new((&enc_key).into());
        let mut nonce_bytes = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce_bytes).expect("OS CSPRNG unavailable");
        let aad = format!("{vault_id}:{purpose}:{item_id}");
        let ciphertext = cipher
            .encrypt(
                XNonce::from_slice(&nonce_bytes),
                Payload {
                    msg: &compressed,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Encrypt)?;

        let mut out = Vec::with_capacity(1 + NONCE_LEN + ciphertext.len());
        out.push(ENVELOPE_VERSION);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Decrypt and decompress a sealed envelope, verifying AAD `(vault_id, purpose, item_id)`.
    pub fn open(
        &self,
        vault_id: &str,
        purpose: &str,
        item_id: &str,
        sealed: &[u8],
        max_decompressed_bytes: usize,
    ) -> Result<Vec<u8>, CryptoError> {
        if sealed.len() < 1 + NONCE_LEN + 16 || sealed[0] != ENVELOPE_VERSION {
            return Err(CryptoError::Decrypt);
        }
        let nonce = XNonce::from_slice(&sealed[1..1 + NONCE_LEN]);
        let ciphertext = &sealed[1 + NONCE_LEN..];
        let enc_key = self.derive_enc_key(vault_id);
        let cipher = XChaCha20Poly1305::new((&enc_key).into());
        let aad = format!("{vault_id}:{purpose}:{item_id}");
        let compressed = cipher
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Decrypt)?;
        zstd::bulk::decompress(&compressed, max_decompressed_bytes)
            .map_err(|e| CryptoError::Decompression(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_round_trip_and_tamper_rejection() {
        let key = SyncKey::generate();
        let recovered = SyncKey::from_recovery_string(&key.to_recovery_string()).unwrap();
        assert_eq!(key, recovered);
        assert_ne!(
            key.derive_enc_key("vault-1"),
            key.derive_auth_key("vault-1")
        );

        let payload = b"{\"op\":\"hello\",\"repeat\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaa\"}";
        let sealed = key.seal("vault-1", "batch", "batch-42", payload).unwrap();
        let opened = key
            .open("vault-1", "batch", "batch-42", &sealed, 1024 * 1024)
            .unwrap();
        assert_eq!(opened, payload);

        // Wrong AAD (item_id or vault_id) fails authentication.
        assert!(
            key.open("vault-1", "batch", "batch-99", &sealed, 1024)
                .is_err()
        );
        assert!(
            key.open("vault-2", "batch", "batch-42", &sealed, 1024)
                .is_err()
        );

        // Flipped bit fails authentication.
        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 0x01;
        assert!(
            key.open("vault-1", "batch", "batch-42", &tampered, 1024)
                .is_err()
        );
    }

    #[test]
    fn pairing_uri_round_trips() {
        let key = SyncKey::generate();
        let uri = key.pairing_uri("https://sync.moss.example", "vault-abc-123");
        let (relay, vault, parsed_key) = SyncKey::parse_pairing_uri(&uri).unwrap();
        assert_eq!(relay, "https://sync.moss.example");
        assert_eq!(vault, "vault-abc-123");
        assert_eq!(parsed_key, key);
    }
}
