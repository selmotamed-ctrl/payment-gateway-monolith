//! Portal `runtime-config.js` generator & static site path catalogue (Phase V3-3).
//!
//! Each SPA portal (`admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front`)
//! reads `/runtime-config.js` at page load so runtime feature flags (`ADMIN_SHOW_CHECKLISTS`,
//! `ADMIN_SHOW_HELP_PANELS`, `UAT_STUDIO_ENABLED`) come from [`PgctlConfig`] without rebuilding
//! static bundles.

#![forbid(unsafe_code)]

use pg_deploy_config::PgctlConfig;
use serde::Serialize;

/// Portal identity matching static Vite bundles and nginx roots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalKind {
    Admin,
    Merchant,
    Checkout,
    FakeRails,
}

impl PortalKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Merchant => "merchant",
            Self::Checkout => "checkout",
            Self::FakeRails => "fake-rails",
        }
    }

    #[must_use]
    pub const fn source_dir(self) -> &'static str {
        match self {
            Self::Admin => "admin-front",
            Self::Merchant => "merchant-front",
            Self::Checkout => "checkout-front",
            Self::FakeRails => "fake-rails-front",
        }
    }

    #[must_use]
    pub fn remote_dir(self, config: &PgctlConfig) -> &str {
        match self {
            Self::Admin => &config.services.edges.admin.remote_dir,
            Self::Merchant => &config.services.edges.merchant.remote_dir,
            Self::Checkout => &config.services.edges.checkout.remote_dir,
            Self::FakeRails => &config.services.fake_rails.remote_dir,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeConfigPayload {
    environment: String,
    api_base: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkout_base_url: Option<String>,
    base_currency: String,
    gateway_timezone: String,
    is_test_server: bool,
    sandbox_enabled: bool,
    show_checklists: bool,
    show_snapshot_export_checklist: bool,
    show_help_panels: bool,
    fake_rails_enabled: bool,
    uat_studio_enabled: bool,
    /// Public checkout base for `/verify/certificate/<publicId>`; empty when not configured.
    academy_certificate_verify_url: Option<String>,
}

/// Render `window.__PG_RUNTIME_CONFIG__` JavaScript for `portal`.
#[must_use]
pub fn render_runtime_config_js(
    config: &PgctlConfig,
    plan: &crate::Plan,
    portal: PortalKind,
) -> String {
    let edges = &config.services.edges;
    let checklists = edges
        .admin
        .show_checklists
        .unwrap_or(!config.is_production());

    let api_base = match portal {
        PortalKind::Admin | PortalKind::Merchant | PortalKind::Checkout => "/api".to_owned(),
        PortalKind::FakeRails => "/api".to_owned(),
    };
    let academy_certificate_verify_url = edges
        .checkout
        .public_host
        .as_deref()
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(|host| format!("https://{}/verify/certificate", host.trim_end_matches('/')));

    let payload = RuntimeConfigPayload {
        environment: config.deployment.environment.as_str().to_owned(),
        api_base,
        checkout_base_url: (portal == PortalKind::Merchant)
            .then(|| crate::service_env::checkout_front_base_url(config, plan)),
        base_currency: config.services.core.base_currency.clone(),
        gateway_timezone: config.services.core.gateway_timezone.clone(),
        is_test_server: config.is_testing_server(),
        sandbox_enabled: true,
        show_checklists: checklists,
        show_snapshot_export_checklist: edges.admin.show_snapshot_export_checklist,
        show_help_panels: edges.admin.show_help_panels,
        fake_rails_enabled: true,
        uat_studio_enabled: config.uat_studio.enabled && !config.is_production(),
        academy_certificate_verify_url,
    };

    let json = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned());
    format!("window.__PG_RUNTIME_CONFIG__ = Object.freeze({json});\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::Environment;

    #[test]
    fn renders_admin_runtime_flags_respecting_production_guard() {
        let mut cfg = PgctlConfig::new(Environment::Production);
        cfg.uat_studio.enabled = true;
        let js = render_runtime_config_js(&cfg, &crate::plan(&cfg), PortalKind::Admin);
        assert!(js.contains("window.__PG_RUNTIME_CONFIG__"));
        assert!(js.contains("\"showChecklists\": false"));
        // Fake Rails and Sandbox are mandatory in every environment.
        assert!(js.contains("\"fakeRailsEnabled\": true"));
        assert!(js.contains("\"sandboxEnabled\": true"));
        assert!(js.contains("\"isTestServer\": false"));
        assert!(js.contains("\"uatStudioEnabled\": false"));

        let mut dev = PgctlConfig::new(Environment::Development);
        dev.deployment.testing_server = true;
        dev.uat_studio.enabled = true;
        let dev_js = render_runtime_config_js(&dev, &crate::plan(&dev), PortalKind::Admin);
        assert!(dev_js.contains("\"showChecklists\": true"));
        assert!(dev_js.contains("\"fakeRailsEnabled\": true"));
        assert!(dev_js.contains("\"isTestServer\": true"));
        assert!(dev_js.contains("\"uatStudioEnabled\": true"));
    }

    #[test]
    fn merchant_runtime_uses_the_planned_checkout_listener_and_public_override() {
        let parsed = pg_deploy_config::parse_env_source(
            "DEPLOY_ENV=development\nCHECKOUT_DOMAIN=checkout.pg.lan\nCHECKOUT_SSL=false\nCHECKOUT_HTTP_PORT=8083\n",
        );
        let mut cfg = pg_deploy_config::import_env_detailed(&parsed).config;
        let render = |config: &PgctlConfig| {
            render_runtime_config_js(config, &crate::plan(config), PortalKind::Merchant)
        };
        assert!(render(&cfg).contains(r#""checkoutBaseUrl": "http://127.0.0.1:8083""#));
        cfg.services.edges.checkout.public_base_url =
            Some("https://pay.example.test:8443/store/".into());
        assert!(
            render(&cfg).contains(r#""checkoutBaseUrl": "https://pay.example.test:8443/store""#)
        );
    }

    #[test]
    fn renders_the_academy_certificate_verify_url_from_the_checkout_public_host() {
        let mut cfg = PgctlConfig::new(Environment::Test);
        cfg.services.edges.checkout.public_host = Some("checkout.example.test".to_owned());
        let js = render_runtime_config_js(&cfg, &crate::plan(&cfg), PortalKind::Admin);
        assert!(
            js.contains(
                "\"academyCertificateVerifyUrl\": \"https://checkout.example.test/verify/certificate\""
            ),
            "{js}"
        );
    }
}
