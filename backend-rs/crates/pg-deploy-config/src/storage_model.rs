//! Unified storage, resource-policy, build, and auxiliary tier configuration types.
//!
//! Previously, `[storage.*]` overrides lived exclusively inside `pg-deploy-plan` and caused
//! `pg_deploy_config::load_toml_file` to fail with `unknown field`. Moving these types here
//! unifies `PgctlConfig` into one schema so `pgctl config validate`, `pgctl plan`, `pgctl
//! provision`, `pgctl deploy`, and `pgctl up` all accept the exact same document.

#![forbid(unsafe_code)]

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ports;

/// Default PostgreSQL major version.
pub const POSTGRES_MAJOR: u8 = 18;
/// Default ClamAV loopback port.
pub const CLAMD_PORT: u16 = 3310;
/// Default Redis Sentinel listener.
pub const SENTINEL_PORT: u16 = 26379;
/// Default Patroni REST API listener.
pub const PATRONI_RESTAPI_PORT: u16 = 8008;
/// Default etcd client listener.
pub const ETCD_CLIENT_PORT: u16 = 2379;
/// Default etcd peer listener.
pub const ETCD_PEER_PORT: u16 = 2380;

/// Where the PostgreSQL packages come from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PgSource {
    /// Add the PGDG repository and install `postgresql-18` from it.
    #[default]
    Pgdg,
    /// Trust the distribution package to be PostgreSQL 18.
    Distro,
}

/// PostgreSQL 18 asynchronous I/O method for storage planning (`auto` probes target kernel).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum IoMethod {
    /// `io_uring` when kernel >= 5.6 + liburing + non-HDD, else `worker`.
    #[default]
    Auto,
    /// Worker threads.
    Worker,
    /// Linux `io_uring`.
    #[serde(rename = "io_uring", alias = "io-uring")]
    IoUring,
    /// Synchronous I/O.
    Sync,
}

impl IoMethod {
    #[must_use]
    pub fn rendered(self) -> &'static str {
        match self {
            Self::Auto | Self::Worker => "worker",
            Self::IoUring => "io_uring",
            Self::Sync => "sync",
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Worker => "worker",
            Self::IoUring => "io_uring",
            Self::Sync => "sync",
        }
    }
}

/// `synchronous_commit` for the ledger cluster.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SyncCommit {
    /// Durable at commit (ledger default, S-DB-12).
    #[default]
    On,
    /// Faster, loses the last commits on a crash (never for production money).
    Off,
    /// Local flush, wait for remote apply.
    RemoteApply,
    /// Local flush, wait for remote flush.
    RemoteWrite,
}

impl SyncCommit {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::RemoteApply => "remote_apply",
            Self::RemoteWrite => "remote_write",
        }
    }
}

/// High-availability mode for PostgreSQL.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HaMode {
    /// One primary plus optional streaming replicas.
    #[default]
    None,
    /// Operator-driven standby promotion.
    ManualStandby,
    /// Patroni + etcd.
    Patroni,
}

impl HaMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ManualStandby => "manual-standby",
            Self::Patroni => "patroni",
        }
    }
}

/// TLS verification mode for a client link (`sslmode` spelling).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TlsVerify {
    /// Encrypt, do not verify the peer.
    Require,
    /// Verify the chain against the internal CA.
    VerifyCa,
    /// Verify chain and hostname (`verify-full`).
    #[default]
    VerifyFull,
}

impl TlsVerify {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Require => "require",
            Self::VerifyCa => "verify-ca",
            Self::VerifyFull => "verify-full",
        }
    }

    #[must_use]
    pub fn verifies(self) -> bool {
        !matches!(self, Self::Require)
    }
}

/// Client-certificate policy of a `hostssl` rule.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ClientCertMode {
    /// No client certificate.
    Off,
    /// Certificate signed by the internal CA, hostname not checked.
    VerifyCa,
    /// Certificate signed by the internal CA, CN must match the database user.
    #[default]
    VerifyFull,
}

impl ClientCertMode {
    #[must_use]
    pub fn hba_suffix(self) -> &'static str {
        match self {
            Self::Off => "",
            Self::VerifyCa => " clientcert=verify-ca",
            Self::VerifyFull => " clientcert=verify-full",
        }
    }
}

/// Redis-compatible engine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RedisEngine {
    /// `redis-server`.
    #[default]
    Redis,
    /// `valkey`.
    Valkey,
}

impl RedisEngine {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Redis => "redis",
            Self::Valkey => "valkey",
        }
    }

    #[must_use]
    pub fn unit_candidates(self) -> &'static [&'static str] {
        match self {
            Self::Redis => &["redis-server", "redis", "valkey"],
            Self::Valkey => &["valkey", "redis-server", "redis"],
        }
    }

    #[must_use]
    pub fn packages(self) -> (&'static [&'static str], &'static [&'static str]) {
        match self {
            Self::Redis => (&["redis-server"], &["valkey"]),
            Self::Valkey => (&["valkey"], &["valkey"]),
        }
    }
}

/// Sentinel (Redis HA) mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SentinelMode {
    #[default]
    None,
    Sentinel,
}

/// ClamAV management mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ClamavMode {
    /// pgctl installs and converges `clamd` on every core host.
    Managed,
    /// An operator runs `clamd` elsewhere (`KYB_CLAMD_ADDRESS` is set).
    External,
    /// No scanner.
    #[default]
    Disabled,
}

impl ClamavMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Managed => "managed",
            Self::External => "external",
            Self::Disabled => "disabled",
        }
    }
}

/// PostgreSQL role names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PgRoles {
    /// Database owner; runs migrations and seeds only.
    pub owner: String,
    /// Runtime login; a member of [`Self::app_group`].
    pub app: String,
    /// Runtime group with DML-only grants.
    pub app_group: String,
    /// Background worker login (scoped `BYPASSRLS` in production).
    pub worker: String,
    /// Streaming replication role.
    pub replication: String,
}

impl Default for PgRoles {
    fn default() -> Self {
        Self {
            owner: "gw_core_user".to_owned(),
            app: "pgw_app_login".to_owned(),
            app_group: "pgw_app".to_owned(),
            worker: "pgw_worker_login".to_owned(),
            replication: "gw_replicator".to_owned(),
        }
    }
}

/// `[storage.postgres]` configuration/overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PostgresOverrides {
    pub version: Option<u8>,
    pub source: Option<PgSource>,
    pub ram_gb: Option<u32>,
    pub io_method: Option<IoMethod>,
    pub max_connections: Option<u16>,
    pub work_mem_mb: Option<u32>,
    pub synchronous_commit: Option<SyncCommit>,
    pub sync_standbys: Option<bool>,
    pub max_slot_wal_keep_size: Option<String>,
    pub wal_compression: Option<bool>,
    pub log_min_duration_ms: Option<u32>,
    pub hot_standby_feedback: Option<bool>,
    pub data_checksums: Option<bool>,
    pub max_replication_slots: Option<u16>,
    pub max_wal_senders: Option<u16>,
    pub pg_stat_statements: Option<bool>,
    pub ha: Option<HaMode>,
    pub tls: Option<TlsVerify>,
    pub client_cert: Option<ClientCertMode>,
    pub replica_rebuild: Option<bool>,
    pub roles: Option<PgRoles>,
}

/// `[storage.pgbouncer]` configuration/overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PgbouncerOverrides {
    pub enabled: Option<bool>,
    pub port: Option<u16>,
    pub max_client_conn: Option<u32>,
    pub default_pool_size: Option<u32>,
    pub reserve_pool_size: Option<u32>,
    pub max_prepared_statements: Option<u32>,
    pub session_alias: Option<String>,
    pub server_tls: Option<TlsVerify>,
    pub client_tls: Option<TlsVerify>,
    pub listen_addr: Option<String>,
    pub server_lifetime: Option<u32>,
    pub server_idle_timeout: Option<u32>,
}

/// `[storage.patroni]` configuration/overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PatroniOverrides {
    pub scope: Option<String>,
    pub namespace: Option<String>,
    pub restapi_port: Option<u16>,
    pub etcd_client_port: Option<u16>,
    pub etcd_peer_port: Option<u16>,
    pub etcd_data_dir: Option<String>,
    pub etcd_config_dir: Option<String>,
    pub patroni_config_dir: Option<String>,
    pub data_dir: Option<String>,
    pub bin_dir: Option<String>,
    pub superuser: Option<String>,
    pub superuser_password: Option<String>,
    pub restapi_password: Option<String>,
    pub ttl: Option<u32>,
    pub loop_wait: Option<u32>,
    pub retry_timeout: Option<u32>,
    pub maximum_lag_on_failover: Option<u64>,
    pub synchronous_mode: Option<bool>,
    pub use_pg_rewind: Option<bool>,
}

/// `[storage.redis]` configuration/overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct RedisOverrides {
    pub engine: Option<RedisEngine>,
    pub enabled: Option<bool>,
    pub port: Option<u16>,
    pub tls: Option<bool>,
    pub acl: Option<bool>,
    pub core_password: Option<String>,
    pub worker_password: Option<String>,
    pub backup_password: Option<String>,
    pub maxmemory: Option<String>,
    pub maxmemory_policy: Option<String>,
    pub appendonly: Option<bool>,
    pub appendfsync: Option<String>,
    pub ha: Option<SentinelMode>,
    pub sentinel_port: Option<u16>,
    pub sentinel_quorum: Option<u8>,
    pub sentinel_hosts: Option<Vec<String>>,
    pub data_dir: Option<String>,
}

/// `[storage.audit]` / `[storage.log]` configuration/overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct TierOverrides {
    pub database: Option<String>,
    pub owner_role: Option<String>,
    pub writer_role: Option<String>,
    pub writer_password: Option<String>,
    pub owner_password: Option<String>,
    pub retention_months: Option<u32>,
    pub partitions_ahead: Option<u32>,
}

/// `[storage.clamav]` configuration/overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct ClamavOverrides {
    pub mode: Option<ClamavMode>,
    pub address: Option<String>,
    pub tcp_port: Option<u16>,
    pub stream_max_mb: Option<u32>,
    pub min_memory_mb: Option<u32>,
    pub max_threads: Option<u32>,
}

/// `[storage]`: unified storage provisioner settings embedded directly in `PgctlConfig`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct StorageOverrides {
    #[serde(default)]
    pub postgres: PostgresOverrides,
    #[serde(default)]
    pub pgbouncer: PgbouncerOverrides,
    #[serde(default)]
    pub patroni: PatroniOverrides,
    #[serde(default)]
    pub redis: RedisOverrides,
    #[serde(default)]
    pub audit: TierOverrides,
    #[serde(default)]
    pub log: TierOverrides,
    #[serde(default)]
    pub clamav: ClamavOverrides,
}

impl StorageOverrides {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Build strategy selector for `pgctl up` / `pgctl deploy`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BuildStrategyMode {
    /// Build locally when host arch matches targets; otherwise remote/cross.
    #[default]
    Auto,
    /// Always build locally on the control host.
    Local,
    /// Always upload source and compile on the remote build host.
    Remote,
    /// Skip compilation and reuse cached binaries.
    Skip,
}

/// SSH host-key verification policy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KnownHostsPolicy {
    /// Fail unless the host key is already pinned in `known_hosts` (production default).
    #[default]
    Strict,
    /// Prompt interactively for unseen keys; fail on mismatch.
    Prompt,
    /// Trust-on-first-use for unseen keys; **always** fail on mismatch.
    Tofu,
}

/// Hardware resource sizing profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ResourceProfile {
    /// Derive optimal budgets automatically from live `HostTelemetry`.
    #[default]
    Auto,
    /// Conservative memory caps (test/dev VMs).
    Compact,
    /// Balanced compute/database allocation.
    Balanced,
    /// Aggressive database/worker concurrency for dedicated production nodes.
    Performance,
}

/// `[resources]`: hardware-aware resource & worker tuning overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct ResourcePolicyConfig {
    /// Sizing profile.
    pub profile: ResourceProfile,
    /// Explicit worker thread count override for `core-rs`.
    pub core_workers: Option<u16>,
    /// Explicit worker thread count override for edge BFFs.
    pub edge_workers: Option<u16>,
    /// Explicit SQLx connection pool limit override for `core-rs`.
    pub core_db_pool_max: Option<u16>,
    /// Explicit SQLx connection pool limit override for background workers.
    pub worker_db_pool_max: Option<u16>,
    /// Enforce systemd cgroup v2 `MemoryHigh`/`MemoryMax`/`CPUWeight` limits.
    #[serde(default = "default_true")]
    pub cgroup_limits: bool,
    /// Converge `/etc/sysctl.d/90-pgctl.conf`.
    #[serde(default = "default_true")]
    pub sysctl_tuning: bool,
}

fn default_true() -> bool {
    true
}

/// `[admin_bootstrap]`: idempotent initial administrator creation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct AdminBootstrapConfig {
    /// Email of the initial administrator created via `core-rs admin create`.
    pub email: Option<String>,
    /// Reference (`secret:<name>`) to the initial administrator password.
    pub password: Option<String>,
    /// Display name of the initial administrator.
    pub full_name: Option<String>,
    /// Also create development users via `core-rs admin dev-users` (refused in production).
    pub create_dev_users: bool,
    /// Reference (`secret:<name>`) to the shared development password (`DEV_PASSWORD`); required
    /// when `create_dev_users` is set.
    pub dev_password: Option<String>,
    /// Development maker admin (default `dev-admin@payment-gateway.local`).
    pub dev_admin_email: Option<String>,
    /// Development checker admin (default `dev-checker@payment-gateway.local`).
    pub dev_checker_email: Option<String>,
    /// Development merchant user (default `dev-merchant@payment-gateway.local`).
    pub dev_merchant_email: Option<String>,
    /// Additional named superuser admins seeded with the dev password (test team accounts).
    pub dev_extra_admins: Vec<String>,
    /// Leave the development practice merchant unrestricted across applications
    /// (`DEV_MERCHANT_UNSCOPED=true` for `core-rs admin dev-users`). Non-production only; used by
    /// the test server so the Sandbox Studio practice shop can create custom payment links even
    /// though its Live app scope ids differ from Sandbox application ids.
    pub dev_merchant_unscoped: bool,
}

/// `[uat_studio]`: optional UAT Studio portal/backend (development/staging/test only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct UatStudioConfig {
    pub enabled: bool,
    /// Host that serves UAT Studio (default: the first core host).
    pub host: Option<String>,
    /// Loopback backend listener (5299).
    pub port: u16,
    /// Nginx TLS listener of the UAT vhost (443, shared by `server_name`).
    pub nginx_port: u16,
    /// Public FQDN of the UAT vhost; with `tls.mode = "certbot"` it gets its own ACME certificate.
    pub domain: Option<String>,
    pub ssl: bool,
    /// Optional source allowlist for the vhost (empty = any source; basic auth still applies).
    pub allowed_cidrs: Vec<String>,
    /// HTTP basic-auth user in front of UAT Studio (and the mail inbox under `/mail/`).
    pub basic_auth_user: Option<String>,
    /// Reference (`secret:<name>`) to the basic-auth password; required with a public `domain`.
    pub basic_auth_password: Option<String>,
    /// Optional explicit reference for the `uat.datalab@pg.dev` fixture password.
    pub data_lab_password: Option<String>,
    /// Optional explicit reference for the `uat.operator@pg.dev` fixture password.
    pub operator_password: Option<String>,
    /// Optional explicit reference for the `uat.verifier@pg.dev` fixture password.
    pub verifier_password: Option<String>,
    /// Optional explicit reference for the `uat.caseb.owner@uat.local` fixture password.
    pub case_b_owner_password: Option<String>,
    /// Fixture account e-mails passed to the UAT server.
    pub data_lab_email: String,
    pub operator_email: String,
    pub verifier_email: String,
    pub case_b_owner_email: String,
    /// Fixed Sandbox lab merchant id (`UAT_LAB_MERCHANT_ID`); validated as a UUID when enabled.
    pub lab_merchant_id: String,
    /// Endpoint URLs passed to the UAT server.
    pub admin_api_url: String,
    pub merchant_api_url: String,
    pub checkout_api_url: String,
    pub public_checkout_url: String,
    pub admin_portal_url: String,
    pub merchant_portal_url: String,
    pub checkout_portal_url: String,
    pub fake_rails_portal_url: String,
    /// Hostnames the UAT server is allowed to serve.
    pub allowed_hosts: Vec<String>,
    /// Optional public origin override.
    pub public_origin: Option<String>,
    /// Legacy tracks input: non-empty values are rejected by validation (UAT v2 has no tracks API).
    pub tracks: Vec<String>,
}

impl Default for UatStudioConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: None,
            port: ports::UAT_STUDIO_PORT,
            nginx_port: 443,
            domain: None,
            ssl: true,
            allowed_cidrs: Vec::new(),
            basic_auth_user: None,
            basic_auth_password: None,
            data_lab_password: None,
            operator_password: None,
            verifier_password: None,
            case_b_owner_password: None,
            data_lab_email: "uat.datalab@pg.dev".to_owned(),
            operator_email: "uat.operator@pg.dev".to_owned(),
            verifier_email: "uat.verifier@pg.dev".to_owned(),
            case_b_owner_email: "uat.caseb.owner@uat.local".to_owned(),
            lab_merchant_id: "0192f6a0-1111-7111-8111-111111111111".to_owned(),
            admin_api_url: "http://127.0.0.1:4101".to_owned(),
            merchant_api_url: "http://127.0.0.1:4102".to_owned(),
            checkout_api_url: "http://127.0.0.1:4103".to_owned(),
            public_checkout_url: "http://127.0.0.1:8083".to_owned(),
            admin_portal_url: "http://127.0.0.1:8080".to_owned(),
            merchant_portal_url: "http://127.0.0.1:8085".to_owned(),
            checkout_portal_url: "http://127.0.0.1:8083".to_owned(),
            fake_rails_portal_url: "https://127.0.0.1:8447".to_owned(),
            allowed_hosts: vec![
                "127.0.0.1".to_owned(),
                "localhost".to_owned(),
                "[::1]".to_owned(),
                "uat.pg.lan".to_owned(),
            ],
            public_origin: None,
            tracks: Vec::new(),
        }
    }
}

/// `[mail_sink]`: optional local SMTP + web inbox sink (development/test only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct MailSinkConfig {
    pub enabled: bool,
    pub smtp_port: u16,
    pub http_port: u16,
}

impl Default for MailSinkConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            smtp_port: ports::MAIL_SINK_SMTP_PORT,
            http_port: ports::MAIL_SINK_HTTP_PORT,
        }
    }
}

/// `[certbot]`: ACME / Let's Encrypt automation settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct CertbotConfig {
    /// Contact email passed to `certbot certonly --email`.
    pub email: Option<String>,
    /// Use Let's Encrypt staging CA (`--staging`).
    pub staging: bool,
    /// Automatically obtain missing public certificates via HTTP-01 webroot before enabling TLS vhosts.
    pub auto_issue: bool,
    /// Webroot directory served for `.well-known/acme-challenge/`.
    pub webroot_dir: String,
}

impl Default for CertbotConfig {
    fn default() -> Self {
        Self {
            email: None,
            staging: false,
            auto_issue: true,
            webroot_dir: "/var/www/acme".to_owned(),
        }
    }
}
