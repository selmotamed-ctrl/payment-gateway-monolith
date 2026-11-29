//! Platform-setting defaults and decision-register records.
//!
//! Port of `core-back/prisma/platformSettingsSeed.ts`. The data is the committed
//! [`crate::seed::data::PLATFORM_SETTINGS`] snapshot; this module only types it and checks the
//! invariants the TypeScript registry-coverage test asserts (unique keys, object values).
//!
//! `prisma/seed.ts` inserts every row with `scope = PLATFORM`, `version = 1` and
//! `effective_from = 2026-01-01T00:00:00.000Z`, and `update: {}` — a conflict leaves the operator's
//! value untouched. [`crate::seed::base::seed_base`] does the same.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use crate::seed::data::PLATFORM_SETTINGS;
use crate::seed::SeedError;

/// One seeded platform setting (`platformSettings`).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSettingSeed {
    pub key: String,
    pub value_json: Value,
}

/// Parses the committed platform-setting defaults.
///
/// # Errors
/// Returns [`SeedError::Data`] when the snapshot is malformed or a key repeats.
pub fn load() -> Result<Vec<PlatformSettingSeed>, SeedError> {
    let settings: Vec<PlatformSettingSeed> = serde_json::from_str(PLATFORM_SETTINGS)
        .map_err(|error| SeedError::Data(format!("seed data/platform-settings.json: {error}")))?;
    let mut keys = BTreeSet::new();
    for setting in &settings {
        if !keys.insert(setting.key.as_str()) {
            return Err(SeedError::Data(format!(
                "duplicate platform setting key {}",
                setting.key
            )));
        }
        if !setting.value_json.is_object() {
            return Err(SeedError::Data(format!(
                "platform setting {} is not a JSON object",
                setting.key
            )));
        }
    }
    Ok(settings)
}

/// Looks up one default by key (used by tests and by operator documentation).
///
/// # Errors
/// Returns [`SeedError::Data`] when the snapshot is malformed.
pub fn get(key: &str) -> Result<Option<PlatformSettingSeed>, SeedError> {
    Ok(load()?.into_iter().find(|setting| setting.key == key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_is_an_object_with_a_unique_key() {
        let settings = load().expect("platform settings");
        assert_eq!(settings.len(), 20);
    }

    #[test]
    fn the_documented_switches_are_present_with_their_code_defaults() {
        let fail_closed = get("screening.fail_closed")
            .expect("load")
            .expect("screening.fail_closed");
        assert_eq!(
            fail_closed
                .value_json
                .get("failClosed")
                .and_then(Value::as_bool),
            Some(true)
        );

        let self_payment = get("SELF_PAYMENT_POLICY").expect("load").expect("policy");
        assert_eq!(
            self_payment
                .value_json
                .get("policy")
                .and_then(Value::as_str),
            Some("BLOCK")
        );

        let calendar = get("calendar.holidays").expect("load").expect("calendar");
        assert_eq!(
            calendar
                .value_json
                .get("holidays")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(0)
        );

        let route_health = get("route_health.policy")
            .expect("load")
            .expect("route health");
        assert_eq!(
            route_health.value_json.get("mode").and_then(Value::as_str),
            Some("ENFORCE")
        );
        assert_eq!(
            route_health
                .value_json
                .get("canaryPercent")
                .and_then(Value::as_i64),
            Some(5)
        );

        let merchant_reports = get("merchant_reports.policy")
            .expect("load")
            .expect("merchant reports");
        assert_eq!(
            merchant_reports
                .value_json
                .get("enabled")
                .and_then(Value::as_bool),
            Some(true)
        );

        // Decision-register records are data, not switches: they are seeded with the same key
        // shape and must stay present so the settings catalogue can label them.
        for decision in [
            "OD-1", "OD-2", "OD-3", "OD-4", "OD-5", "OD-6", "OD-7", "OD-8", "OD-9", "OD-11",
        ] {
            assert!(get(decision).expect("load").is_some(), "{decision}");
        }
    }
}
