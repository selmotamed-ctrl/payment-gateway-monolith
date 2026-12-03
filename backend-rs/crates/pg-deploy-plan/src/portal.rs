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
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct RuntimeConfigPayload {
    environment: String,
    api_base: String,
    base_currency: String,
    gateway_timezone: String,
    is_test_server: bool,
    sandbox_enabled: bool,
    admin_show_checklists: bool,
    admin_show_snapshot_export_checklist: bool,
    admin_show_help_panels: bool,
    fake_rails_enabled: bool,
    uat_studio_enabled: bool,
}

/// Render `window.__PG_RUNTIME_CONFIG__` JavaScript for `portal`.
#[must_use]
pub fn render_runtime_config_js(config: &PgctlConfig, portal: PortalKind) -> String {
    let edges = &config.services.edges;
    let checklists = edges
        .admin
        .show_checklists
        .unwrap_or(!config.is_production());

    let api_base = match portal {
        PortalKind::Admin | PortalKind::Merchant | PortalKind::Checkout => "/api".to_owned(),
        PortalKind::FakeRails => "/api".to_owned(),
    };

    let payload = RuntimeConfigPayload {
        environment: config.deployment.environment.as_str().to_owned(),
        api_base,
        base_currency: config.services.core.base_currency.clone(),
        gateway_timezone: config.services.core.gateway_timezone.clone(),
        is_test_server: config.services.core.is_test_server,
        sandbox_enabled: config.sandbox.enabled,
        admin_show_checklists: checklists,
        admin_show_snapshot_export_checklist: edges.admin.show_snapshot_export_checklist,
        admin_show_help_panels: edges.admin.show_help_panels,
        fake_rails_enabled: config.services.fake_rails.enabled && !config.is_production(),
        uat_studio_enabled: config.uat_studio.enabled && !config.is_production(),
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
        cfg.services.fake_rails.enabled = true;
        cfg.uat_studio.enabled = true;
        let js = render_runtime_config_js(&cfg, PortalKind::Admin);
        assert!(js.contains("window.__PG_RUNTIME_CONFIG__"));
        assert!(js.contains("\"ADMIN_SHOW_CHECKLISTS\": false"));
        assert!(js.contains("\"FAKE_RAILS_ENABLED\": false"));
        assert!(js.contains("\"UAT_STUDIO_ENABLED\": false"));

        let mut dev = PgctlConfig::new(Environment::Development);
        dev.services.fake_rails.enabled = true;
        dev.uat_studio.enabled = true;
        let dev_js = render_runtime_config_js(&dev, PortalKind::Admin);
        assert!(dev_js.contains("\"ADMIN_SHOW_CHECKLISTS\": true"));
        assert!(dev_js.contains("\"FAKE_RAILS_ENABLED\": true"));
        assert!(dev_js.contains("\"UAT_STUDIO_ENABLED\": true"));
    }
}
