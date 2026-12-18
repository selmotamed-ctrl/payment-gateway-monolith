//! Every mounted core route must exist in the committed TypeScript route inventory.
//!
//! `routes-policy.json` proves the binary and its own policy document agree; this test proves the
//! mounted table was not invented. The reverse direction (inventory routes not yet mounted) is
//! expected during P4-P8 and is reported, not asserted, until the cutover phase.
//!
//! Run with `cargo test -p core-rs --test inventory_parity`.

use std::collections::BTreeSet;

use core_rs::routes;
use serde_json::Value;

fn inventory() -> Vec<Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden-vectors/route-inventory/routes.json"
    );
    let raw = std::fs::read_to_string(path).expect("read the committed route inventory");
    serde_json::from_str(&raw).expect("route inventory is valid JSON")
}

#[test]
fn every_mounted_route_is_in_the_typescript_inventory() {
    let rows = inventory();
    let known: BTreeSet<(String, String)> = rows
        .iter()
        .filter_map(|row| {
            Some((
                row.get("method")?.as_str()?.to_ascii_uppercase(),
                row.get("fullPath")?.as_str()?.to_owned(),
            ))
        })
        .collect();

    const EVOLUTION_ROUTE_ADDITIONS: &[(&str, &str)] = &[
        // Runtime policy for the admin-edge sign-in limiter (no TypeScript origin).
        ("GET", "/internal/admin/runtime/auth-limit"),
        // Roles & direct authorities (R0-R6, 2026-12-10): Rust-only role management.
        ("GET", "/internal/admin/roles"),
        ("GET", "/internal/admin/roles/summary"),
        ("GET", "/internal/admin/roles/export"),
        ("GET", "/internal/admin/roles/authority-catalog"),
        ("GET", "/internal/admin/roles/:id"),
        ("POST", "/internal/admin/roles"),
        ("PATCH", "/internal/admin/roles/:id"),
        ("POST", "/internal/admin/roles/:id/archive"),
        ("DELETE", "/internal/admin/roles/:id"),
        ("GET", "/internal/admin/authorities/:key/holders"),
        ("GET", "/internal/admin/config/v1/definitions"),
        ("GET", "/internal/admin/config/v1/values"),
        ("PUT", "/internal/admin/config/v1/values"),
        ("GET", "/internal/admin/config/v1/history"),
        ("POST", "/internal/admin/config/v1/rollback"),
        ("GET", "/internal/admin/workers/v1"),
        ("PUT", "/internal/admin/workers/v1/:name"),
        ("GET", "/internal/admin/operations/metrics"),
        ("GET", "/internal/admin/feature-flags"),
        ("PUT", "/internal/admin/feature-flags/:key"),
        ("GET", "/internal/admin/policies/v1"),
        ("POST", "/internal/admin/policies/v1/calendar"),
        ("PUT", "/internal/admin/policies/v1/retry/:name"),
        ("GET", "/internal/admin/sandbox/sync"),
        ("POST", "/internal/admin/sandbox/sync"),
        ("GET", "/internal/auth/jwks.json"),
        ("GET", "/internal/merchant/events"),
        ("GET", "/internal/merchant/webhooks/deliveries/:id/attempts"),
        (
            "GET",
            "/internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url",
        ),
        ("GET", "/internal/merchant/reports/assets/download"),
        ("GET", "/internal/merchant/external/events"),
        ("GET", "/internal/merchant/external/events/schema"),
        ("GET", "/internal/merchant/external/openapi.json"),
        // System finalization (F1–F3, 2026-12-02): Rust-only routes with no TypeScript origin.
        (
            "POST",
            "/internal/merchant/external/payments/:reference/refund",
        ),
        ("GET", "/internal/merchant/external/webhooks/endpoints"),
        ("POST", "/internal/merchant/external/webhooks/endpoints"),
        (
            "PATCH",
            "/internal/merchant/external/webhooks/endpoints/:id",
        ),
        (
            "DELETE",
            "/internal/merchant/external/webhooks/endpoints/:id",
        ),
        (
            "POST",
            "/internal/merchant/external/webhooks/deliveries/:id/redeliver",
        ),
        ("GET", "/internal/merchant/external/reports/catalog"),
        ("POST", "/internal/merchant/external/reports/:code/execute"),
        (
            "GET",
            "/internal/merchant/external/reports/bundles/:bundleId/assets/:assetKey/signed-url",
        ),
        ("POST", "/internal/admin/approvals/:id/withdraw"),
        ("GET", "/internal/admin/gateways/:id/wire-logs"),
        ("POST", "/internal/admin/adjustments/:id/reverse"),
        ("POST", "/internal/admin/auth/change-password"),
        // System finalization B4 (merchant backend, 2026-12-02).
        ("POST", "/internal/merchant/pos/screens/:screenCode/cancel"),
        ("GET", "/internal/sandbox/fake-rails/accounts/summary"),
        // System finalization sessions/checkout (2026-12-02).
        ("POST", "/internal/merchant/auth/refresh"),
        ("POST", "/internal/admin/auth/refresh"),
        (
            "POST",
            "/internal/checkout/pay/:linkKey/logs/:attemptId/capture",
        ),
        (
            "POST",
            "/internal/admin/checkout/pay/:linkKey/logs/:attemptId/settlement-fetch",
        ),
        // Mass retry of failed notifications (2026-12-13): Rust-only batch route.
        ("POST", "/internal/admin/system/notifications/retry-failed"),
        // Gateway suspension and gateway-level circuit breaker (2026-12-16).
        ("POST", "/internal/admin/gateways/:id/suspend"),
        ("POST", "/internal/admin/gateways/:id/resume"),
        ("POST", "/internal/admin/gateways/:id/retire"),
        ("POST", "/internal/admin/gateways/:id/health/override"),
        ("POST", "/internal/admin/gateways/:id/health/override/clear"),
        // Fake Rails / Sandbox redesign (2026-12-17): provider policy context and Live auth bridge.
        ("GET", "/internal/admin/provider-policy"),
        ("POST", "/internal/auth/introspect"),
    ];

    let mut unknown = Vec::new();
    let mut wrong_file = Vec::new();
    for route in routes::mounted_routes() {
        let key = (
            route.policy.method.to_ascii_uppercase(),
            route.policy.path.clone(),
        );
        if EVOLUTION_ROUTE_ADDITIONS
            .iter()
            .any(|(m, p)| *m == key.0 && *p == key.1)
        {
            continue;
        }
        if !known.contains(&key) {
            unknown.push(format!("{} {}", key.0, key.1));
            continue;
        }
        let Some(row) = rows.iter().find(|row| {
            row.get("method").and_then(Value::as_str) == Some(key.0.as_str())
                && row.get("fullPath").and_then(Value::as_str) == Some(key.1.as_str())
        }) else {
            continue;
        };
        let file = row.get("file").and_then(Value::as_str).unwrap_or_default();
        if !route.policy.ts_origin.starts_with(file) {
            wrong_file.push(format!(
                "{} {}: policy origin `{}` does not start with inventory file `{}`",
                key.0, key.1, route.policy.ts_origin, file
            ));
        }
    }

    assert!(
        unknown.is_empty(),
        "mounted routes that are not in the TypeScript inventory:\n{}",
        unknown.join("\n")
    );
    assert!(
        wrong_file.is_empty(),
        "mounted routes whose tsOrigin names a different TypeScript file:\n{}",
        wrong_file.join("\n")
    );
}

#[test]
fn inventory_coverage_is_reported_for_the_cutover_phase() {
    let rows = inventory();
    let mounted: BTreeSet<(String, String)> = routes::mounted_routes()
        .into_iter()
        .map(|route| (route.policy.method.to_ascii_uppercase(), route.policy.path))
        .collect();
    let all: BTreeSet<(String, String)> = rows
        .iter()
        .filter_map(|row| {
            Some((
                row.get("method")?.as_str()?.to_ascii_uppercase(),
                row.get("fullPath")?.as_str()?.to_owned(),
            ))
        })
        .collect();
    let mut missing_get: Vec<&(String, String)> = all
        .difference(&mounted)
        .filter(|(method, _)| method == "GET")
        .collect();
    missing_get.sort();
    eprintln!(
        "inventory parity: {} mounted, {} inventory routes, {} GET routes still unmounted",
        mounted.len(),
        all.len(),
        missing_get.len()
    );
    if !missing_get.is_empty() {
        eprintln!(
            "unmounted GET routes:\n{}",
            missing_get
                .iter()
                .map(|(_, path)| format!("  GET {path}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
    // P4 gate: every inventory GET is mounted. The write surface is covered by the same mounted
    // table and the policy document; `missing_get` is kept for the cutover evidence print.
    assert!(
        missing_get.is_empty(),
        "inventory GET routes still unmounted: {missing_get:?}"
    );
}
