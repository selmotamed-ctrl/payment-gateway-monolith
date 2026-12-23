//! Rust-owned route contract tests.
//!
//! The committed `routes-policy.json` is the binary's route policy document. These tests prove the
//! mounted route table and the committed document agree entry for entry (method, path, channel and
//! authentication) using the same validation as `core-rs routes check`.

use std::collections::BTreeSet;

use core_rs::routes;
use pg_http::{Authn, Channel};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
struct PolicyEntry {
    method: String,
    path: String,
    channel: Channel,
    authn: Authn,
    #[serde(rename = "tsOrigin")]
    ts_origin: String,
}

fn policy_entries() -> Vec<PolicyEntry> {
    serde_json::from_str(routes::COMMITTED_POLICY).expect("routes-policy.json is valid JSON")
}

#[test]
fn mounted_routes_are_unique_and_match_the_route_policy() {
    routes::check_policy_document(routes::COMMITTED_POLICY)
        .expect("routes-policy.json must satisfy the routes check validation");
    let entries = policy_entries();

    let mut mounted_keys = BTreeSet::new();
    for route in routes::mounted_routes() {
        let key = route.key();
        assert!(
            mounted_keys.insert(key.clone()),
            "duplicate mounted route policy: {key}"
        );
        let matching: Vec<&PolicyEntry> = entries
            .iter()
            .filter(|entry| {
                entry.method.eq_ignore_ascii_case(&route.policy.method)
                    && entry.path == route.policy.path
            })
            .collect();
        assert_eq!(
            matching.len(),
            1,
            "mounted route {key} must have exactly one routes-policy.json entry"
        );
        let entry = matching[0];
        assert_eq!(
            entry.method.to_ascii_uppercase(),
            route.policy.method.to_ascii_uppercase(),
            "method mismatch for {key}"
        );
        assert_eq!(entry.path, route.policy.path, "path mismatch for {key}");
        assert_eq!(
            entry.channel, route.policy.channel,
            "channel mismatch for {key}"
        );
        assert_eq!(entry.authn, route.policy.authn, "authn mismatch for {key}");
    }

    let mut policy_keys = BTreeSet::new();
    for entry in &entries {
        let key = format!("{} {}", entry.method.to_ascii_uppercase(), entry.path);
        assert!(
            policy_keys.insert(key.clone()),
            "duplicate routes-policy.json entry: {key}"
        );
        assert!(
            mounted_keys.contains(&key),
            "routes-policy.json names a route that is not mounted: {key}"
        );
    }
}

#[test]
fn every_route_has_a_non_empty_source_reference() {
    for route in routes::mounted_routes() {
        assert!(
            !route.policy.ts_origin.trim().is_empty(),
            "mounted route {} has an empty source reference",
            route.key()
        );
    }
    for entry in policy_entries() {
        assert!(
            !entry.ts_origin.trim().is_empty(),
            "routes-policy.json entry {} {} has an empty source reference",
            entry.method,
            entry.path
        );
    }
}
