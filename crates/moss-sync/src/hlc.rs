//! Hybrid Logical Clock (HLC) for deterministic total ordering across devices.
//!
//! Serializes to a fixed 38-character ASCII string:
//! `<16-hex physical_ms>:<4-hex logical>:<16-hex device_id>`
//! which sorts identically in Rust (`Ord`) and SQLite (`TEXT` comparison).

use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum tolerated forward clock drift from a remote peer (5 minutes).
pub const MAX_CLOCK_DRIFT_MS: u64 = 5 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hlc {
    pub physical_ms: u64,
    pub logical: u16,
    pub device_id: String,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum HlcError {
    #[error("invalid HLC format: {0}")]
    InvalidFormat(String),
    #[error("remote clock drift exceeded limit ({drift_ms} ms)")]
    ClockDriftExceeded { drift_ms: u64 },
}

impl Hlc {
    pub fn zero(device_id: impl Into<String>) -> Self {
        Self {
            physical_ms: 0,
            logical: 0,
            device_id: normalize_device_id(&device_id.into()),
        }
    }

    pub fn new(physical_ms: u64, logical: u16, device_id: impl Into<String>) -> Self {
        Self {
            physical_ms,
            logical,
            device_id: normalize_device_id(&device_id.into()),
        }
    }

    /// Encode into a fixed-width lexicographically sortable string.
    pub fn encode(&self) -> String {
        format!(
            "{:016x}:{:04x}:{}",
            self.physical_ms, self.logical, self.device_id
        )
    }

    /// Advance this clock for a new local event at wall time `now_ms`.
    pub fn tick(&mut self, now_ms: u64) -> Self {
        if now_ms > self.physical_ms {
            self.physical_ms = now_ms;
            self.logical = 0;
        } else {
            self.logical = self.logical.saturating_add(1);
            if self.logical == u16::MAX {
                self.physical_ms = self.physical_ms.saturating_add(1);
                self.logical = 0;
            }
        }
        self.clone()
    }

    /// Merge a remote HLC at local wall time `now_ms`.
    pub fn receive(&mut self, remote: &Hlc, now_ms: u64) -> Result<Self, HlcError> {
        if remote.physical_ms > now_ms.saturating_add(MAX_CLOCK_DRIFT_MS) {
            return Err(HlcError::ClockDriftExceeded {
                drift_ms: remote.physical_ms - now_ms,
            });
        }
        let prev_phys = self.physical_ms;
        let max_phys = prev_phys.max(remote.physical_ms).max(now_ms);
        if max_phys == prev_phys && max_phys == remote.physical_ms {
            self.logical = self.logical.max(remote.logical).saturating_add(1);
        } else if max_phys == prev_phys {
            self.logical = self.logical.saturating_add(1);
        } else if max_phys == remote.physical_ms {
            self.logical = remote.logical.saturating_add(1);
        } else {
            self.logical = 0;
        }
        self.physical_ms = max_phys;
        if self.logical == u16::MAX {
            self.physical_ms = self.physical_ms.saturating_add(1);
            self.logical = 0;
        }
        Ok(self.clone())
    }
}

impl fmt::Display for Hlc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.encode())
    }
}

impl FromStr for Hlc {
    type Err = HlcError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut parts = s.split(':');
        let phys_str = parts
            .next()
            .ok_or_else(|| HlcError::InvalidFormat(s.to_owned()))?;
        let log_str = parts
            .next()
            .ok_or_else(|| HlcError::InvalidFormat(s.to_owned()))?;
        let dev_str = parts
            .next()
            .ok_or_else(|| HlcError::InvalidFormat(s.to_owned()))?;
        if parts.next().is_some()
            || phys_str.len() != 16
            || log_str.len() != 4
            || dev_str.len() != 16
        {
            return Err(HlcError::InvalidFormat(s.to_owned()));
        }
        let physical_ms =
            u64::from_str_radix(phys_str, 16).map_err(|_| HlcError::InvalidFormat(s.to_owned()))?;
        let logical =
            u16::from_str_radix(log_str, 16).map_err(|_| HlcError::InvalidFormat(s.to_owned()))?;
        if !dev_str.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(HlcError::InvalidFormat(s.to_owned()));
        }
        Ok(Self {
            physical_ms,
            logical,
            device_id: dev_str.to_ascii_lowercase(),
        })
    }
}

impl serde::Serialize for Hlc {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.encode())
    }
}

impl<'de> serde::Deserialize<'de> for Hlc {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Generate a random 16-char lowercase hex device ID.
pub fn new_device_id() -> String {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("OS random source unavailable");
    hex::encode(bytes)
}

/// Current wall-clock milliseconds since UNIX epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn normalize_device_id(id: &str) -> String {
    let clean: String = id
        .bytes()
        .filter(|b| b.is_ascii_hexdigit())
        .map(|b| (b as char).to_ascii_lowercase())
        .take(16)
        .collect();
    if clean.len() == 16 {
        clean
    } else {
        format!("{clean:0>16}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hlc_tick_is_strictly_monotonic_even_when_wall_clock_rewinds() {
        let mut clock = Hlc::zero("0000000000000001");
        let a = clock.tick(1_000);
        let b = clock.tick(1_000);
        let c = clock.tick(500); // wall clock went backwards
        let d = clock.tick(2_000);
        assert!(a < b && b < c && c < d);
        assert!(a.encode() < b.encode() && b.encode() < c.encode() && c.encode() < d.encode());
    }

    #[test]
    fn hlc_receive_merges_remote_and_rejects_excessive_drift() {
        let mut local = Hlc::new(10_000, 0, "000000000000000a");
        let remote = Hlc::new(15_000, 3, "000000000000000b");
        let merged = local.receive(&remote, 10_500).unwrap();
        assert_eq!(merged.physical_ms, 15_000);
        assert_eq!(merged.logical, 4);
        assert!(merged > remote);

        let far_future = Hlc::new(10_500 + MAX_CLOCK_DRIFT_MS + 1, 0, "000000000000000b");
        assert!(matches!(
            local.receive(&far_future, 10_500),
            Err(HlcError::ClockDriftExceeded { .. })
        ));
    }

    #[test]
    fn hlc_round_trips_through_string_and_json() {
        let hlc = Hlc::new(1_734_000_000_123, 42, "abcdef0123456789");
        let encoded = hlc.encode();
        assert_eq!(encoded.len(), 38);
        let parsed: Hlc = encoded.parse().unwrap();
        assert_eq!(parsed, hlc);
        let json = serde_json::to_string(&hlc).unwrap();
        let from_json: Hlc = serde_json::from_str(&json).unwrap();
        assert_eq!(from_json, hlc);
    }
}
