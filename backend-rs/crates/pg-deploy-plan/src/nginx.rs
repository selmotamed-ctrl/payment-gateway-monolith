//! Nginx reverse-proxy vhosts, security headers and certbot renewal planner (D5-T08).
//!
//! Port of `deploy/templates/nginx.{admin.lan,merchant.ssl,merchant.lan,checkout.ssl,checkout.lan,fakerails}.conf.tpl`,
//! `deploy/lib/hostPlanner.ts` (`buildNginx`, `upstreamFor`), `deploy/deploy.ts`
//! (`renderNginxTemplate`, `renderNginx`, `resolvePublicCertificate`, `ensureCertbotRenewal`),
//! `deploy/lib/certRenewal.ts` (`certbotRenewalService`, `certbotRenewalTimer`) and
//! chapter 7 §9 (`design/14-rust-port/07_deploy_engine_v2.md`, E-SEC-10).
//!
//! The module is pure: it reads a [`PgctlConfig`] and returns deterministic data. Nothing here
//! opens a socket, reads a certificate or touches the filesystem, so `pgctl` nginx plans are
//! deterministic and golden-comparable with the TypeScript templates.
//!
//! # Rendered vhosts
//!
//! | Site | Portal | Default port | Upload limit | SSE stream |
//! | :--- | :--- | ---: | ---: | :--- |
//! | `admin-lan` | admin (LAN-only) | 8443 | 25m | — |
//! | `merchant-public` | merchant | 80 / 443 | 25m | `/api/v1/merchant/pos/screens/<id>/stream` |
//! | `merchant-lan` | merchant (optional LAN) | 8081 | 25m | `/api/v1/merchant/pos/screens/<id>/stream` |
//! | `checkout-public` | checkout | 80 / 443 | 10m | `/api/v1/pay/<t>/logs/<id>/status` |
//! | `checkout-lan` | checkout (optional LAN) | 8082 | 10m | `/api/v1/pay/<t>/logs/<id>/status` |
//! | `fake-rails` | fake-rails (when enabled) | 8444 | 25m | `/portal-api/transactions/stream` |
//!
//! # Security posture
//!
//! - Modern TLS 1.2/1.3 cipher suite, `ssl_prefer_server_ciphers off`, `ssl_session_tickets off`,
//!   HSTS (`max-age=63072000; includeSubDomains[; preload]`) and OCSP stapling on CA-signed certs.
//! - Security headers on every response (E-SEC-10): `X-Content-Type-Options`, `X-Frame-Options`,
//!   `Referrer-Policy`, `Permissions-Policy` and per-portal `Content-Security-Policy`.
//! - Admin stays LAN-only on port 8443 with an explicit CIDR allowlist + `deny all;` and never
//!   shares the public 80/443 listeners.
//! - Certbot systemd units (`pg-certbot-renew.service` + `pg-certbot-renew.timer` with
//!   `--deploy-hook "systemctl reload nginx"`) are only planned on hosts that serve at least one
//!   TLS vhost in [`TlsMode::Certbot`] mode; custom, self-signed and mTLS-only hosts skip certbot.
//! - Zero secrets ever appear in rendered files, scripts or JSON output.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::IpAddr;

use serde::Serialize;

use pg_deploy_config::{
    is_cidr, is_fqdn, is_safe_abs_path, validate, ConfigProblem, PgctlConfig, TlsMode,
};

use crate::plan::{plan, slug, Plan, PlannedHost, PlannedService};
use crate::storage::model::{
    ProvisionFinding, ProvisionHost, ProvisionMode, ProvisionPlan, ProvisionStep, ProvisionTarget,
    RestartPolicy, StepKind, UnitAction, VerifyExpect, PROVISION_PLAN_SCHEMA,
};
use crate::storage::redact::redact_value;
use crate::storage::render::{managed_header, shell_quote};
use crate::storage::steps::{file_step, packages_step, script_step, systemd_step, verify_step};
use crate::storage::{sha256_hex, GENERATOR};

/// JSON schema id of a rendered Nginx plan.
pub const NGINX_PLAN_SCHEMA: &str = "pgctl.nginx-plan/v1";

/// Directory holding available Nginx site definitions.
pub const NGINX_SITES_AVAILABLE_DIR: &str = "/etc/nginx/sites-available";

/// Directory holding enabled Nginx site symlinks.
pub const NGINX_SITES_ENABLED_DIR: &str = "/etc/nginx/sites-enabled";

/// Webroot served for ACME HTTP-01 challenges (`/.well-known/acme-challenge/`).
pub const ACME_WEBROOT_DIR: &str = "/var/www/acme";

/// Directory for host-local self-signed TLS certificates (LAN and dev vhosts).
pub const SELF_SIGNED_SSL_DIR: &str = "/etc/ssl/pg";

/// systemd oneshot unit that runs `certbot renew`.
pub const CERTBOT_SERVICE_UNIT: &str = "pg-certbot-renew.service";

/// systemd timer unit that triggers twice-daily Let's Encrypt renewals.
pub const CERTBOT_TIMER_UNIT: &str = "pg-certbot-renew.timer";

/// Remote path of the certbot renewal service unit (TS `CERTBOT_SERVICE_PATH`).
pub const CERTBOT_SERVICE_PATH: &str = "/etc/systemd/system/pg-certbot-renew.service";

/// Remote path of the certbot renewal timer unit (TS `CERTBOT_TIMER_PATH`).
pub const CERTBOT_TIMER_PATH: &str = "/etc/systemd/system/pg-certbot-renew.timer";

/// Upload body limit for the admin portal (matches `nginx.admin.lan.conf.tpl`).
pub const ADMIN_MAX_BODY_SIZE: &str = "25m";

/// Upload body limit for the merchant portal (matches `nginx.merchant.ssl.conf.tpl`, KYB uploads).
pub const MERCHANT_MAX_BODY_SIZE: &str = "25m";

/// Upload body limit for the checkout portal (matches `nginx.checkout.ssl.conf.tpl`).
pub const CHECKOUT_MAX_BODY_SIZE: &str = "10m";

/// Upload body limit for Fake Payment Rails (matches `nginx.fakerails.conf.tpl`).
pub const FAKE_RAILS_MAX_BODY_SIZE: &str = "25m";

/// Internal TLS material directory of the Fake Rails `/control/` proxy.
pub const FAKE_RAILS_CONTROL_DIR: &str = "/etc/pg/fake-rails-control";

/// Server name of the internal `/control/` proxy vhost.
pub const FAKE_RAILS_CONTROL_SERVER_NAME: &str = "fake-rails-control.internal";

/// TLS protocols allowed on every TLS-terminating vhost.
pub const MODERN_TLS_PROTOCOLS: &str = "TLSv1.2 TLSv1.3";

/// Mozilla Intermediate modern cipher suite for TLS 1.2 (TLS 1.3 ciphers are negotiated natively).
pub const MODERN_TLS_CIPHERS: &str = "\
ECDHE-ECDSA-AES128-GCM-SHA256:\
ECDHE-RSA-AES128-GCM-SHA256:\
ECDHE-ECDSA-AES256-GCM-SHA384:\
ECDHE-RSA-AES256-GCM-SHA384:\
ECDHE-ECDSA-CHACHA20-POLY1305:\
ECDHE-RSA-CHACHA20-POLY1305";

/// Restrictive `Permissions-Policy` header applied to every vhost (E-SEC-10).
pub const PERMISSIONS_POLICY: &str = "camera=(), microphone=(), geolocation=(), payment=()";

/// Stable finding codes for Nginx planning.
pub mod codes {
    /// A public vhost is enabled without a configured domain (`public_host`).
    pub const DOMAIN_MISSING: &str = "PROVISION_NGINX_DOMAIN_MISSING";
    /// A domain or `server_name` is malformed or unsafe to interpolate into Nginx config.
    pub const DOMAIN_INVALID: &str = "PROVISION_NGINX_DOMAIN_INVALID";
    /// Custom TLS mode requires both `ssl_cert_path` and `ssl_key_path`.
    pub const CUSTOM_CERT_MISSING: &str = "PROVISION_NGINX_CUSTOM_CERT_MISSING";
    /// A certificate, key or static-root path is not a safe absolute POSIX path.
    pub const INVALID_PATH: &str = "PROVISION_NGINX_INVALID_PATH";
    /// An allowlist CIDR is invalid.
    pub const INVALID_CIDR: &str = "PROVISION_NGINX_INVALID_CIDR";
    /// A remote core host has no literal IP to allow on the internal `/control` vhost.
    pub const INVALID_ADDRESS: &str = "PROVISION_NGINX_INVALID_ADDRESS";
    /// All edge portals and Fake Rails are disabled; no Nginx sites are planned.
    pub const DISABLED: &str = "PROVISION_NGINX_DISABLED";
    /// Certbot renewal units are skipped because no vhost uses `tls.mode = "certbot"`.
    pub const CERTBOT_SKIPPED: &str = "PROVISION_NGINX_CERTBOT_SKIPPED";
}

/// One of the six Nginx virtual host templates ported from `deploy/templates/nginx.*.conf.tpl`.
///
/// Port of `deploy/lib/hostPlanner.ts:NginxSiteName`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NginxSiteKind {
    /// LAN-only admin back office on port 8443 (`nginx.admin.lan.conf.tpl`).
    AdminLan,
    /// Public merchant portal + API on 80/443 (`nginx.merchant.ssl.conf.tpl`).
    MerchantPublic,
    /// Optional LAN-only merchant listener without a domain on 8081 (`nginx.merchant.lan.conf.tpl`).
    MerchantLan,
    /// Public checkout payer page + API on 80/443 (`nginx.checkout.ssl.conf.tpl`).
    CheckoutPublic,
    /// Optional LAN-only checkout listener without a domain on 8082 (`nginx.checkout.lan.conf.tpl`).
    CheckoutLan,
    /// Optional Fake Payment Rails tester portal + emulated gateway APIs on 8444 (`nginx.fakerails.conf.tpl`).
    FakeRails,
    /// Internal-TLS `/control/` proxy for a remote core (`ssl_verify_client on`).
    FakeRailsControl,
}

impl NginxSiteKind {
    /// Canonical site slug used in `/etc/nginx/sites-available/pg-<site>.conf`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AdminLan => "admin-lan",
            Self::MerchantPublic => "merchant-public",
            Self::MerchantLan => "merchant-lan",
            Self::CheckoutPublic => "checkout-public",
            Self::CheckoutLan => "checkout-lan",
            Self::FakeRails => "fake-rails",
            Self::FakeRailsControl => "fake-rails-control",
        }
    }

    /// Logical portal name (`admin`, `merchant`, `checkout`, `fake-rails`).
    #[must_use]
    pub fn portal(self) -> &'static str {
        match self {
            Self::AdminLan => "admin",
            Self::MerchantPublic | Self::MerchantLan => "merchant",
            Self::CheckoutPublic | Self::CheckoutLan => "checkout",
            Self::FakeRails | Self::FakeRailsControl => "fake-rails",
        }
    }

    /// True when the vhost is public-facing (HTTP->HTTPS redirect + OCSP stapling).
    #[must_use]
    pub fn is_public(self) -> bool {
        matches!(self, Self::MerchantPublic | Self::CheckoutPublic)
    }

    /// Upload limit matching the edge service.
    #[must_use]
    pub fn max_body_size(self) -> &'static str {
        match self {
            Self::AdminLan => ADMIN_MAX_BODY_SIZE,
            Self::MerchantPublic | Self::MerchantLan => MERCHANT_MAX_BODY_SIZE,
            Self::CheckoutPublic | Self::CheckoutLan => CHECKOUT_MAX_BODY_SIZE,
            Self::FakeRails | Self::FakeRailsControl => FAKE_RAILS_MAX_BODY_SIZE,
        }
    }

    /// True when this site defines an unbuffered SSE proxy location.
    #[must_use]
    pub fn has_sse(self) -> bool {
        matches!(
            self,
            Self::MerchantPublic
                | Self::MerchantLan
                | Self::CheckoutPublic
                | Self::CheckoutLan
                | Self::FakeRails
        )
    }

    /// Unique `limit_req_zone` identifier (Nginx zones are global in the `http` context).
    #[must_use]
    fn rate_limit_zone(self) -> &'static str {
        match self {
            Self::AdminLan => "pg_admin_req",
            Self::MerchantPublic => "pg_merchant_req",
            Self::MerchantLan => "pg_merchantlan_req",
            Self::CheckoutPublic => "pg_checkout_req",
            Self::CheckoutLan => "pg_checkoutlan_req",
            Self::FakeRails => "pg_fakerails_req",
            Self::FakeRailsControl => "pg_fakerails_ctl_req",
        }
    }

    /// Rate limit `(rate, burst)` matching the TS templates.
    #[must_use]
    fn rate_limit_params(self) -> (&'static str, u32) {
        match self {
            Self::FakeRails | Self::FakeRailsControl => ("20r/s", 40),
            _ => ("50r/s", 100),
        }
    }
}

/// One rendered Nginx site attached to a specific host.
///
/// Port of `deploy/lib/hostPlanner.ts:NginxPlan`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NginxSite {
    /// Template/site kind (`admin-lan`, `merchant-public`, ...).
    pub site: NginxSiteKind,
    /// Host id from `hosts[]` receiving this vhost.
    pub host: String,
    /// Nginx `server_name`.
    pub server_name: String,
    /// Effective primary listener port (`https_port` when TLS is on, else `http_port`).
    pub listen_port: u16,
    /// Plain-HTTP listener port (redirect listener on public TLS sites).
    pub http_port: u16,
    /// TLS listener port.
    pub https_port: u16,
    /// Whether TLS is terminated on this site.
    pub ssl: bool,
    /// Effective TLS posture for this site (`certbot`, `custom`, `self-signed`, `mtls`).
    pub tls_mode: TlsMode,
    /// True when the site is restricted to LAN allowlists and never exposed on public 80/443.
    pub lan_only: bool,
    /// Certificate file path when `ssl = true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cert_path: Option<String>,
    /// Private key file path when `ssl = true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_path: Option<String>,
    /// Static SPA root directory (`<remote_dir>/current/<portal>-front/dist`).
    pub static_root: String,
    /// Global Nginx `upstream` block name (`pg_<portal>[_<site>]_backend`).
    pub upstream_name: String,
    /// Backend `ip:port` entries in deterministic order.
    pub upstream_servers: Vec<String>,
    /// Rendered `client_max_body_size` value (`25m` or `10m`).
    pub client_max_body_size: String,
    /// Absolute path under `/etc/nginx/sites-available/`.
    pub config_path: String,
    /// Absolute symlink path under `/etc/nginx/sites-enabled/`.
    pub enabled_path: String,
    /// True when the vhost includes an unbuffered SSE proxy location.
    pub has_sse: bool,
    /// Complete rendered Nginx configuration file.
    pub rendered_config: String,
}

/// Complete, pure Nginx + certbot provisioning plan across all edge and Fake Rails hosts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NginxPlan {
    /// Schema identifier ([`NGINX_PLAN_SCHEMA`]).
    pub schema: &'static str,
    /// Generator and version (`pgctl <version>`).
    pub generator: &'static str,
    /// Deployment environment (`production`, `staging`, `development`, `test`).
    pub environment: String,
    /// Fresh install or convergence update.
    pub mode: ProvisionMode,
    /// True when at least one host requires certbot renewal units.
    pub certbot_enabled: bool,
    /// Rendered vhosts, sorted deterministically by host then site kind.
    pub sites: Vec<NginxSite>,
    /// Per-host executable step lists, in deploy order.
    pub hosts: Vec<ProvisionHost>,
    /// Blocking errors and advisory warnings.
    pub findings: Vec<ProvisionFinding>,
    /// Operator notes (TLS posture, LAN separation, certbot behavior).
    pub notes: Vec<String>,
    /// SHA-256 identity over the plan content (excluding this field).
    pub fingerprint: String,
}

impl NginxPlan {
    /// True when any finding is a blocking error.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.findings.iter().any(ProvisionFinding::is_error)
    }

    /// Number of blocking findings.
    #[must_use]
    pub fn error_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|finding| finding.is_error())
            .count()
    }

    /// Number of advisory findings.
    #[must_use]
    pub fn warning_count(&self) -> usize {
        self.findings.len().saturating_sub(self.error_count())
    }

    /// True when the plan has no blocking errors and may be applied.
    #[must_use]
    pub fn is_applicable(&self) -> bool {
        !self.has_errors()
    }

    /// Total planned remote steps across all hosts.
    #[must_use]
    pub fn step_count(&self) -> usize {
        self.hosts.iter().map(|host| host.steps.len()).sum()
    }

    /// Look up the first rendered site of the given kind.
    #[must_use]
    pub fn site(&self, kind: NginxSiteKind) -> Option<&NginxSite> {
        self.sites.iter().find(|site| site.site == kind)
    }

    /// Pretty-printed, redacted JSON representation.
    #[must_use]
    pub fn to_json_pretty(&self) -> String {
        let value = serde_json::to_value(self).unwrap_or(serde_json::Value::Null);
        let redacted = redact_value(&value);
        serde_json::to_string_pretty(&redacted)
            .unwrap_or_else(|_| "{\"schema\":\"pgctl.nginx-plan/v1\"}".to_owned())
    }

    /// Convert to the generic [`ProvisionPlan`] consumed by the D5 executor.
    ///
    /// The plan carries [`ProvisionTarget::Nginx`], so the executor stores its convergence markers
    /// under `provision/nginx/` and an Nginx plan can never share markers with a PostgreSQL or
    /// backup plan on the same host.
    #[must_use]
    pub fn to_provision_plan(&self) -> ProvisionPlan {
        ProvisionPlan {
            schema: PROVISION_PLAN_SCHEMA,
            generator: self.generator,
            environment: self.environment.clone(),
            target: ProvisionTarget::Nginx,
            mode: self.mode,
            fingerprint: self.fingerprint.clone(),
            findings: self.findings.clone(),
            hosts: self.hosts.clone(),
            notes: self.notes.clone(),
        }
    }

    /// Human-readable summary lines for CLI output.
    #[must_use]
    pub fn summary_lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "{} nginx plan ({}): {} host(s), {} site(s), {} step(s), certbot={}, {} error(s), {} warning(s)",
            self.environment,
            self.mode,
            self.hosts.len(),
            self.sites.len(),
            self.step_count(),
            if self.certbot_enabled { "on" } else { "off" },
            self.error_count(),
            self.warning_count(),
        )];
        for site in &self.sites {
            lines.push(format!(
                "  {} on {} -> {}:{} ({}, tls={}, body={}, upstreams=[{}])",
                site.site.as_str(),
                site.host,
                site.server_name,
                site.listen_port,
                if site.ssl { "https" } else { "http" },
                site.tls_mode.as_str(),
                site.client_max_body_size,
                site.upstream_servers.join(", "),
            ));
        }
        for finding in &self.findings {
            lines.push(format!("  {finding}"));
        }
        for note in &self.notes {
            lines.push(format!("  note: {note}"));
        }
        lines.push(format!("  fingerprint {}", self.fingerprint));
        lines
    }
}

/// Build the pure, deterministic Nginx + certbot plan for a `pgctl.toml` document.
///
/// Port of `deploy/lib/hostPlanner.ts:buildNginx` + `deploy/deploy.ts:renderNginx` +
/// `deploy/lib/certRenewal.ts`. Never panics and never fails: configuration problems are attached
/// as blocking [`ProvisionFinding`] entries so callers can inspect the full plan.
#[must_use]
pub fn plan_nginx(config: &PgctlConfig, mode: ProvisionMode) -> NginxPlan {
    let desired = plan(config);
    let mut nginx_plan = NginxPlan {
        schema: NGINX_PLAN_SCHEMA,
        generator: GENERATOR,
        environment: config.deployment.environment.as_str().to_owned(),
        mode,
        certbot_enabled: false,
        sites: Vec::new(),
        hosts: Vec::new(),
        findings: relevant_validation_findings(config),
        notes: Vec::new(),
        fingerprint: String::new(),
    };

    let edges = &config.services.edges;

    if config.hosts.is_empty() {
        nginx_plan.findings.push(ProvisionFinding::error(
            crate::storage::codes::HOST_MISSING,
            "hosts",
            "at least one host is required to plan Nginx virtual hosts",
        ));
        finalize_plan(&mut nginx_plan);
        return nginx_plan;
    }

    // Validate LAN allowlist CIDRs once before rendering any LAN-gated vhosts.
    let lan_allow_cidrs = normalize_allow_cidrs(
        &config.network.lan_allowlist,
        "network.lan_allowlist",
        &mut nginx_plan.findings,
    );
    let fake_rails_allow_cidrs = normalize_allow_cidrs(
        &config.services.fake_rails.allowed_cidrs,
        "services.fake_rails.allowed_cidrs",
        &mut nginx_plan.findings,
    );

    // Collect sites grouped by host id so co-located roles share one ProvisionHost.
    let mut sites_by_host: BTreeMap<String, Vec<NginxSite>> = BTreeMap::new();

    if edges.enabled && edges.admin.enabled {
        plan_admin_sites(
            config,
            &desired,
            &lan_allow_cidrs,
            &mut sites_by_host,
            &mut nginx_plan.findings,
        );
    }

    if edges.enabled && edges.merchant.enabled {
        plan_public_portal_sites(
            config,
            &desired,
            PublicPortalSpec {
                portal: "merchant",
                public_kind: NginxSiteKind::MerchantPublic,
                lan_kind: NginxSiteKind::MerchantLan,
                edge: &edges.merchant,
                toml_prefix: "services.edges.merchant",
            },
            &lan_allow_cidrs,
            &mut sites_by_host,
            &mut nginx_plan.findings,
        );
    }

    if edges.enabled && edges.checkout.enabled {
        plan_public_portal_sites(
            config,
            &desired,
            PublicPortalSpec {
                portal: "checkout",
                public_kind: NginxSiteKind::CheckoutPublic,
                lan_kind: NginxSiteKind::CheckoutLan,
                edge: &edges.checkout,
                toml_prefix: "services.edges.checkout",
            },
            &lan_allow_cidrs,
            &mut sites_by_host,
            &mut nginx_plan.findings,
        );
    }

    // Fake Rails is mandatory infrastructure: always plan its vhosts and internal control proxy.
    plan_fake_rails_sites(
        config,
        &desired,
        &fake_rails_allow_cidrs,
        &mut sites_by_host,
        &mut nginx_plan.findings,
    );

    // Emit hosts in the deterministic deploy order of `plan.rs`.
    let mut any_certbot = false;
    for planned_host in &desired.hosts {
        let Some(mut host_sites) = sites_by_host.remove(&planned_host.name) else {
            continue;
        };
        host_sites.sort_by_key(|site| site.site);
        let host_uses_certbot = host_sites.iter().any(site_needs_certbot);
        if host_uses_certbot {
            any_certbot = true;
        }
        let primary_port = host_sites
            .iter()
            .find(|site| site.site.is_public())
            .or_else(|| host_sites.first())
            .map_or(443, |site| site.listen_port);
        let steps = build_host_steps(
            planned_host,
            &host_sites,
            host_uses_certbot,
            mode,
            &config.certbot,
            config.is_production(),
        );
        nginx_plan.sites.extend(host_sites);
        nginx_plan.hosts.push(ProvisionHost {
            id: planned_host.name.clone(),
            address: planned_host.address.clone(),
            role: "nginx".to_owned(),
            service: "nginx".to_owned(),
            port: primary_port,
            cluster: None,
            steps,
        });
    }

    nginx_plan.certbot_enabled = any_certbot;

    nginx_plan.notes.push(
        "admin portal stays LAN-only on its dedicated port (default 8443) with CIDR allowlisting \
         and never shares the public 80/443 vhosts"
            .to_owned(),
    );
    nginx_plan.notes.push(
        "all vhosts enforce TLS 1.2/1.3 modern ciphers, HSTS, X-Content-Type-Options, \
         X-Frame-Options/frame-ancestors, Referrer-Policy, Permissions-Policy and CSP (E-SEC-10)"
            .to_owned(),
    );
    nginx_plan.notes.push(
        "nginx -t validates the full configuration before every reload; an invalid config never \
         interrupts running listeners"
            .to_owned(),
    );
    if any_certbot {
        nginx_plan.notes.push(format!(
            "certbot renewal timer ({CERTBOT_TIMER_UNIT} + {CERTBOT_SERVICE_UNIT}) is scheduled \
             twice daily with --deploy-hook \"systemctl reload nginx\""
        ));
        nginx_plan.notes.push(format!(
            "certbot mode never issues a certificate from pgctl: the plan fails closed when the \
             live certificate is missing; issue it once with `certbot certonly --webroot -w \
             {ACME_WEBROOT_DIR} -d <domain>` before applying"
        ));
    } else {
        nginx_plan.notes.push(
            "no vhost uses tls.mode = \"certbot\" with TLS enabled; certbot packages and renewal \
             timer units are skipped"
                .to_owned(),
        );
    }
    if mode == ProvisionMode::Fresh {
        nginx_plan.notes.push(
            "fresh mode: nginx directories, site configs, symlinks and (when needed) self-signed \
             or certbot units are bootstrapped from scratch"
                .to_owned(),
        );
    }

    finalize_plan(&mut nginx_plan);
    nginx_plan
}

struct PublicPortalSpec<'a> {
    portal: &'static str,
    public_kind: NginxSiteKind,
    lan_kind: NginxSiteKind,
    edge: &'a pg_deploy_config::PublicEdge,
    toml_prefix: &'static str,
}

/// HTTP redirect/ACME listener of a publicly exposed admin vhost (shared with merchant/checkout).
const ADMIN_PUBLIC_HTTP_PORT: u16 = 80;

fn plan_admin_sites(
    config: &PgctlConfig,
    desired: &Plan,
    lan_allow_cidrs: &[String],
    sites_by_host: &mut BTreeMap<String, Vec<NginxSite>>,
    findings: &mut Vec<ProvisionFinding>,
) {
    let admin = &config.services.edges.admin;
    if !is_safe_abs_path(&admin.remote_dir) {
        findings.push(ProvisionFinding::error(
            codes::INVALID_PATH,
            "services.edges.admin.remote_dir",
            format!("'{}' must be a safe absolute POSIX path", admin.remote_dir),
        ));
        return;
    }
    let target_hosts = nginx_hosts_for(desired, "admin");
    let upstreams = upstream_servers_for(desired, "admin", admin.port, false);
    let multi_node = target_hosts.len() > 1;

    for host in target_hosts {
        let public = admin.is_public();
        // Admin is LAN-only unless an explicit `public_host` + `tls.mode = certbot` is configured.
        let tls_mode = if admin.public_host.is_some() && config.tls.mode == TlsMode::Certbot {
            TlsMode::Certbot
        } else {
            TlsMode::SelfSigned
        };
        // With an ACME certificate the name must be the public FQDN the certificate covers, not
        // the LAN-only `domain`; otherwise Nginx serves a certificate for another name.
        let server_name = if tls_mode == TlsMode::Certbot {
            admin
                .public_host
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .or_else(|| {
                    admin
                        .domain
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                })
        } else {
            admin
                .domain
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .or_else(|| {
                    admin
                        .public_host
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                })
        }
        .unwrap_or_else(|| {
            let peer = host.peer_address();
            if peer.is_empty() {
                "admin.internal"
            } else {
                peer
            }
        })
        .to_owned();

        if !is_safe_server_name(&server_name) {
            findings.push(ProvisionFinding::error(
                codes::DOMAIN_INVALID,
                "services.edges.admin.domain",
                format!("'{server_name}' is not a valid Nginx server_name"),
            ));
            continue;
        }

        let (cert_path, key_path) = if admin.ssl {
            match tls_mode {
                TlsMode::Certbot => (
                    Some(format!("/etc/letsencrypt/live/{server_name}/fullchain.pem")),
                    Some(format!("/etc/letsencrypt/live/{server_name}/privkey.pem")),
                ),
                _ => (
                    Some(format!("{SELF_SIGNED_SSL_DIR}/{server_name}.crt")),
                    Some(format!("{SELF_SIGNED_SSL_DIR}/{server_name}.key")),
                ),
            }
        } else {
            (None, None)
        };

        let static_root = static_root_for(&admin.remote_dir, "admin-front", &host.name, multi_node);
        let upstream_name = "pg_admin_backend".to_owned();
        let rendered = render_admin_lan_vhost(&AdminVhostInput {
            server_name: &server_name,
            listen_port: admin.nginx_port,
            ssl: admin.ssl,
            cert_path: cert_path.as_deref(),
            key_path: key_path.as_deref(),
            ocsp_stapling: admin.ssl && matches!(tls_mode, TlsMode::Certbot | TlsMode::Custom),
            static_root: &static_root,
            upstream_name: &upstream_name,
            upstream_servers: &upstreams,
            lan_allow_cidrs,
            public_http_port: public.then_some(ADMIN_PUBLIC_HTTP_PORT),
        });

        let site = build_site_record(SiteRecordInput {
            kind: NginxSiteKind::AdminLan,
            host: host.name.clone(),
            server_name,
            listen_port: admin.nginx_port,
            http_port: if public && admin.ssl {
                ADMIN_PUBLIC_HTTP_PORT
            } else {
                admin.nginx_port
            },
            https_port: admin.nginx_port,
            ssl: admin.ssl,
            tls_mode,
            lan_only: !public,
            cert_path,
            key_path,
            static_root,
            upstream_name,
            upstream_servers: upstreams.clone(),
            rendered_config: rendered,
        });
        sites_by_host
            .entry(host.name.clone())
            .or_default()
            .push(site);
    }
}

fn plan_public_portal_sites(
    config: &PgctlConfig,
    desired: &Plan,
    spec: PublicPortalSpec<'_>,
    lan_allow_cidrs: &[String],
    sites_by_host: &mut BTreeMap<String, Vec<NginxSite>>,
    findings: &mut Vec<ProvisionFinding>,
) {
    let edge = spec.edge;
    if !is_safe_abs_path(&edge.remote_dir) {
        findings.push(ProvisionFinding::error(
            codes::INVALID_PATH,
            format!("{}.remote_dir", spec.toml_prefix),
            format!("'{}' must be a safe absolute POSIX path", edge.remote_dir),
        ));
        return;
    }

    let effective_tls_mode = edge.ssl_mode.unwrap_or(config.tls.mode);
    let target_hosts = nginx_hosts_for(desired, spec.portal);
    let upstreams = upstream_servers_for(desired, spec.portal, edge.port, false);
    let multi_node = target_hosts.len() > 1;
    let frontend = format!("{}-front", spec.portal);

    // 1. Public vhost (skipped only when `tls_mode == TlsMode::Mtls`, which declares no public vhost).
    if effective_tls_mode != TlsMode::Mtls {
        let domain = edge
            .public_host
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        match domain {
            None => {
                findings.push(ProvisionFinding::error(
                    codes::DOMAIN_MISSING,
                    format!("{}.public_host", spec.toml_prefix),
                    format!(
                        "{} public vhost requires {}.public_host (FQDN)",
                        spec.portal, spec.toml_prefix
                    ),
                ));
            }
            Some(domain) if !is_fqdn(domain) => {
                findings.push(ProvisionFinding::error(
                    codes::DOMAIN_INVALID,
                    format!("{}.public_host", spec.toml_prefix),
                    format!("'{domain}' must be a valid fully qualified domain name"),
                ));
            }
            Some(domain) => {
                let tls_paths = resolve_public_tls_paths(
                    domain,
                    edge.ssl,
                    effective_tls_mode,
                    edge.ssl_cert_path.as_deref(),
                    edge.ssl_key_path.as_deref(),
                    spec.toml_prefix,
                    findings,
                );
                if let Some((cert_path, key_path)) = tls_paths {
                    let listen_port = if edge.ssl {
                        edge.nginx_port
                    } else {
                        edge.http_port
                    };
                    let upstream_name = format!("pg_{}_public_backend", spec.portal);
                    for host in &target_hosts {
                        let static_root =
                            static_root_for(&edge.remote_dir, &frontend, &host.name, multi_node);
                        let rendered = render_public_portal_vhost(&PublicVhostInput {
                            kind: spec.public_kind,
                            server_name: domain,
                            http_port: edge.http_port,
                            https_port: edge.nginx_port,
                            ssl: edge.ssl,
                            tls_mode: effective_tls_mode,
                            cert_path: cert_path.as_deref(),
                            key_path: key_path.as_deref(),
                            static_root: &static_root,
                            upstream_name: &upstream_name,
                            upstream_servers: &upstreams,
                        });
                        let site = build_site_record(SiteRecordInput {
                            kind: spec.public_kind,
                            host: host.name.clone(),
                            server_name: domain.to_owned(),
                            listen_port,
                            http_port: edge.http_port,
                            https_port: edge.nginx_port,
                            ssl: edge.ssl,
                            tls_mode: effective_tls_mode,
                            lan_only: false,
                            cert_path: cert_path.clone(),
                            key_path: key_path.clone(),
                            static_root,
                            upstream_name: upstream_name.clone(),
                            upstream_servers: upstreams.clone(),
                            rendered_config: rendered,
                        });
                        sites_by_host
                            .entry(host.name.clone())
                            .or_default()
                            .push(site);
                    }
                }
            }
        }
    }

    // 2. Optional LAN-only listener (no public domain required, self-signed TLS when `lan_ssl = true`).
    if let Some(lan_port) = edge.lan_port.filter(|port| *port > 0) {
        let upstream_name = format!("pg_{}_lan_backend", spec.portal);
        for host in &target_hosts {
            let server_name = {
                let peer = host.peer_address();
                if peer.is_empty() || !is_safe_server_name(peer) {
                    "_".to_owned()
                } else {
                    peer.to_owned()
                }
            };
            let cert_stem = if server_name == "_" {
                spec.lan_kind.as_str()
            } else {
                &server_name
            };
            let (cert_path, key_path) = if edge.lan_ssl {
                (
                    Some(format!("{SELF_SIGNED_SSL_DIR}/{cert_stem}.crt")),
                    Some(format!("{SELF_SIGNED_SSL_DIR}/{cert_stem}.key")),
                )
            } else {
                (None, None)
            };
            let static_root = static_root_for(&edge.remote_dir, &frontend, &host.name, multi_node);
            let rendered = render_lan_portal_vhost(&LanPortalVhostInput {
                kind: spec.lan_kind,
                server_name: &server_name,
                listen_port: lan_port,
                ssl: edge.lan_ssl,
                cert_path: cert_path.as_deref(),
                key_path: key_path.as_deref(),
                static_root: &static_root,
                upstream_name: &upstream_name,
                upstream_servers: &upstreams,
                lan_allow_cidrs,
            });
            let site = build_site_record(SiteRecordInput {
                kind: spec.lan_kind,
                host: host.name.clone(),
                server_name,
                listen_port: lan_port,
                http_port: lan_port,
                https_port: lan_port,
                ssl: edge.lan_ssl,
                tls_mode: TlsMode::SelfSigned,
                lan_only: true,
                cert_path,
                key_path,
                static_root,
                upstream_name: upstream_name.clone(),
                upstream_servers: upstreams.clone(),
                rendered_config: rendered,
            });
            sites_by_host
                .entry(host.name.clone())
                .or_default()
                .push(site);
        }
    }
}

fn plan_fake_rails_sites(
    config: &PgctlConfig,
    desired: &Plan,
    allowed_cidrs: &[String],
    sites_by_host: &mut BTreeMap<String, Vec<NginxSite>>,
    findings: &mut Vec<ProvisionFinding>,
) {
    let fake_rails = &config.services.fake_rails;
    if !is_safe_abs_path(&fake_rails.remote_dir) {
        findings.push(ProvisionFinding::error(
            codes::INVALID_PATH,
            "services.fake_rails.remote_dir",
            format!(
                "'{}' must be a safe absolute POSIX path",
                fake_rails.remote_dir
            ),
        ));
        return;
    }

    let target_hosts = nginx_hosts_for(desired, "fake-rails");
    let upstreams = upstream_servers_for(desired, "fake-rails", fake_rails.port, true);
    let frame_ancestors = build_fake_rails_frame_ancestors(config);

    for host in target_hosts {
        let server_name = match fake_rails
            .public_host
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(domain) => domain.to_owned(),
            None if fake_rails.ssl && fake_rails.ssl_mode == TlsMode::Certbot => {
                findings.push(ProvisionFinding::error(
                    codes::DOMAIN_MISSING,
                    "services.fake_rails.public_host",
                    "fake-rails in certbot mode requires services.fake_rails.public_host",
                ));
                continue;
            }
            None => {
                let peer = host.peer_address();
                if peer.is_empty() {
                    "127.0.0.1".to_owned()
                } else {
                    peer.to_owned()
                }
            }
        };

        if !is_safe_server_name(&server_name) {
            findings.push(ProvisionFinding::error(
                codes::DOMAIN_INVALID,
                "services.fake_rails.public_host",
                format!("'{server_name}' is not a valid Nginx server_name"),
            ));
            continue;
        }

        let custom_cert = fake_rails
            .ssl_cert_path
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let custom_key = fake_rails
            .ssl_key_path
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if custom_cert.is_some() != custom_key.is_some() {
            findings.push(ProvisionFinding::error(
                codes::CUSTOM_CERT_MISSING,
                "services.fake_rails.ssl_cert_path",
                "services.fake_rails.ssl_cert_path and ssl_key_path must be set together",
            ));
            continue;
        }
        let (cert_path, key_path) = if fake_rails.ssl {
            match (custom_cert, custom_key) {
                (Some(cert), Some(key)) => {
                    if !check_cert_key_paths(cert, key, "services.fake_rails", findings) {
                        continue;
                    }
                    (Some(cert.to_owned()), Some(key.to_owned()))
                }
                _ => match fake_rails.ssl_mode {
                    TlsMode::Certbot => (
                        Some(format!("/etc/letsencrypt/live/{server_name}/fullchain.pem")),
                        Some(format!("/etc/letsencrypt/live/{server_name}/privkey.pem")),
                    ),
                    _ => (
                        Some(format!(
                            "{}/shared/certs/fake-rails.crt",
                            fake_rails.remote_dir.trim_end_matches('/')
                        )),
                        Some(format!(
                            "{}/shared/certs/fake-rails.key",
                            fake_rails.remote_dir.trim_end_matches('/')
                        )),
                    ),
                },
            }
        } else {
            (None, None)
        };

        let static_root = format!("{}/current/fake-rails-front/dist", fake_rails.remote_dir);
        let upstream_name = "pg_fake_rails_backend".to_owned();
        let rendered = render_fake_rails_vhost(&FakeRailsVhostInput {
            server_name: &server_name,
            listen_port: fake_rails.nginx_port,
            ssl: fake_rails.ssl,
            cert_path: cert_path.as_deref(),
            key_path: key_path.as_deref(),
            ocsp_stapling: fake_rails.ssl
                && matches!(fake_rails.ssl_mode, TlsMode::Certbot | TlsMode::Custom),
            static_root: &static_root,
            upstream_name: &upstream_name,
            upstream_servers: &upstreams,
            allowed_cidrs,
            frame_ancestors: &frame_ancestors,
        });

        let site = build_site_record(SiteRecordInput {
            kind: NginxSiteKind::FakeRails,
            host: host.name.clone(),
            server_name,
            listen_port: fake_rails.nginx_port,
            http_port: fake_rails.nginx_port,
            https_port: fake_rails.nginx_port,
            ssl: fake_rails.ssl,
            tls_mode: fake_rails.ssl_mode,
            lan_only: true,
            cert_path,
            key_path,
            static_root,
            upstream_name,
            upstream_servers: upstreams.clone(),
            rendered_config: rendered,
        });
        sites_by_host
            .entry(host.name.clone())
            .or_default()
            .push(site);

        // A core plane process on another host (Live core or a dedicated Sandbox host that may
        // carry no Role::Core) cannot reach the loopback control listener. Publish a dedicated
        // internal-TLS `/control/` vhost with `ssl_verify_client on`; the co-located path keeps
        // the plain loopback URL and gets no extra listener.
        let mut remote_core_ips = Vec::new();
        for core in config
            .core_plane_hosts()
            .into_iter()
            .filter(|core| core.name != host.name)
        {
            let address = core.peer_address();
            if let Ok(ip) = address.parse::<IpAddr>() {
                let cidr = match ip {
                    IpAddr::V4(_) => format!("{address}/32"),
                    IpAddr::V6(_) => format!("{address}/128"),
                };
                if !remote_core_ips.contains(&cidr) {
                    remote_core_ips.push(cidr);
                }
            } else {
                findings.push(ProvisionFinding::error(
                    codes::INVALID_ADDRESS,
                    format!("hosts[{}].private_ip", core.name),
                    format!(
                        "remote Fake Rails control needs a literal core IP; '{address}' is not one"
                    ),
                ));
            }
        }
        if !remote_core_ips.is_empty() {
            let mut control_allow = vec!["127.0.0.1/32".to_owned(), "::1/128".to_owned()];
            control_allow.extend(remote_core_ips);
            let control_port = crate::fake_rails::control_port(config);
            let control_upstream_name = "pg_fake_rails_control".to_owned();
            let control_cert = format!("{FAKE_RAILS_CONTROL_DIR}/server.crt");
            let control_key = format!("{FAKE_RAILS_CONTROL_DIR}/server.key");
            let rendered_control = render_fake_rails_control_vhost(&FakeRailsControlInput {
                server_name: FAKE_RAILS_CONTROL_SERVER_NAME,
                listen_port: control_port,
                cert_path: &control_cert,
                key_path: &control_key,
                ca_path: &format!("{FAKE_RAILS_CONTROL_DIR}/ca.crt"),
                upstream_name: &control_upstream_name,
                upstream_servers: &upstreams,
                allowed_cidrs: &control_allow,
            });
            let control_site = build_site_record(SiteRecordInput {
                kind: NginxSiteKind::FakeRailsControl,
                host: host.name.clone(),
                server_name: FAKE_RAILS_CONTROL_SERVER_NAME.to_owned(),
                listen_port: control_port,
                http_port: control_port,
                https_port: control_port,
                ssl: true,
                tls_mode: TlsMode::Custom,
                lan_only: true,
                cert_path: Some(control_cert),
                key_path: Some(control_key),
                static_root: fake_rails.remote_dir.clone(),
                upstream_name: control_upstream_name,
                upstream_servers: upstreams.clone(),
                rendered_config: rendered_control,
            });
            sites_by_host
                .entry(host.name.clone())
                .or_default()
                .push(control_site);
        }
    }
}

/// Render the internal-TLS `/control/` proxy used by a remote core.
struct FakeRailsControlInput<'a> {
    server_name: &'a str,
    listen_port: u16,
    cert_path: &'a str,
    key_path: &'a str,
    ca_path: &'a str,
    upstream_name: &'a str,
    upstream_servers: &'a [String],
    allowed_cidrs: &'a [String],
}

fn render_fake_rails_control_vhost(input: &FakeRailsControlInput<'_>) -> String {
    let kind = NginxSiteKind::FakeRailsControl;
    let zone = kind.rate_limit_zone();
    let (_, burst) = kind.rate_limit_params();
    let mut out = String::with_capacity(2200);
    write_upstream_and_rate_zone(&mut out, kind, input.upstream_name, input.upstream_servers);

    let _ = writeln!(
        out,
        "# Fake Rails control plane for a remote core: internal TLS + required client certificate."
    );
    let _ = writeln!(out, "server {{");
    let _ = writeln!(out, "    listen {} ssl http2;", input.listen_port);
    let _ = writeln!(out, "    listen [::]:{} ssl http2;", input.listen_port);
    let _ = writeln!(out, "    server_name {};", input.server_name);
    let _ = writeln!(out, "    server_tokens off;");
    let _ = writeln!(out, "    limit_req zone={zone} burst={burst} nodelay;");
    let _ = writeln!(out, "    limit_req_status 429;");
    let _ = writeln!(out);
    write_allow_rules(&mut out, input.allowed_cidrs);
    let _ = writeln!(out);
    write_tls_directives(
        &mut out,
        input.cert_path,
        input.key_path,
        false,
        false,
        false,
    );
    let _ = writeln!(out, "    ssl_client_certificate {};", input.ca_path);
    let _ = writeln!(out, "    ssl_verify_client on;");
    let _ = writeln!(out, "    ssl_verify_depth 2;");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "    add_header X-Content-Type-Options \"nosniff\" always;"
    );
    let _ = writeln!(out, "    client_max_body_size {FAKE_RAILS_MAX_BODY_SIZE};");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location = /health {{");
    let _ = writeln!(out, "        default_type text/plain;");
    let _ = writeln!(out, "        return 200 \"ok\\n\";");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location /control/ {{");
    let _ = writeln!(out, "        proxy_pass http://{};", input.upstream_name);
    let _ = writeln!(out, "        proxy_http_version 1.1;");
    let _ = writeln!(out, "        proxy_set_header Host 127.0.0.1;");
    let _ = writeln!(out, "        proxy_set_header X-Real-IP $remote_addr;");
    let _ = writeln!(
        out,
        "        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;"
    );
    let _ = writeln!(out, "        proxy_set_header X-Forwarded-Proto $scheme;");
    let _ = writeln!(out, "        proxy_read_timeout 60s;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location / {{");
    let _ = writeln!(out, "        return 404;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    out
}

/// Resolve TLS certificate and key paths for a public vhost, emitting findings when invalid.
fn resolve_public_tls_paths(
    domain: &str,
    ssl: bool,
    tls_mode: TlsMode,
    custom_cert: Option<&str>,
    custom_key: Option<&str>,
    toml_prefix: &str,
    findings: &mut Vec<ProvisionFinding>,
) -> Option<(Option<String>, Option<String>)> {
    if !ssl {
        return Some((None, None));
    }
    match tls_mode {
        TlsMode::Certbot => {
            let cert = custom_cert
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map_or_else(
                    || format!("/etc/letsencrypt/live/{domain}/fullchain.pem"),
                    str::to_owned,
                );
            let key = custom_key
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map_or_else(
                    || format!("/etc/letsencrypt/live/{domain}/privkey.pem"),
                    str::to_owned,
                );
            if !check_cert_key_paths(&cert, &key, toml_prefix, findings) {
                return None;
            }
            Some((Some(cert), Some(key)))
        }
        TlsMode::Custom => {
            let cert = custom_cert.map(str::trim).filter(|value| !value.is_empty());
            let key = custom_key.map(str::trim).filter(|value| !value.is_empty());
            let (Some(cert), Some(key)) = (cert, key) else {
                findings.push(ProvisionFinding::error(
                    codes::CUSTOM_CERT_MISSING,
                    format!("{toml_prefix}.ssl_cert_path"),
                    format!(
                        "{toml_prefix}: custom TLS mode requires both ssl_cert_path and ssl_key_path"
                    ),
                ));
                return None;
            };
            if !check_cert_key_paths(cert, key, toml_prefix, findings) {
                return None;
            }
            Some((Some(cert.to_owned()), Some(key.to_owned())))
        }
        TlsMode::SelfSigned => {
            let cert = format!("{SELF_SIGNED_SSL_DIR}/{domain}.crt");
            let key = format!("{SELF_SIGNED_SSL_DIR}/{domain}.key");
            Some((Some(cert), Some(key)))
        }
        TlsMode::Mtls => Some((None, None)),
    }
}

fn check_cert_key_paths(
    cert: &str,
    key: &str,
    toml_prefix: &str,
    findings: &mut Vec<ProvisionFinding>,
) -> bool {
    let mut ok = true;
    if !is_safe_abs_path(cert) {
        findings.push(ProvisionFinding::error(
            codes::INVALID_PATH,
            format!("{toml_prefix}.ssl_cert_path"),
            format!("'{cert}' must be a safe absolute POSIX path"),
        ));
        ok = false;
    }
    if !is_safe_abs_path(key) {
        findings.push(ProvisionFinding::error(
            codes::INVALID_PATH,
            format!("{toml_prefix}.ssl_key_path"),
            format!("'{key}' must be a safe absolute POSIX path"),
        ));
        ok = false;
    }
    ok
}

struct SiteRecordInput {
    kind: NginxSiteKind,
    host: String,
    server_name: String,
    listen_port: u16,
    http_port: u16,
    https_port: u16,
    ssl: bool,
    tls_mode: TlsMode,
    lan_only: bool,
    cert_path: Option<String>,
    key_path: Option<String>,
    static_root: String,
    upstream_name: String,
    upstream_servers: Vec<String>,
    rendered_config: String,
}

fn build_site_record(input: SiteRecordInput) -> NginxSite {
    let slug = input.kind.as_str();
    NginxSite {
        site: input.kind,
        host: input.host,
        server_name: input.server_name,
        listen_port: input.listen_port,
        http_port: input.http_port,
        https_port: input.https_port,
        ssl: input.ssl,
        tls_mode: input.tls_mode,
        lan_only: input.lan_only,
        cert_path: input.cert_path,
        key_path: input.key_path,
        static_root: input.static_root,
        upstream_name: input.upstream_name,
        upstream_servers: input.upstream_servers,
        client_max_body_size: input.kind.max_body_size().to_owned(),
        config_path: format!("{NGINX_SITES_AVAILABLE_DIR}/pg-{slug}.conf"),
        enabled_path: format!("{NGINX_SITES_ENABLED_DIR}/pg-{slug}.conf"),
        has_sse: input.kind.has_sse(),
        rendered_config: input.rendered_config,
    }
}

/// Hosts that own `pg-<portal>-nginx*` according to [`crate::plan::plan`].
fn nginx_hosts_for<'a>(desired: &'a Plan, portal: &str) -> Vec<&'a PlannedHost> {
    let exact = format!("pg-{portal}-nginx");
    let prefix = format!("pg-{portal}-nginx-");
    let mut host_names: Vec<&str> = desired
        .services
        .iter()
        .filter(|service| service.name == exact || service.name.starts_with(&prefix))
        .map(|service| service.host.as_str())
        .collect();
    host_names.sort_unstable();
    host_names.dedup();
    desired
        .hosts
        .iter()
        .filter(|host| host_names.contains(&host.name.as_str()))
        .collect()
}

/// All `ip:port` backend targets for `pg-<portal>-back*` in deterministic order.
fn upstream_servers_for(
    desired: &Plan,
    portal: &str,
    default_port: u16,
    force_loopback: bool,
) -> Vec<String> {
    let exact = format!("pg-{portal}-back");
    let prefix = format!("pg-{portal}-back-");
    let mut matching: Vec<&PlannedService> = desired
        .services
        .iter()
        .filter(|service| service.name == exact || service.name.starts_with(&prefix))
        .collect();
    matching.sort_by(|left, right| left.name.cmp(&right.name));

    let mut servers = Vec::new();
    for service in matching {
        let host_addr = if force_loopback {
            "127.0.0.1".to_owned()
        } else {
            desired
                .host(&service.host)
                .map(|host| host.peer_address().to_owned())
                .filter(|address| !address.is_empty())
                .unwrap_or_else(|| "127.0.0.1".to_owned())
        };
        let entry = format!("{}:{}", bracketed(&host_addr), service.port);
        if !servers.contains(&entry) {
            servers.push(entry);
        }
    }
    if servers.is_empty() {
        servers.push(format!("127.0.0.1:{default_port}"));
    }
    servers
}

fn static_root_for(remote_dir: &str, frontend: &str, host_name: &str, multi_node: bool) -> String {
    let trimmed = remote_dir.trim_end_matches('/');
    if multi_node {
        format!("{trimmed}/current-{}/{frontend}/dist", slug(host_name))
    } else {
        format!("{trimmed}/current/{frontend}/dist")
    }
}

/// Normalize a CIDR allowlist, adding IPv4 and IPv6 loopback (port of TS `withIpv6Loopback`).
fn normalize_allow_cidrs(
    raw: &[String],
    toml_path: &str,
    findings: &mut Vec<ProvisionFinding>,
) -> Vec<String> {
    let mut out = Vec::new();
    for (index, entry) in raw.iter().enumerate() {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !is_cidr(trimmed) {
            findings.push(ProvisionFinding::error(
                codes::INVALID_CIDR,
                format!("{toml_path}[{index}]"),
                format!("'{trimmed}' must be a valid IPv4 or IPv6 CIDR"),
            ));
            continue;
        }
        if !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    if !out.iter().any(|existing| existing == "127.0.0.1/32") {
        out.push("127.0.0.1/32".to_owned());
    }
    if !out.iter().any(|existing| existing == "::1/128") {
        out.push("::1/128".to_owned());
    }
    out
}

fn build_fake_rails_frame_ancestors(config: &PgctlConfig) -> String {
    let mut origins = vec!["'self'".to_owned()];
    for edge in [
        &config.services.edges.merchant,
        &config.services.edges.checkout,
    ] {
        if let Some(domain) = edge
            .public_host
            .as_deref()
            .map(str::trim)
            .filter(|domain| is_fqdn(domain))
        {
            origins.push(public_origin(
                domain,
                false,
                edge.http_port,
                edge.nginx_port,
            ));
            origins.push(public_origin(domain, true, edge.http_port, edge.nginx_port));
        }
    }
    origins.push("http://localhost:*".to_owned());
    origins.push("http://127.0.0.1:*".to_owned());
    origins.join(" ")
}

fn public_origin(domain: &str, ssl: bool, http_port: u16, https_port: u16) -> String {
    let port = if ssl { https_port } else { http_port };
    let default_port = if ssl { 443 } else { 80 };
    let scheme = if ssl { "https" } else { "http" };
    if port == default_port {
        format!("{scheme}://{domain}")
    } else {
        format!("{scheme}://{domain}:{port}")
    }
}

fn site_needs_certbot(site: &NginxSite) -> bool {
    site.ssl && site.tls_mode == TlsMode::Certbot
}

fn site_needs_self_signed_file(site: &NginxSite) -> bool {
    site.ssl
        && site.tls_mode == TlsMode::SelfSigned
        && site
            .cert_path
            .as_deref()
            .is_some_and(|path| path.starts_with(SELF_SIGNED_SSL_DIR))
}

// ---------------------------------------------------------------------------
// Pure Nginx vhost renderers
// ---------------------------------------------------------------------------

fn write_upstream_and_rate_zone(
    out: &mut String,
    kind: NginxSiteKind,
    upstream_name: &str,
    upstream_servers: &[String],
) {
    out.push_str(&managed_header(&format!("nginx:{}", kind.as_str())));
    let _ = writeln!(out, "upstream {upstream_name} {{");
    let _ = writeln!(out, "    least_conn;");
    for server in upstream_servers {
        let _ = writeln!(out, "    server {server} max_fails=2 fail_timeout=3s;");
    }
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
    let zone = kind.rate_limit_zone();
    let (rate, _) = kind.rate_limit_params();
    let _ = writeln!(
        out,
        "# Per-client request limiting (http context; unique zone per vhost)."
    );
    let _ = writeln!(
        out,
        "limit_req_zone $binary_remote_addr zone={zone}:10m rate={rate};"
    );
    let _ = writeln!(out);
}

/// Compression for the static portal bundles and JSON/API responses.
///
/// Portal `dist/` files ship unminified sizes to Nginx; without these directives a landing page
/// transferred ~2 MB of JS/CSS. `text/event-stream` is deliberately absent so SSE is never
/// buffered or compressed.
fn write_gzip_directives(out: &mut String) {
    let _ = writeln!(out, "    gzip on;");
    let _ = writeln!(out, "    gzip_vary on;");
    let _ = writeln!(out, "    gzip_proxied any;");
    let _ = writeln!(out, "    gzip_comp_level 5;");
    let _ = writeln!(out, "    gzip_min_length 1024;");
    let _ = writeln!(
        out,
        "    gzip_types application/javascript application/json application/manifest+json application/wasm application/xml application/xhtml+xml image/svg+xml text/css text/javascript text/plain text/xml;"
    );
}

fn write_tls_directives(
    out: &mut String,
    cert_path: &str,
    key_path: &str,
    ocsp_stapling: bool,
    hsts_preload: bool,
    include_hsts: bool,
) {
    let _ = writeln!(out, "    ssl_certificate     {cert_path};");
    let _ = writeln!(out, "    ssl_certificate_key {key_path};");
    let _ = writeln!(out, "    ssl_protocols {MODERN_TLS_PROTOCOLS};");
    let _ = writeln!(out, "    ssl_ciphers {MODERN_TLS_CIPHERS};");
    let _ = writeln!(out, "    ssl_prefer_server_ciphers off;");
    let _ = writeln!(out, "    ssl_session_cache shared:SSL:10m;");
    let _ = writeln!(out, "    ssl_session_timeout 1d;");
    let _ = writeln!(out, "    ssl_session_tickets off;");
    if ocsp_stapling {
        let _ = writeln!(out, "    ssl_stapling on;");
        let _ = writeln!(out, "    ssl_stapling_verify on;");
    }
    if include_hsts {
        let _ = writeln!(out);
        if hsts_preload {
            let _ = writeln!(
                out,
                "    add_header Strict-Transport-Security \"max-age=63072000; includeSubDomains; preload\" always;"
            );
        } else {
            let _ = writeln!(
                out,
                "    add_header Strict-Transport-Security \"max-age=63072000; includeSubDomains\" always;"
            );
        }
    }
}

fn write_allow_rules(out: &mut String, cidrs: &[String]) {
    for cidr in cidrs {
        let _ = writeln!(out, "    allow {cidr};");
    }
    let _ = writeln!(out, "    deny all;");
}

fn write_api_proxy_location(out: &mut String, upstream_name: &str) {
    let _ = writeln!(out, "    location /api/ {{");
    let _ = writeln!(out, "        proxy_pass http://{upstream_name};");
    let _ = writeln!(out, "        proxy_http_version 1.1;");
    let _ = writeln!(out, "        proxy_set_header Host $host;");
    let _ = writeln!(out, "        proxy_set_header X-Real-IP $remote_addr;");
    let _ = writeln!(
        out,
        "        proxy_set_header X-Real-Client-IP $remote_addr;"
    );
    let _ = writeln!(
        out,
        "        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;"
    );
    let _ = writeln!(out, "        proxy_set_header X-Forwarded-Proto $scheme;");
    let _ = writeln!(out, "        proxy_set_header X-Request-Id $request_id;");
    let _ = writeln!(out, "        proxy_read_timeout 60s;");
    let _ = writeln!(out, "    }}");
}

fn write_sse_location(out: &mut String, kind: NginxSiteKind, upstream_name: &str) {
    match kind {
        NginxSiteKind::MerchantPublic | NginxSiteKind::MerchantLan => {
            let _ = writeln!(out);
            let _ = writeln!(
                out,
                "    # POS realtime room: unbuffered SSE, long read timeout."
            );
            let _ = writeln!(
                out,
                "    location ~ ^/api/v1/merchant/pos/screens/[^/]+/stream$ {{"
            );
            let _ = writeln!(out, "        proxy_pass http://{upstream_name};");
            let _ = writeln!(out, "        proxy_http_version 1.1;");
            let _ = writeln!(out, "        proxy_set_header Host $host;");
            let _ = writeln!(out, "        proxy_set_header Connection \"\";");
            let _ = writeln!(out, "        proxy_set_header X-Real-IP $remote_addr;");
            let _ = writeln!(
                out,
                "        proxy_set_header X-Real-Client-IP $remote_addr;"
            );
            let _ = writeln!(out, "        proxy_set_header X-Forwarded-Proto $scheme;");
            let _ = writeln!(out, "        proxy_buffering off;");
            let _ = writeln!(out, "        proxy_cache off;");
            let _ = writeln!(out, "        proxy_read_timeout 3600s;");
            let _ = writeln!(out, "        proxy_send_timeout 3600s;");
            let _ = writeln!(out, "        chunked_transfer_encoding on;");
            let _ = writeln!(out, "    }}");
        }
        NginxSiteKind::CheckoutPublic | NginxSiteKind::CheckoutLan => {
            let _ = writeln!(out);
            let _ = writeln!(
                out,
                "    # Payer status SSE stream: unbuffered, long read timeout."
            );
            let _ = writeln!(
                out,
                "    location ~ ^/api/v1/pay/[^/]+/logs/[^/]+/status$ {{"
            );
            let _ = writeln!(out, "        proxy_pass http://{upstream_name};");
            let _ = writeln!(out, "        proxy_http_version 1.1;");
            let _ = writeln!(out, "        proxy_set_header Host $host;");
            let _ = writeln!(out, "        proxy_set_header Connection \"\";");
            let _ = writeln!(out, "        proxy_set_header X-Real-IP $remote_addr;");
            let _ = writeln!(
                out,
                "        proxy_set_header X-Real-Client-IP $remote_addr;"
            );
            let _ = writeln!(out, "        proxy_set_header X-Forwarded-Proto $scheme;");
            let _ = writeln!(out, "        proxy_buffering off;");
            let _ = writeln!(out, "        proxy_cache off;");
            let _ = writeln!(out, "        proxy_read_timeout 300s;");
            let _ = writeln!(out, "        chunked_transfer_encoding on;");
            let _ = writeln!(out, "    }}");
        }
        NginxSiteKind::AdminLan | NginxSiteKind::FakeRails | NginxSiteKind::FakeRailsControl => {}
    }
}

struct AdminVhostInput<'a> {
    server_name: &'a str,
    listen_port: u16,
    ssl: bool,
    cert_path: Option<&'a str>,
    key_path: Option<&'a str>,
    ocsp_stapling: bool,
    static_root: &'a str,
    upstream_name: &'a str,
    upstream_servers: &'a [String],
    lan_allow_cidrs: &'a [String],
    /// `Some(http_port)` when the admin portal is publicly exposed (`expose_public`): the vhost
    /// gets an HTTP->HTTPS redirect + ACME listener, dual-stack listeners and no LAN allowlist.
    public_http_port: Option<u16>,
}

/// Port of `deploy/templates/nginx.admin.lan.conf.tpl` + E-SEC-10 security headers.
fn render_admin_lan_vhost(input: &AdminVhostInput<'_>) -> String {
    let kind = NginxSiteKind::AdminLan;
    let zone = kind.rate_limit_zone();
    let (_, burst) = kind.rate_limit_params();
    let mut out = String::with_capacity(2048);

    write_upstream_and_rate_zone(&mut out, kind, input.upstream_name, input.upstream_servers);

    if let Some(http_port) = input.public_http_port {
        let _ = writeln!(
            out,
            "# PUBLICLY EXPOSED admin back office (services.edges.admin.expose_public; risk acknowledged or dev/test)."
        );
        if input.ssl {
            let _ = writeln!(out, "server {{");
            let _ = writeln!(out, "    listen {http_port};");
            let _ = writeln!(out, "    listen [::]:{http_port};");
            let _ = writeln!(out, "    server_name {};", input.server_name);
            let _ = writeln!(out, "    server_tokens off;");
            let _ = writeln!(out);
            let _ = writeln!(out, "    location /.well-known/acme-challenge/ {{");
            let _ = writeln!(out, "        root {ACME_WEBROOT_DIR};");
            let _ = writeln!(out, "    }}");
            let _ = writeln!(out);
            let _ = writeln!(out, "    location / {{");
            let _ = writeln!(out, "        return 308 https://$host$request_uri;");
            let _ = writeln!(out, "    }}");
            let _ = writeln!(out, "}}");
            let _ = writeln!(out);
        }
    } else {
        let _ = writeln!(
            out,
            "# LAN-only admin back office (never router-forwarded; separate from public 80/443)."
        );
    }
    let _ = writeln!(out, "server {{");
    if input.ssl {
        let _ = writeln!(out, "    listen {} ssl http2;", input.listen_port);
        if input.public_http_port.is_some() {
            let _ = writeln!(out, "    listen [::]:{} ssl http2;", input.listen_port);
        }
    } else {
        let _ = writeln!(out, "    listen {};", input.listen_port);
        if input.public_http_port.is_some() {
            let _ = writeln!(out, "    listen [::]:{};", input.listen_port);
        }
    }
    let _ = writeln!(out, "    server_name {};", input.server_name);
    let _ = writeln!(out, "    server_tokens off;");
    let _ = writeln!(out, "    limit_req zone={zone} burst={burst} nodelay;");
    let _ = writeln!(out, "    limit_req_status 429;");
    write_gzip_directives(&mut out);
    let _ = writeln!(out);
    if input.public_http_port.is_some() {
        let _ = writeln!(
            out,
            "    # No LAN allowlist: public exposure was explicitly enabled for this deployment."
        );
    } else {
        let _ = writeln!(
            out,
            "    # Outer LAN allowlist; admin-back enforces ADMIN_LAN_CIDRS again (defence in depth)."
        );
        write_allow_rules(&mut out, input.lan_allow_cidrs);
    }
    let _ = writeln!(out);

    if input.ssl {
        if let (Some(cert), Some(key)) = (input.cert_path, input.key_path) {
            write_tls_directives(&mut out, cert, key, input.ocsp_stapling, false, true);
        }
    }
    let _ = writeln!(
        out,
        "    add_header X-Content-Type-Options \"nosniff\" always;"
    );
    let _ = writeln!(out, "    add_header X-Frame-Options \"DENY\" always;");
    let _ = writeln!(
        out,
        "    add_header Referrer-Policy \"no-referrer\" always;"
    );
    let _ = writeln!(
        out,
        "    add_header Permissions-Policy \"{PERMISSIONS_POLICY}\" always;"
    );
    let _ = writeln!(
        out,
        "    add_header Content-Security-Policy \"default-src 'self'; img-src 'self' data: blob: https:; style-src 'self' 'unsafe-inline'; script-src 'self'; object-src 'self' blob:; frame-src 'self' blob:; frame-ancestors 'none'; base-uri 'self'; form-action 'self'\" always;"
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "    client_max_body_size {ADMIN_MAX_BODY_SIZE};");
    let _ = writeln!(out);
    let _ = writeln!(out, "    root {};", input.static_root);
    let _ = writeln!(out, "    index index.html;");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location = /index.html {{");
    let _ = writeln!(out, "        expires -1;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location = /runtime-config.js {{");
    let _ = writeln!(out, "        expires -1;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);
    write_api_proxy_location(&mut out, input.upstream_name);
    let _ = writeln!(out);
    let _ = writeln!(out, "    location / {{");
    let _ = writeln!(out, "        try_files $uri $uri/ /index.html;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    out
}

struct PublicVhostInput<'a> {
    kind: NginxSiteKind,
    server_name: &'a str,
    http_port: u16,
    https_port: u16,
    ssl: bool,
    tls_mode: TlsMode,
    cert_path: Option<&'a str>,
    key_path: Option<&'a str>,
    static_root: &'a str,
    upstream_name: &'a str,
    upstream_servers: &'a [String],
}

/// Port of `deploy/templates/nginx.{merchant,checkout}.ssl.conf.tpl` + E-SEC-10 security headers.
fn render_public_portal_vhost(input: &PublicVhostInput<'_>) -> String {
    let zone = input.kind.rate_limit_zone();
    let (_, burst) = input.kind.rate_limit_params();
    let max_body = input.kind.max_body_size();
    let mut out = String::with_capacity(2800);

    write_upstream_and_rate_zone(
        &mut out,
        input.kind,
        input.upstream_name,
        input.upstream_servers,
    );

    if input.ssl {
        let _ = writeln!(
            out,
            "# HTTP -> HTTPS permanent redirect + ACME HTTP-01 challenge webroot."
        );
        let _ = writeln!(out, "server {{");
        let _ = writeln!(out, "    listen {};", input.http_port);
        let _ = writeln!(out, "    listen [::]:{};", input.http_port);
        let _ = writeln!(out, "    server_name {};", input.server_name);
        let _ = writeln!(out, "    server_tokens off;");
        let _ = writeln!(out, "    limit_req zone={zone} burst={burst} nodelay;");
        let _ = writeln!(out, "    limit_req_status 429;");
        let _ = writeln!(out);
        let _ = writeln!(out, "    location /.well-known/acme-challenge/ {{");
        let _ = writeln!(out, "        root {ACME_WEBROOT_DIR};");
        let _ = writeln!(out, "    }}");
        let _ = writeln!(out);
        let _ = writeln!(out, "    location / {{");
        let _ = writeln!(out, "        return 308 https://$host$request_uri;");
        let _ = writeln!(out, "    }}");
        let _ = writeln!(out, "}}");
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "server {{");
    if input.ssl {
        let _ = writeln!(out, "    listen {} ssl http2;", input.https_port);
        let _ = writeln!(out, "    listen [::]:{} ssl http2;", input.https_port);
    } else {
        let _ = writeln!(out, "    listen {};", input.http_port);
        let _ = writeln!(out, "    listen [::]:{};", input.http_port);
    }
    let _ = writeln!(out, "    server_name {};", input.server_name);
    let _ = writeln!(out, "    server_tokens off;");
    let _ = writeln!(out, "    limit_req zone={zone} burst={burst} nodelay;");
    let _ = writeln!(out, "    limit_req_status 429;");
    write_gzip_directives(&mut out);
    let _ = writeln!(out);

    if input.ssl {
        if let (Some(cert), Some(key)) = (input.cert_path, input.key_path) {
            let ocsp = matches!(input.tls_mode, TlsMode::Certbot | TlsMode::Custom);
            write_tls_directives(&mut out, cert, key, ocsp, true, true);
        }
    }
    let _ = writeln!(
        out,
        "    add_header X-Content-Type-Options \"nosniff\" always;"
    );
    let _ = writeln!(out, "    add_header X-Frame-Options \"DENY\" always;");
    let _ = writeln!(
        out,
        "    add_header Referrer-Policy \"strict-origin-when-cross-origin\" always;"
    );
    let _ = writeln!(
        out,
        "    add_header Permissions-Policy \"{PERMISSIONS_POLICY}\" always;"
    );
    let _ = writeln!(
        out,
        "    add_header Content-Security-Policy \"default-src 'self'; img-src 'self' data: https:; style-src 'self' 'unsafe-inline'; script-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'\" always;"
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "    client_max_body_size {max_body};");
    let _ = writeln!(out);
    let _ = writeln!(out, "    root {};", input.static_root);
    let _ = writeln!(out, "    index index.html;");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location = /index.html {{");
    let _ = writeln!(out, "        expires -1;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location = /runtime-config.js {{");
    let _ = writeln!(out, "        expires -1;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);
    write_api_proxy_location(&mut out, input.upstream_name);
    write_sse_location(&mut out, input.kind, input.upstream_name);
    let _ = writeln!(out);
    let _ = writeln!(out, "    location / {{");
    let _ = writeln!(out, "        try_files $uri $uri/ /index.html;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    out
}

struct LanPortalVhostInput<'a> {
    kind: NginxSiteKind,
    server_name: &'a str,
    listen_port: u16,
    ssl: bool,
    cert_path: Option<&'a str>,
    key_path: Option<&'a str>,
    static_root: &'a str,
    upstream_name: &'a str,
    upstream_servers: &'a [String],
    lan_allow_cidrs: &'a [String],
}

/// Port of `deploy/templates/nginx.{merchant,checkout}.lan.conf.tpl` + E-SEC-10 security headers.
fn render_lan_portal_vhost(input: &LanPortalVhostInput<'_>) -> String {
    let zone = input.kind.rate_limit_zone();
    let (_, burst) = input.kind.rate_limit_params();
    let max_body = input.kind.max_body_size();
    let mut out = String::with_capacity(2200);

    write_upstream_and_rate_zone(
        &mut out,
        input.kind,
        input.upstream_name,
        input.upstream_servers,
    );

    let _ = writeln!(
        out,
        "# LAN-only {} listener (no public domain required).",
        input.kind.portal()
    );
    let _ = writeln!(out, "server {{");
    if input.ssl {
        let _ = writeln!(
            out,
            "    listen {} ssl http2 default_server;",
            input.listen_port
        );
        let _ = writeln!(
            out,
            "    listen [::]:{} ssl http2 default_server;",
            input.listen_port
        );
    } else {
        let _ = writeln!(out, "    listen {} default_server;", input.listen_port);
        let _ = writeln!(out, "    listen [::]:{} default_server;", input.listen_port);
    }
    if input.server_name == "_" {
        let _ = writeln!(out, "    server_name _;");
    } else {
        let _ = writeln!(out, "    server_name {} _;", input.server_name);
    }
    let _ = writeln!(out, "    server_tokens off;");
    let _ = writeln!(out, "    limit_req zone={zone} burst={burst} nodelay;");
    let _ = writeln!(out, "    limit_req_status 429;");
    write_gzip_directives(&mut out);
    let _ = writeln!(out);
    write_allow_rules(&mut out, input.lan_allow_cidrs);
    let _ = writeln!(out);

    if input.ssl {
        if let (Some(cert), Some(key)) = (input.cert_path, input.key_path) {
            write_tls_directives(&mut out, cert, key, false, false, false);
            let _ = writeln!(out);
        }
    }
    let _ = writeln!(
        out,
        "    add_header X-Content-Type-Options \"nosniff\" always;"
    );
    let _ = writeln!(out, "    add_header X-Frame-Options \"DENY\" always;");
    let _ = writeln!(
        out,
        "    add_header Referrer-Policy \"strict-origin-when-cross-origin\" always;"
    );
    let _ = writeln!(
        out,
        "    add_header Permissions-Policy \"{PERMISSIONS_POLICY}\" always;"
    );
    let _ = writeln!(
        out,
        "    add_header Content-Security-Policy \"default-src 'self'; img-src 'self' data: https:; style-src 'self' 'unsafe-inline'; script-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'\" always;"
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "    client_max_body_size {max_body};");
    let _ = writeln!(out);
    let _ = writeln!(out, "    root {};", input.static_root);
    let _ = writeln!(out, "    index index.html;");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location = /index.html {{");
    let _ = writeln!(out, "        expires -1;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location = /runtime-config.js {{");
    let _ = writeln!(out, "        expires -1;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);
    write_api_proxy_location(&mut out, input.upstream_name);
    write_sse_location(&mut out, input.kind, input.upstream_name);
    let _ = writeln!(out);
    let _ = writeln!(out, "    location / {{");
    let _ = writeln!(out, "        try_files $uri $uri/ /index.html;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    out
}

struct FakeRailsVhostInput<'a> {
    server_name: &'a str,
    listen_port: u16,
    ssl: bool,
    cert_path: Option<&'a str>,
    key_path: Option<&'a str>,
    ocsp_stapling: bool,
    static_root: &'a str,
    upstream_name: &'a str,
    upstream_servers: &'a [String],
    allowed_cidrs: &'a [String],
    frame_ancestors: &'a str,
}

/// Port of `deploy/templates/nginx.fakerails.conf.tpl` + E-SEC-10 security headers.
fn render_fake_rails_vhost(input: &FakeRailsVhostInput<'_>) -> String {
    let kind = NginxSiteKind::FakeRails;
    let zone = kind.rate_limit_zone();
    let (_, burst) = kind.rate_limit_params();
    let mut out = String::with_capacity(2800);

    write_upstream_and_rate_zone(&mut out, kind, input.upstream_name, input.upstream_servers);

    let _ = writeln!(
        out,
        "# Standalone Fake Payment Rails: tester portal, hosted checkout simulator and emulated gateway APIs."
    );
    let _ = writeln!(out, "server {{");
    if input.ssl {
        let _ = writeln!(out, "    listen {} ssl http2;", input.listen_port);
        let _ = writeln!(out, "    listen [::]:{} ssl http2;", input.listen_port);
    } else {
        let _ = writeln!(out, "    listen {};", input.listen_port);
        let _ = writeln!(out, "    listen [::]:{};", input.listen_port);
    }
    let _ = writeln!(out, "    server_name {};", input.server_name);
    let _ = writeln!(out, "    server_tokens off;");
    let _ = writeln!(out, "    limit_req zone={zone} burst={burst} nodelay;");
    let _ = writeln!(out, "    limit_req_status 429;");
    write_gzip_directives(&mut out);
    let _ = writeln!(out);
    let _ = writeln!(out, "    # Network allowlist (FAKE_RAILS_ALLOWED_CIDRS).");
    write_allow_rules(&mut out, input.allowed_cidrs);
    let _ = writeln!(out);

    if input.ssl {
        if let (Some(cert), Some(key)) = (input.cert_path, input.key_path) {
            write_tls_directives(&mut out, cert, key, input.ocsp_stapling, false, true);
        }
        // Request an optional TLS client certificate for provider mTLS credentials. Fake Rails
        // pins the certificate fingerprint, so Nginx does not need a provider-specific CA.
        let _ = writeln!(out, "    ssl_verify_client optional_no_ca;");
        let _ = writeln!(
            out,
            "    ssl_client_certificate /etc/ssl/certs/ca-certificates.crt;"
        );
    }
    let _ = writeln!(
        out,
        "    add_header X-Content-Type-Options \"nosniff\" always;"
    );
    let _ = writeln!(
        out,
        "    add_header Referrer-Policy \"no-referrer\" always;"
    );
    let _ = writeln!(
        out,
        "    add_header Permissions-Policy \"{PERMISSIONS_POLICY}\" always;"
    );
    // Fake Rails hosted widget is embedded by checkout/merchant portals, so CSP `frame-ancestors`
    // controls framing instead of `X-Frame-Options: DENY` (parity with `nginx.fakerails.conf.tpl`).
    let _ = writeln!(
        out,
        "    add_header Content-Security-Policy \"default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; object-src 'none'; frame-ancestors {}; base-uri 'self'; form-action 'self'\" always;",
        input.frame_ancestors
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "    client_max_body_size {FAKE_RAILS_MAX_BODY_SIZE};");
    let _ = writeln!(out);
    let _ = writeln!(out, "    root {};", input.static_root);
    let _ = writeln!(out, "    index index.html;");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location = /index.html {{");
    let _ = writeln!(out, "        expires -1;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);
    let _ = writeln!(out, "    location = /runtime-config.js {{");
    let _ = writeln!(out, "        expires -1;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);

    for prefix in ["/rails/", "/providers/", "/portal-api/"] {
        let _ = writeln!(out, "    location {prefix} {{");
        let _ = writeln!(out, "        proxy_pass http://{};", input.upstream_name);
        let _ = writeln!(out, "        proxy_http_version 1.1;");
        let _ = writeln!(out, "        proxy_set_header Host $host;");
        let _ = writeln!(out, "        proxy_set_header X-Real-IP $remote_addr;");
        let _ = writeln!(
            out,
            "        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;"
        );
        let _ = writeln!(out, "        proxy_set_header X-Forwarded-Proto $scheme;");
        // Never forward caller-supplied client-cert headers. Only the certificate observed by
        // this TLS listener (app-pinned by Fake Rails) reaches the upstream.
        let _ = writeln!(
            out,
            "        proxy_set_header X-Fake-Rails-Client-Cert \"\";"
        );
        let _ = writeln!(
            out,
            "        proxy_set_header X-Fake-Rails-Client-Cert-Der \"\";"
        );
        let _ = writeln!(
            out,
            "        proxy_set_header X-Ssl-Client-Cert $ssl_client_escaped_cert;"
        );
        let _ = writeln!(out, "        proxy_read_timeout 60s;");
        let _ = writeln!(out, "    }}");
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "    location /sdk/ {{");
    let _ = writeln!(out, "        proxy_pass http://{};", input.upstream_name);
    let _ = writeln!(out, "        proxy_http_version 1.1;");
    let _ = writeln!(out, "        proxy_set_header Host $host;");
    let _ = writeln!(out, "        proxy_set_header X-Real-IP $remote_addr;");
    let _ = writeln!(out, "        proxy_set_header X-Forwarded-Proto $scheme;");
    let _ = writeln!(
        out,
        "        proxy_set_header X-Fake-Rails-Client-Cert \"\";"
    );
    let _ = writeln!(
        out,
        "        proxy_set_header X-Fake-Rails-Client-Cert-Der \"\";"
    );
    let _ = writeln!(
        out,
        "        proxy_set_header X-Ssl-Client-Cert $ssl_client_escaped_cert;"
    );
    let _ = writeln!(
        out,
        "        add_header Cache-Control \"public, max-age=300\";"
    );
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);

    let _ = writeln!(
        out,
        "    # Tester SSE stream: unbuffered, long read timeout."
    );
    let _ = writeln!(out, "    location /portal-api/transactions/stream {{");
    let _ = writeln!(out, "        proxy_pass http://{};", input.upstream_name);
    let _ = writeln!(out, "        proxy_http_version 1.1;");
    let _ = writeln!(out, "        proxy_set_header Host $host;");
    let _ = writeln!(out, "        proxy_set_header Connection \"\";");
    let _ = writeln!(out, "        proxy_set_header X-Real-IP $remote_addr;");
    let _ = writeln!(out, "        proxy_set_header X-Forwarded-Proto $scheme;");
    let _ = writeln!(
        out,
        "        proxy_set_header X-Fake-Rails-Client-Cert \"\";"
    );
    let _ = writeln!(
        out,
        "        proxy_set_header X-Fake-Rails-Client-Cert-Der \"\";"
    );
    let _ = writeln!(
        out,
        "        proxy_set_header X-Ssl-Client-Cert $ssl_client_escaped_cert;"
    );
    let _ = writeln!(out, "        proxy_buffering off;");
    let _ = writeln!(out, "        proxy_cache off;");
    let _ = writeln!(out, "        proxy_read_timeout 3600s;");
    let _ = writeln!(out, "        chunked_transfer_encoding on;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);

    let _ = writeln!(out, "    location /health {{");
    let _ = writeln!(
        out,
        "        proxy_pass http://{}/health;",
        input.upstream_name
    );
    let _ = writeln!(out, "        proxy_set_header Host $host;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);

    let _ = writeln!(out, "    location = /ready {{");
    let _ = writeln!(
        out,
        "        proxy_pass http://{}/ready;",
        input.upstream_name
    );
    let _ = writeln!(out, "        proxy_set_header Host $host;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out);

    let _ = writeln!(out, "    location / {{");
    let _ = writeln!(out, "        try_files $uri $uri/ /index.html;");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    out
}

// ---------------------------------------------------------------------------
// Certbot systemd service + timer renderers (port of `deploy/lib/certRenewal.ts`)
// ---------------------------------------------------------------------------

/// Render `/etc/systemd/system/pg-certbot-renew.service` with `--deploy-hook "systemctl reload nginx"`.
///
/// Port of `deploy/lib/certRenewal.ts:certbotRenewalService`.
#[must_use]
pub fn render_certbot_service() -> String {
    format!(
        "{header}[Unit]
Description=Renew Let's Encrypt certificates (pgctl-managed)
Documentation=man:certbot(1)
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=/usr/bin/env certbot renew --quiet --deploy-hook \"systemctl reload nginx\"
",
        header = managed_header("certbot")
    )
}

/// Render `/etc/systemd/system/pg-certbot-renew.timer` (twice daily, randomized delay, persistent).
///
/// Port of `deploy/lib/certRenewal.ts:certbotRenewalTimer`.
#[must_use]
pub fn render_certbot_timer() -> String {
    format!(
        "{header}[Unit]
Description=Twice-daily Let's Encrypt renewal (pgctl-managed)

[Timer]
OnCalendar=*-*-* 03,15:00:00
RandomizedDelaySec=3600
Persistent=true

[Install]
WantedBy=timers.target
",
        header = managed_header("certbot")
    )
}

// ---------------------------------------------------------------------------
// Per-host step builder
// ---------------------------------------------------------------------------

fn build_host_steps(
    host: &PlannedHost,
    sites: &[NginxSite],
    uses_certbot: bool,
    mode: ProvisionMode,
    certbot: &pg_deploy_config::CertbotConfig,
    is_production: bool,
) -> Vec<ProvisionStep> {
    let mut steps = Vec::new();

    // 1. Packages: nginx (+ certbot only when at least one vhost on this host uses certbot).
    if uses_certbot {
        steps.push(packages_step(
            "install-nginx-certbot",
            format!("install nginx and certbot on {}", host.name),
            &["nginx", "certbot"],
            &["nginx", "certbot"],
        ));
    } else {
        steps.push(packages_step(
            "install-nginx",
            format!("install nginx on {}", host.name),
            &["nginx"],
            &["nginx"],
        ));
    }

    // 2. Ensure base directories exist (always idempotent; fresh mode also creates ACME/SSL dirs)
    // and ensure `/etc/nginx/nginx.conf` includes `/etc/nginx/sites-enabled/*.conf;` inside `http {`
    // (Arch Linux ships `/etc/nginx/nginx.conf` without a `sites-enabled` include).
    let mut dirs_script = format!(
        "set -eu\ninstall -d -m 0755 {NGINX_SITES_AVAILABLE_DIR} {NGINX_SITES_ENABLED_DIR}"
    );
    if uses_certbot {
        let _ = write!(dirs_script, " {ACME_WEBROOT_DIR}");
    }
    if sites.iter().any(site_needs_self_signed_file) || mode == ProvisionMode::Fresh {
        let _ = write!(dirs_script, " {SELF_SIGNED_SSL_DIR}");
    }
    let mut fake_rails_cert_dirs: Vec<String> = Vec::new();
    for site in sites {
        if site.site != NginxSiteKind::FakeRails || !site.ssl || site.tls_mode == TlsMode::Certbot {
            continue;
        }
        let Some(cert_path) = site.cert_path.as_deref() else {
            continue;
        };
        let Some((dir, _)) = cert_path.rsplit_once('/') else {
            continue;
        };
        if dir.is_empty() || dir == "/" || fake_rails_cert_dirs.iter().any(|d| d == dir) {
            continue;
        }
        fake_rails_cert_dirs.push(dir.to_owned());
        let _ = write!(dirs_script, " {}", shell_quote(dir));
    }
    dirs_script.push('\n');
    dirs_script.push_str(
        "if [ -f /etc/nginx/nginx.conf ] && ! grep -qE '^[[:space:]]*include[[:space:]]+/etc/nginx/sites-enabled/(\\*|\\*\\.conf);' /etc/nginx/nginx.conf; then\n\
         \x20 awk '/^[[:space:]]*http[[:space:]]*\\{/ && !done { print; print \"    include /etc/nginx/sites-enabled/*.conf;\"; done=1; next } { print }' /etc/nginx/nginx.conf > /etc/nginx/nginx.conf.pgtmp && mv /etc/nginx/nginx.conf.pgtmp /etc/nginx/nginx.conf\n\
         fi\n",
    );
    steps.push(script_step(
        "nginx-dirs",
        "ensure Nginx site, ACME and TLS directories exist",
        StepKind::ConfigFile,
        true,
        dirs_script,
        RestartPolicy::None,
        Vec::new(),
    ));

    // 3. Self-signed certificates for LAN/dev vhosts before `nginx -t`.
    let mut minted_certs = Vec::new();
    for site in sites {
        if !site_needs_self_signed_file(site) {
            continue;
        }
        let (Some(cert_path), Some(key_path)) =
            (site.cert_path.as_deref(), site.key_path.as_deref())
        else {
            continue;
        };
        if minted_certs.iter().any(|existing| existing == cert_path) {
            continue;
        }
        minted_certs.push(cert_path.to_owned());
        let cn = if site.server_name == "_" {
            site.site.as_str()
        } else {
            site.server_name.as_str()
        };
        let san = if cn.parse::<IpAddr>().is_ok() {
            format!("IP:{cn}")
        } else {
            format!("DNS:{cn}")
        };
        let cert_q = shell_quote(cert_path);
        let key_q = shell_quote(key_path);
        let subj_q = shell_quote(&format!("/CN={cn}"));
        let ext_q = shell_quote(&format!("subjectAltName={san}"));
        let script = format!(
            "set -eu\n\
             install -d -m 0755 {SELF_SIGNED_SSL_DIR}\n\
             if [ ! -s {cert_q} ] || [ ! -s {key_q} ]; then\n\
               openssl req -x509 -newkey rsa:2048 -nodes -keyout {key_q} -out {cert_q} -days 365 -subj {subj_q} -addext {ext_q}\n\
               chmod 0644 {cert_q}\n\
               chmod 0600 {key_q}\n\
             fi\n"
        );
        steps.push(script_step(
            &format!("self-signed-tls-{}", site.site.as_str()),
            format!(
                "ensure self-signed TLS certificate for {}",
                site.site.as_str()
            ),
            StepKind::TlsMaterial,
            true,
            script,
            RestartPolicy::None,
            Vec::new(),
        ));
    }

    // 3b. Certbot mode: the certificate must already exist. The plan never issues one (that needs
    // a reachable public host and the ACME account); it fails closed with the exact command.
    let mut checked_certbot: Vec<String> = Vec::new();
    for site in sites {
        if !site_needs_certbot(site) {
            continue;
        }
        let (Some(cert_path), Some(key_path)) =
            (site.cert_path.as_deref(), site.key_path.as_deref())
        else {
            continue;
        };
        if checked_certbot
            .iter()
            .any(|existing| existing.as_str() == cert_path)
        {
            continue;
        }
        checked_certbot.push(cert_path.to_owned());
        let cert_q = shell_quote(cert_path);
        let key_q = shell_quote(key_path);
        let webroot_q = shell_quote(&certbot.webroot_dir);
        let domain_q = shell_quote(&site.server_name);
        let email_flag = match certbot.email.as_deref() {
            Some(email) if !email.trim().is_empty() => format!("--email {}", shell_quote(email)),
            _ if !is_production => "--register-unsafely-without-email".to_owned(),
            _ => String::new(),
        };
        let staging_flag = if certbot.staging { "--staging" } else { "" };
        let auto_issue_block = if certbot.auto_issue && !email_flag.is_empty() {
            format!(
                "if [ ! -s {cert_q} ] || [ ! -s {key_q} ]; then\n\
                   install -d -m 0755 {webroot_q}\n\
                   cat > /etc/nginx/sites-enabled/00-pg-acme-bootstrap.conf <<'PGACME'\n\
server {{\n\
    listen {http_port};\n\
    listen [::]:{http_port};\n\
    server_name {server_name};\n\
    location /.well-known/acme-challenge/ {{ root {webroot}; }}\n\
}}\n\
PGACME\n\
                   nginx -t && (systemctl is-active --quiet nginx && systemctl reload nginx || systemctl start nginx)\n\
                   certbot certonly --webroot -w {webroot_q} -d {domain_q} --non-interactive --agree-tos {email_flag} {staging_flag} || true\n\
                   rm -f /etc/nginx/sites-enabled/00-pg-acme-bootstrap.conf\n\
                 fi\n",
                http_port = site.http_port,
                server_name = site.server_name,
                webroot = certbot.webroot_dir,
            )
        } else {
            String::new()
        };
        let script = format!(
            "set -eu\n\
             {auto_issue_block}\
             if [ ! -s {cert_q} ] || [ ! -s {key_q} ]; then\n\
               echo 'missing certbot certificate {cert_path}; run: certbot certonly --webroot -w {ACME_WEBROOT_DIR} -d {server_name}' >&2\n\
               exit 3\n\
             fi\n",
            cert_path = cert_path,
            server_name = site.server_name,
        );
        steps.push(script_step(
            &format!("certbot-certificate-{}", site.site.as_str()),
            format!("verify the certbot certificate for {}", site.server_name),
            StepKind::TlsMaterial,
            true,
            script,
            RestartPolicy::None,
            Vec::new(),
        ));
    }

    // 3c. A remote Fake Rails core reaches /control through this vhost. The certificate, key and
    // client leaf are uploaded by `pgctl provision --target nginx` (credential binding); fail
    // closed here if a previous apply left them missing.
    if sites
        .iter()
        .any(|site| site.site == NginxSiteKind::FakeRailsControl)
    {
        steps.push(verify_step(
            "fake-rails-control-tls",
            "verify the internal-TLS /control certificate, CA and client leaf",
            format!(
                "test -s {FAKE_RAILS_CONTROL_DIR}/server.crt \
                 && test -s {FAKE_RAILS_CONTROL_DIR}/server.key \
                 && test -s {FAKE_RAILS_CONTROL_DIR}/ca.crt \
                 && test -s {FAKE_RAILS_CONTROL_DIR}/client.crt \
                 && test -s {FAKE_RAILS_CONTROL_DIR}/client.key"
            ),
            VerifyExpect::ExitZero,
        ));
    }

    // 3d. The Fake Rails tester/provider vhost needs its leaf and key at the configured paths
    // before `nginx -t`. The default PKI-issued leaf is uploaded by `pgctl provision --target
    // nginx` as a credential binding; custom paths are operator-supplied. Fail closed either way.
    for site in sites {
        if site.site != NginxSiteKind::FakeRails || !site.ssl || site.tls_mode == TlsMode::Certbot {
            continue;
        }
        let (Some(cert_path), Some(key_path)) =
            (site.cert_path.as_deref(), site.key_path.as_deref())
        else {
            continue;
        };
        steps.push(verify_step(
            "fake-rails-tls",
            "verify the Fake Rails TLS certificate and private key",
            format!(
                "test -s {} && test -s {}",
                shell_quote(cert_path),
                shell_quote(key_path)
            ),
            VerifyExpect::ExitZero,
        ));
        break;
    }

    // 4. Write each rendered vhost config file.
    let mut combined_configs = String::new();
    let mut enable_script = String::from("set -eu\n");
    for site in sites {
        let slug = site.site.as_str();
        combined_configs.push_str(&site.config_path);
        combined_configs.push('\n');
        combined_configs.push_str(&site.rendered_config);
        combined_configs.push('\n');

        steps.push(file_step(
            &format!("vhost-{slug}"),
            format!(
                "write {} ({}:{})",
                site.config_path, site.server_name, site.listen_port
            ),
            StepKind::ConfigFile,
            site.config_path.clone(),
            0o644,
            "root",
            "root",
            site.rendered_config.clone(),
            RestartPolicy::Reload,
            Vec::new(),
        ));

        let _ = writeln!(
            enable_script,
            "ln -sfn {} {}",
            shell_quote(&site.config_path),
            shell_quote(&site.enabled_path),
        );
    }
    let _ = writeln!(enable_script, "rm -f {NGINX_SITES_ENABLED_DIR}/default");
    steps.push(script_step(
        "enable-vhosts",
        "symlink planned Nginx vhosts into sites-enabled and remove default site",
        StepKind::ConfigFile,
        true,
        enable_script,
        RestartPolicy::Reload,
        Vec::new(),
    ));

    // 5. Certbot systemd service + timer (only when at least one vhost on this host uses certbot).
    if uses_certbot {
        steps.push(file_step(
            "certbot-service",
            format!("write {CERTBOT_SERVICE_PATH}"),
            StepKind::Unit,
            CERTBOT_SERVICE_PATH,
            0o644,
            "root",
            "root",
            render_certbot_service(),
            RestartPolicy::None,
            Vec::new(),
        ));
        steps.push(file_step(
            "certbot-timer",
            format!("write {CERTBOT_TIMER_PATH}"),
            StepKind::Unit,
            CERTBOT_TIMER_PATH,
            0o644,
            "root",
            "root",
            render_certbot_timer(),
            RestartPolicy::None,
            Vec::new(),
        ));
        steps.push(systemd_step(
            "certbot-daemon-reload",
            "reload systemd manager to pick up certbot renewal units",
            CERTBOT_TIMER_UNIT,
            UnitAction::DaemonReload,
        ));
        steps.push(systemd_step(
            "certbot-timer-enable",
            format!("enable and start {CERTBOT_TIMER_UNIT}"),
            CERTBOT_TIMER_UNIT,
            UnitAction::EnableNow,
        ));
    }

    // 6. Validate with `nginx -t` BEFORE reloading/starting nginx.
    let apply_script = "\
set -eu
nginx -t
systemctl enable nginx >/dev/null 2>&1 || true
if systemctl is-active --quiet nginx; then
  systemctl reload nginx
  echo __PG_APPLY__=reloaded
else
  systemctl start nginx
  echo __PG_APPLY__=started
fi
"
    .to_owned();
    let mut apply_step = script_step(
        "apply-nginx",
        "validate configuration with nginx -t and reload or start nginx",
        StepKind::Service,
        true,
        apply_script,
        RestartPolicy::Reload,
        Vec::new(),
    );
    apply_step.idempotency_check = format!(
        "nginx-reload:{}:{}",
        sha256_hex(combined_configs.as_bytes()),
        host.name
    );
    steps.push(apply_step);

    // 7. Verification steps: config syntax, active service, HTTP/HTTPS probes, certbot timer.
    steps.push(verify_step(
        "verify-nginx-config",
        "nginx -t reports a valid configuration",
        "nginx -t",
        VerifyExpect::ExitZero,
    ));
    steps.push(verify_step(
        "verify-nginx-active",
        "nginx systemd service is active",
        "systemctl is-active --quiet nginx",
        VerifyExpect::ExitZero,
    ));

    for site in sites {
        let slug = site.site.as_str();
        let host_header = shell_quote(&format!("Host: {}", site.server_name));
        if site.site == NginxSiteKind::FakeRailsControl {
            steps.push(verify_step(
                "verify-https-fake-rails-control",
                format!(
                    "HTTPS /control vhost responds on 127.0.0.1:{} with the client certificate",
                    site.https_port
                ),
                format!(
                    "curl -fsS --max-time 10 --cacert {FAKE_RAILS_CONTROL_DIR}/ca.crt \
                     --cert {FAKE_RAILS_CONTROL_DIR}/client.crt \
                     --key {FAKE_RAILS_CONTROL_DIR}/client.key \
                     -H {host_header} https://127.0.0.1:{}/health -o /dev/null",
                    site.https_port
                ),
                VerifyExpect::ExitZero,
            ));
            continue;
        }
        if site.ssl {
            let url = format!("https://127.0.0.1:{}/", site.https_port);
            steps.push(verify_step(
                &format!("verify-https-{slug}"),
                format!(
                    "HTTPS vhost {} responds on 127.0.0.1:{}",
                    site.server_name, site.https_port
                ),
                format!(
                    "curl -fsSk --max-time 10 -H {host_header} {} -o /dev/null",
                    shell_quote(&url)
                ),
                VerifyExpect::ExitZero,
            ));
            if site.site.is_public() {
                let http_url = format!("http://127.0.0.1:{}/", site.http_port);
                steps.push(verify_step(
                    &format!("verify-http-redirect-{slug}"),
                    format!(
                        "HTTP vhost {} on :{} redirects permanently (308) to HTTPS",
                        site.server_name, site.http_port
                    ),
                    format!(
                        "curl -sS --max-time 10 -H {host_header} -o /dev/null -w '%{{http_code}}' {}",
                        shell_quote(&http_url)
                    ),
                    VerifyExpect::Equals {
                        value: "308".to_owned(),
                    },
                ));
            }
        } else {
            let url = format!("http://127.0.0.1:{}/", site.listen_port);
            steps.push(verify_step(
                &format!("verify-http-{slug}"),
                format!(
                    "HTTP vhost {} responds on 127.0.0.1:{}",
                    site.server_name, site.listen_port
                ),
                format!(
                    "curl -fsS --max-time 10 -H {host_header} {} -o /dev/null",
                    shell_quote(&url)
                ),
                VerifyExpect::ExitZero,
            ));
        }
    }

    if uses_certbot {
        steps.push(verify_step(
            "verify-certbot-timer",
            format!("{CERTBOT_TIMER_UNIT} is enabled"),
            format!("systemctl is-enabled --quiet {CERTBOT_TIMER_UNIT}"),
            VerifyExpect::ExitZero,
        ));
    }

    steps
}

// ---------------------------------------------------------------------------
// Validation bridging, sanitizers and deterministic fingerprinting
// ---------------------------------------------------------------------------

fn relevant_validation_findings(config: &PgctlConfig) -> Vec<ProvisionFinding> {
    validate(config)
        .into_iter()
        .filter(is_nginx_problem)
        .map(|problem| ProvisionFinding {
            code: problem.code.to_owned(),
            path: problem.path,
            message: problem.message,
            severity: problem.severity,
        })
        .collect()
}

fn is_nginx_problem(problem: &ConfigProblem) -> bool {
    problem.path.starts_with("tls")
        || problem.path.starts_with("services.edges")
        || problem.path.starts_with("services.fake_rails")
        || problem.path.starts_with("network.lan_allowlist")
        || matches!(
            problem.code,
            pg_deploy_config::codes::INVALID_DOMAIN
                | pg_deploy_config::codes::CERT_SAN_MISMATCH
                | pg_deploy_config::codes::PRODUCTION_REQUIRES_TLS
        )
}

/// Safe Nginx `server_name` check (rejects injection characters like `;`, `{`, `}`, whitespace).
fn is_safe_server_name(value: &str) -> bool {
    if value.is_empty() || value.len() > 253 {
        return false;
    }
    if value == "_" || value.parse::<IpAddr>().is_ok() || is_fqdn(value) {
        return true;
    }
    value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

fn bracketed(value: &str) -> String {
    if value.contains(':') && !value.starts_with('[') {
        format!("[{value}]")
    } else {
        value.to_owned()
    }
}

fn finalize_plan(plan: &mut NginxPlan) {
    plan.findings.sort_by(|left, right| {
        (&left.code, &left.path, &left.message).cmp(&(&right.code, &right.path, &right.message))
    });
    plan.findings.dedup();
    plan.fingerprint = fingerprint_of(plan);
}

fn fingerprint_of(plan: &NginxPlan) -> String {
    let mut identity = plan.clone();
    identity.fingerprint = String::new();
    let bytes = serde_json::to_vec(&identity).unwrap_or_default();
    sha256_hex(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::model::StepApply;
    use pg_deploy_config::{Environment, Host, Role};

    fn host(name: &str, ip: &str, roles: Vec<Role>) -> Host {
        Host {
            name: name.to_owned(),
            address: ip.to_owned(),
            private_ip: ip.to_owned(),
            roles,
            ..Host::default()
        }
    }

    fn full_production_config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Production);
        config.hosts = vec![
            host("core-1", "10.0.0.11", vec![Role::Core, Role::FakeRails]),
            host("admin-1", "10.0.0.30", vec![Role::Admin]),
            host("merchant-1", "10.0.0.40", vec![Role::Merchant]),
            host("checkout-1", "10.0.0.50", vec![Role::Checkout]),
        ];
        config.services.edges.admin.domain = Some("admin.internal.ly".to_owned());
        config.services.edges.merchant.public_host = Some("merchant.example.ly".to_owned());
        config.services.edges.checkout.public_host = Some("pay.example.ly".to_owned());
        config.services.fake_rails.public_host = Some("fakerails.example.ly".to_owned());
        config.services.fake_rails.public_base_url = "https://fakerails.example.ly:8444".to_owned();
        config.services.fake_rails.ssl = true;
        config.services.fake_rails.ssl_mode = TlsMode::Custom;
        config.services.fake_rails.allowed_cidrs = vec!["10.0.0.0/24".to_owned()];
        config.services.fake_rails.admin_password =
            Some("secret:fake_rails_admin_password".to_owned());
        config.services.fake_rails.jwt_secret = Some("secret:fake_rails_jwt_secret".to_owned());
        config.services.fake_rails.seeder_token = Some("secret:fake_rails_seeder_token".to_owned());
        config.services.fake_rails.control_token =
            Some("secret:fake_rails_control_token".to_owned());
        config.services.fake_rails.webhook_rsa_private_key =
            Some("secret:fake_rails_webhook_rsa_private_key".to_owned());
        config.tls.mode = TlsMode::Certbot;
        config.tls.certbot_domains = vec![
            "merchant.example.ly".to_owned(),
            "pay.example.ly".to_owned(),
            "fakerails.example.ly".to_owned(),
        ];
        config
    }

    fn dev_config_with_fake_rails() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("core-1", "10.0.0.11", vec![Role::Core]),
            host("admin-1", "10.0.0.30", vec![Role::Admin]),
            host("merchant-1", "10.0.0.40", vec![Role::Merchant]),
            host("checkout-1", "10.0.0.50", vec![Role::Checkout]),
            host("rails-1", "10.0.0.60", vec![Role::Core, Role::FakeRails]),
        ];
        config.services.edges.merchant.public_host = Some("merchant.dev.local".to_owned());
        config.services.edges.checkout.public_host = Some("pay.dev.local".to_owned());
        config.services.edges.merchant.lan_port = None;
        config.services.edges.checkout.lan_port = None;
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        config.services.fake_rails.ssl = false;
        config.tls.mode = TlsMode::SelfSigned;
        config
    }

    #[test]
    fn renders_all_edge_vhosts_with_expected_upstreams_and_ports() {
        let config = full_production_config();
        let plan = plan_nginx(&config, ProvisionMode::Fresh);

        assert_eq!(plan.schema, NGINX_PLAN_SCHEMA);
        assert!(!plan.has_errors(), "unexpected errors: {:?}", plan.findings);
        assert!(plan.is_applicable());
        assert!(plan.certbot_enabled);
        // core-1 also hosts the mandatory Fake Rails vhost, plus the admin/merchant/checkout hosts.
        assert_eq!(plan.hosts.len(), 4);
        assert!(plan.site(NginxSiteKind::FakeRails).is_some());

        // Admin LAN separation on port 8443 -> upstream 4101
        let admin = plan.site(NginxSiteKind::AdminLan).expect("admin-lan site");
        assert_eq!(admin.listen_port, 8443);
        assert!(admin.lan_only);
        assert_eq!(admin.upstream_servers, vec!["10.0.0.30:4101"]);
        assert!(admin.rendered_config.contains("listen 8443 ssl http2;"));
        assert!(!admin.rendered_config.contains("http2 on;"));
        assert!(admin.rendered_config.contains("server 10.0.0.30:4101"));
        assert!(admin.rendered_config.contains("deny all;"));
        assert!(admin.rendered_config.contains("client_max_body_size 25m;"));
        assert!(!admin.rendered_config.contains("listen 443"));

        // Merchant public on 80/443 -> upstream 4102
        let merchant = plan
            .site(NginxSiteKind::MerchantPublic)
            .expect("merchant-public site");
        assert_eq!(merchant.listen_port, 443);
        assert_eq!(merchant.http_port, 80);
        assert!(!merchant.lan_only);
        assert_eq!(merchant.upstream_servers, vec!["10.0.0.40:4102"]);
        assert!(merchant.rendered_config.contains("server 10.0.0.40:4102"));
        assert!(merchant
            .rendered_config
            .contains("/etc/letsencrypt/live/merchant.example.ly/fullchain.pem"));
        assert!(merchant
            .rendered_config
            .contains("return 308 https://$host$request_uri;"));

        // Checkout public on 80/443 -> upstream 4103
        let checkout = plan
            .site(NginxSiteKind::CheckoutPublic)
            .expect("checkout-public site");
        assert_eq!(checkout.listen_port, 443);
        assert_eq!(checkout.upstream_servers, vec!["10.0.0.50:4103"]);
        assert!(checkout.rendered_config.contains("server 10.0.0.50:4103"));
        assert!(checkout
            .rendered_config
            .contains("/etc/letsencrypt/live/pay.example.ly/fullchain.pem"));
    }

    #[test]
    fn renders_sse_proxy_settings_and_upload_limits() {
        let config = full_production_config();
        let plan = plan_nginx(&config, ProvisionMode::Update);

        let merchant = plan
            .site(NginxSiteKind::MerchantPublic)
            .expect("merchant-public");
        assert!(merchant.has_sse);
        assert_eq!(merchant.client_max_body_size, "25m");
        assert!(merchant
            .rendered_config
            .contains("client_max_body_size 25m;"));
        assert!(merchant
            .rendered_config
            .contains("location ~ ^/api/v1/merchant/pos/screens/[^/]+/stream$"));
        assert!(merchant.rendered_config.contains("proxy_buffering off;"));
        assert!(merchant.rendered_config.contains("proxy_http_version 1.1;"));
        assert!(merchant
            .rendered_config
            .contains("proxy_read_timeout 3600s;"));

        let checkout = plan
            .site(NginxSiteKind::CheckoutPublic)
            .expect("checkout-public");
        assert!(checkout.has_sse);
        assert_eq!(checkout.client_max_body_size, "10m");
        assert!(checkout
            .rendered_config
            .contains("client_max_body_size 10m;"));
        assert!(checkout
            .rendered_config
            .contains("location ~ ^/api/v1/pay/[^/]+/logs/[^/]+/status$"));
        assert!(checkout.rendered_config.contains("proxy_buffering off;"));
        assert!(checkout.rendered_config.contains("proxy_http_version 1.1;"));
        assert!(checkout
            .rendered_config
            .contains("proxy_read_timeout 300s;"));
    }

    #[test]
    fn content_vhosts_compress_assets_and_never_compress_sse() {
        let config = full_production_config();
        let plan = plan_nginx(&config, ProvisionMode::Update);
        for kind in [
            NginxSiteKind::AdminLan,
            NginxSiteKind::MerchantPublic,
            NginxSiteKind::CheckoutPublic,
        ] {
            let site = plan.site(kind).expect("content vhost");
            assert!(site.rendered_config.contains("gzip on;"), "{kind:?}");
            assert!(site.rendered_config.contains("gzip_vary on;"), "{kind:?}");
            assert!(
                site.rendered_config
                    .contains("gzip_types application/javascript"),
                "{kind:?}"
            );
            assert!(
                !site.rendered_config.contains("text/event-stream"),
                "{kind:?} must never buffer or compress SSE"
            );
        }
        let rails_plan = plan_nginx(&dev_config_with_fake_rails(), ProvisionMode::Update);
        let rails = rails_plan
            .site(NginxSiteKind::FakeRails)
            .expect("fake-rails site");
        assert!(rails.rendered_config.contains("gzip on;"));
        assert!(!rails.rendered_config.contains("text/event-stream"));
    }

    #[test]
    fn renders_modern_tls_ocsp_hsts_and_security_headers() {
        let config = full_production_config();
        let plan = plan_nginx(&config, ProvisionMode::Update);

        for kind in [NginxSiteKind::MerchantPublic, NginxSiteKind::CheckoutPublic] {
            let site = plan.site(kind).expect("public site");
            let rendered = &site.rendered_config;
            assert!(rendered.contains("ssl_protocols TLSv1.2 TLSv1.3;"));
            assert!(rendered.contains("ssl_ciphers ECDHE-ECDSA-AES128-GCM-SHA256"));
            assert!(rendered.contains("ssl_prefer_server_ciphers off;"));
            assert!(rendered.contains("ssl_session_tickets off;"));
            assert!(rendered.contains("ssl_stapling on;"));
            assert!(rendered.contains("ssl_stapling_verify on;"));
            assert!(rendered.contains(
                "add_header Strict-Transport-Security \"max-age=63072000; includeSubDomains; preload\" always;"
            ));
            assert!(rendered.contains("add_header X-Content-Type-Options \"nosniff\" always;"));
            assert!(rendered.contains("add_header X-Frame-Options \"DENY\" always;"));
            assert!(rendered.contains(
                "add_header Referrer-Policy \"strict-origin-when-cross-origin\" always;"
            ));
            assert!(rendered.contains(&format!(
                "add_header Permissions-Policy \"{PERMISSIONS_POLICY}\" always;"
            )));
        }

        let admin = plan.site(NginxSiteKind::AdminLan).expect("admin-lan");
        assert!(admin
            .rendered_config
            .contains("add_header X-Content-Type-Options \"nosniff\" always;"));
        assert!(admin
            .rendered_config
            .contains("add_header X-Frame-Options \"DENY\" always;"));
        assert!(admin
            .rendered_config
            .contains("add_header Referrer-Policy \"no-referrer\" always;"));
        assert!(admin.rendered_config.contains(&format!(
            "add_header Permissions-Policy \"{PERMISSIONS_POLICY}\" always;"
        )));
        // Self-signed LAN admin cert must not enable OCSP stapling.
        assert!(!admin.rendered_config.contains("ssl_stapling on;"));
    }

    #[test]
    fn a_remote_core_gets_an_internal_tls_control_vhost() {
        let mut config = dev_config_with_fake_rails();
        config
            .hosts
            .iter_mut()
            .find(|host| host.name == "rails-1")
            .expect("rails host")
            .roles = vec![Role::FakeRails];
        let plan = plan_nginx(&config, ProvisionMode::Update);
        let control = plan
            .site(NginxSiteKind::FakeRailsControl)
            .expect("control vhost");
        let expected_port = config.services.fake_rails.nginx_port + 1;
        assert_eq!(control.listen_port, expected_port);
        assert!(control.ssl);
        assert_eq!(control.tls_mode, TlsMode::Custom);
        assert!(control.rendered_config.contains("ssl_verify_client on;"));
        assert!(control
            .rendered_config
            .contains("ssl_client_certificate /etc/pg/fake-rails-control/ca.crt;"));
        assert!(control
            .rendered_config
            .contains("proxy_pass http://pg_fake_rails_control;"));
        assert!(control.rendered_config.contains("allow 10.0.0.11/32;"));
        assert!(!control.rendered_config.contains("location /sdk/"));
        assert!(control.rendered_config.contains("location /control/"));
    }

    #[test]
    fn fake_rails_replicas_and_a_dedicated_sandbox_host_each_get_vhosts_and_control_allowlists() {
        let mut config = dev_config_with_fake_rails();
        config
            .hosts
            .iter_mut()
            .find(|host| host.name == "rails-1")
            .expect("rails-1")
            .roles = vec![Role::FakeRails];
        config
            .hosts
            .push(host("rails-2", "10.0.0.61", vec![Role::FakeRails]));
        config.hosts.push(host("sbx-1", "10.0.0.70", Vec::new()));
        config.sandbox.host = Some("sbx-1".to_owned());
        let plan = plan_nginx(&config, ProvisionMode::Update);
        assert!(
            !plan.has_errors(),
            "unexpected findings: {:?}",
            plan.findings
        );
        let fake_sites: Vec<&NginxSite> = plan
            .sites
            .iter()
            .filter(|site| site.site == NginxSiteKind::FakeRails)
            .collect();
        assert_eq!(fake_sites.len(), 2);
        let control_sites: Vec<&NginxSite> = plan
            .sites
            .iter()
            .filter(|site| site.site == NginxSiteKind::FakeRailsControl)
            .collect();
        assert_eq!(control_sites.len(), 2);
        for site in control_sites {
            assert!(
                site.rendered_config.contains("allow 10.0.0.11/32;"),
                "Live core must be allowed on {}: {}",
                site.host,
                site.rendered_config
            );
            assert!(
                site.rendered_config.contains("allow 10.0.0.70/32;"),
                "dedicated Sandbox host without Role::Core must be allowed on {}: {}",
                site.host,
                site.rendered_config
            );
            assert!(!site.rendered_config.contains("allow 10.0.0.61/32;"));
        }
    }

    #[test]
    fn a_colocated_only_plan_gets_no_control_vhost() {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![host(
            "app-1",
            "10.0.0.11",
            vec![Role::Core, Role::FakeRails],
        )];
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        let plan = plan_nginx(&config, ProvisionMode::Update);
        assert!(plan.site(NginxSiteKind::FakeRails).is_some());
        assert!(plan.site(NginxSiteKind::FakeRailsControl).is_none());
    }

    #[test]
    fn renders_fake_rails_vhost_when_enabled() {
        let config = dev_config_with_fake_rails();
        let plan = plan_nginx(&config, ProvisionMode::Update);

        assert!(!plan.has_errors(), "unexpected errors: {:?}", plan.findings);
        let rails = plan
            .site(NginxSiteKind::FakeRails)
            .expect("fake-rails site");
        assert_eq!(rails.listen_port, 8444);
        assert_eq!(rails.upstream_servers, vec!["127.0.0.1:4104"]);
        assert!(rails.rendered_config.contains("server 127.0.0.1:4104"));
        assert!(rails
            .rendered_config
            .contains("location /portal-api/transactions/stream"));
        assert!(rails.rendered_config.contains("location /rails/ {"));
        assert!(rails.rendered_config.contains("location /providers/ {"));
        assert!(rails.rendered_config.contains("location /portal-api/ {"));
        assert!(rails.rendered_config.contains("proxy_buffering off;"));
        assert!(rails.rendered_config.contains("client_max_body_size 25m;"));
        assert!(rails.rendered_config.contains("Permissions-Policy"));
    }

    #[test]
    fn fake_rails_vhost_proxies_ready_and_health() {
        let config = dev_config_with_fake_rails();
        let plan = plan_nginx(&config, ProvisionMode::Update);

        assert!(!plan.has_errors(), "unexpected errors: {:?}", plan.findings);
        let rails = plan
            .site(NginxSiteKind::FakeRails)
            .expect("fake-rails site");
        assert!(rails.rendered_config.contains("location = /ready {"));
        assert!(rails
            .rendered_config
            .contains("proxy_pass http://pg_fake_rails_backend/ready;"));
        assert!(rails.rendered_config.contains("location /health {"));
        assert!(rails
            .rendered_config
            .contains("proxy_pass http://pg_fake_rails_backend/health;"));
        assert!(!rails.rendered_config.contains("location /control"));
    }

    #[test]
    fn certbot_timer_installed_only_on_certbot_hosts() {
        let config = full_production_config();
        let plan = plan_nginx(&config, ProvisionMode::Fresh);

        // Admin-only host uses LAN self-signed certs -> NO certbot packages or timer.
        let admin_host = plan
            .hosts
            .iter()
            .find(|host| host.id == "admin-1")
            .expect("admin-1");
        assert!(!admin_host
            .steps
            .iter()
            .any(|step| step.id.contains("certbot")));

        // Merchant host uses certbot -> certbot package + service + timer + verify.
        let merchant_host = plan
            .hosts
            .iter()
            .find(|host| host.id == "merchant-1")
            .expect("merchant-1");
        let pkg = merchant_host
            .steps
            .iter()
            .find(|step| step.id == "install-nginx-certbot")
            .expect("install-nginx-certbot step");
        match &pkg.apply {
            StepApply::Packages { debian, arch } => {
                assert!(debian.contains(&"nginx".to_owned()));
                assert!(debian.contains(&"certbot".to_owned()));
                assert!(arch.contains(&"certbot".to_owned()));
            }
            other => panic!("expected Packages step, got {other:?}"),
        }

        let service_step = merchant_host
            .steps
            .iter()
            .find(|step| step.id == "certbot-service")
            .expect("certbot-service");
        match &service_step.apply {
            StepApply::WriteFile(file) => {
                assert_eq!(file.path, CERTBOT_SERVICE_PATH);
                assert!(file
                    .content
                    .contains("--deploy-hook \"systemctl reload nginx\""));
            }
            other => panic!("expected WriteFile step, got {other:?}"),
        }

        let timer_step = merchant_host
            .steps
            .iter()
            .find(|step| step.id == "certbot-timer")
            .expect("certbot-timer");
        match &timer_step.apply {
            StepApply::WriteFile(file) => {
                assert_eq!(file.path, CERTBOT_TIMER_PATH);
                assert!(file.content.contains("OnCalendar=*-*-* 03,15:00:00"));
                assert!(file.content.contains("Persistent=true"));
            }
            other => panic!("expected WriteFile step, got {other:?}"),
        }

        assert!(merchant_host
            .steps
            .iter()
            .any(|step| step.id == "verify-certbot-timer"));
    }

    #[test]
    fn certbot_is_skipped_for_custom_and_self_signed_tls_modes() {
        // Custom TLS mode
        let mut custom = full_production_config();
        custom.tls.mode = TlsMode::Custom;
        custom.services.edges.merchant.ssl_cert_path =
            Some("/etc/ssl/custom/merchant.crt".to_owned());
        custom.services.edges.merchant.ssl_key_path =
            Some("/etc/ssl/custom/merchant.key".to_owned());
        custom.services.edges.checkout.ssl_cert_path =
            Some("/etc/ssl/custom/checkout.crt".to_owned());
        custom.services.edges.checkout.ssl_key_path =
            Some("/etc/ssl/custom/checkout.key".to_owned());

        let custom_plan = plan_nginx(&custom, ProvisionMode::Update);
        assert!(!custom_plan.has_errors(), "{:?}", custom_plan.findings);
        assert!(!custom_plan.certbot_enabled);
        for host in &custom_plan.hosts {
            assert!(!host.steps.iter().any(|step| step.id.contains("certbot")));
        }

        // Self-signed dev mode
        let dev = dev_config_with_fake_rails();
        let dev_plan = plan_nginx(&dev, ProvisionMode::Fresh);
        assert!(!dev_plan.has_errors(), "{:?}", dev_plan.findings);
        assert!(!dev_plan.certbot_enabled);
        for host in &dev_plan.hosts {
            assert!(!host.steps.iter().any(|step| step.id.contains("certbot")));
        }
    }

    #[test]
    fn nginx_test_runs_before_reload_and_verification_probes_exist() {
        let config = full_production_config();
        let plan = plan_nginx(&config, ProvisionMode::Update);

        let merchant_host = plan
            .hosts
            .iter()
            .find(|host| host.id == "merchant-1")
            .expect("merchant-1");
        let apply = merchant_host
            .steps
            .iter()
            .find(|step| step.id == "apply-nginx")
            .expect("apply-nginx");
        match &apply.apply {
            StepApply::RunScript(script) => {
                let test_pos = script.script.find("nginx -t").expect("nginx -t present");
                let reload_pos = script
                    .script
                    .find("systemctl reload nginx")
                    .expect("reload present");
                assert!(test_pos < reload_pos, "nginx -t must precede reload");
            }
            other => panic!("expected RunScript, got {other:?}"),
        }

        assert!(merchant_host
            .steps
            .iter()
            .any(|step| step.id == "verify-nginx-config"));
        assert!(merchant_host
            .steps
            .iter()
            .any(|step| step.id == "verify-nginx-active"));
        assert!(merchant_host
            .steps
            .iter()
            .any(|step| step.id == "verify-https-merchant-public"));
        assert!(merchant_host
            .steps
            .iter()
            .any(|step| step.id == "verify-http-redirect-merchant-public"));
    }

    #[test]
    fn missing_domains_and_custom_certs_produce_blocking_error_findings() {
        let mut missing_domains = full_production_config();
        missing_domains.services.edges.merchant.public_host = None;
        missing_domains.services.edges.checkout.public_host = None;

        let plan = plan_nginx(&missing_domains, ProvisionMode::Update);
        assert!(plan.has_errors());
        assert!(!plan.is_applicable());
        assert!(plan.findings.iter().any(|finding| {
            finding.code == codes::DOMAIN_MISSING
                && finding.path == "services.edges.merchant.public_host"
                && finding.is_error()
        }));
        assert!(plan.findings.iter().any(|finding| {
            finding.code == codes::DOMAIN_MISSING
                && finding.path == "services.edges.checkout.public_host"
                && finding.is_error()
        }));
        assert!(plan.site(NginxSiteKind::MerchantPublic).is_none());
        assert!(plan.site(NginxSiteKind::CheckoutPublic).is_none());

        // Custom mode without cert/key paths
        let mut missing_custom = full_production_config();
        missing_custom.tls.mode = TlsMode::Custom;
        let custom_plan = plan_nginx(&missing_custom, ProvisionMode::Update);
        assert!(custom_plan.has_errors());
        assert!(custom_plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::CUSTOM_CERT_MISSING && finding.is_error()));
    }

    #[test]
    fn plan_is_deterministic_and_contains_no_secrets() {
        let config = full_production_config();
        let first = plan_nginx(&config, ProvisionMode::Fresh);
        let second = plan_nginx(&config, ProvisionMode::Fresh);

        assert_eq!(first, second);
        assert_eq!(first.fingerprint, second.fingerprint);
        assert!(first.fingerprint.starts_with("sha256:"));
        assert_eq!(first.fingerprint.len(), "sha256:".len() + 64);

        let json = first.to_json_pretty();
        assert!(json.contains(NGINX_PLAN_SCHEMA));
        for forbidden in [
            "BEGIN PRIVATE KEY",
            "BEGIN RSA PRIVATE KEY",
            "KMS_MASTER_KEY",
        ] {
            assert!(
                !json.contains(forbidden),
                "unexpected secret marker {forbidden}"
            );
        }
        for host in &first.hosts {
            for step in &host.steps {
                assert!(!step.sensitive, "nginx steps must carry zero secrets");
            }
        }
    }

    #[test]
    fn to_provision_plan_preserves_hosts_steps_findings_and_fingerprint() {
        let config = full_production_config();
        let nginx_plan = plan_nginx(&config, ProvisionMode::Update);
        let provision = nginx_plan.to_provision_plan();

        assert_eq!(provision.schema, PROVISION_PLAN_SCHEMA);
        assert_eq!(provision.target, ProvisionTarget::Nginx);
        assert_eq!(provision.environment, nginx_plan.environment);
        assert_eq!(provision.mode, ProvisionMode::Update);
        assert_eq!(provision.fingerprint, nginx_plan.fingerprint);
        assert_eq!(provision.hosts, nginx_plan.hosts);
        assert_eq!(provision.findings, nginx_plan.findings);
        assert_eq!(provision.notes, nginx_plan.notes);
        assert_eq!(provision.step_count(), nginx_plan.step_count());
        assert!(provision.is_applicable());
    }

    #[test]
    fn handles_no_hosts_and_disabled_portals_gracefully() {
        let empty = PgctlConfig::new(Environment::Development);
        let no_hosts = plan_nginx(&empty, ProvisionMode::Fresh);
        assert!(no_hosts.has_errors());
        assert!(no_hosts
            .findings
            .iter()
            .any(|finding| finding.code == crate::storage::codes::HOST_MISSING));
        assert!(no_hosts.hosts.is_empty());

        // Fake Rails is mandatory: a disabled document is refused, yet the planner still renders
        // the mandatory Fake Rails vhost instead of silently skipping it.
        let mut disabled = full_production_config();
        disabled.services.edges.enabled = false;
        disabled.services.fake_rails.enabled = false;
        let disabled_plan = plan_nginx(&disabled, ProvisionMode::Update);
        assert!(disabled_plan.has_errors());
        assert!(!disabled_plan.hosts.is_empty());
        assert!(disabled_plan.site(NginxSiteKind::FakeRails).is_some());
        assert!(disabled_plan
            .findings
            .iter()
            .any(|finding| finding.code == "FAKE_RAILS_MANDATORY"));
    }

    #[test]
    fn certbot_vhosts_verify_the_existing_certificate_before_nginx_test() {
        let plan = plan_nginx(&full_production_config(), ProvisionMode::Update);
        assert!(plan.certbot_enabled);
        assert!(plan
            .notes
            .iter()
            .any(|note| note.contains("certbot certonly --webroot")));
        let merchant_host = plan
            .hosts
            .iter()
            .find(|host| host.id == "merchant-1")
            .expect("merchant host");
        let ids: Vec<&str> = merchant_host
            .steps
            .iter()
            .map(|step| step.id.as_str())
            .collect();
        let preflight = ids
            .iter()
            .position(|id| *id == "certbot-certificate-merchant-public")
            .expect("certificate preflight");
        let apply = ids
            .iter()
            .position(|id| *id == "apply-nginx")
            .expect("apply step");
        assert!(preflight < apply, "{ids:?}");
        let step = &merchant_host.steps[preflight];
        let StepApply::RunScript(script) = &step.apply else {
            panic!("expected a script step");
        };
        assert!(script
            .script
            .contains("/etc/letsencrypt/live/merchant.example.ly"));
        assert!(script.script.contains(ACME_WEBROOT_DIR));
    }

    #[test]
    fn admin_certbot_uses_the_public_name_the_certificate_covers() {
        let mut config = full_production_config();
        config.services.edges.admin.public_host = Some("admin.example.ly".to_owned());
        config
            .tls
            .certbot_domains
            .push("admin.example.ly".to_owned());
        let plan = plan_nginx(&config, ProvisionMode::Update);
        let admin = plan.site(NginxSiteKind::AdminLan).expect("admin site");
        assert_eq!(admin.server_name, "admin.example.ly");
        assert_eq!(admin.tls_mode, TlsMode::Certbot);
        assert_eq!(
            admin.cert_path.as_deref(),
            Some("/etc/letsencrypt/live/admin.example.ly/fullchain.pem")
        );
    }

    #[test]
    fn exposed_admin_drops_the_lan_allowlist_and_adds_the_redirect_listener() {
        let mut config = full_production_config();
        config.services.edges.admin.public_host = Some("admin.example.ly".to_owned());
        config.services.edges.admin.nginx_port = 443;
        config
            .tls
            .certbot_domains
            .push("admin.example.ly".to_owned());

        // LAN-only by default: allowlist + deny, no :80 listener.
        let lan = plan_nginx(&config, ProvisionMode::Update);
        let lan_admin = lan.site(NginxSiteKind::AdminLan).expect("admin site");
        assert!(lan_admin.lan_only);
        assert!(lan_admin.rendered_config.contains("deny all;"));
        assert!(!lan_admin.rendered_config.contains("return 308"));

        config.services.edges.admin.expose_public = true;
        config.services.edges.admin.acknowledge_public_risk = true;
        let public = plan_nginx(&config, ProvisionMode::Update);
        let admin = public.site(NginxSiteKind::AdminLan).expect("admin site");
        assert!(!admin.lan_only);
        assert_eq!(admin.http_port, 80);
        assert!(!admin.rendered_config.contains("deny all;"));
        assert!(admin
            .rendered_config
            .contains("PUBLICLY EXPOSED admin back office"));
        assert!(admin.rendered_config.contains("listen [::]:443 ssl http2;"));
        assert!(admin
            .rendered_config
            .contains("location /.well-known/acme-challenge/"));
        assert!(admin
            .rendered_config
            .contains("return 308 https://$host$request_uri;"));
    }

    #[test]
    fn no_rendered_vhost_carries_a_credential() {
        let plan = plan_nginx(&full_production_config(), ProvisionMode::Fresh);
        assert!(!plan.sites.is_empty());
        for site in &plan.sites {
            let lowered = site.rendered_config.to_ascii_lowercase();
            assert!(!lowered.contains("password"), "{}", site.config_path);
            assert!(!lowered.contains("secret"), "{}", site.config_path);
            assert!(
                !site.rendered_config.contains("{{secret:"),
                "{}",
                site.config_path
            );
        }
    }

    #[test]
    fn nginx_dirs_ensures_sites_enabled_include_in_nginx_conf() {
        let plan = plan_nginx(&full_production_config(), ProvisionMode::Update);
        let dirs_step = plan
            .hosts
            .iter()
            .flat_map(|h| h.steps.iter())
            .find(|s| s.id == "nginx-dirs")
            .expect("nginx-dirs step");
        match &dirs_step.apply {
            crate::storage::model::StepApply::RunScript(spec) => {
                assert!(spec.script.contains(NGINX_SITES_AVAILABLE_DIR));
                assert!(spec.script.contains(NGINX_SITES_ENABLED_DIR));
                assert!(spec
                    .script
                    .contains("include /etc/nginx/sites-enabled/*.conf;"));
                assert!(spec.script.contains("/etc/nginx/nginx.conf"));
            }
            other => panic!("expected RunScript step, got {other:?}"),
        }
    }
}
