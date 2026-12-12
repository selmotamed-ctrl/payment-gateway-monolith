//! Regression guard for merchant list scoping.
//!
//! `pgw_app_login` is `BYPASSRLS` (GAP-092), so every merchant `ListSpec` must declare its
//! synthetic tenant filter. The wallet list once missed `__merchant` and returned all 96 wallets;
//! this test scans the merchant route modules and fails when a new spec omits the scope.
//!
//! This is not a replacement for request-scoped RLS; it is the guard that keeps the current
//! explicit-filter design from regressing while that migration is designed.

use std::ffi::OsStr;
use std::fs;
use std::path::Path;

#[test]
fn merchant_list_specs_always_declare_a_tenant_scope() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/routes/merchant");
    let mut failures = Vec::new();
    let entries = fs::read_dir(&directory).expect("merchant route directory");
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension() != Some(OsStr::new("rs")) {
            continue;
        }
        // The guard's own source mentions the marker.
        if path.file_name() == Some(OsStr::new("scope_guard.rs")) {
            continue;
        }
        let text = fs::read_to_string(&path).expect("read merchant route");
        let mut offset = 0;
        while let Some(relative) = text[offset..].find("ListSpec::default()") {
            let start = offset + relative;
            let end = text[start..]
                .find("build_list_query")
                .or_else(|| text[start..].find(".build()"))
                .map(|value| start + value)
                .unwrap_or(text.len());
            let block = &text[start..end.min(start + 4_000)];
            if !["__merchant", "__owner", "__applications"]
                .iter()
                .any(|scope| block.contains(scope))
            {
                let line = text[..start].lines().count();
                failures.push(format!("{}:{line}", path.display()));
            }
            offset = start + "ListSpec::default()".len();
        }
    }
    assert!(
        failures.is_empty(),
        "merchant ListSpec without __merchant/__owner/__applications scope: {failures:?}"
    );
}
