//! Deprecated compatibility module for the old Fake Rails blueprint bridge.
//!
//! The legacy bridge rewrote operator configuration and derived demo secrets from the shared
//! seeder token. It has been removed: Sandbox emulated providers are now provisioned by
//! [`crate::seed::sandbox_providers`] through Fake Rails' credential control plane, and no
//! credential is ever derived from `FAKE_RAILS_SEEDER_TOKEN`.
//!
//! Only the pure URL/allow-list/SDK helpers remain here, together with a thin alias so existing
//! callers of `seed_fake_rails` are routed to the Sandbox-only provider bootstrap.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use sqlx::PgPool;

use crate::seed::sandbox_providers::{
    seed_sandbox_providers, SandboxProviderSeedOptions, SandboxProviderSeedSummary,
};
use crate::seed::SeedError;

/// Backwards-compatible alias for [`SandboxProviderSeedOptions`].
pub type FakeRailsSeedOptions = SandboxProviderSeedOptions;
/// Backwards-compatible alias for [`SandboxProviderSeedSummary`].
pub type FakeRailsSeedSummary = SandboxProviderSeedSummary;

/// `SDK_BY_GATEWAY`.
#[must_use]
pub fn sdk_for_gateway(code: &str) -> Option<&'static str> {
    match code {
        "moamalat" => Some("moamalat-lightbox.js"),
        "mpgs" => Some("mpgs-session.js"),
        _ => None,
    }
}

/// The provider API base URL for one emulated gateway (`<public_base>/providers/<code>/v1`).
#[must_use]
pub fn provider_base_url(public_base_url: &str, gateway_code: &str) -> String {
    let base = public_base_url.strip_suffix('/').unwrap_or(public_base_url);
    format!("{base}/providers/{gateway_code}/v1")
}

/// The legacy `/rails/<code>` base URL (kept for compatibility/tests).
#[must_use]
pub fn gateway_base_url(public_base_url: &str, gateway_code: &str) -> String {
    let base = public_base_url.strip_suffix('/').unwrap_or(public_base_url);
    format!("{base}/rails/{gateway_code}")
}

/// Exactly one trailing slash removed (`String.replace(/\/$/, "")`).
#[must_use]
pub fn strip_one_trailing_slash(value: &str) -> &str {
    value.strip_suffix('/').unwrap_or(value)
}

/// Deduplicated allowed hosts: the public base URL host, configured extras and loopback names.
#[must_use]
pub fn allowed_hosts_for(public_base_url: &str, extra: &[String]) -> Vec<String> {
    let host = url::Url::parse(public_base_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for candidate in std::iter::once(host)
        .chain(extra.iter().cloned())
        .chain(["127.0.0.1".to_owned(), "localhost".to_owned()])
    {
        let trimmed = candidate.trim().to_owned();
        if trimmed.is_empty() || !seen.insert(trimmed.clone()) {
            continue;
        }
        out.push(trimmed);
    }
    out
}

/// Deprecated entry point; delegates to [`seed_sandbox_providers`] (Sandbox-only).
///
/// # Errors
/// Returns the sandbox provider seed error; a Live database is refused.
pub async fn seed_fake_rails(
    pool: &PgPool,
    options: &FakeRailsSeedOptions,
) -> Result<FakeRailsSeedSummary, SeedError> {
    seed_sandbox_providers(pool, options).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_base_url_trims_one_trailing_slash() {
        assert_eq!(
            gateway_base_url("http://127.0.0.1:8444/", "edfali"),
            "http://127.0.0.1:8444/rails/edfali"
        );
        assert_eq!(
            provider_base_url("http://127.0.0.1:8444/", "edfali"),
            "http://127.0.0.1:8444/providers/edfali/v1"
        );
        assert_eq!(
            gateway_base_url("https://rails.example", "mpgs"),
            "https://rails.example/rails/mpgs"
        );
    }

    #[test]
    fn allowed_hosts_are_deduplicated_and_keep_loopback() {
        let hosts = allowed_hosts_for(
            "http://rails.example:8444",
            &["extra.example".to_owned(), "127.0.0.1".to_owned()],
        );
        assert_eq!(
            hosts,
            ["rails.example", "extra.example", "127.0.0.1", "localhost"]
        );
        let fallback = allowed_hosts_for("not a url", &[]);
        assert_eq!(fallback, ["127.0.0.1", "localhost"]);
    }

    #[test]
    fn the_sdk_map_is_exactly_the_two_widget_gateways() {
        assert_eq!(sdk_for_gateway("moamalat"), Some("moamalat-lightbox.js"));
        assert_eq!(sdk_for_gateway("mpgs"), Some("mpgs-session.js"));
        assert_eq!(sdk_for_gateway("edfali"), None);
    }
}
