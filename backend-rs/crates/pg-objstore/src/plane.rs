//! Execution-plane identity for the object vault and per-plane KEK derivation.
//!
//! The Live and Sandbox execution planes share the same binary and (optionally) the same vault
//! daemon host, so every blob path, envelope and KEK is namespaced by the plane:
//!
//! * the vault stores blobs under `<root>/live` and `<root>/sandbox` (and the remote API carries
//!   the plane in `/v1/planes/{PLANE}/...`);
//! * `pgos2` envelope chunks and wrapped DEKs bind the plane in their AAD;
//! * a KEK keyring is domain-separated with HKDF-SHA256 per plane (`pgw-object-storage-plane-kek-v1`)
//!   so the same configured keyring material yields unrelated Live and Sandbox KEKs. Deployments
//!   should additionally supply distinct per-plane keyrings (`OBJECT_STORAGE_LIVE_KEK_KEYRING`,
//!   `OBJECT_STORAGE_SANDBOX_KEK_KEYRING`); in production a missing explicit per-plane keyring is
//!   warned about (and refused by the backup daemon for the non-primary plane).

#![forbid(unsafe_code)]

use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// HKDF salt/domain for plane KEK derivation. Changing this string is a breaking key change.
pub const PLANE_KEK_DOMAIN: &[u8] = b"pgw-object-storage-plane-kek-v1";

/// The execution plane that owns a vault path, key or storage object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ExecutionPlane {
    Live,
    Sandbox,
}

impl ExecutionPlane {
    /// Parse `LIVE` / `SANDBOX` case-insensitively.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "LIVE" => Some(Self::Live),
            "SANDBOX" => Some(Self::Sandbox),
            _ => None,
        }
    }

    /// `LIVE` / `SANDBOX`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "LIVE",
            Self::Sandbox => "SANDBOX",
        }
    }

    /// Directory segment under the vault root (`live` / `sandbox`).
    #[must_use]
    pub fn dir_name(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Sandbox => "sandbox",
        }
    }

    /// One-byte tag embedded in a `pgos2` envelope header.
    #[must_use]
    pub fn tag_byte(self) -> u8 {
        match self {
            Self::Live => b'L',
            Self::Sandbox => b'S',
        }
    }

    /// Parse the one-byte `pgos2` envelope tag.
    #[must_use]
    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            b'L' => Some(Self::Live),
            b'S' => Some(Self::Sandbox),
            _ => None,
        }
    }

    /// The plane this process runs on (`EXECUTION_PLANE`, default `LIVE`; an unrecognised value
    /// is treated as `LIVE` — core boot validates the value before any request runs).
    #[must_use]
    pub fn from_env() -> Self {
        std::env::var("EXECUTION_PLANE")
            .ok()
            .and_then(|value| Self::parse(&value))
            .unwrap_or(Self::Live)
    }

    /// The other plane.
    #[must_use]
    pub fn opposite(self) -> Self {
        match self {
            Self::Live => Self::Sandbox,
            Self::Sandbox => Self::Live,
        }
    }
}

impl std::fmt::Display for ExecutionPlane {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Derive the effective 32-byte KEK for `(plane, version)` from one raw keyring key using
/// HKDF-SHA256 with explicit domain separation.
pub fn derive_plane_kek(
    raw_key: &[u8; 32],
    plane: ExecutionPlane,
    version: u32,
) -> Result<[u8; 32], String> {
    let hkdf = Hkdf::<Sha256>::new(Some(PLANE_KEK_DOMAIN), raw_key);
    let info = format!("{}:v{}", plane.as_str(), version);
    let mut out = [0_u8; 32];
    hkdf.expand(info.as_bytes(), &mut out)
        .map_err(|_| "HKDF output length is invalid".to_owned())?;
    if out.iter().all(|byte| *byte == 0) {
        return Err("derived plane KEK is all zeroes".to_owned());
    }
    Ok(out)
}

/// The per-plane environment suffix (`LIVE` / `SANDBOX`).
#[must_use]
pub fn plane_env_name(prefix: &str, plane: ExecutionPlane, suffix: &str) -> String {
    format!("{prefix}_{}_{suffix}", plane.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planes_round_trip_and_are_distinct() {
        assert_eq!(ExecutionPlane::parse("live"), Some(ExecutionPlane::Live));
        assert_eq!(
            ExecutionPlane::parse(" SANDBOX "),
            Some(ExecutionPlane::Sandbox)
        );
        assert_eq!(ExecutionPlane::parse("Production"), None);
        assert_eq!(ExecutionPlane::Live.as_str(), "LIVE");
        assert_eq!(ExecutionPlane::Sandbox.dir_name(), "sandbox");
        assert_eq!(
            ExecutionPlane::from_tag(ExecutionPlane::Live.tag_byte()),
            Some(ExecutionPlane::Live)
        );
        assert_ne!(
            ExecutionPlane::Live.tag_byte(),
            ExecutionPlane::Sandbox.tag_byte()
        );
    }

    #[test]
    fn kek_derivation_is_domain_separated_by_plane_and_version() {
        let raw = [7_u8; 32];
        let live_v1 = derive_plane_kek(&raw, ExecutionPlane::Live, 1).expect("live v1");
        let live_v2 = derive_plane_kek(&raw, ExecutionPlane::Live, 2).expect("live v2");
        let sandbox_v1 = derive_plane_kek(&raw, ExecutionPlane::Sandbox, 1).expect("sandbox");
        assert_ne!(live_v1, raw);
        assert_ne!(live_v1, sandbox_v1);
        assert_ne!(live_v1, live_v2);
        assert_eq!(
            live_v1,
            derive_plane_kek(&raw, ExecutionPlane::Live, 1).expect("deterministic")
        );
    }

    #[test]
    fn env_names_are_plane_specific() {
        assert_eq!(
            plane_env_name("OBJECT_STORAGE", ExecutionPlane::Sandbox, "KEK_KEYRING"),
            "OBJECT_STORAGE_SANDBOX_KEK_KEYRING"
        );
        assert_eq!(
            plane_env_name("OBJECT_STORAGE", ExecutionPlane::Live, "DAEMON_URL"),
            "OBJECT_STORAGE_LIVE_DAEMON_URL"
        );
    }
}
