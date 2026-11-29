//! Committed seed snapshots (generated from the TypeScript contract).
//!
//! `backend-rs/tools/seed-snapshot/gen.ts` imports `core-back/prisma/**` and writes these files.
//! `meta.json` pins the SHA-256 of every snapshot; [`verify_snapshots`] fails when an embedded file
//! no longer matches its recorded digest, so an accidental edit cannot silently change the data.
//! The generator's `--check` mode additionally proves the snapshots still match the TypeScript
//! sources.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::seed::SeedError;

pub const ADMIN_USERS: &str = include_str!("data/admin-users.json");
pub const NOTIFICATION_TEMPLATES: &str = include_str!("data/notification-templates.json");
pub const REPORTING_RULES: &str = include_str!("data/reporting-rules.json");
pub const PLATFORM_SETTINGS: &str = include_str!("data/platform-settings.json");
pub const BLUEPRINTS: &str = include_str!("data/blueprints.json");
pub const BLUEPRINT_SNAPSHOTS: &str = include_str!("data/blueprint-snapshots.json");
pub const GUIDES: &str = include_str!("data/guides.json");
pub const CHROME_HEADER: &str = include_str!("data/chrome-header-v1.json");
pub const CHROME_FOOTER: &str = include_str!("data/chrome-footer-v1.json");
pub const META: &str = include_str!("data/meta.json");

/// The files listed in `meta.json`, in the same shape the generator writes.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotMeta {
    pub generated_by: String,
    pub gateway_version_number: i32,
    pub files: BTreeMap<String, String>,
    pub source_digests: BTreeMap<String, String>,
}

/// Parses the meta file.
///
/// # Errors
/// Returns [`SeedError::Data`] when the committed meta file is malformed.
pub fn meta() -> Result<SnapshotMeta, SeedError> {
    serde_json::from_str(META)
        .map_err(|error| SeedError::Data(format!("seed data/meta.json: {error}")))
}

/// The embedded snapshot bodies keyed by file name.
#[must_use]
pub fn files() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        ("admin-users.json", ADMIN_USERS),
        ("notification-templates.json", NOTIFICATION_TEMPLATES),
        ("reporting-rules.json", REPORTING_RULES),
        ("platform-settings.json", PLATFORM_SETTINGS),
        ("blueprints.json", BLUEPRINTS),
        ("blueprint-snapshots.json", BLUEPRINT_SNAPSHOTS),
        ("guides.json", GUIDES),
        ("chrome-header-v1.json", CHROME_HEADER),
        ("chrome-footer-v1.json", CHROME_FOOTER),
    ])
}

/// Verifies every embedded snapshot against the digest recorded in `meta.json`.
///
/// # Errors
/// Returns [`SeedError::Data`] on a digest mismatch (a hand-edited snapshot or a stale meta file)
/// and when the meta file omits an embedded snapshot.
pub fn verify_snapshots() -> Result<(), SeedError> {
    let meta = meta()?;
    for (name, body) in files() {
        let expected = meta.files.get(name).ok_or_else(|| {
            SeedError::Data(format!("seed data/meta.json has no digest for {name}"))
        })?;
        let actual = pg_crypto::sha256_hex(body.as_bytes());
        if &actual != expected {
            return Err(SeedError::Data(format!(
                "seed snapshot {name} does not match meta.json (expected {expected}, got {actual})"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_snapshot_matches_the_committed_checksum() {
        verify_snapshots().expect("snapshots must match meta.json");
    }

    #[test]
    fn the_contract_counts_are_the_typescript_ones() {
        let admin: serde_json::Value = serde_json::from_str(ADMIN_USERS).expect("admin users");
        assert_eq!(admin.as_array().map(Vec::len), Some(7));

        let templates: serde_json::Value =
            serde_json::from_str(NOTIFICATION_TEMPLATES).expect("templates");
        assert_eq!(templates.as_array().map(Vec::len), Some(9));

        let settings: serde_json::Value =
            serde_json::from_str(PLATFORM_SETTINGS).expect("platform settings");
        assert_eq!(settings.as_array().map(Vec::len), Some(20));

        let blueprints: serde_json::Value = serde_json::from_str(BLUEPRINTS).expect("blueprints");
        let catalogue = blueprints
            .get("catalogue")
            .and_then(serde_json::Value::as_array)
            .expect("catalogue");
        assert_eq!(catalogue.len(), 7, "design v5 §10 has seven blueprints");
        let gateways: usize = catalogue
            .iter()
            .map(|blueprint| {
                blueprint
                    .get("gateways")
                    .and_then(serde_json::Value::as_array)
                    .map_or(0, Vec::len)
            })
            .sum();
        let rails: usize = catalogue
            .iter()
            .map(|blueprint| {
                blueprint
                    .get("rails")
                    .and_then(serde_json::Value::as_array)
                    .map_or(0, Vec::len)
            })
            .sum();
        assert_eq!((gateways, rails), (13, 13));

        let guides: serde_json::Value = serde_json::from_str(GUIDES).expect("guides");
        assert_eq!(
            guides
                .get("railHelpGuides")
                .and_then(serde_json::Value::as_object)
                .map(serde_json::Map::len),
            Some(14),
            "13 seeded rails plus the extra walkthrough"
        );
    }

    #[test]
    fn chrome_snapshots_declare_the_released_versions() {
        for body in [CHROME_HEADER, CHROME_FOOTER] {
            let snapshot: serde_json::Value = serde_json::from_str(body).expect("chrome snapshot");
            let spec = snapshot.get("spec").expect("spec");
            assert_eq!(
                spec.get("spec_kind").and_then(serde_json::Value::as_str),
                Some("REPORT_CHROME")
            );
            assert_eq!(
                spec.get("spec_version").and_then(serde_json::Value::as_str),
                Some("1.0")
            );
            let expected = snapshot
                .get("specSha256")
                .and_then(serde_json::Value::as_str)
                .expect("specSha256");
            let compact = serde_json::to_string(spec).expect("serialise spec");
            assert_eq!(pg_crypto::sha256_hex(compact.as_bytes()), expected);
        }
    }
}
