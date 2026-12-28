//! The route table must cover every real merchant route of the generated inventory.
//!
//! `backend-rs/tests/golden-vectors/route-inventory/edge-routes.json` is produced from the
//! TypeScript AST (P0-T04). This test fails when a TS route is added/renamed and the Rust table is
//! not updated, and when the table invents a route the TS edge does not serve.

use std::collections::HashSet;

use merchant_edge::routes::ROUTES;
use serde_json::Value;

fn inventory() -> Vec<(String, String)> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden-vectors/route-inventory/edge-routes.json"
    );
    let raw = std::fs::read_to_string(path).expect("route inventory");
    let entries: Vec<Value> = serde_json::from_str(&raw).expect("json");
    entries
        .into_iter()
        .filter(|entry| entry["service"] == "merchant-back")
        .map(|entry| {
            (
                entry["method"].as_str().expect("method").to_owned(),
                entry["fullPath"].as_str().expect("path").to_owned(),
            )
        })
        .collect()
}

#[test]
fn every_inventory_route_is_registered() {
    let registered: HashSet<(String, String)> = ROUTES
        .iter()
        .filter(|route| route.method != "*")
        .map(|route| (route.method.to_owned(), route.pattern.to_owned()))
        .collect();
    let mut missing = Vec::new();
    for (method, path) in inventory() {
        if !registered.contains(&(method.clone(), path.clone())) {
            missing.push(format!("{method} {path}"));
        }
    }
    assert!(missing.is_empty(), "unregistered routes: {missing:#?}");
}

/// Track E Evolution merchant/external additions post-TS-retirement.
const EVOLUTION_ROUTE_ADDITIONS: &[(&str, &str)] = &[
    ("GET", "/api/v1/merchant/events"),
    ("GET", "/api/v1/merchant/webhooks/deliveries/:id/attempts"),
    (
        "GET",
        "/api/v1/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url",
    ),
    ("GET", "/api/v1/merchant/reports/assets/download"),
    ("GET", "/api/v1/external/events"),
    ("GET", "/api/v1/external/events/schema"),
    ("GET", "/api/v1/external/openapi.json"),
    ("POST", "/api/v1/external/payments/:reference/refund"),
    ("GET", "/api/v1/external/webhooks/endpoints"),
    ("POST", "/api/v1/external/webhooks/endpoints"),
    ("PATCH", "/api/v1/external/webhooks/endpoints/:id"),
    ("DELETE", "/api/v1/external/webhooks/endpoints/:id"),
    ("POST", "/api/v1/external/webhooks/deliveries/:id/redeliver"),
    ("GET", "/api/v1/external/reports/catalog"),
    ("POST", "/api/v1/external/reports/:code/execute"),
    (
        "GET",
        "/api/v1/external/reports/bundles/:bundleId/assets/:assetKey/signed-url",
    ),
    // Security workstream: refresh-token rotation for the merchant portal.
    ("POST", "/api/v1/merchant/auth/refresh"),
    // Merchant UI workstream: cashier cancel of the screen's pending attempt.
    ("POST", "/api/v1/merchant/pos/screens/:screenCode/cancel"),
    // Audit 2026-12-03: the portal option lists core serves at `/internal/merchant/options/:kind`
    // were never exposed, leaving the wallet/cash-out pickers and table filters empty.
    ("GET", "/api/v1/merchant/options/:kind"),
    // Live merchant portal parity 2026-12-28: read-only merchant-safe payment detail.
    ("GET", "/api/v1/merchant/payments/:id"),
];

#[test]
fn the_table_only_adds_the_documented_sandbox_wildcard() {
    let inventory: HashSet<(String, String)> = inventory().into_iter().collect();
    let expected_additions: HashSet<(String, String)> = EVOLUTION_ROUTE_ADDITIONS
        .iter()
        .map(|(m, p)| ((*m).to_owned(), (*p).to_owned()))
        .collect();
    let mut extra = Vec::new();
    for route in ROUTES.iter() {
        if route.method == "*" {
            continue;
        }
        let key = (route.method.to_owned(), route.pattern.to_owned());
        if !inventory.contains(&key) && !expected_additions.contains(&key) {
            extra.push(format!("{} {}", route.method, route.pattern));
        }
    }
    assert_eq!(
        extra,
        Vec::<String>::new(),
        "the table serves undocumented routes absent from the TS inventory and Evolution additions"
    );
    let registered: HashSet<(String, String)> = ROUTES
        .iter()
        .filter(|route| route.method != "*")
        .map(|route| (route.method.to_owned(), route.pattern.to_owned()))
        .collect();
    for (method, path) in EVOLUTION_ROUTE_ADDITIONS {
        assert!(
            registered.contains(&((*method).to_owned(), (*path).to_owned())),
            "missing Evolution addition {method} {path}"
        );
    }
    let wildcard: Vec<&str> = ROUTES
        .iter()
        .filter(|route| route.method == "*")
        .map(|route| route.pattern)
        .collect();
    assert_eq!(wildcard, vec!["/api/v1/merchant/sandbox/{*rest}"]);
}

#[test]
fn the_inventory_has_the_documented_merchant_route_count() {
    // 105 API routes + `/health`. The `/sandbox` catch-all is not enumerable by the AST tool.
    // + 19 Evolution/system-finalization routes added post-TS-retirement.
    assert_eq!(inventory().len(), 106);
    assert_eq!(ROUTES.len(), 107 + EVOLUTION_ROUTE_ADDITIONS.len());
}
