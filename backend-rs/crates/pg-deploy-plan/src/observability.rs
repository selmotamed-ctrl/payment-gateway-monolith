//! Optional observability stack: Prometheus, Alertmanager, Grafana and exporters (D5-T07).
//!
//! Implements the observability provisioner described in
//! `design/14-rust-port/07_deploy_engine_v2.md` (chapter 7 §9: "Observability (optional) —
//! node_exporter on all hosts; Prometheus + Alertmanager + Grafana on a monitor node with scrape
//! configs for `METRICS_BIND` endpoints, postgres_exporter, redis_exporter; alert rules (error
//! rate, latency, outbox lag, replica lag, cert expiry < 14 d, backup age, disk)") and §13 of the
//! same chapter for the verification list. The TypeScript engine has no equivalent: `deploy/**`
//! contains no Prometheus or Grafana code, so the file layout, ports and rule set below are new and
//! are recorded as a deviation by the coordinator.
//!
//! The module is pure: it reads a [`PgctlConfig`] plus the already-planned application services and
//! returns data. Nothing here opens a socket, reads a certificate, a secret or a file, so the
//! rendered plan is deterministic and golden-comparable, and `pgctl plan --json` stays stable.
//!
//! # What is rendered
//!
//! | Component | Listener | Files | Unit |
//! | :--- | ---: | :--- | :--- |
//! | Prometheus | 9090 | `prometheus.yml`, `rules/pg-baseline.yml` | `pg-prometheus` |
//! | Alertmanager | 9093 | `alertmanager.yml` | `pg-alertmanager` |
//! | Grafana | 3000 | datasource + dashboard provider + dashboard JSON | `pg-grafana` |
//! | `node_exporter` | 9100 | — | `pg-node-exporter[-<host>]` |
//! | `postgres_exporter` | 9187 | — | `pg-postgres-exporter` |
//!
//! The five binaries are installed from pinned releases under `/opt/pg/observability/bin/` by the
//! provisioner step that consumes this plan; the units never point at a mutable checkout. Every
//! unit reproduces the sandboxing of [`crate::systemd`]: `NoNewPrivileges`, `ProtectSystem=strict`,
//! `ProtectHome`, `PrivateTmp`, an empty `CapabilityBoundingSet`, `SystemCallFilter=@system-service`
//! and `MemoryDenyWriteExecute`. Prometheus and Alertmanager write only their state directory;
//! Grafana writes its data and log directories; the exporters write nothing.
//!
//! # Metric contract
//!
//! Only `core-rs` implements Prometheus text today (`METRICS_BIND`, loopback-only, S-OPS-02:
//! `pg_core_http_requests_total`, `pg_core_http_request_duration_ms_*`,
//! `pg_core_http_responses_total{class}`, `pg_core_uptime_seconds`). The baseline money-path rules
//! define the series the core and the daemons must export for the alert set to be live:
//!
//! | Series | Meaning |
//! | :--- | :--- |
//! | `pg_ledger_checkpoint_age_seconds` | Age of the newest per-shard ledger checkpoint |
//! | `pg_outbox_pending_total` | Outbox events waiting for relay |
//! | `pg_backup_last_success_age_seconds` | Seconds since the newest successful backup |
//! | `pg_wal_archive_lag_seconds` | WAL archive lag of the primary |
//! | `pg_routes_open_breaker` | Routes whose effective health is `OPEN_BREAKER` |
//! | `pg_ledger_shard_parity_mismatch` | Shards whose balance disagrees with the journal |
//!
//! A rule whose series is not exported yet stays inactive (Prometheus evaluates no data as no
//! result), so the file is safe to ship before S-OPS-02 covers the daemons. [`ObservabilityPlan`]
//! carries a note listing every scrape target that has no `/metrics` endpoint yet. The design also
//! lists certificate expiry (needs a blackbox exporter) and replica lag (the postgres_exporter
//! replica collector); both are operator rules because neither exporter is one of the five
//! components this plan installs.
//!
//! # Secrets
//!
//! No rendered file carries a secret. The Grafana administrator password and the
//! `postgres_exporter` DSN are `secret:<name>` references in `pgctl.toml`; the plan lists them as
//! systemd `LoadCredential` files under `/etc/pg/credentials/<service>/` (root-owned 0400) and the
//! units read them from `%d` (`$CREDENTIALS_DIRECTORY`). Alertmanager renders a single `default`
//! receiver with no integration, so no webhook, SMTP password or token can leak into its config.
//!
//! ```no_run
//! use pg_deploy_config::load_toml_file;
//! use pg_deploy_plan::observability::plan_observability;
//! use pg_deploy_plan::plan;
//!
//! let Ok(config) = load_toml_file(std::path::Path::new("pgctl.toml")) else {
//!     return;
//! };
//! let desired = plan(&config);
//! let monitoring = plan_observability(&config, &desired.services);
//! println!("{}", monitoring.to_json_pretty());
//! ```

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use pg_deploy_config::model::{AlertRuleConfig, AlertSeverity, PgctlConfig};
use pg_deploy_config::{ImplKind, Role};

use crate::plan::{slug, PlannedService};

/// JSON schema id of a rendered observability plan.
pub const OBSERVABILITY_PLAN_SCHEMA: &str = "pgctl.observability-plan/v1";

/// Service account every monitor process runs as (no login shell, no home).
pub const MONITOR_USER: &str = "pgmonitor";

/// Root of the pinned observability release (`<root>/bin/<binary>`).
pub const OBSERVABILITY_ROOT: &str = "/opt/pg/observability";

/// Directory of the pinned binaries.
pub const BIN_DIR: &str = "/opt/pg/observability/bin";

/// Prometheus executable.
pub const PROMETHEUS_BIN: &str = "/opt/pg/observability/bin/prometheus";

/// Alertmanager executable.
pub const ALERTMANAGER_BIN: &str = "/opt/pg/observability/bin/alertmanager";

/// Grafana server executable.
pub const GRAFANA_BIN: &str = "/opt/pg/observability/bin/grafana-server";

/// Grafana home (dashboards shipped with the release).
pub const GRAFANA_HOME: &str = "/opt/pg/observability/share/grafana";

/// `node_exporter` executable.
pub const NODE_EXPORTER_BIN: &str = "/opt/pg/observability/bin/node_exporter";

/// `postgres_exporter` executable.
pub const POSTGRES_EXPORTER_BIN: &str = "/opt/pg/observability/bin/postgres_exporter";

/// Prometheus configuration file.
pub const PROMETHEUS_CONFIG: &str = "/etc/prometheus/prometheus.yml";

/// Prometheus rule directory.
pub const PROMETHEUS_RULES_DIR: &str = "/etc/prometheus/rules";

/// Baseline money-path rule file (rendered by this module).
pub const PROMETHEUS_BASELINE_RULES: &str = "/etc/prometheus/rules/pg-baseline.yml";

/// Prometheus TSDB directory.
pub const PROMETHEUS_DATA_DIR: &str = "/var/lib/prometheus";

/// Alertmanager configuration file.
pub const ALERTMANAGER_CONFIG: &str = "/etc/alertmanager/alertmanager.yml";

/// Alertmanager state directory.
pub const ALERTMANAGER_DATA_DIR: &str = "/var/lib/alertmanager";

/// Grafana datasource provisioning file.
pub const GRAFANA_DATASOURCE: &str = "/etc/grafana/provisioning/datasources/pg-prometheus.yml";

/// Grafana dashboard provider file.
pub const GRAFANA_DASHBOARD_PROVIDER: &str = "/etc/grafana/provisioning/dashboards/pg-provider.yml";

/// Grafana dashboard JSON.
pub const GRAFANA_DASHBOARD: &str = "/var/lib/grafana/dashboards/pg-payment-gateway.json";

/// Grafana state directory.
pub const GRAFANA_DATA_DIR: &str = "/var/lib/grafana";

/// Grafana log directory.
pub const GRAFANA_LOG_DIR: &str = "/var/log/grafana";

/// Grafana folder of the provisioned dashboard.
pub const GRAFANA_FOLDER: &str = "Payment Gateway";

/// Datasource uid referenced by the dashboard panels.
pub const GRAFANA_DATASOURCE_UID: &str = "pg-prometheus";

/// Dashboard uid.
pub const GRAFANA_DASHBOARD_UID: &str = "pg-payment-gateway";

/// Credential directory root (`/etc/pg/credentials/<service>/`).
pub const CREDENTIALS_ROOT: &str = "/etc/pg/credentials";

/// Directory of the rendered systemd units.
pub const UNIT_DIR: &str = "/etc/systemd/system";

/// Prometheus service name.
pub const PROMETHEUS_SERVICE: &str = "pg-prometheus";

/// Alertmanager service name.
pub const ALERTMANAGER_SERVICE: &str = "pg-alertmanager";

/// Grafana service name.
pub const GRAFANA_SERVICE: &str = "pg-grafana";

/// `node_exporter` service name (suffixed per host when several hosts are monitored).
pub const NODE_EXPORTER_SERVICE: &str = "pg-node-exporter";

/// `postgres_exporter` service name.
pub const POSTGRES_EXPORTER_SERVICE: &str = "pg-postgres-exporter";

/// Prometheus self-scrape job.
pub const PROMETHEUS_JOB: &str = "pg-prometheus";

/// Alertmanager self-scrape job.
pub const ALERTMANAGER_JOB: &str = "pg-alertmanager";

/// Stable plan-note codes (never a validation code; see `pg_deploy_config::problem::codes`).
pub mod codes {
    /// `observability.host` (or a component override) names no `[[hosts]]` entry.
    pub const HOST_UNMATCHED: &str = "OBSERVABILITY_HOST_UNMATCHED";
    /// The document has no host at all; the stack is planned unassigned.
    pub const NO_HOST: &str = "OBSERVABILITY_NO_HOST";
    /// A core scrape target is not reachable from the monitor node (loopback-only listener).
    pub const CORE_METRICS_LOOPBACK: &str = "OBSERVABILITY_CORE_METRICS_LOOPBACK";
    /// A planned service has no `/metrics` endpoint yet.
    pub const METRICS_ENDPOINT_MISSING: &str = "OBSERVABILITY_METRICS_ENDPOINT_MISSING";
    /// The scrape of a daemon uses the internal CA and a client certificate.
    pub const MTLS_SCRAPE: &str = "OBSERVABILITY_MTLS_SCRAPE";
    /// Redis is deployed but no `redis_exporter` is configured.
    pub const REDIS_EXPORTER_ABSENT: &str = "OBSERVABILITY_REDIS_EXPORTER_ABSENT";
    /// `pgctl firewall` does not open the observability ports yet.
    pub const FIREWALL_UNMANAGED: &str = "OBSERVABILITY_FIREWALL_UNMANAGED";
    /// An inline rule reuses a baseline alert name.
    pub const ALERT_NAME_COLLISION: &str = "OBSERVABILITY_ALERT_NAME_COLLISION";
    /// Grafana has no administrator password reference.
    pub const GRAFANA_DEFAULT_PASSWORD: &str = "OBSERVABILITY_GRAFANA_DEFAULT_PASSWORD";
    /// `postgres_exporter` is enabled but the plan has no PostgreSQL primary.
    pub const NO_POSTGRES: &str = "OBSERVABILITY_NO_POSTGRES";
    /// Bootstrap binaries are not downloaded by `pgctl`.
    pub const BINARIES_UNMANAGED: &str = "OBSERVABILITY_BINARIES_UNMANAGED";
    /// A credential field is set but is not a `secret:<name>` reference.
    pub const INVALID_SECRET_REF: &str = "OBSERVABILITY_INVALID_SECRET_REF";
    /// An operator rule file is referenced but is not rendered by pgctl.
    pub const ALERT_RULES_OPERATOR: &str = "OBSERVABILITY_ALERT_RULES_OPERATOR";
}

/// A non-blocking planner finding (rendered as a [`crate::plan::PlanWarning`] by `plan()`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanNote {
    /// Stable code (see [`codes`]).
    pub code: String,
    /// Dotted TOML path or service name.
    pub path: String,
    /// Explanation.
    pub message: String,
}

impl PlanNote {
    fn new(code: &str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            path: path.into(),
            message: message.into(),
        }
    }
}

/// A host resolved from `[[hosts]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HostRef {
    /// Node id.
    pub name: String,
    /// SSH address.
    pub address: String,
    /// LAN address peers use (falls back to `address`).
    pub private_ip: String,
}

impl HostRef {
    /// The address a listener binds and a peer scrapes.
    #[must_use]
    pub fn bind_address(&self) -> &str {
        if self.private_ip.trim().is_empty() {
            &self.address
        } else {
            &self.private_ip
        }
    }

    /// The placeholder used when the document has no matching host.
    #[must_use]
    pub fn unassigned() -> Self {
        Self {
            name: "unassigned".to_owned(),
            address: "127.0.0.1".to_owned(),
            private_ip: "127.0.0.1".to_owned(),
        }
    }
}

/// Where a `LoadCredential` file comes from (the executor reads the bytes from here).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CredentialSource {
    /// The internal CA certificate (`internal-ca.crt`).
    InternalCa,
    /// A `prometheus` client leaf signed by the internal CA.
    PrometheusClientCert,
    /// The private key of the `prometheus` client leaf.
    PrometheusClientKey,
    /// The Grafana administrator password, read from the secret store.
    GrafanaAdminPassword,
    /// The `postgres_exporter` DSN, read from the secret store.
    PostgresDsn,
}

impl CredentialSource {
    /// Stable label of the source.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InternalCa => "internal-ca",
            Self::PrometheusClientCert => "prometheus-client-cert",
            Self::PrometheusClientKey => "prometheus-client-key",
            Self::GrafanaAdminPassword => "grafana-admin-password",
            Self::PostgresDsn => "postgres-dsn",
        }
    }
}

/// One `LoadCredential` file the install step must place on a monitor host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CredentialFile {
    /// Service that reads it (`pg-prometheus`, ...).
    pub service: String,
    /// Credential id inside the unit (`tls-ca`, `admin-password`, ...).
    pub id: String,
    /// Absolute remote path.
    pub path: String,
    /// File mode; always `0o400`.
    pub mode: u32,
    /// Where the executor reads the bytes.
    pub source: CredentialSource,
}

/// One service the stack adds to the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ObservabilityService {
    /// Service name (`pg-prometheus`, `pg-node-exporter-core-1`, ...).
    pub name: String,
    /// Host name it runs on (`unassigned` when the document has none).
    pub host: String,
    /// Listener port.
    pub port: u16,
    /// systemd unit name.
    pub unit: String,
    /// Component role (`prometheus`, `alertmanager`, `grafana`, `node-exporter`, `postgres-exporter`).
    pub role: String,
}

/// One rendered configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigFile {
    /// Absolute path on the monitor host.
    pub path: String,
    /// File mode (`0o644`; no file carries a secret).
    pub mode: u32,
    /// File content.
    pub content: String,
}

/// One rendered systemd unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnitFile {
    /// Unit name without `.service`.
    pub name: String,
    /// Absolute unit path.
    pub path: String,
    /// Unit content.
    pub content: String,
}

/// One scrape target of a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScrapeTarget {
    /// `address:port` (IPv6 bracketed).
    pub address: String,
    /// Static labels, sorted by key.
    pub labels: BTreeMap<String, String>,
}

/// One Prometheus scrape job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScrapeJob {
    /// `job_name`.
    pub job: String,
    /// `http` or `https`.
    pub scheme: String,
    /// `metrics_path`.
    pub metrics_path: String,
    /// Targets, sorted by address.
    pub targets: Vec<ScrapeTarget>,
    /// True when the scrape presents the `prometheus` client certificate.
    pub client_certificate: bool,
}

/// One alert rule of the rendered set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertRule {
    /// Alert name.
    pub name: String,
    /// PromQL expression.
    pub expr: String,
    /// `for:` in seconds.
    pub for_seconds: u32,
    /// Severity label.
    pub severity: AlertSeverity,
    /// One-line summary.
    pub summary: String,
    /// True for the shipped money-path set, false for an operator rule.
    pub baseline: bool,
}

/// One inbound port the stack needs (the firewall module does not consume it yet; see
/// [`codes::FIREWALL_UNMANAGED`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PortRule {
    /// Listener port.
    pub port: u16,
    /// Source CIDRs; empty means any source (never used here).
    pub from: Vec<String>,
    /// Why the rule exists.
    pub comment: String,
}

/// The complete observability plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ObservabilityPlan {
    /// JSON schema id.
    pub schema: String,
    /// False when `[observability] enabled = false` (every other field is then empty).
    pub enabled: bool,
    /// Monitor node name, when resolved.
    pub monitor_host: Option<String>,
    /// Services to add to the deployment plan.
    pub services: Vec<ObservabilityService>,
    /// Configuration files, sorted by path.
    pub files: Vec<ConfigFile>,
    /// systemd units, sorted by name.
    pub units: Vec<UnitFile>,
    /// `LoadCredential` files, sorted by service then id.
    pub credentials: Vec<CredentialFile>,
    /// Scrape jobs, sorted by job name.
    pub scrape_jobs: Vec<ScrapeJob>,
    /// Baseline rules followed by operator rules.
    pub alert_rules: Vec<AlertRule>,
    /// Required inbound ports, sorted by port.
    pub firewall_rules: Vec<PortRule>,
    /// Non-blocking planner findings, sorted by code then message.
    pub notes: Vec<PlanNote>,
}

impl ObservabilityPlan {
    /// The plan of a disabled stack: nothing is rendered and nothing is added.
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            schema: OBSERVABILITY_PLAN_SCHEMA.to_owned(),
            enabled: false,
            monitor_host: None,
            services: Vec::new(),
            files: Vec::new(),
            units: Vec::new(),
            credentials: Vec::new(),
            scrape_jobs: Vec::new(),
            alert_rules: Vec::new(),
            firewall_rules: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// Look a service up by name.
    #[must_use]
    pub fn service(&self, name: &str) -> Option<&ObservabilityService> {
        self.services.iter().find(|service| service.name == name)
    }

    /// Look a rendered file up by path.
    #[must_use]
    pub fn file(&self, path: &str) -> Option<&ConfigFile> {
        self.files.iter().find(|file| file.path == path)
    }

    /// Look a unit up by name.
    #[must_use]
    pub fn unit(&self, name: &str) -> Option<&UnitFile> {
        self.units.iter().find(|unit| unit.name == name)
    }

    /// Look a scrape job up by name.
    #[must_use]
    pub fn scrape_job(&self, job: &str) -> Option<&ScrapeJob> {
        self.scrape_jobs
            .iter()
            .find(|candidate| candidate.job == job)
    }

    /// The plan as pretty JSON, for `pgctl plan --json` consumers and a future provision target.
    #[must_use]
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "null".to_owned())
    }

    /// One line per component, for the human plan output.
    #[must_use]
    pub fn summary_lines(&self) -> Vec<String> {
        if !self.enabled {
            return vec!["observability: disabled".to_owned()];
        }
        let mut lines = vec![format!(
            "observability: enabled on {}",
            self.monitor_host.as_deref().unwrap_or("unassigned")
        )];
        for service in &self.services {
            lines.push(format!(
                "  {:<24} {}:{} ({})",
                service.name, service.host, service.port, service.role
            ));
        }
        lines.push(format!(
            "  {} scrape job(s), {} alert rule(s), {} file(s), {} unit(s)",
            self.scrape_jobs.len(),
            self.alert_rules.len(),
            self.files.len(),
            self.units.len()
        ));
        for note in &self.notes {
            lines.push(format!("  note {}: {}", note.code, note.message));
        }
        lines
    }
}

/// Prometheus placement and tuning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrometheusSettings {
    /// Monitor host.
    pub host: HostRef,
    /// Listener (9090).
    pub port: u16,
    /// TSDB retention.
    pub retention: String,
    /// `global.scrape_interval`.
    pub scrape_interval_seconds: u32,
    /// `global.evaluation_interval`.
    pub evaluation_interval_seconds: u32,
    /// Metrics port of a live `core-rs` (`METRICS_BIND`).
    pub core_metrics_port: u16,
}

/// Alertmanager placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertmanagerSettings {
    /// Monitor host.
    pub host: HostRef,
    /// Listener (9093).
    pub port: u16,
}

/// Grafana placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GrafanaSettings {
    /// Monitor host.
    pub host: HostRef,
    /// Listener (3000).
    pub port: u16,
    /// Administrator account.
    pub admin_user: String,
    /// True when a password reference is configured (the value is never carried).
    pub admin_password_set: bool,
}

/// `node_exporter` placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodeExporterSettings {
    /// Whether it is deployed.
    pub enabled: bool,
    /// Listener (9100).
    pub port: u16,
    /// Hosts it runs on, in document order.
    pub hosts: Vec<HostRef>,
}

/// `postgres_exporter` placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PostgresExporterSettings {
    /// Whether it is deployed.
    pub enabled: bool,
    /// Host it runs on.
    pub host: HostRef,
    /// Listener (9187).
    pub port: u16,
    /// True when a DSN reference is configured (the value is never carried).
    pub data_source_set: bool,
}

/// `redis_exporter` scrape target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RedisExporterSettings {
    /// Host it runs on.
    pub host: HostRef,
    /// Listener (9121).
    pub port: u16,
}

/// Resolved settings: the raw `[observability]` table with every host matched to `[[hosts]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ObservabilitySettings {
    /// Whether the stack is enabled.
    pub enabled: bool,
    /// `deployment.name` (external label).
    pub deployment: String,
    /// `deployment.environment` (external label).
    pub environment: String,
    /// Monitor node, when resolved.
    pub monitor: Option<HostRef>,
    /// Prometheus.
    pub prometheus: PrometheusSettings,
    /// Alertmanager.
    pub alertmanager: AlertmanagerSettings,
    /// Grafana.
    pub grafana: GrafanaSettings,
    /// `node_exporter`.
    pub node_exporter: NodeExporterSettings,
    /// `postgres_exporter`.
    pub postgres_exporter: PostgresExporterSettings,
    /// `redis_exporter`, when enabled.
    pub redis_exporter: Option<RedisExporterSettings>,
    /// Operator rule file (a `rule_files` entry), when configured.
    pub alert_rules_path: Option<String>,
    /// Operator rules, in document order.
    pub extra_rules: Vec<AlertRule>,
    /// Derived scrape jobs.
    pub scrape_jobs: Vec<ScrapeJob>,
    /// Planner notes.
    pub notes: Vec<PlanNote>,
}

impl ObservabilitySettings {
    /// Resolve the settings of a document.
    ///
    /// `planned` is the application plan built so far (storage, core, edges, Fake Rails, object
    /// storage, backup). Observability entries in it are ignored, so passing the services of a
    /// complete [`crate::plan::plan`] is idempotent.
    #[must_use]
    pub fn resolve(config: &PgctlConfig, planned: &[PlannedService]) -> Self {
        let observability = &config.observability;
        let mut notes = Vec::new();
        if !observability.enabled {
            return Self::inactive(config);
        }

        let monitor = match observability.host.as_deref() {
            Some(value) if !value.trim().is_empty() => match resolve_host(config, value.trim()) {
                Some(host) => Some(host),
                None => {
                    notes.push(PlanNote::new(
                            codes::HOST_UNMATCHED,
                            "observability.host",
                            format!(
                                "\"{value}\" matches no [[hosts]] entry; the stack is planned on the first host"
                            ),
                        ));
                    config.hosts.first().map(host_ref)
                }
            },
            _ => {
                notes.push(PlanNote::new(
                    codes::NO_HOST,
                    "observability.host",
                    "no monitor node is configured; the stack is planned on the first host",
                ));
                config.hosts.first().map(host_ref)
            }
        };
        if monitor.is_none() {
            notes.push(PlanNote::new(
                codes::NO_HOST,
                "observability.host",
                "the document has no hosts; every monitor service is unassigned",
            ));
        }

        let prometheus = PrometheusSettings {
            host: resolve_override(
                config,
                observability.prometheus.host.as_deref(),
                &monitor,
                &mut notes,
            ),
            port: observability.prometheus.port,
            retention: observability.prometheus.retention.clone(),
            scrape_interval_seconds: observability.prometheus.scrape_interval_seconds,
            evaluation_interval_seconds: observability.prometheus.evaluation_interval_seconds,
            core_metrics_port: observability.prometheus.core_metrics_port,
        };
        let alertmanager = AlertmanagerSettings {
            host: resolve_override(
                config,
                observability.alertmanager.host.as_deref(),
                &monitor,
                &mut notes,
            ),
            port: observability.alertmanager.port,
        };
        let grafana = GrafanaSettings {
            host: resolve_override(
                config,
                observability.grafana.host.as_deref(),
                &monitor,
                &mut notes,
            ),
            port: observability.grafana.port,
            admin_user: observability.grafana.admin_user.clone(),
            admin_password_set: observability.grafana.admin_password.is_some(),
        };
        if !grafana.admin_password_set {
            notes.push(PlanNote::new(
                codes::GRAFANA_DEFAULT_PASSWORD,
                "observability.grafana.admin_password",
                "no password reference: Grafana starts with its built-in default administrator account",
            ));
        } else if let Some(reference) = observability.grafana.admin_password.as_deref() {
            if !reference.trim().starts_with("secret:") {
                notes.push(PlanNote::new(
                    codes::INVALID_SECRET_REF,
                    "observability.grafana.admin_password",
                    "must be a secret:<name> reference; a literal password never belongs in pgctl.toml or a plan",
                ));
            }
        }
        if let Some(reference) = observability.postgres_exporter.data_source.as_deref() {
            if !reference.trim().starts_with("secret:") {
                notes.push(PlanNote::new(
                    codes::INVALID_SECRET_REF,
                    "observability.postgres_exporter.data_source",
                    "must be a secret:<name> reference; a literal DSN never belongs in pgctl.toml or a plan",
                ));
            }
        }

        let node_exporter = NodeExporterSettings {
            enabled: observability.node_exporter.enabled,
            port: observability.node_exporter.port,
            hosts: if observability.node_exporter.enabled {
                node_exporter_hosts(config, &observability.node_exporter.hosts, &mut notes)
            } else {
                Vec::new()
            },
        };

        let postgres_exporter = PostgresExporterSettings {
            enabled: observability.postgres_exporter.enabled,
            host: postgres_exporter_host(
                config,
                planned,
                &observability.postgres_exporter.host,
                &monitor,
                &mut notes,
            ),
            port: observability.postgres_exporter.port,
            data_source_set: observability.postgres_exporter.data_source.is_some(),
        };

        let redis_exporter = if observability.redis_exporter.enabled {
            Some(RedisExporterSettings {
                host: redis_exporter_host(
                    config,
                    planned,
                    &observability.redis_exporter.host,
                    &monitor,
                    &mut notes,
                ),
                port: observability.redis_exporter.port,
            })
        } else if config.redis.enabled {
            notes.push(PlanNote::new(
                codes::REDIS_EXPORTER_ABSENT,
                "observability.redis_exporter",
                "redis is deployed but no redis_exporter is configured; core /metrics still reports pool latency",
            ));
            None
        } else {
            None
        };

        let extra_rules = observability
            .alert_rules
            .iter()
            .map(operator_rule)
            .collect::<Vec<_>>();
        let baseline = baseline_alert_rules();
        let baseline_names: BTreeSet<&str> =
            baseline.iter().map(|rule| rule.name.as_str()).collect();
        for rule in &extra_rules {
            if baseline_names.contains(rule.name.as_str()) {
                notes.push(PlanNote::new(
                    codes::ALERT_NAME_COLLISION,
                    format!("observability.alert_rules.{}", rule.name),
                    format!(
                        "\"{}\" also names a baseline rule; both are rendered in separate groups",
                        rule.name
                    ),
                ));
            }
        }

        let scrape_jobs = build_scrape_jobs(
            config,
            planned,
            &prometheus,
            &alertmanager,
            &node_exporter,
            &postgres_exporter,
            redis_exporter.as_ref(),
            &mut notes,
        );

        notes.push(PlanNote::new(
            codes::FIREWALL_UNMANAGED,
            "observability",
            "pgctl firewall does not open the observability ports yet; allow the ports listed in firewall_rules from the LAN before enabling the stack on a live host",
        ));
        notes.push(PlanNote::new(
            codes::BINARIES_UNMANAGED,
            "observability",
            format!(
                "pinned binaries under {BIN_DIR} are not downloaded by pgctl; a fresh apply verifies them and fails with the missing path"
            ),
        ));
        if observability.alert_rules_path.is_some() {
            notes.push(PlanNote::new(
                codes::ALERT_RULES_OPERATOR,
                "observability.alert_rules_path",
                "the operator rule file is not rendered by pgctl; it must exist on the monitor host or Prometheus refuses to start",
            ));
        }

        let mut settings = Self {
            enabled: true,
            deployment: config.deployment.name.clone(),
            environment: config.deployment.environment.as_str().to_owned(),
            monitor,
            prometheus,
            alertmanager,
            grafana,
            node_exporter,
            postgres_exporter,
            redis_exporter,
            alert_rules_path: observability.alert_rules_path.clone(),
            extra_rules,
            scrape_jobs,
            notes,
        };
        settings
            .scrape_jobs
            .sort_by(|left, right| left.job.cmp(&right.job));
        settings.notes.sort_by(|left, right| {
            (
                left.code.as_str(),
                left.path.as_str(),
                left.message.as_str(),
            )
                .cmp(&(
                    right.code.as_str(),
                    right.path.as_str(),
                    right.message.as_str(),
                ))
        });
        settings.notes.dedup();
        settings
    }

    fn inactive(config: &PgctlConfig) -> Self {
        let host = HostRef::unassigned();
        Self {
            enabled: false,
            deployment: config.deployment.name.clone(),
            environment: config.deployment.environment.as_str().to_owned(),
            monitor: None,
            prometheus: PrometheusSettings {
                host: host.clone(),
                port: config.observability.prometheus.port,
                retention: config.observability.prometheus.retention.clone(),
                scrape_interval_seconds: config.observability.prometheus.scrape_interval_seconds,
                evaluation_interval_seconds: config
                    .observability
                    .prometheus
                    .evaluation_interval_seconds,
                core_metrics_port: config.observability.prometheus.core_metrics_port,
            },
            alertmanager: AlertmanagerSettings {
                host: host.clone(),
                port: config.observability.alertmanager.port,
            },
            grafana: GrafanaSettings {
                host: host.clone(),
                port: config.observability.grafana.port,
                admin_user: config.observability.grafana.admin_user.clone(),
                admin_password_set: false,
            },
            node_exporter: NodeExporterSettings {
                enabled: false,
                port: config.observability.node_exporter.port,
                hosts: Vec::new(),
            },
            postgres_exporter: PostgresExporterSettings {
                enabled: false,
                host,
                port: config.observability.postgres_exporter.port,
                data_source_set: false,
            },
            redis_exporter: None,
            alert_rules_path: None,
            extra_rules: Vec::new(),
            scrape_jobs: Vec::new(),
            notes: Vec::new(),
        }
    }
}

/// Plan the observability stack of a document.
///
/// `planned` is the application plan (see [`ObservabilitySettings::resolve`]). A disabled stack
/// returns [`ObservabilityPlan::disabled`] and adds nothing to the deployment.
#[must_use]
pub fn plan_observability(config: &PgctlConfig, planned: &[PlannedService]) -> ObservabilityPlan {
    let settings = ObservabilitySettings::resolve(config, planned);
    if !settings.enabled {
        return ObservabilityPlan::disabled();
    }

    let mut services = vec![
        observability_service(
            PROMETHEUS_SERVICE,
            &settings.prometheus.host,
            settings.prometheus.port,
            "prometheus",
        ),
        observability_service(
            ALERTMANAGER_SERVICE,
            &settings.alertmanager.host,
            settings.alertmanager.port,
            "alertmanager",
        ),
        observability_service(
            GRAFANA_SERVICE,
            &settings.grafana.host,
            settings.grafana.port,
            "grafana",
        ),
    ];
    let node_hosts = &settings.node_exporter.hosts;
    for host in node_hosts {
        let name = if node_hosts.len() > 1 {
            format!("{NODE_EXPORTER_SERVICE}-{}", slug(&host.name))
        } else {
            NODE_EXPORTER_SERVICE.to_owned()
        };
        services.push(observability_service(
            &name,
            host,
            settings.node_exporter.port,
            "node-exporter",
        ));
    }
    if settings.postgres_exporter.enabled {
        services.push(observability_service(
            POSTGRES_EXPORTER_SERVICE,
            &settings.postgres_exporter.host,
            settings.postgres_exporter.port,
            "postgres-exporter",
        ));
    }
    services.sort_by(|left, right| left.name.cmp(&right.name));

    let mut files = vec![
        ConfigFile {
            path: PROMETHEUS_CONFIG.to_owned(),
            mode: 0o644,
            content: render_prometheus_config(&settings),
        },
        ConfigFile {
            path: PROMETHEUS_BASELINE_RULES.to_owned(),
            mode: 0o644,
            content: render_alert_rules(&settings),
        },
        ConfigFile {
            path: ALERTMANAGER_CONFIG.to_owned(),
            mode: 0o644,
            content: render_alertmanager_config(&settings),
        },
        ConfigFile {
            path: GRAFANA_DATASOURCE.to_owned(),
            mode: 0o644,
            content: render_grafana_datasource(&settings),
        },
        ConfigFile {
            path: GRAFANA_DASHBOARD_PROVIDER.to_owned(),
            mode: 0o644,
            content: render_grafana_provider(&settings),
        },
        ConfigFile {
            path: GRAFANA_DASHBOARD.to_owned(),
            mode: 0o644,
            content: render_grafana_dashboard(&settings),
        },
    ];
    files.sort_by(|left, right| left.path.cmp(&right.path));

    let mut units = render_units(&settings);
    units.sort_by(|left, right| left.name.cmp(&right.name));

    let mut credentials = credential_placements(&settings);
    credentials.sort_by(|left, right| {
        (left.service.as_str(), left.id.as_str()).cmp(&(right.service.as_str(), right.id.as_str()))
    });

    let mut alert_rules = baseline_alert_rules();
    alert_rules.extend(settings.extra_rules.iter().cloned());

    let mut firewall_rules = firewall_rules(config, &settings);
    firewall_rules.sort_by_key(|rule| rule.port);

    ObservabilityPlan {
        schema: OBSERVABILITY_PLAN_SCHEMA.to_owned(),
        enabled: true,
        monitor_host: settings.monitor.as_ref().map(|host| host.name.clone()),
        services,
        files,
        units,
        credentials,
        scrape_jobs: settings.scrape_jobs.clone(),
        alert_rules,
        firewall_rules,
        notes: settings.notes.clone(),
    }
}

fn observability_service(
    name: &str,
    host: &HostRef,
    port: u16,
    role: &str,
) -> ObservabilityService {
    ObservabilityService {
        name: name.to_owned(),
        host: host.name.clone(),
        port,
        unit: name.to_owned(),
        role: role.to_owned(),
    }
}

// --- host resolution ---------------------------------------------------------------------------

fn host_ref(host: &pg_deploy_config::Host) -> HostRef {
    HostRef {
        name: host.name.clone(),
        address: host.address.clone(),
        private_ip: if host.private_ip.trim().is_empty() {
            host.address.clone()
        } else {
            host.private_ip.clone()
        },
    }
}

/// Match a name, address or private IP against `[[hosts]]`.
fn resolve_host(config: &PgctlConfig, value: &str) -> Option<HostRef> {
    config
        .hosts
        .iter()
        .find(|host| host.name == value || host.address == value || host.private_ip == value)
        .map(host_ref)
}

fn host_by_name(config: &PgctlConfig, name: &str) -> HostRef {
    config
        .hosts
        .iter()
        .find(|host| host.name == name)
        .map(host_ref)
        .unwrap_or_else(|| HostRef {
            name: name.to_owned(),
            address: name.to_owned(),
            private_ip: name.to_owned(),
        })
}

fn resolve_override(
    config: &PgctlConfig,
    value: Option<&str>,
    fallback: &Option<HostRef>,
    notes: &mut Vec<PlanNote>,
) -> HostRef {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return fallback.clone().unwrap_or_else(HostRef::unassigned);
    };
    match resolve_host(config, value) {
        Some(host) => host,
        None => {
            notes.push(PlanNote::new(
                codes::HOST_UNMATCHED,
                "observability",
                format!(
                    "\"{value}\" matches no [[hosts]] entry; the component uses the monitor node"
                ),
            ));
            fallback.clone().unwrap_or_else(HostRef::unassigned)
        }
    }
}

fn node_exporter_hosts(
    config: &PgctlConfig,
    wanted: &[String],
    notes: &mut Vec<PlanNote>,
) -> Vec<HostRef> {
    if wanted.is_empty() {
        return config.hosts.iter().map(host_ref).collect();
    }
    let mut hosts = Vec::new();
    for value in wanted {
        match resolve_host(config, value.trim()) {
            Some(host) => {
                if !hosts
                    .iter()
                    .any(|candidate: &HostRef| candidate.name == host.name)
                {
                    hosts.push(host);
                }
            }
            None => notes.push(PlanNote::new(
                codes::HOST_UNMATCHED,
                "observability.node_exporter.hosts",
                format!(
                    "\"{}\" matches no [[hosts]] entry and is not monitored",
                    value.trim()
                ),
            )),
        }
    }
    hosts
}

fn postgres_exporter_host(
    config: &PgctlConfig,
    planned: &[PlannedService],
    override_host: &Option<String>,
    monitor: &Option<HostRef>,
    notes: &mut Vec<PlanNote>,
) -> HostRef {
    if let Some(value) = override_host
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return resolve_host(config, value).unwrap_or_else(|| {
            notes.push(PlanNote::new(
                codes::HOST_UNMATCHED,
                "observability.postgres_exporter.host",
                format!("\"{value}\" matches no [[hosts]] entry; the exporter follows the primary"),
            ));
            HostRef::unassigned()
        });
    }
    if let Some(service) = planned
        .iter()
        .find(|service| service.name == "pg-postgres-primary")
    {
        return host_by_name(config, &service.host);
    }
    if let Some(host) = config.first_host_with_role(Role::PgPrimary) {
        return host_ref(host);
    }
    notes.push(PlanNote::new(
        codes::NO_POSTGRES,
        "observability.postgres_exporter",
        "the plan has no PostgreSQL primary; the exporter runs on the monitor node",
    ));
    monitor.clone().unwrap_or_else(HostRef::unassigned)
}

fn redis_exporter_host(
    config: &PgctlConfig,
    planned: &[PlannedService],
    override_host: &Option<String>,
    monitor: &Option<HostRef>,
    notes: &mut Vec<PlanNote>,
) -> HostRef {
    if let Some(value) = override_host
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return resolve_host(config, value).unwrap_or_else(|| {
            notes.push(PlanNote::new(
                codes::HOST_UNMATCHED,
                "observability.redis_exporter.host",
                format!("\"{value}\" matches no [[hosts]] entry; the exporter follows Redis"),
            ));
            HostRef::unassigned()
        });
    }
    if let Some(service) = planned
        .iter()
        .find(|service| service.name.starts_with("pg-redis"))
    {
        return host_by_name(config, &service.host);
    }
    if let Some(host) = config
        .redis
        .host
        .as_deref()
        .and_then(|value| resolve_host(config, value))
    {
        return host;
    }
    monitor.clone().unwrap_or_else(HostRef::unassigned)
}

// --- scrape topology ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn build_scrape_jobs(
    config: &PgctlConfig,
    planned: &[PlannedService],
    prometheus: &PrometheusSettings,
    alertmanager: &AlertmanagerSettings,
    node_exporter: &NodeExporterSettings,
    postgres_exporter: &PostgresExporterSettings,
    redis_exporter: Option<&RedisExporterSettings>,
    notes: &mut Vec<PlanNote>,
) -> Vec<ScrapeJob> {
    let mut jobs = Vec::new();

    // Core: only the Rust implementation serves `/metrics` (S-OPS-02). A live and a sandbox core
    // on the same host cannot share one metrics port, so the sandbox uses the next port.
    let mut core_targets = Vec::new();
    let mut sandbox_targets = Vec::new();
    for service in planned {
        if service.impl_ != ImplKind::Rs {
            continue;
        }
        let (targets, port) = if service.name.starts_with("pg-core-sandbox") {
            (
                &mut sandbox_targets,
                crate::metrics::metrics_port(prometheus.core_metrics_port, "pg-core-sandbox")
                    .unwrap_or_else(|| prometheus.core_metrics_port.saturating_add(1)),
            )
        } else if service.name.starts_with("pg-core-back") {
            (
                &mut core_targets,
                crate::metrics::metrics_port(prometheus.core_metrics_port, "pg-core-back")
                    .unwrap_or(prometheus.core_metrics_port),
            )
        } else {
            continue;
        };
        let Some(mut target) = app_target(config, service, port, "service") else {
            continue;
        };
        target.labels.insert(
            "plane".to_owned(),
            if service.name.starts_with("pg-core-sandbox") {
                "sandbox".to_owned()
            } else {
                "live".to_owned()
            },
        );
        targets.push(target);
    }
    if !core_targets.is_empty() || !sandbox_targets.is_empty() {
        if core_targets
            .iter()
            .chain(sandbox_targets.iter())
            .any(|target| !target.address.starts_with("127.0.0.1:"))
        {
            notes.push(PlanNote::new(
                codes::CORE_METRICS_LOOPBACK,
                "observability.prometheus",
                format!(
                    "core-rs binds METRICS_BIND on loopback only (S-OPS-02); a monitor node other than the core host needs an SSH tunnel or a core change before these targets can be scraped (live port {}, sandbox {})",
                    prometheus.core_metrics_port,
                    prometheus.core_metrics_port.saturating_add(1)
                ),
            ));
        }
        if !core_targets.is_empty() {
            jobs.push(scrape_job("pg-core", core_targets, false));
        }
        if !sandbox_targets.is_empty() {
            jobs.push(scrape_job("pg-core-sandbox", sandbox_targets, false));
        }
    }

    for (job, prefix) in [
        ("pg-admin", "pg-admin-back"),
        ("pg-merchant", "pg-merchant-back"),
        ("pg-checkout", "pg-checkout-back"),
        ("pg-fake-rails", "pg-fake-rails-back"),
        ("pg-backup", "pg-backup-daemon"),
        ("pg-object-storage", "pg-object-storage-daemon"),
    ] {
        let targets = metrics_targets(config, planned, prefix);
        if targets.is_empty() {
            continue;
        }
        // Every one of these binaries serves Prometheus text on its own loopback
        // `METRICS_BIND` socket (`pgctl` sets it when this stack is enabled), never on the
        // service listener, so the scrape is plain HTTP at the mapped port.
        jobs.push(scrape_job(job, targets, false));
    }
    if planned.iter().any(|service| {
        service.impl_ == ImplKind::Rs
            && crate::metrics::service_implements_metrics(&service.name)
            && !service.name.starts_with("pg-core")
            && service.host != prometheus.host.name
    }) {
        notes.push(PlanNote::new(
            codes::CORE_METRICS_LOOPBACK,
            "observability.prometheus",
            "the Rust metrics listeners bind loopback only (S-OPS-02); a monitor node other than the service host needs an SSH tunnel or a service change before these targets can be scraped",
        ));
    }

    if postgres_exporter.enabled {
        jobs.push(scrape_job(
            "pg-postgres",
            vec![exporter_target(
                &postgres_exporter.host,
                postgres_exporter.port,
                POSTGRES_EXPORTER_SERVICE,
            )],
            false,
        ));
    }
    if let Some(redis) = redis_exporter {
        jobs.push(scrape_job(
            "pg-redis",
            vec![exporter_target(&redis.host, redis.port, "redis-exporter")],
            false,
        ));
    }
    if node_exporter.enabled && !node_exporter.hosts.is_empty() {
        let targets = node_exporter
            .hosts
            .iter()
            .map(|host| ScrapeTarget {
                address: endpoint(host, node_exporter.port),
                labels: BTreeMap::from([("service".to_owned(), NODE_EXPORTER_SERVICE.to_owned())]),
            })
            .collect();
        jobs.push(scrape_job("pg-node", targets, false));
    }
    jobs.push(scrape_job(
        PROMETHEUS_JOB,
        vec![exporter_target(
            &prometheus.host,
            prometheus.port,
            PROMETHEUS_SERVICE,
        )],
        false,
    ));
    jobs.push(scrape_job(
        ALERTMANAGER_JOB,
        vec![exporter_target(
            &alertmanager.host,
            alertmanager.port,
            ALERTMANAGER_SERVICE,
        )],
        false,
    ));

    jobs
}

/// Targets of every planned Rust service whose name starts with `prefix`, at its mapped
/// `METRICS_BIND` port (nginx sites and TypeScript services are excluded).
fn metrics_targets(
    config: &PgctlConfig,
    planned: &[PlannedService],
    prefix: &str,
) -> Vec<ScrapeTarget> {
    let mut targets = Vec::new();
    for service in planned {
        if !service.name.starts_with(prefix) || service.name.ends_with("-nginx") {
            continue;
        }
        if service.impl_ != ImplKind::Rs {
            continue;
        }
        let Some(port) = crate::metrics::metrics_port(
            config.observability.prometheus.core_metrics_port,
            &service.name,
        ) else {
            continue;
        };
        if let Some(target) = app_target(config, service, port, "service") {
            targets.push(target);
        }
    }
    targets.sort_by(|left, right| left.address.cmp(&right.address));
    targets.dedup_by(|left, right| left.address == right.address);
    targets
}

/// `address:port` of a planned service, with a `service`-style label.
fn app_target(
    config: &PgctlConfig,
    service: &PlannedService,
    port: u16,
    label: &str,
) -> Option<ScrapeTarget> {
    if service.host == "unassigned" || service.host.trim().is_empty() {
        return None;
    }
    let host = host_by_name(config, &service.host);
    Some(ScrapeTarget {
        address: endpoint(&host, port),
        labels: BTreeMap::from([(label.to_owned(), service.name.clone())]),
    })
}

fn exporter_target(host: &HostRef, port: u16, service: &str) -> ScrapeTarget {
    ScrapeTarget {
        address: endpoint(host, port),
        labels: BTreeMap::from([("service".to_owned(), service.to_owned())]),
    }
}

fn scrape_job(job: &str, mut targets: Vec<ScrapeTarget>, client_certificate: bool) -> ScrapeJob {
    targets.sort_by(|left, right| left.address.cmp(&right.address));
    let scheme = if client_certificate { "https" } else { "http" };
    ScrapeJob {
        job: job.to_owned(),
        scheme: scheme.to_owned(),
        metrics_path: "/metrics".to_owned(),
        targets,
        client_certificate,
    }
}

/// `address:port` with IPv6 brackets.
fn endpoint(host: &HostRef, port: u16) -> String {
    let address = host.bind_address();
    if address.contains(':') && !address.starts_with('[') {
        format!("[{address}]:{port}")
    } else {
        format!("{address}:{port}")
    }
}

// --- renderers ---------------------------------------------------------------------------------

/// Render `prometheus.yml` for the resolved settings.
#[must_use]
pub fn render_prometheus_config(settings: &ObservabilitySettings) -> String {
    let mut text = String::from("# managed by pgctl, do not edit\n# component: prometheus\n");
    text.push_str(&format!(
        "global:\n  scrape_interval: {}s\n  evaluation_interval: {}s\n",
        settings.prometheus.scrape_interval_seconds,
        settings.prometheus.evaluation_interval_seconds
    ));
    text.push_str("  external_labels:\n");
    text.push_str(&format!(
        "    deployment: {}\n",
        yaml_double_quote(&settings.deployment)
    ));
    text.push_str(&format!(
        "    environment: {}\n",
        yaml_double_quote(&settings.environment)
    ));
    text.push_str("rule_files:\n");
    text.push_str(&format!("  - {PROMETHEUS_BASELINE_RULES}\n"));
    if let Some(path) = &settings.alert_rules_path {
        text.push_str(&format!("  - {path}\n"));
    }
    text.push_str("alerting:\n  alertmanagers:\n    - static_configs:\n        - targets:\n");
    text.push_str(&format!(
        "            - {}\n",
        endpoint(&settings.alertmanager.host, settings.alertmanager.port)
    ));
    text.push_str("scrape_configs:\n");
    for job in &settings.scrape_jobs {
        text.push_str(&format!("  - job_name: {}\n", job.job));
        if job.scheme != "http" {
            text.push_str(&format!("    scheme: {}\n", job.scheme));
        }
        text.push_str(&format!("    metrics_path: {}\n", job.metrics_path));
        if job.client_certificate {
            text.push_str("    tls_config:\n");
            text.push_str(&format!(
                "      ca_file: {CREDENTIALS_ROOT}/{PROMETHEUS_SERVICE}/internal-ca.crt\n"
            ));
            text.push_str(&format!(
                "      cert_file: {CREDENTIALS_ROOT}/{PROMETHEUS_SERVICE}/prometheus-client.crt\n"
            ));
            text.push_str(&format!(
                "      key_file: {CREDENTIALS_ROOT}/{PROMETHEUS_SERVICE}/prometheus-client.key\n"
            ));
        }
        text.push_str("    static_configs:\n");
        for target in &job.targets {
            text.push_str(&format!(
                "      - targets:\n          - {}\n",
                target.address
            ));
            if !target.labels.is_empty() {
                text.push_str("        labels:\n");
                for (key, value) in &target.labels {
                    text.push_str(&format!("          {key}: {}\n", yaml_double_quote(value)));
                }
            }
        }
    }
    text
}

/// Render the baseline money-path rule file followed by the operator rules.
#[must_use]
pub fn render_alert_rules(settings: &ObservabilitySettings) -> String {
    let baseline = baseline_alert_rules();
    let mut text = String::from(
        "# managed by pgctl, do not edit\n\
         # component: prometheus rules (money path)\n\
         # The series below are the S-OPS-02 contract: a rule whose series is not exported yet\n\
         # stays inactive (no data). PgCoreDown uses `up`; PgCoreErrorRate uses the core counters,\n\
         # which are emitted when METRICS_BIND is set.\n\
         groups:\n  - name: pg-money-path\n    rules:\n",
    );
    for rule in &baseline {
        text.push_str(&render_rule(rule, 6));
    }
    if !settings.extra_rules.is_empty() {
        text.push_str("  - name: pg-operator\n    rules:\n");
        for rule in &settings.extra_rules {
            text.push_str(&render_rule(rule, 6));
        }
    }
    text
}

fn render_rule(rule: &AlertRule, indent: usize) -> String {
    let pad = " ".repeat(indent);
    format!(
        "{pad}- alert: {name}\n\
         {pad}  expr: {expr}\n\
         {pad}  for: {for_label}\n\
         {pad}  labels:\n\
         {pad}    severity: {severity}\n\
         {pad}  annotations:\n\
         {pad}    summary: {summary}\n",
        name = rule.name,
        expr = yaml_single_quote(&rule.expr),
        for_label = duration_label(rule.for_seconds),
        severity = rule.severity.as_str(),
        summary = yaml_single_quote(&rule.summary),
    )
}

/// Render `alertmanager.yml` with a single `default` receiver and no integration.
#[must_use]
pub fn render_alertmanager_config(_settings: &ObservabilitySettings) -> String {
    String::from(
        "# managed by pgctl, do not edit\n\
         # component: alertmanager\n\
         # The default receiver has no integration: alerts are visible in the Alertmanager UI and\n\
         # are delivered nowhere else until an operator adds a receiver. No secret is rendered.\n\
         global:\n\
         \x20 resolve_timeout: 5m\n\
         route:\n\
         \x20 receiver: default\n\
         \x20 group_by:\n\
         \x20   - alertname\n\
         \x20   - deployment\n\
         \x20 group_wait: 30s\n\
         \x20 group_interval: 5m\n\
         \x20 repeat_interval: 4h\n\
         receivers:\n\
         \x20 - name: default\n\
         inhibit_rules:\n\
         \x20 - source_matchers:\n\
         \x20     - 'severity=\"critical\"'\n\
         \x20   target_matchers:\n\
         \x20     - 'severity=\"warning\"'\n\
         \x20   equal:\n\
         \x20     - alertname\n\
         \x20     - deployment\n",
    )
}

/// Render the Grafana datasource provisioning file.
#[must_use]
pub fn render_grafana_datasource(settings: &ObservabilitySettings) -> String {
    let url = if settings.grafana.host.name == settings.prometheus.host.name {
        format!("http://127.0.0.1:{}", settings.prometheus.port)
    } else {
        format!(
            "http://{}",
            endpoint(&settings.prometheus.host, settings.prometheus.port)
        )
    };
    format!(
        "# managed by pgctl, do not edit\n\
         # component: grafana datasource\n\
         apiVersion: 1\n\
         datasources:\n\
         \x20 - name: Prometheus\n\
         \x20   uid: {GRAFANA_DATASOURCE_UID}\n\
         \x20   type: prometheus\n\
         \x20   access: proxy\n\
         \x20   url: {url}\n\
         \x20   isDefault: true\n\
         \x20   editable: false\n\
         \x20   jsonData:\n\
         \x20     timeInterval: {interval}s\n",
        interval = settings.prometheus.scrape_interval_seconds
    )
}

/// Render the Grafana dashboard provider file.
#[must_use]
pub fn render_grafana_provider(_settings: &ObservabilitySettings) -> String {
    format!(
        "# managed by pgctl, do not edit\n\
         # component: grafana dashboard provider\n\
         apiVersion: 1\n\
         providers:\n\
         \x20 - name: pg-payment-gateway\n\
         \x20   orgId: 1\n\
         \x20   folder: {GRAFANA_FOLDER}\n\
         \x20   type: file\n\
         \x20   disableDeletion: true\n\
         \x20   allowUiUpdates: false\n\
         \x20   options:\n\
         \x20     path: {GRAFANA_DATA_DIR}/dashboards\n"
    )
}

/// Render the small provisioned dashboard (money path + infrastructure).
#[must_use]
pub fn render_grafana_dashboard(settings: &ObservabilitySettings) -> String {
    let mut panels = Vec::new();
    // (title, kind, expr, unit, x, y, w, h)
    #[allow(clippy::type_complexity)]
    let specs: [(&str, &str, &str, &str, u32, u32, u32, u32); 10] = [
        (
            "Core scrape",
            "stat",
            "min(up{job=~\"pg-core.*\"})",
            "short",
            0,
            0,
            8,
            4,
        ),
        (
            "Core request rate",
            "timeseries",
            "sum by (service) (rate(pg_core_http_requests_total[5m]))",
            "reqps",
            8,
            0,
            8,
            4,
        ),
        (
            "Core 5xx ratio",
            "timeseries",
            "sum(rate(pg_core_http_responses_total{class=\"5xx\"}[5m])) / clamp_min(sum(rate(pg_core_http_responses_total[5m])), 1)",
            "percentunit",
            16,
            0,
            8,
            4,
        ),
        (
            "Ledger checkpoint age",
            "timeseries",
            "max by (instance) (pg_ledger_checkpoint_age_seconds)",
            "s",
            0,
            4,
            8,
            6,
        ),
        (
            "Outbox backlog",
            "timeseries",
            "max by (instance) (pg_outbox_pending_total)",
            "short",
            8,
            4,
            8,
            6,
        ),
        (
            "Backup age",
            "timeseries",
            "max by (target) (pg_backup_last_success_age_seconds)",
            "s",
            16,
            4,
            8,
            6,
        ),
        (
            "WAL archive lag",
            "timeseries",
            "max (pg_wal_archive_lag_seconds)",
            "s",
            0,
            10,
            8,
            6,
        ),
        (
            "Open breakers",
            "stat",
            "max (pg_routes_open_breaker)",
            "short",
            8,
            10,
            8,
            6,
        ),
        (
            "Shard parity mismatches",
            "stat",
            "max (pg_ledger_shard_parity_mismatch)",
            "short",
            16,
            10,
            8,
            6,
        ),
        (
            "Filesystem free",
            "timeseries",
            "min by (instance) (node_filesystem_avail_bytes{fstype!~\"tmpfs|overlay\"} / node_filesystem_size_bytes{fstype!~\"tmpfs|overlay\"})",
            "percentunit",
            0,
            16,
            24,
            6,
        ),
    ];
    for (id, (title, kind, expr, unit, x, y, w, h)) in (1_u32..).zip(specs) {
        panels.push(serde_json::json!({
            "id": id,
            "type": kind,
            "title": title,
            "gridPos": {"h": h, "w": w, "x": x, "y": y},
            "datasource": {"type": "prometheus", "uid": GRAFANA_DATASOURCE_UID},
            "targets": [{"refId": "A", "expr": expr, "legendFormat": "__auto"}],
            "fieldConfig": {"defaults": {"unit": unit}, "overrides": []},
            "options": {"reduceOptions": {"calcs": ["lastNotNull"], "fields": "", "values": false}},
        }));
    }
    let dashboard = serde_json::json!({
        "uid": GRAFANA_DASHBOARD_UID,
        "title": format!("Payment Gateway — money path ({})", settings.environment),
        "tags": ["pgctl", "payment-gateway"],
        "timezone": "utc",
        "schemaVersion": 39,
        "version": 1,
        "refresh": "1m",
        "editable": false,
        "time": {"from": "now-6h", "to": "now"},
        "templating": {"list": []},
        "panels": panels,
    });
    serde_json::to_string_pretty(&dashboard).unwrap_or_else(|_| "{}".to_owned())
}

/// The shipped money-path rule set, in a fixed order.
#[must_use]
pub fn baseline_alert_rules() -> Vec<AlertRule> {
    vec![
        AlertRule {
            name: "PgCoreDown".to_owned(),
            expr: "up{job=~\"pg-core.*\"} == 0".to_owned(),
            for_seconds: 120,
            severity: AlertSeverity::Critical,
            summary: "A core instance is not being scraped; payments cannot be authorised.".to_owned(),
            baseline: true,
        },
        AlertRule {
            name: "PgCoreErrorRate".to_owned(),
            expr: "sum(rate(pg_core_http_responses_total{class=\"5xx\"}[5m])) / clamp_min(sum(rate(pg_core_http_responses_total[5m])), 1) > 0.02".to_owned(),
            for_seconds: 600,
            severity: AlertSeverity::Warning,
            summary: "More than 2% of core responses are 5xx.".to_owned(),
            baseline: true,
        },
        AlertRule {
            name: "PgLedgerCheckpointStale".to_owned(),
            expr: "max by (instance) (pg_ledger_checkpoint_age_seconds) > 600".to_owned(),
            for_seconds: 300,
            severity: AlertSeverity::Critical,
            summary: "A ledger shard checkpoint has not advanced for 10 minutes.".to_owned(),
            baseline: true,
        },
        AlertRule {
            name: "PgOutboxBacklog".to_owned(),
            expr: "max by (instance) (pg_outbox_pending_total) > 1000".to_owned(),
            for_seconds: 600,
            severity: AlertSeverity::Warning,
            summary: "More than 1000 outbox events are waiting; webhooks and notifications are delayed.".to_owned(),
            baseline: true,
        },
        AlertRule {
            name: "PgBackupFailed".to_owned(),
            expr: "max by (target) (pg_backup_last_success_age_seconds) > 93600".to_owned(),
            for_seconds: 600,
            severity: AlertSeverity::Critical,
            summary: "No successful backup in 26 hours; point-in-time recovery is at risk.".to_owned(),
            baseline: true,
        },
        AlertRule {
            name: "PgWalLag".to_owned(),
            expr: "max (pg_wal_archive_lag_seconds) > 300".to_owned(),
            for_seconds: 600,
            severity: AlertSeverity::Critical,
            summary: "WAL archiving is more than 5 minutes behind.".to_owned(),
            baseline: true,
        },
        AlertRule {
            name: "PgRouteOpenBreaker".to_owned(),
            expr: "max (pg_routes_open_breaker) > 0".to_owned(),
            for_seconds: 300,
            severity: AlertSeverity::Critical,
            summary: "A gateway route is OPEN_BREAKER; that rail cannot settle.".to_owned(),
            baseline: true,
        },
        AlertRule {
            name: "PgShardParityMismatch".to_owned(),
            expr: "max (pg_ledger_shard_parity_mismatch) > 0".to_owned(),
            for_seconds: 60,
            severity: AlertSeverity::Critical,
            summary: "A ledger shard balance disagrees with the journal.".to_owned(),
            baseline: true,
        },
        AlertRule {
            name: "PgDiskSpaceLow".to_owned(),
            expr: "min by (instance) (node_filesystem_avail_bytes{fstype!~\"tmpfs|overlay\"} / node_filesystem_size_bytes{fstype!~\"tmpfs|overlay\"}) < 0.10".to_owned(),
            for_seconds: 900,
            severity: AlertSeverity::Warning,
            summary: "Less than 10% free space on a monitored filesystem.".to_owned(),
            baseline: true,
        },
    ]
}

// --- units -------------------------------------------------------------------------------------

/// Render the units of every planned component, in a fixed order.
#[must_use]
pub fn render_units(settings: &ObservabilitySettings) -> Vec<UnitFile> {
    let mut units = vec![
        prometheus_unit(settings),
        alertmanager_unit(settings),
        grafana_unit(settings),
    ];
    if settings.postgres_exporter.enabled {
        units.push(postgres_exporter_unit(settings));
    }
    for host in &settings.node_exporter.hosts {
        let name = if settings.node_exporter.hosts.len() > 1 {
            format!("{NODE_EXPORTER_SERVICE}-{}", slug(&host.name))
        } else {
            NODE_EXPORTER_SERVICE.to_owned()
        };
        units.push(node_exporter_unit(&name, host, settings.node_exporter.port));
    }
    units.sort_by(|left, right| left.name.cmp(&right.name));
    units
}

struct UnitSpec<'a> {
    name: &'a str,
    description: String,
    exec_start: String,
    exec_reload: Option<String>,
    environment: Vec<String>,
    credentials: Vec<(String, String)>,
    read_write_paths: Vec<String>,
    timeout_stop_seconds: u32,
}

fn render_unit(spec: &UnitSpec<'_>) -> String {
    let mut text = String::from("# managed by pgctl, do not edit\n");
    text.push_str(&format!(
        "# listener: {} (see ExecStart); restart on failure, {} s drain\n",
        spec.name, spec.timeout_stop_seconds
    ));
    text.push_str("[Unit]\n");
    text.push_str(&format!("Description={}\n", spec.description));
    text.push_str("After=network-online.target\n");
    text.push_str("Wants=network-online.target\n");
    text.push_str("StartLimitIntervalSec=0\n\n");
    text.push_str("[Service]\n");
    text.push_str("Type=simple\n");
    text.push_str(&format!("User={MONITOR_USER}\n"));
    text.push_str(&format!("Group={MONITOR_USER}\n"));
    for environment in &spec.environment {
        text.push_str(&format!("Environment={environment}\n"));
    }
    text.push_str(&format!("ExecStart={}\n", spec.exec_start));
    if let Some(reload) = &spec.exec_reload {
        text.push_str(&format!("ExecReload={reload}\n"));
    }
    text.push_str("Restart=always\n");
    text.push_str("RestartSec=3\n");
    text.push_str(&format!("TimeoutStopSec={}\n", spec.timeout_stop_seconds));
    text.push_str("LimitNOFILE=1048576\n");
    text.push_str("NoNewPrivileges=yes\n");
    text.push_str("ProtectSystem=strict\n");
    text.push_str("ProtectHome=yes\n");
    text.push_str("PrivateTmp=yes\n");
    if !spec.read_write_paths.is_empty() {
        text.push_str(&format!(
            "ReadWritePaths={}\n",
            spec.read_write_paths.join(" ")
        ));
    }
    text.push_str("CapabilityBoundingSet=\n");
    text.push_str("SystemCallFilter=@system-service\n");
    text.push_str("MemoryDenyWriteExecute=yes\n");
    for (id, path) in &spec.credentials {
        text.push_str(&format!("LoadCredential={id}:{path}\n"));
    }
    text.push_str("\n[Install]\nWantedBy=multi-user.target\n");
    text
}

fn unit_file(name: &str, content: String) -> UnitFile {
    UnitFile {
        name: name.to_owned(),
        path: format!("{UNIT_DIR}/{name}.service"),
        content,
    }
}

fn credential_path(service: &str, file: &str) -> String {
    format!("{CREDENTIALS_ROOT}/{service}/{file}")
}

fn prometheus_unit(settings: &ObservabilitySettings) -> UnitFile {
    let mut credentials = Vec::new();
    if settings
        .scrape_jobs
        .iter()
        .any(|job| job.client_certificate)
    {
        credentials.push((
            "tls-ca".to_owned(),
            credential_path(PROMETHEUS_SERVICE, "internal-ca.crt"),
        ));
        credentials.push((
            "tls-client-cert".to_owned(),
            credential_path(PROMETHEUS_SERVICE, "prometheus-client.crt"),
        ));
        credentials.push((
            "tls-client-key".to_owned(),
            credential_path(PROMETHEUS_SERVICE, "prometheus-client.key"),
        ));
    }
    let spec = UnitSpec {
        name: PROMETHEUS_SERVICE,
        description: format!(
            "{PROMETHEUS_SERVICE} (Prometheus, retention {}, port {})",
            settings.prometheus.retention, settings.prometheus.port
        ),
        exec_start: format!(
            "{PROMETHEUS_BIN} --config.file={PROMETHEUS_CONFIG} --storage.tsdb.path={PROMETHEUS_DATA_DIR} --storage.tsdb.retention.time={} --web.listen-address={}",
            settings.prometheus.retention,
            endpoint(&settings.prometheus.host, settings.prometheus.port)
        ),
        exec_reload: Some("/bin/kill -HUP $MAINPID".to_owned()),
        environment: Vec::new(),
        credentials,
        read_write_paths: vec![PROMETHEUS_DATA_DIR.to_owned()],
        timeout_stop_seconds: 30,
    };
    unit_file(PROMETHEUS_SERVICE, render_unit(&spec))
}

fn alertmanager_unit(settings: &ObservabilitySettings) -> UnitFile {
    let spec = UnitSpec {
        name: ALERTMANAGER_SERVICE,
        description: format!(
            "{ALERTMANAGER_SERVICE} (Alertmanager, port {})",
            settings.alertmanager.port
        ),
        exec_start: format!(
            "{ALERTMANAGER_BIN} --config.file={ALERTMANAGER_CONFIG} --storage.path={ALERTMANAGER_DATA_DIR} --web.listen-address={}",
            endpoint(&settings.alertmanager.host, settings.alertmanager.port)
        ),
        exec_reload: Some("/bin/kill -HUP $MAINPID".to_owned()),
        environment: Vec::new(),
        credentials: Vec::new(),
        read_write_paths: vec![ALERTMANAGER_DATA_DIR.to_owned()],
        timeout_stop_seconds: 30,
    };
    unit_file(ALERTMANAGER_SERVICE, render_unit(&spec))
}

fn grafana_unit(settings: &ObservabilitySettings) -> UnitFile {
    let mut environment = vec![
        format!(
            "GF_SERVER_HTTP_ADDR={}",
            settings.grafana.host.bind_address()
        ),
        format!("GF_SERVER_HTTP_PORT={}", settings.grafana.port),
        format!(
            "GF_SERVER_ROOT_URL=http://{}",
            endpoint(&settings.grafana.host, settings.grafana.port)
        ),
        format!("GF_SECURITY_ADMIN_USER={}", settings.grafana.admin_user),
        "GF_USERS_ALLOW_SIGN_UP=false".to_owned(),
        "GF_AUTH_ANONYMOUS_ENABLED=false".to_owned(),
        "GF_ANALYTICS_REPORTING_ENABLED=false".to_owned(),
        "GF_ANALYTICS_CHECK_FOR_UPDATES=false".to_owned(),
        format!("GF_PATHS_DATA={GRAFANA_DATA_DIR}"),
        format!("GF_PATHS_LOGS={GRAFANA_LOG_DIR}"),
        format!("GF_PATHS_PLUGINS={GRAFANA_DATA_DIR}/plugins"),
    ];
    let mut credentials = Vec::new();
    if settings.grafana.admin_password_set {
        environment.push("GF_SECURITY_ADMIN_PASSWORD__FILE=%d/admin-password".to_owned());
        credentials.push((
            "admin-password".to_owned(),
            credential_path(GRAFANA_SERVICE, "admin-password"),
        ));
    }
    let spec = UnitSpec {
        name: GRAFANA_SERVICE,
        description: format!(
            "{GRAFANA_SERVICE} (Grafana, port {})",
            settings.grafana.port
        ),
        exec_start: format!("{GRAFANA_BIN} --homepath {GRAFANA_HOME}"),
        exec_reload: None,
        environment,
        credentials,
        read_write_paths: vec![GRAFANA_DATA_DIR.to_owned(), GRAFANA_LOG_DIR.to_owned()],
        timeout_stop_seconds: 30,
    };
    unit_file(GRAFANA_SERVICE, render_unit(&spec))
}

fn node_exporter_unit(name: &str, host: &HostRef, port: u16) -> UnitFile {
    let spec = UnitSpec {
        name,
        description: format!("{name} (node_exporter on {})", host.name),
        exec_start: format!(
            "{NODE_EXPORTER_BIN} --web.listen-address={}",
            endpoint(host, port)
        ),
        exec_reload: None,
        environment: Vec::new(),
        credentials: Vec::new(),
        read_write_paths: Vec::new(),
        timeout_stop_seconds: 15,
    };
    unit_file(name, render_unit(&spec))
}

fn postgres_exporter_unit(settings: &ObservabilitySettings) -> UnitFile {
    let mut environment = Vec::new();
    let mut credentials = Vec::new();
    if settings.postgres_exporter.data_source_set {
        environment.push("DATA_SOURCE_NAME_FILE=%d/postgres-dsn".to_owned());
        credentials.push((
            "postgres-dsn".to_owned(),
            credential_path(POSTGRES_EXPORTER_SERVICE, "postgres-dsn"),
        ));
    }
    let spec = UnitSpec {
        name: POSTGRES_EXPORTER_SERVICE,
        description: format!(
            "{POSTGRES_EXPORTER_SERVICE} (postgres_exporter on {}, port {})",
            settings.postgres_exporter.host.name, settings.postgres_exporter.port
        ),
        exec_start: format!(
            "{POSTGRES_EXPORTER_BIN} --web.listen-address={}",
            endpoint(
                &settings.postgres_exporter.host,
                settings.postgres_exporter.port
            )
        ),
        exec_reload: None,
        environment,
        credentials,
        read_write_paths: Vec::new(),
        timeout_stop_seconds: 15,
    };
    unit_file(POSTGRES_EXPORTER_SERVICE, render_unit(&spec))
}

fn credential_placements(settings: &ObservabilitySettings) -> Vec<CredentialFile> {
    let mut files = Vec::new();
    if settings
        .scrape_jobs
        .iter()
        .any(|job| job.client_certificate)
    {
        files.push(CredentialFile {
            service: PROMETHEUS_SERVICE.to_owned(),
            id: "tls-ca".to_owned(),
            path: credential_path(PROMETHEUS_SERVICE, "internal-ca.crt"),
            mode: 0o400,
            source: CredentialSource::InternalCa,
        });
        files.push(CredentialFile {
            service: PROMETHEUS_SERVICE.to_owned(),
            id: "tls-client-cert".to_owned(),
            path: credential_path(PROMETHEUS_SERVICE, "prometheus-client.crt"),
            mode: 0o400,
            source: CredentialSource::PrometheusClientCert,
        });
        files.push(CredentialFile {
            service: PROMETHEUS_SERVICE.to_owned(),
            id: "tls-client-key".to_owned(),
            path: credential_path(PROMETHEUS_SERVICE, "prometheus-client.key"),
            mode: 0o400,
            source: CredentialSource::PrometheusClientKey,
        });
    }
    if settings.grafana.admin_password_set {
        files.push(CredentialFile {
            service: GRAFANA_SERVICE.to_owned(),
            id: "admin-password".to_owned(),
            path: credential_path(GRAFANA_SERVICE, "admin-password"),
            mode: 0o400,
            source: CredentialSource::GrafanaAdminPassword,
        });
    }
    if settings.postgres_exporter.enabled && settings.postgres_exporter.data_source_set {
        files.push(CredentialFile {
            service: POSTGRES_EXPORTER_SERVICE.to_owned(),
            id: "postgres-dsn".to_owned(),
            path: credential_path(POSTGRES_EXPORTER_SERVICE, "postgres-dsn"),
            mode: 0o400,
            source: CredentialSource::PostgresDsn,
        });
    }
    files
}

fn firewall_rules(config: &PgctlConfig, settings: &ObservabilitySettings) -> Vec<PortRule> {
    let mut ui_sources = lan_cidrs(config);
    if ui_sources.is_empty() {
        // Never render an unrestricted rule: with no LAN allowlist the UI is reachable only from
        // the monitor host itself (an operator uses an SSH tunnel).
        ui_sources = vec!["127.0.0.1/32".to_owned(), "::1/128".to_owned()];
    }
    let monitor = settings
        .monitor
        .as_ref()
        .and_then(|host| host_cidr(host.bind_address()))
        .into_iter()
        .collect::<Vec<_>>();
    let scrape_sources = if monitor.is_empty() {
        ui_sources.clone()
    } else {
        monitor.clone()
    };
    let mut rules = vec![
        PortRule {
            port: settings.prometheus.port,
            from: ui_sources.clone(),
            comment: "prometheus UI/API from the LAN allowlist".to_owned(),
        },
        PortRule {
            port: settings.alertmanager.port,
            from: ui_sources.clone(),
            comment: "alertmanager UI/API from the LAN allowlist".to_owned(),
        },
        PortRule {
            port: settings.grafana.port,
            from: ui_sources.clone(),
            comment: "grafana from the LAN allowlist".to_owned(),
        },
    ];
    if settings.node_exporter.enabled {
        rules.push(PortRule {
            port: settings.node_exporter.port,
            from: scrape_sources.clone(),
            comment: "node_exporter scraped by prometheus".to_owned(),
        });
    }
    if settings.postgres_exporter.enabled {
        rules.push(PortRule {
            port: settings.postgres_exporter.port,
            from: scrape_sources.clone(),
            comment: "postgres_exporter scraped by prometheus".to_owned(),
        });
    }
    if let Some(redis) = &settings.redis_exporter {
        rules.push(PortRule {
            port: redis.port,
            from: scrape_sources,
            comment: "redis_exporter scraped by prometheus".to_owned(),
        });
    }
    rules.sort_by_key(|rule| rule.port);
    rules
}

fn lan_cidrs(config: &PgctlConfig) -> Vec<String> {
    let mut cidrs: Vec<String> = config
        .network
        .lan_allowlist
        .iter()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .collect();
    cidrs.sort();
    cidrs.dedup();
    cidrs
}

/// `/32` for IPv4, `/128` for IPv6; `None` for a hostname.
fn host_cidr(address: &str) -> Option<String> {
    if address.parse::<std::net::Ipv4Addr>().is_ok() {
        return Some(format!("{address}/32"));
    }
    if address.parse::<std::net::Ipv6Addr>().is_ok() {
        return Some(format!("{address}/128"));
    }
    None
}

// --- small helpers -----------------------------------------------------------------------------

fn operator_rule(rule: &AlertRuleConfig) -> AlertRule {
    AlertRule {
        name: rule.name.clone(),
        expr: rule.expr.clone(),
        for_seconds: rule.for_seconds,
        severity: rule.severity,
        summary: rule.summary.clone(),
        baseline: false,
    }
}

/// `for:` label of a rule (`90s`, `5m`, `2h`).
fn duration_label(seconds: u32) -> String {
    if seconds == 0 {
        return "0s".to_owned();
    }
    if seconds.is_multiple_of(3_600) {
        return format!("{}h", seconds / 3_600);
    }
    if seconds.is_multiple_of(60) {
        return format!("{}m", seconds / 60);
    }
    format!("{seconds}s")
}

fn yaml_double_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn yaml_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::plan;
    use pg_deploy_config::{Environment, Host};

    fn host(name: &str, role: Role, address: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: address.to_owned(),
            roles: vec![role],
            private_ip: address.to_owned(),
            ..Host::default()
        }
    }

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.deployment.name = "pg-lab".to_owned();
        config.hosts = vec![
            host("db-1", Role::PgPrimary, "10.0.0.21"),
            host("core-1", Role::Core, "10.0.0.11"),
            host("admin-1", Role::Admin, "10.0.0.30"),
            host("merchant-1", Role::Merchant, "10.0.0.40"),
            host("checkout-1", Role::Checkout, "10.0.0.50"),
            host("backup-1", Role::Backup, "10.0.0.60"),
            host("obj-1", Role::ObjectStorage, "10.0.0.70"),
        ];
        config.database.mode = pg_deploy_config::DatabaseMode::Managed;
        config.database.host = Some("10.0.0.21".to_owned());
        config.database.tls = true;
        config.services.core.implementation = ImplKind::Rs;
        config.services.edges.implementation = ImplKind::Rs;
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        config.services.fake_rails.implementation = ImplKind::Rs;
        config.services.backup.enabled = true;
        config.services.backup.implementation = ImplKind::Rs;
        config.services.object_storage.enabled = true;
        config.services.object_storage.implementation = ImplKind::Rs;
        config.redis.enabled = true;
        config.observability.enabled = true;
        config.observability.host = Some("core-1".to_owned());
        config.observability.grafana.admin_password =
            Some("secret:grafana_admin_password".to_owned());
        config.observability.postgres_exporter.data_source =
            Some("secret:postgres_exporter_dsn".to_owned());
        config.network.lan_allowlist = vec!["10.0.0.0/24".to_owned()];
        config
    }

    fn settings() -> ObservabilitySettings {
        let config = config();
        let desired = plan(&config);
        ObservabilitySettings::resolve(&config, &desired.services)
    }

    fn monitoring() -> ObservabilityPlan {
        let config = config();
        let desired = plan(&config);
        plan_observability(&config, &desired.services)
    }

    #[test]
    fn the_stack_is_disabled_by_default() {
        let config = PgctlConfig::new(Environment::Development);
        assert!(!config.observability.enabled);
        let desired = plan(&config);
        assert!(
            !desired
                .services
                .iter()
                .any(|service| service.name.starts_with("pg-prometheus")),
            "a disabled stack must not add services"
        );
        let plan = plan_observability(&config, &desired.services);
        assert!(!plan.enabled);
        assert!(plan.services.is_empty());
        assert!(plan.files.is_empty());
        assert!(plan.units.is_empty());
        assert!(plan.scrape_jobs.is_empty());
        assert!(plan.alert_rules.is_empty());
        assert_eq!(plan.summary_lines(), vec!["observability: disabled"]);
        assert!(plan.to_json_pretty().contains("\"enabled\": false"));
    }

    #[test]
    fn enabled_stack_adds_every_service_on_the_planned_ports() {
        let config = config();
        let desired = plan(&config);
        assert_eq!(desired.service("pg-prometheus").map(|s| s.port), Some(9090));
        assert_eq!(
            desired.service("pg-alertmanager").map(|s| s.port),
            Some(9093)
        );
        assert_eq!(desired.service("pg-grafana").map(|s| s.port), Some(3000));
        assert_eq!(
            desired.service("pg-postgres-exporter").map(|s| s.port),
            Some(9187)
        );
        assert_eq!(
            desired
                .service("pg-postgres-exporter")
                .map(|s| s.host.as_str()),
            Some("db-1")
        );
        // node_exporter runs on every host, suffixed because there are several.
        let node: Vec<&str> = desired
            .services
            .iter()
            .filter(|service| service.name.starts_with("pg-node-exporter"))
            .map(|service| service.name.as_str())
            .collect();
        assert_eq!(node.len(), config.hosts.len());
        assert!(node.contains(&"pg-node-exporter-core-1"));
        assert!(node.contains(&"pg-node-exporter-db-1"));
        // Every monitor service is on the monitor node except the exporters.
        assert_eq!(
            desired.service("pg-prometheus").map(|s| s.host.as_str()),
            Some("core-1")
        );
        // Verification gives each of them one TCP probe.
        let checks = desired.verification();
        for name in [
            "pg-prometheus.tcp",
            "pg-alertmanager.tcp",
            "pg-grafana.tcp",
            "pg-node-exporter-core-1.tcp",
            "pg-postgres-exporter.tcp",
        ] {
            assert!(
                checks.iter().any(|check| check.name == name),
                "missing {name}"
            );
        }
        // They are third-party binaries, not release services: no unit is rendered by
        // `systemd.rs` because `runtime_for` has no entry for them. The plan marks them with the
        // Rust engine (the only implementation the deploy engine ships) so no `ts` default
        // survives anywhere in the plan.
        assert_eq!(
            desired
                .service("pg-prometheus")
                .map(|service| service.impl_),
            Some(ImplKind::Rs)
        );
    }

    #[test]
    fn a_single_monitored_host_keeps_the_unsuffixed_exporter_name() {
        let mut config = config();
        config.observability.node_exporter.hosts = vec!["core-1".to_owned()];
        let desired = plan(&config);
        assert!(desired.service("pg-node-exporter").is_some());
        assert!(desired.service("pg-node-exporter-core-1").is_none());
    }

    #[test]
    fn disabled_exporters_add_no_service_or_unit() {
        let mut config = config();
        config.observability.node_exporter.enabled = false;
        config.observability.postgres_exporter.enabled = false;
        let desired = plan(&config);
        assert!(desired
            .services
            .iter()
            .all(|service| !service.name.starts_with("pg-node-exporter")));
        assert!(desired.service("pg-postgres-exporter").is_none());
        let stack = plan_observability(&config, &desired.services);
        assert!(stack
            .services
            .iter()
            .all(|service| !service.name.starts_with("pg-node-exporter")));
        assert!(stack.unit("pg-node-exporter").is_none());
        assert!(stack.unit("pg-postgres-exporter").is_none());
        assert!(stack.scrape_job("pg-node").is_none());
        assert!(stack.scrape_job("pg-postgres").is_none());
        let ports: Vec<u16> = stack.firewall_rules.iter().map(|rule| rule.port).collect();
        assert_eq!(ports, vec![3000, 9090, 9093]);
        // The stack itself is still planned.
        assert!(stack.service("pg-prometheus").is_some());
        assert!(stack.service("pg-grafana").is_some());
    }

    #[test]
    fn prometheus_config_lists_every_scrape_target_deterministically() {
        let settings = settings();
        let text = render_prometheus_config(&settings);
        assert!(text.starts_with("# managed by pgctl, do not edit"));
        assert!(text.contains("  scrape_interval: 15s"));
        assert!(text.contains("  evaluation_interval: 30s"));
        assert!(text.contains("    deployment: \"pg-lab\""));
        assert!(text.contains("    environment: \"development\""));
        assert!(text.contains(&format!("  - {PROMETHEUS_BASELINE_RULES}")));
        assert!(text.contains("            - 10.0.0.11:9093"));
        for job in [
            "pg-core",
            "pg-admin",
            "pg-merchant",
            "pg-checkout",
            "pg-fake-rails",
            "pg-object-storage",
            "pg-backup",
            "pg-postgres",
            "pg-node",
            "pg-prometheus",
            "pg-alertmanager",
        ] {
            assert!(
                text.contains(&format!("  - job_name: {job}\n")),
                "missing job {job}:\n{text}"
            );
        }
        // Core metrics use the dedicated loopback listener, not the API port.
        assert!(text.contains("          - 10.0.0.11:9600"));
        // Edge, Fake Rails, backup and object-storage metrics use their mapped loopback port,
        // never the service listener and never mTLS.
        assert!(text.contains("          - 10.0.0.30:9610"));
        assert!(text.contains("          - 10.0.0.60:9614"));
        assert!(text.contains("          - 10.0.0.70:9615"));
        assert!(
            !text.contains("scheme: https"),
            "the metrics listeners are plaintext loopback: {text}"
        );
        assert!(!text.contains("cert_file: /etc/pg/credentials/pg-prometheus"));
        // Deterministic: rendering twice is byte-identical, and targets are sorted.
        assert_eq!(text, render_prometheus_config(&settings));
        let core = settings
            .scrape_jobs
            .iter()
            .find(|job| job.job == "pg-core")
            .expect("core job");
        let addresses: Vec<&str> = core
            .targets
            .iter()
            .map(|target| target.address.as_str())
            .collect();
        let mut sorted = addresses.clone();
        sorted.sort_unstable();
        assert_eq!(addresses, sorted);
    }

    #[test]
    fn an_operator_rule_file_is_referenced_but_never_rendered() {
        let mut config = config();
        config.observability.alert_rules_path =
            Some("/etc/pg/observability/operator-rules.yml".to_owned());
        let desired = plan(&config);
        let stack = plan_observability(&config, &desired.services);
        let text = stack
            .file(PROMETHEUS_CONFIG)
            .expect("prometheus config")
            .content
            .clone();
        assert!(text.contains("  - /etc/pg/observability/operator-rules.yml\n"));
        assert!(stack
            .notes
            .iter()
            .any(|note| note.code == codes::ALERT_RULES_OPERATOR));
        assert!(
            stack
                .file("/etc/pg/observability/operator-rules.yml")
                .is_none(),
            "site rules are operator-supplied, not invented by pgctl"
        );
    }

    #[test]
    fn alertmanager_has_one_default_receiver_and_no_secret() {
        let text = render_alertmanager_config(&settings());
        assert!(text.contains("route:\n  receiver: default"));
        assert!(text.contains("  - name: default"));
        assert!(text.contains("  resolve_timeout: 5m"));
        assert!(text.contains("source_matchers:"));
        // No integration, no token, no URL: nothing can carry a secret.
        for forbidden in [
            "http://", "https://", "smtp", "password", "token", "webhook",
        ] {
            assert!(
                !text.to_ascii_lowercase().contains(forbidden),
                "alertmanager config contains {forbidden}:\n{text}"
            );
        }
    }

    #[test]
    fn grafana_provisioning_is_small_and_deterministic() {
        let settings = settings();
        let datasource = render_grafana_datasource(&settings);
        assert!(datasource.contains("uid: pg-prometheus"));
        assert!(datasource.contains("url: http://127.0.0.1:9090"));
        assert!(datasource.contains("isDefault: true"));
        let provider = render_grafana_provider(&settings);
        assert!(provider.contains("path: /var/lib/grafana/dashboards"));
        assert!(provider.contains("folder: Payment Gateway"));
        let dashboard = render_grafana_dashboard(&settings);
        let parsed: serde_json::Value =
            serde_json::from_str(&dashboard).expect("the dashboard is valid JSON");
        assert_eq!(parsed["uid"], "pg-payment-gateway");
        assert_eq!(parsed["panels"].as_array().map(Vec::len), Some(10));
        assert_eq!(parsed["refresh"], "1m");
        assert_eq!(dashboard, render_grafana_dashboard(&settings));
    }

    #[test]
    fn baseline_rules_cover_the_money_path() {
        let rules = baseline_alert_rules();
        let names: Vec<&str> = rules.iter().map(|rule| rule.name.as_str()).collect();
        for expected in [
            "PgCoreDown",
            "PgLedgerCheckpointStale",
            "PgOutboxBacklog",
            "PgBackupFailed",
            "PgWalLag",
            "PgRouteOpenBreaker",
            "PgShardParityMismatch",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
        }
        let unique: BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(unique.len(), names.len(), "duplicate baseline alert name");
        for rule in &rules {
            assert!(rule.baseline);
            assert!(!rule.expr.trim().is_empty(), "{}", rule.name);
            assert!(!rule.expr.contains('\n'), "{}", rule.name);
            assert!(rule.for_seconds > 0, "{}", rule.name);
        }
        let text = render_alert_rules(&settings());
        assert!(text.contains("groups:\n  - name: pg-money-path\n    rules:\n"));
        assert!(text.contains("      - alert: PgShardParityMismatch"));
        assert!(text.contains("        for: 1m"));
        assert!(text.contains("          severity: critical"));
        assert!(text.contains("        expr: 'max (pg_ledger_shard_parity_mismatch) > 0'"));
    }

    #[test]
    fn operator_rules_are_appended_in_document_order() {
        let mut config = config();
        config.observability.alert_rules = vec![
            AlertRuleConfig {
                name: "PgSettlementLag".to_owned(),
                expr: "max(pg_settlement_lag_seconds) > 900".to_owned(),
                for_seconds: 600,
                severity: AlertSeverity::Warning,
                summary: "Settlement is 15 minutes behind.".to_owned(),
            },
            AlertRuleConfig {
                name: "PgCashoutQueue".to_owned(),
                expr: "max(pg_cashout_queue_depth) > 50".to_owned(),
                for_seconds: 300,
                severity: AlertSeverity::Critical,
                summary: "More than 50 cash-outs are waiting.".to_owned(),
            },
        ];
        let desired = plan(&config);
        let stack = plan_observability(&config, &desired.services);
        let names: Vec<&str> = stack
            .alert_rules
            .iter()
            .map(|rule| rule.name.as_str())
            .collect();
        let last_two = &names[names.len() - 2..];
        assert_eq!(last_two[0], "PgSettlementLag");
        assert_eq!(last_two[1], "PgCashoutQueue");
        let text = stack
            .file(PROMETHEUS_BASELINE_RULES)
            .expect("rules")
            .content
            .clone();
        assert!(text.contains("  - name: pg-operator\n    rules:\n"));
        assert!(text.contains("      - alert: PgSettlementLag"));
        assert!(text.contains("        for: 10m"));
    }

    #[test]
    fn units_are_hardened_and_point_at_the_pinned_binaries() {
        let plan = monitoring();
        let prometheus = plan.unit("pg-prometheus").expect("prometheus unit");
        assert_eq!(prometheus.path, "/etc/systemd/system/pg-prometheus.service");
        assert!(prometheus
            .content
            .contains("ExecStart=/opt/pg/observability/bin/prometheus --config.file=/etc/prometheus/prometheus.yml"));
        assert!(prometheus
            .content
            .contains("--storage.tsdb.retention.time=30d"));
        assert!(prometheus
            .content
            .contains("--web.listen-address=10.0.0.11:9090"));
        assert!(prometheus
            .content
            .contains("ReadWritePaths=/var/lib/prometheus"));
        assert!(prometheus
            .content
            .contains("ExecReload=/bin/kill -HUP $MAINPID"));
        // The Rust metrics listeners are plaintext loopback, so Prometheus needs no client leaf.
        assert!(
            !prometheus.content.contains("LoadCredential="),
            "{}",
            prometheus.content
        );
        for unit in &plan.units {
            assert!(
                !unit.content.contains('{'),
                "{}: {}",
                unit.name,
                unit.content
            );
            assert!(unit.content.contains("User=pgmonitor"), "{}", unit.name);
            assert!(
                unit.content.contains("NoNewPrivileges=yes"),
                "{}",
                unit.name
            );
            assert!(
                unit.content.contains("ProtectSystem=strict"),
                "{}",
                unit.name
            );
            assert!(unit.content.contains("PrivateTmp=yes"), "{}", unit.name);
            assert!(
                unit.content.contains("CapabilityBoundingSet=\n"),
                "{}",
                unit.name
            );
            assert!(
                unit.content.contains("SystemCallFilter=@system-service"),
                "{}",
                unit.name
            );
            assert!(
                unit.content.contains("MemoryDenyWriteExecute=yes"),
                "{}",
                unit.name
            );
            assert!(unit.content.ends_with("WantedBy=multi-user.target\n"));
        }
        let grafana = plan.unit("pg-grafana").expect("grafana unit");
        assert!(grafana
            .content
            .contains("Environment=GF_SECURITY_ADMIN_PASSWORD__FILE=%d/admin-password"));
        assert!(grafana.content.contains("LoadCredential=admin-password:"));
        let postgres = plan.unit("pg-postgres-exporter").expect("postgres unit");
        assert!(postgres
            .content
            .contains("Environment=DATA_SOURCE_NAME_FILE=%d/postgres-dsn"));
        assert!(postgres
            .content
            .contains("ExecStart=/opt/pg/observability/bin/postgres_exporter --web.listen-address=10.0.0.21:9187"));
        let node = plan
            .unit("pg-node-exporter-core-1")
            .expect("node exporter unit");
        assert!(node.content.contains("--web.listen-address=10.0.0.11:9100"));
        assert!(!node.content.contains("ReadWritePaths="));
    }

    #[test]
    fn credential_placements_are_0400_and_never_carry_a_value() {
        let plan = monitoring();
        let sources: Vec<CredentialSource> = plan
            .credentials
            .iter()
            .map(|credential| credential.source)
            .collect();
        // The daemons expose plaintext loopback metrics now, so Prometheus needs no client leaf;
        // only the Grafana password and the exporter DSN are credentials of the stack itself.
        assert!(!sources.contains(&CredentialSource::InternalCa));
        assert!(!sources.contains(&CredentialSource::PrometheusClientCert));
        assert!(!sources.contains(&CredentialSource::PrometheusClientKey));
        assert!(sources.contains(&CredentialSource::GrafanaAdminPassword));
        assert!(sources.contains(&CredentialSource::PostgresDsn));
        for credential in &plan.credentials {
            assert_eq!(credential.mode, 0o400);
            assert!(credential.path.starts_with("/etc/pg/credentials/"));
            assert!(!credential.path.contains("secret:"));
        }
        // No rendered file carries a secret reference either.
        for file in &plan.files {
            assert!(
                !file.content.contains("secret:"),
                "{} carries a secret reference",
                file.path
            );
        }
        let text = plan.to_json_pretty();
        assert!(!text.contains("hunter2"));
        assert!(!text.contains("grafana_admin_password"));
        assert!(!text.contains("postgres_exporter_dsn"));
    }

    #[test]
    fn firewall_rules_expose_the_ports_without_opening_them_publicly() {
        let plan = monitoring();
        let ports: Vec<u16> = plan.firewall_rules.iter().map(|rule| rule.port).collect();
        assert_eq!(ports, vec![3000, 9090, 9093, 9100, 9187]);
        for rule in &plan.firewall_rules {
            assert!(!rule.from.is_empty(), "port {} is public", rule.port);
        }
        // Scrape ports are reachable only from the monitor node.
        let node = plan
            .firewall_rules
            .iter()
            .find(|rule| rule.port == 9100)
            .expect("node exporter rule");
        assert_eq!(node.from, vec!["10.0.0.11/32".to_owned()]);
        assert!(plan
            .notes
            .iter()
            .any(|note| note.code == codes::FIREWALL_UNMANAGED));
    }

    #[test]
    fn notes_name_the_loopback_metrics_and_absent_exporters() {
        let plan = monitoring();
        let found: Vec<&str> = plan.notes.iter().map(|note| note.code.as_str()).collect();
        assert!(found.contains(&codes::CORE_METRICS_LOOPBACK));
        assert!(found.contains(&codes::REDIS_EXPORTER_ABSENT));
        // The Sandbox core is mandatory and planned: its scrape job is present.
        assert!(plan.scrape_job("pg-core-sandbox").is_some());
        // Every plan now scrapes the Rust `/metrics` listener at its mapped port, not the service
        // listener, and never over mTLS.
        for job in &plan.scrape_jobs {
            assert!(!job.client_certificate, "{} uses mTLS", job.job);
            for target in &job.targets {
                assert!(
                    !target.address.ends_with(":4090"),
                    "{} scrapes the backup API",
                    job.job
                );
                assert!(
                    !target.address.ends_with(":4095"),
                    "{} scrapes the vault API",
                    job.job
                );
            }
        }
    }

    #[test]
    fn an_empty_lan_allowlist_never_renders_an_open_rule() {
        let mut config = config();
        config.network.lan_allowlist.clear();
        let desired = plan(&config);
        let stack = plan_observability(&config, &desired.services);
        assert!(!stack.firewall_rules.is_empty());
        for rule in &stack.firewall_rules {
            assert!(
                !rule.from.is_empty(),
                "port {} would be open to any source",
                rule.port
            );
            if [3000, 9090, 9093].contains(&rule.port) {
                assert_eq!(
                    rule.from,
                    vec!["127.0.0.1/32".to_owned(), "::1/128".to_owned()],
                    "the UI of port {} stays loopback-only",
                    rule.port
                );
            } else {
                assert_eq!(
                    rule.from,
                    vec!["10.0.0.11/32".to_owned()],
                    "scrape port {} accepts only the monitor",
                    rule.port
                );
            }
        }
    }

    #[test]
    fn the_sandbox_core_gets_its_own_metrics_job() {
        let mut config = config();
        config.sandbox.enabled = true;
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        let desired = plan(&config);
        let stack = plan_observability(&config, &desired.services);
        let sandbox = stack.scrape_job("pg-core-sandbox").expect("sandbox job");
        assert_eq!(sandbox.targets[0].address, "10.0.0.11:9601");
        assert_eq!(
            sandbox.targets[0].labels.get("plane").map(String::as_str),
            Some("sandbox")
        );
        let live = stack.scrape_job("pg-core").expect("live job");
        assert_eq!(live.targets[0].address, "10.0.0.11:9600");
    }

    #[test]
    fn redis_and_node_exporter_are_scraped_when_configured() {
        let mut config = config();
        config.observability.redis_exporter.enabled = true;
        let desired = plan(&config);
        let stack = plan_observability(&config, &desired.services);
        let redis = stack.scrape_job("pg-redis").expect("redis job");
        assert_eq!(redis.targets[0].address, "10.0.0.11:9121");
        assert!(
            stack.unit("pg-redis-exporter").is_none(),
            "the redis exporter is operator-provided"
        );
        let node = stack.scrape_job("pg-node").expect("node job");
        assert_eq!(node.targets.len(), config.hosts.len());
        assert_eq!(node.targets[0].address, "10.0.0.11:9100");
    }

    #[test]
    fn a_host_outside_the_document_falls_back_with_a_note() {
        let mut config = config();
        config.observability.host = Some("mon-9".to_owned());
        let desired = plan(&config);
        let stack = plan_observability(&config, &desired.services);
        assert_eq!(stack.monitor_host.as_deref(), Some("db-1"));
        assert!(stack
            .notes
            .iter()
            .any(|note| note.code == codes::HOST_UNMATCHED));
    }

    #[test]
    fn a_document_without_hosts_plans_unassigned_services() {
        let mut config = PgctlConfig::default();
        config.deployment.environment = Environment::Development;
        config.observability.enabled = true;
        let stack = plan_observability(&config, &[]);
        assert!(stack.enabled);
        assert_eq!(stack.monitor_host, None);
        assert_eq!(
            stack
                .service("pg-prometheus")
                .map(|service| service.host.as_str()),
            Some("unassigned")
        );
        assert!(stack.notes.iter().any(|note| note.code == codes::NO_HOST));
        // Unassigned services are skipped by the verifier and produce no scrape target.
        assert!(stack.scrape_job("pg-node").is_none());
    }

    #[test]
    fn postgres_exporter_follows_the_primary_and_reports_missing_postgres() {
        let desired = plan(&config());
        let stack = plan_observability(&config(), &desired.services);
        assert_eq!(
            stack
                .service("pg-postgres-exporter")
                .map(|service| service.host.as_str()),
            Some("db-1")
        );

        let mut external = PgctlConfig::new(Environment::Development);
        external.hosts = vec![host("core-1", Role::Core, "10.0.0.11")];
        external.observability.enabled = true;
        external.observability.host = Some("core-1".to_owned());
        external.observability.postgres_exporter.data_source = Some("secret:dsn".to_owned());
        let desired = plan(&external);
        let stack = plan_observability(&external, &desired.services);
        assert_eq!(
            stack
                .service("pg-postgres-exporter")
                .map(|service| service.host.as_str()),
            Some("core-1"),
            "no managed primary: the exporter runs on the monitor node"
        );
        assert!(stack
            .notes
            .iter()
            .any(|note| note.code == codes::NO_POSTGRES));
    }

    #[test]
    fn an_inline_rule_reusing_a_baseline_name_is_noted() {
        let mut config = config();
        config.observability.alert_rules = vec![AlertRuleConfig {
            name: "PgCoreDown".to_owned(),
            expr: "up{job=\"pg-core\"} == 0".to_owned(),
            for_seconds: 60,
            severity: AlertSeverity::Critical,
            summary: "Site-specific core down rule.".to_owned(),
        }];
        let desired = plan(&config);
        let stack = plan_observability(&config, &desired.services);
        assert!(stack
            .notes
            .iter()
            .any(|note| note.code == codes::ALERT_NAME_COLLISION));
    }

    #[test]
    fn summary_and_json_are_stable() {
        let plan = monitoring();
        let lines = plan.summary_lines();
        assert!(lines[0].starts_with("observability: enabled on core-1"));
        assert!(lines.iter().any(|line| line.contains("pg-prometheus")));
        let json = plan.to_json_pretty();
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
        assert_eq!(parsed["schema"], OBSERVABILITY_PLAN_SCHEMA);
        assert_eq!(parsed["enabled"], true);
        assert_eq!(parsed["monitor_host"], "core-1");
        assert_eq!(json, plan.to_json_pretty());
        assert_eq!(plan, monitoring());
    }

    #[test]
    fn ipv6_monitor_addresses_are_bracketed() {
        let host = HostRef {
            name: "mon-1".to_owned(),
            address: "2001:db8::10".to_owned(),
            private_ip: "2001:db8::10".to_owned(),
        };
        assert_eq!(endpoint(&host, 9090), "[2001:db8::10]:9090");
        assert_eq!(host.bind_address(), "2001:db8::10");
        let host = HostRef {
            name: "mon-1".to_owned(),
            address: "mon-1.example.ly".to_owned(),
            private_ip: String::new(),
        };
        assert_eq!(endpoint(&host, 3000), "mon-1.example.ly:3000");
    }

    #[test]
    fn yaml_scalars_are_quoted_safely() {
        assert_eq!(yaml_double_quote("a \"b\""), "\"a \\\"b\\\"\"");
        assert_eq!(yaml_single_quote("it's"), "'it''s'");
        assert_eq!(duration_label(0), "0s");
        assert_eq!(duration_label(90), "90s");
        assert_eq!(duration_label(300), "5m");
        assert_eq!(duration_label(7_200), "2h");
    }

    #[test]
    fn plan_is_secret_free_even_with_operator_values() {
        let plan = monitoring();
        let json = plan.to_json_pretty();
        assert!(!json.contains("grafana_admin_password"));
        assert!(!json.contains("postgres_exporter_dsn"));
        for file in &plan.files {
            assert!(!file.content.to_lowercase().contains("password"));
            assert!(!file.content.contains("{{secret:"));
        }
        for unit in &plan.units {
            // Grafana reads the password through a credential file reference, never a value.
            assert!(unit.content.contains("__FILE=%d/") || !unit.content.contains("PASSWORD"));
            assert!(!unit.content.contains("hunter"));
        }
        assert!(plan.credentials.iter().all(|cred| cred.mode == 0o400));
    }

    #[test]
    fn binaries_are_never_downloaded_by_the_plan() {
        let plan = monitoring();
        assert!(plan
            .notes
            .iter()
            .any(|note| note.code == codes::BINARIES_UNMANAGED));
        assert!(!plan
            .files
            .iter()
            .any(|file| file.content.contains("curl ") && file.content.contains("prometheus")));
    }

    #[test]
    fn literal_credentials_are_flagged_and_not_rendered() {
        let mut config = config();
        config.observability.grafana.admin_password = Some("hunter2".to_owned());
        config.observability.postgres_exporter.data_source =
            Some("postgresql://monitor:hunter3@db-1:5432/core".to_owned());
        let desired = plan(&config);
        let plan = plan_observability(&config, &desired.services);
        let flagged: Vec<&str> = plan
            .notes
            .iter()
            .filter(|note| note.code == codes::INVALID_SECRET_REF)
            .map(|note| note.path.as_str())
            .collect();
        assert!(flagged.contains(&"observability.grafana.admin_password"));
        assert!(flagged.contains(&"observability.postgres_exporter.data_source"));
        let json = plan.to_json_pretty();
        assert!(!json.contains("hunter2"));
        assert!(!json.contains("hunter3"));
    }
}
