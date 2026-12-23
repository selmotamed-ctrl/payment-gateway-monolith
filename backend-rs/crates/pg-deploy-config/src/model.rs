//! Declarative desired state (`pgctl.toml`).
//!
//! Port of `deploy/lib/configSchema.ts` (the 282-key `deploy.env` object) into the TOML model of
//! chapter 7 §7, D0-T01. The model is deliberately *declarative*: it describes what must exist, not
//! how to install it, so `pgctl plan` can diff it against a running fleet.
//!
//! Rules that the model itself enforces:
//!
//! - every table denies unknown keys, so a typo (`prot = 4000`) fails on the operator's machine
//!   instead of halfway through a deploy (the TS engine achieved this with `z.strictObject`);
//! - secrets are never values, only references into `secrets.age` (`secret:<name>`); a literal
//!   secret is rejected by validation;
//! - `environment` defaults to `production`, exactly like the TS fail-safe (`DEPLOY_ENV` unset
//!   means production);
//! - the service ports are 4000/4101/4102/4103/4104/4090/4095 today (see [`crate::ports`]).
//!
//! Extensions beyond the minimum field list in the task are documented on the field and exist
//! because the planner or a validation rule needs them: `hosts[].ssh_port`,
//! `hosts[].service_port` (the `nodeId@sshHost:sshPort:privateIp:servicePort` grammar),
//! `database.owner_role`/`app_role`/`replication_role` (the `pg_*` guard and the app/owner split),
//! `tls.rotate`/`leaf_days`/`renew_within_days`, `network.lan_allowlist`/`core_back_urls`,
//! `deployment.keep_releases`, and the object-storage and backup settings the daemons need.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ports;

/// The only supported document version. Bumped for a breaking model change, never for a new
/// optional field.
pub const CONFIG_VERSION: u32 = 1;

/// Deployment environment. `Production` is the default so a missing `[deployment]` table cannot
/// silently enable test tooling (port of the TS `DEPLOY_ENV` fail-safe).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Environment {
    /// Customer traffic. Test tooling is refused unless explicitly opted in.
    #[default]
    Production,
    /// Pre-production with production-like guards.
    Staging,
    /// Developer machines; Fake Rails and seeds are allowed.
    Development,
    /// CI and throwaway test servers.
    Test,
}

impl Environment {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Production => "production",
            Self::Staging => "staging",
            Self::Development => "development",
            Self::Test => "test",
        }
    }

    #[must_use]
    pub fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }
}

/// How `pgctl apply` reconciles a host. Port of the TS `DEPLOY_MODE` enum; `rolling-update` is
/// accepted for compatibility and behaves like `update` (chapter 7 §18: the TS no-op is retired,
/// rolling batches are the mechanism).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DeployMode {
    /// Probe the host and choose fresh or update.
    #[default]
    Auto,
    /// Wipe and rebuild the managed services.
    Fresh,
    /// Converge an existing installation.
    Update,
    /// Accepted alias of `update` (rolling batches are controlled by `--rolling-batch`).
    RollingUpdate,
}

impl DeployMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Fresh => "fresh",
            Self::Update => "update",
            Self::RollingUpdate => "rolling-update",
        }
    }
}

/// Which implementation serves a service (chapter 7 §10).
///
/// The TypeScript stack is retired: every service defaults to the Rust (systemd)
/// implementation. `ts` and `both` are still *parsed* so historical `pgctl.toml` files and
/// cutover state documents load, but new configurations should omit `impl` (or write `rs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ImplKind {
    /// Retired: the TypeScript service (PM2). Accepted only for historical configs.
    Ts,
    /// The Rust service (systemd) — the default. `rust` is accepted as an alias in TOML.
    #[default]
    #[serde(alias = "rust")]
    Rs,
    /// Retired: TS and Rust side by side during the port (TS port + Rust coexistence port).
    Both,
}

impl ImplKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ts | Self::Both => "ts",
            Self::Rs => "rs",
        }
    }
}

/// A role a host carries. Port of `ROLE_NAMES` + `STORAGE_ROLE_NAMES` in `configSchema.ts`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// Legacy externally managed PostgreSQL host (`DB_*` compatibility path).
    Db,
    /// Application core.
    Core,
    /// Admin edge BFF + SPA.
    Admin,
    /// Merchant edge BFF + SPA.
    Merchant,
    /// Checkout edge BFF + SPA.
    Checkout,
    /// Fake Payment Rails emulator.
    FakeRails,
    /// PostgreSQL 18 primary.
    PgPrimary,
    /// PostgreSQL 18 streaming replica.
    PgReplica,
    /// PgBouncer (co-located with a PostgreSQL node).
    Pgbouncer,
    /// Redis / Valkey.
    Redis,
    /// Dedicated tamper-evident audit database.
    AuditDb,
    /// Dedicated operational log database.
    LogDb,
    /// Backup daemon host.
    Backup,
    /// Shared object and asset storage daemon host.
    ObjectStorage,
}

impl Role {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Db => "db",
            Self::Core => "core",
            Self::Admin => "admin",
            Self::Merchant => "merchant",
            Self::Checkout => "checkout",
            Self::FakeRails => "fake-rails",
            Self::PgPrimary => "pg-primary",
            Self::PgReplica => "pg-replica",
            Self::Pgbouncer => "pgbouncer",
            Self::Redis => "redis",
            Self::AuditDb => "audit-db",
            Self::LogDb => "log-db",
            Self::Backup => "backup",
            Self::ObjectStorage => "object-storage",
        }
    }

    /// True for the roles that host a PostgreSQL listener (they may share 5432, like the TS engine
    /// allows for co-located primary/audit/log databases).
    #[must_use]
    pub fn is_postgres_family(self) -> bool {
        matches!(
            self,
            Self::Db | Self::PgPrimary | Self::PgReplica | Self::AuditDb | Self::LogDb
        )
    }
}

/// Database ownership model. `Managed` means `pgctl` provisions and owns the cluster (the TS
/// `PG_MANAGE_VIA_SSH` path); `External` is an operator-managed server reached with `DATABASE_URL`
/// (the TS `DB_*` compatibility path).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DatabaseMode {
    /// `pgctl` installs PostgreSQL 18 and manages roles, HBA and certificates.
    Managed,
    /// The operator owns the server; `pgctl` only connects.
    #[default]
    External,
}

impl DatabaseMode {
    #[must_use]
    pub fn is_managed(self) -> bool {
        matches!(self, Self::Managed)
    }
}

/// PostgreSQL client TLS posture (`[database].tls_mode`, `DATABASE_TLS_MODE`).
///
/// `managed` keeps the internal CA and `verify-full` of a pgctl-provisioned cluster. `external`
/// uses operator-supplied CA/client material (or the host root store) and never reads the internal
/// PKI. `off` disables TLS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DatabaseTlsMode {
    /// pgctl internal CA, `verify-full` and the per-role client leaf (managed cluster default).
    #[default]
    Managed,
    /// Operator-managed PKI: configured certificates or the host root store.
    External,
    /// Plaintext/opportunistic TLS (loopback or a trusted network).
    Off,
}

impl DatabaseTlsMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Managed => "managed",
            Self::External => "external",
            Self::Off => "off",
        }
    }
}

/// TLS posture for the public vhosts. Port of `SSL_MODES` plus `mtls` for internal-only boxes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TlsMode {
    /// ACME (Let's Encrypt) certificates, renewed by a systemd timer.
    #[default]
    Certbot,
    /// Operator-supplied certificate and key paths.
    Custom,
    /// Self-signed leaf, development and LAN only (refused in production).
    SelfSigned,
    /// Internal mTLS CA only; no public vhost is served.
    Mtls,
}

impl TlsMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Certbot => "certbot",
            Self::Custom => "custom",
            Self::SelfSigned => "self-signed",
            Self::Mtls => "mtls",
        }
    }

    #[must_use]
    pub fn is_public(self) -> bool {
        matches!(self, Self::Certbot | Self::Custom)
    }
}

/// Backup engine. `pg-native` is the default and `auto` resolves to it (ADR-0004; port of
/// `resolveBackupEngineMode`), because it is the only engine verified end to end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BackupEngine {
    /// The daemon's own `pg_basebackup` / `pg_receivewal` / WAL-over-mTLS engine.
    #[default]
    PgNative,
    /// WAL-G 3.0.9 (co-located with the primary only).
    WalG,
    /// Barman 3.10.1 (dedicated backup host).
    Barman,
    /// Alias of `pg-native`.
    Auto,
}

impl BackupEngine {
    /// Resolve the accepted `auto` alias. Port of `resolveBackupEngineMode`.
    #[must_use]
    pub fn effective(self) -> Self {
        match self {
            Self::Auto => Self::PgNative,
            other => other,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self.effective() {
            Self::PgNative | Self::Auto => "pg-native",
            Self::WalG => "wal-g",
            Self::Barman => "barman",
        }
    }
}

/// Who runs the S3 object store used by the backup daemon (port of `BACKUP_S3_MODE`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum S3Mode {
    /// Managed when the endpoint resolves to the backup host, external otherwise.
    #[default]
    Auto,
    /// An existing MinIO/R2/AWS; `pgctl` only verifies it.
    External,
    /// `pgctl` installs and configures MinIO on the backup host.
    ManagedMinio,
}

/// Synthetic seeder volume. Port of `SYNTHETIC_SEED_PROFILE`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SeedProfile {
    /// CI and laptops.
    #[default]
    Compact,
    /// A realistic demo history.
    Standard,
    /// Load-test volume.
    Stress,
}

impl SeedProfile {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "COMPACT",
            Self::Standard => "STANDARD",
            Self::Stress => "STRESS",
        }
    }
}

/// KYB document scanner mode (port of `KYB_SCANNER_MODE`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KybScannerMode {
    /// Built-in content gate (EICAR + active-content sniffing); no malware engine.
    #[default]
    Eicar,
    /// Leave every document PENDING (reviewers cannot preview it).
    Disabled,
    /// Scan with ClamAV `clamd` (AUTO-06).
    Clamd,
}

impl KybScannerMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Eicar => "eicar",
            Self::Disabled => "disabled",
            Self::Clamd => "clamd",
        }
    }
}

/// PostgreSQL I/O method (port of `PG_IO_METHOD`). `worker` is the safe default because io_uring
/// needs kernel/container support.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PgIoMethod {
    /// Thread-pooled I/O; works everywhere.
    #[default]
    Worker,
    /// Linux io_uring, when the kernel and container allow it.
    #[serde(rename = "io_uring")]
    IoUring,
    /// Synchronous I/O.
    Sync,
}

impl PgIoMethod {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Worker => "worker",
            Self::IoUring => "io_uring",
            Self::Sync => "sync",
        }
    }
}

/// Backup compression algorithm (port of `BACKUP_COMPRESSION`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BackupCompression {
    /// Zstandard (default).
    #[default]
    Zstd,
    /// LZ4.
    Lz4,
    /// LZMA.
    Lzma,
    /// Brotli.
    Brotli,
    /// No compression.
    #[serde(rename = "none")]
    Uncompressed,
}

impl BackupCompression {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Zstd => "zstd",
            Self::Lz4 => "lz4",
            Self::Lzma => "lzma",
            Self::Brotli => "brotli",
            Self::Uncompressed => "none",
        }
    }
}

/// SMTP security mode (port of `SMTP_SECURITY`). The TS values are upper case.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum SmtpSecurity {
    /// Implicit TLS (usually port 465).
    Tls,
    /// STARTTLS upgrade (usually port 587).
    #[default]
    Starttls,
    /// Plain text; refused in production.
    None,
}

impl SmtpSecurity {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tls => "TLS",
            Self::Starttls => "STARTTLS",
            Self::None => "NONE",
        }
    }
}

/// `[deployment.watch]`: post-deploy watch window (chapter 7 §12, D3-T03).
///
/// The window monitors health, 5xx rate, p95 latency and worker errors; breaching a threshold
/// triggers an automatic rollback of the services changed by the deploy (never of migrations).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Watch {
    /// Whether the watch window runs after a deploy.
    pub enabled: bool,
    /// Window length in minutes (default 10).
    pub window_minutes: u16,
    /// Maximum error rate in basis points (500 = 5%).
    pub max_error_bps: u32,
    /// Maximum p95 latency in milliseconds.
    pub max_p95_ms: u32,
    /// Maximum worker errors seen in the window.
    pub max_worker_errors: u32,
    /// Roll back automatically when a threshold is breached.
    pub auto_rollback: bool,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            enabled: true,
            window_minutes: 10,
            max_error_bps: 500,
            max_p95_ms: 1_500,
            max_worker_errors: 50,
            auto_rollback: true,
        }
    }
}

/// `[deployment]`: identity and lifecycle of this installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Deployment {
    /// Short installation name, used in logs and release manifests.
    pub name: String,
    /// Target environment; `production` is the fail-safe default.
    pub environment: Environment,
    /// Reconcile mode.
    pub mode: DeployMode,
    /// Pinned release identifier (`pg-release-<version>-<sha>`); empty means "latest built".
    pub release: Option<String>,
    /// Releases kept per host for rollback (TS `KEEP_RELEASES`).
    pub keep_releases: u32,
    /// Nodes per rolling batch (TS `ROLLING_BATCH_SIZE`, 1..100).
    pub rolling_batch_size: u16,
    /// Pinned Bun release installed on the deployed hosts (TS `BUN_VERSION`).
    pub bun_version: String,
    /// SHA-256 of `bun-linux-x64.zip` (64 hex characters, TS `BUN_SHA256`); empty means "reuse
    /// an installed bun".
    pub bun_sha256: Option<String>,
    /// Post-deploy watch window.
    pub watch: Watch,
    /// Build strategy (`auto` | `local` | `remote` | `skip`).
    pub build_strategy: crate::storage_model::BuildStrategyMode,
    /// SSH host-key pinning policy (`strict` | `prompt` | `tofu`).
    pub known_hosts_policy: crate::storage_model::KnownHostsPolicy,
    /// Max concurrent SSH host operations during independent stages.
    pub parallel: u16,
    /// Auto-generate missing internal secrets when compiling a `.env` input.
    pub auto_generate_missing_secrets: bool,
    /// Declares this deployment a testing server (`TESTING_SERVER`; new canonical key).
    ///
    /// A testing-server designation is non-production only: production validation refuses it
    /// with `TESTING_SERVER_PRODUCTION_FORBIDDEN` before any attestation key is generated. On a
    /// non-production testing server the deploy control host issues a signed Ed25519 attestation
    /// that lets the Live plane use emulator provider integrations through normal provider
    /// configuration. Legacy `IS_TEST_SERVER` / `services.core.is_test_server` is accepted as a
    /// deprecated alias on non-production deployments only.
    pub testing_server: bool,
    /// Provider policy flag for official provider sandbox APIs on a testing-server Live plane
    /// (`ALLOW_OFFICIAL_SANDBOX_ON_LIVE`). Default `false`. Only meaningful on a non-production
    /// testing server; validation rejects it in production or without `testing_server`.
    pub allow_official_sandbox_on_live: bool,
}

impl Default for Deployment {
    fn default() -> Self {
        Self {
            name: "payment-gateway".to_owned(),
            environment: Environment::Production,
            mode: DeployMode::Auto,
            release: None,
            keep_releases: 5,
            rolling_batch_size: 1,
            bun_version: "1.4.4".to_owned(),
            bun_sha256: None,
            watch: Watch::default(),
            build_strategy: crate::storage_model::BuildStrategyMode::Auto,
            known_hosts_policy: crate::storage_model::KnownHostsPolicy::Strict,
            parallel: 8,
            auto_generate_missing_secrets: false,
            testing_server: false,
            allow_official_sandbox_on_live: false,
        }
    }
}

/// One machine in the fleet.
///
/// `name` is the TS `nodeId`; `address` is the SSH host; `private_ip` is the LAN address written
/// into TLS SANs and firewall rules; `public_ip` is only used for public vhost verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Host {
    /// Unique node id (`core-1`, `db-1`, `obj-1`).
    pub name: String,
    /// SSH address or DNS name (IPv4, IPv6 or a hostname; the TS grammar was IPv4-only).
    pub address: String,
    /// SSH port.
    pub ssh_port: u16,
    /// SSH/unix account.
    pub ssh_user: String,
    /// Roles carried by this host.
    pub roles: Vec<Role>,
    /// LAN address advertised to peers (TLS SAN + firewall allowlists).
    pub private_ip: String,
    /// Public address of the host, when it terminates public vhosts.
    pub public_ip: String,
    /// Listener of the host's primary service when it differs from the service default.
    /// Port of the `servicePort` field of the TS node grammar.
    pub service_port: Option<u16>,
    /// Private key path used by `pgctl` (chapter 7 §5 per-node SSH; expands `~`).
    pub ssh_key: Option<String>,
    /// Reference to the sudo password (`secret:<name>`), written to the channel's stdin, never argv.
    pub sudo_password: Option<String>,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            name: String::new(),
            address: String::new(),
            ssh_port: 22,
            ssh_user: "deploy".to_owned(),
            roles: Vec::new(),
            private_ip: String::new(),
            public_ip: String::new(),
            service_port: None,
            ssh_key: None,
            sudo_password: None,
        }
    }
}

impl Host {
    /// The address peers and certificates use: the private IP when set, otherwise the SSH address.
    #[must_use]
    pub fn peer_address(&self) -> &str {
        if self.private_ip.is_empty() {
            &self.address
        } else {
            &self.private_ip
        }
    }

    #[must_use]
    pub fn has_role(&self, role: Role) -> bool {
        self.roles.contains(&role)
    }
}

/// `[services.core]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct CoreService {
    /// Whether the Live core is part of this deployment (always true in practice).
    pub enabled: bool,
    /// Implementation: `rs` (the TypeScript implementation is retired; `ts` is historical).
    #[serde(rename = "impl")]
    pub implementation: ImplKind,
    /// Live core listener (4000 in the TS engine).
    pub port: u16,
    /// Sandbox core listener (4005).
    pub sandbox_port: u16,
    /// Instances per host (the TS node array length on one box).
    pub replicas: u16,
    /// Workers enabled in this implementation (coexistence hand-off lists).
    pub workers: Vec<String>,
    /// Release tree on the core hosts (TS `CORE_REMOTE_DIR`).
    pub remote_dir: String,
    /// Reference to the master encryption key (TS `KMS_MASTER_KEY`).
    pub kms_master_key: Option<String>,
    /// Key identifier metadata (TS `KMS_MASTER_KEY_ID`).
    pub kms_master_key_id: String,
    /// Reference to optional 64-hex lab/tooling key material (TS `KMS_MASTER_KEY_HEX`).
    pub kms_master_key_hex: Option<String>,
    /// Reference to the optional explicit key ring (`KMS_KEYS_JSON`, `{"keyId":"base64"}`).
    /// When set, the core units receive it through `LoadCredential=KMS_KEYS_JSON:...` beside
    /// `KMS_MASTER_KEY`; the Vault reads `$CREDENTIALS_DIRECTORY/KMS_KEYS_JSON` first.
    pub kms_keys_json: Option<String>,
    /// Ed25519 session signing (`SESSION_SIGNING_V2_ENABLED`, E-SEC-01). Default `false` keeps
    /// the historical HS256 tokens until the seed is installed and the rollout is intentional.
    pub session_signing_v2_enabled: bool,
    /// Reference to the Ed25519 seed (`SESSION_SIGNING_ED25519_SEED`). Delivered as the
    /// `session_signing_ed25519_seed` `LoadCredential`; the core also accepts the env value.
    pub session_signing_ed25519_seed: Option<String>,
    /// Optional explicit Ed25519 key id (`SESSION_SIGNING_KEY_ID`); the core derives a kid from
    /// the seed when this is absent.
    pub session_signing_key_id: Option<String>,
    /// Refresh-token family rotation (`SESSION_REFRESH_TOKENS_ENABLED`); absent follows
    /// `session_signing_v2_enabled`.
    pub session_refresh_tokens_enabled: Option<bool>,
    /// Refresh-token lifetime in seconds (`SESSION_REFRESH_TTL_SECONDS`, default 30 days).
    pub session_refresh_ttl_seconds: u32,
    /// Vault v2 writes (`VAULT_V2_WRITE_ENABLED`, E-SEC-03). Default `false` keeps v1 reads/writes.
    pub vault_v2_write_enabled: bool,
    /// Per-key active Vault v2 versions (`VAULT_V2_ACTIVE_VERSIONS`, `{"keyClass":2}`).
    pub vault_v2_active_versions: BTreeMap<String, u32>,
    /// Bind the AAD to the row context on Vault v2 writes (`VAULT_V2_BOUND_AAD_ENABLED`).
    pub vault_v2_bound_aad_enabled: bool,
    /// Initial routing width of the system GL accounts (TS `STORAGE_SHARD_COUNT`, 1..256).
    pub storage_shard_count: u16,
    /// Maximum replica lag before reads fall back to the primary (TS `READ_REPLICA_MAX_LAG_MS`).
    pub read_replica_max_lag_ms: u32,
    /// KYB document scanner mode (TS `KYB_SCANNER_MODE`).
    pub kyb_scanner_mode: KybScannerMode,
    /// ClamAV `clamd` address; empty means the deploy installs a loopback daemon (TS `KYB_CLAMD_ADDRESS`).
    pub kyb_clamd_address: String,
    /// Re-scan a CLEAN KYB document after this many days; 0 disables (TS `KYB_RESCAN_DAYS`).
    pub kyb_rescan_days: u16,
    /// Currency used by aggregates and defaults (TS `BASE_CURRENCY`).
    pub base_currency: String,
    /// IANA timezone of business-day and deadline calculations (TS `GATEWAY_TIMEZONE`).
    pub gateway_timezone: String,
    /// Deprecated legacy alias of [`Deployment::testing_server`] (TS `IS_TEST_SERVER`).
    ///
    /// New configurations set `deployment.testing_server` / `TESTING_SERVER`. A true legacy value
    /// is still honoured on non-production deployments (with a deprecation warning) and refused
    /// in production; `TESTING_SERVER` takes precedence when both are configured.
    pub is_test_server: bool,
}

impl Default for CoreService {
    fn default() -> Self {
        Self {
            enabled: true,
            implementation: ImplKind::Rs,
            port: ports::CORE_PORT,
            sandbox_port: ports::CORE_SANDBOX_PORT,
            replicas: 1,
            workers: Vec::new(),
            remote_dir: "/var/www/pg-core".to_owned(),
            kms_master_key: None,
            kms_master_key_id: "v1".to_owned(),
            kms_master_key_hex: None,
            kms_keys_json: None,
            session_signing_v2_enabled: false,
            session_signing_ed25519_seed: None,
            session_signing_key_id: None,
            session_refresh_tokens_enabled: None,
            session_refresh_ttl_seconds: 30 * 24 * 60 * 60,
            vault_v2_write_enabled: false,
            vault_v2_active_versions: BTreeMap::new(),
            vault_v2_bound_aad_enabled: false,
            storage_shard_count: 16,
            read_replica_max_lag_ms: 2_000,
            kyb_scanner_mode: KybScannerMode::Eicar,
            kyb_clamd_address: String::new(),
            kyb_rescan_days: 30,
            base_currency: "LYD".to_owned(),
            gateway_timezone: "Africa/Tripoli".to_owned(),
            is_test_server: false,
        }
    }
}

/// The admin portal: LAN-only, self-signed or certbot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct AdminEdge {
    /// Whether the admin tier is deployed.
    pub enabled: bool,
    /// `admin-back` listener (4101).
    pub port: u16,
    /// nginx LAN listener (8443, never router-forwarded).
    pub nginx_port: u16,
    /// Public hostname when the admin portal is exposed through a vhost.
    ///
    /// Distinct from [`Self::domain`]: a public host is a TLS identity and must appear in
    /// `tls.certbot_domains` in certbot mode, while the admin `server_name` is LAN-only.
    pub public_host: Option<String>,
    /// Nginx `server_name` of the LAN admin vhost (`ADMIN_DOMAIN`), usually an internal name.
    ///
    /// Never added to `tls.certbot_domains`: the admin portal is not publicly resolvable.
    pub domain: Option<String>,
    /// Serve the admin portal over TLS (`ADMIN_SSL`).
    pub ssl: bool,
    /// Release tree on the admin hosts (TS `ADMIN_REMOTE_DIR`).
    pub remote_dir: String,
    /// Master switch for action/export checklists (`ADMIN_SHOW_CHECKLISTS`); unset means the
    /// legacy `show_snapshot_export_checklist` value is used.
    pub show_checklists: Option<bool>,
    /// Legacy per-checklist switch (`ADMIN_SHOW_SNAPSHOT_EXPORT_CHECKLIST`).
    pub show_snapshot_export_checklist: bool,
    /// Show the contextual help panels (`ADMIN_SHOW_HELP_PANELS`).
    pub show_help_panels: bool,
    /// Expose the admin portal publicly on `public_host` (`ADMIN_EXPOSE_PUBLIC`).
    ///
    /// The vhost then drops the LAN allowlist, adds the HTTP redirect/ACME listener and uses the
    /// public certificate. Outside `development`/`test` this also requires
    /// [`Self::acknowledge_public_risk`] (`ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED`).
    pub expose_public: bool,
    /// Operator acknowledgement that a publicly reachable admin portal widens the attack surface
    /// of the back office (`ADMIN_ACKNOWLEDGE_PUBLIC_RISK`).
    pub acknowledge_public_risk: bool,
}

impl AdminEdge {
    /// True when the admin vhost is published on `public_host` instead of the LAN listener.
    #[must_use]
    pub fn is_public(&self) -> bool {
        self.expose_public
            && self
                .public_host
                .as_deref()
                .is_some_and(|host| !host.trim().is_empty())
    }
}

impl Default for AdminEdge {
    fn default() -> Self {
        Self {
            enabled: true,
            port: ports::ADMIN_BACK_PORT,
            nginx_port: ports::ADMIN_NGINX_LAN_PORT,
            public_host: None,
            domain: None,
            ssl: true,
            remote_dir: "/var/www/pg-admin".to_owned(),
            show_checklists: None,
            show_snapshot_export_checklist: true,
            show_help_panels: true,
            expose_public: false,
            acknowledge_public_risk: false,
        }
    }
}

/// A public portal (merchant or checkout).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PublicEdge {
    /// Whether this portal is deployed.
    pub enabled: bool,
    /// Backend listener (4102 merchant, 4103 checkout).
    pub port: u16,
    /// Public TLS listener (443).
    pub nginx_port: u16,
    /// LAN-only listener without a domain (8081/8082); `None` disables it.
    pub lan_port: Option<u16>,
    /// Public hostname; must be present in `tls.certbot_domains` in certbot mode.
    pub public_host: Option<String>,
    /// Optional explicit payer origin override (`CHECKOUT_PUBLIC_BASE_URL`; checkout only).
    #[serde(default)]
    pub public_base_url: Option<String>,
    /// Public plain-HTTP listener (`MERCHANT_HTTP_PORT`/`CHECKOUT_HTTP_PORT`, usually 80).
    pub http_port: u16,
    /// Serve the LAN-only listener over TLS (`*_LAN_SSL`).
    pub lan_ssl: bool,
    /// Serve the public vhost over TLS (`MERCHANT_SSL`/`CHECKOUT_SSL`).
    pub ssl: bool,
    /// Per-portal TLS posture; `None` follows `tls.mode` (the TS engine has one mode per portal
    /// and the TOML model keeps the unified `tls.mode` for compatibility).
    pub ssl_mode: Option<TlsMode>,
    /// Custom certificate path when `ssl_mode = "custom"` (`*_SSL_CERT_PATH`).
    pub ssl_cert_path: Option<String>,
    /// Custom private-key path when `ssl_mode = "custom"` (`*_SSL_KEY_PATH`).
    pub ssl_key_path: Option<String>,
    /// Release tree on the portal hosts (`*_REMOTE_DIR`).
    pub remote_dir: String,
    /// Checkout payer rate limit (`PAY_RATE_LIMIT_MAX`); ignored by the merchant portal.
    pub pay_rate_limit_max: u32,
}

impl Default for PublicEdge {
    fn default() -> Self {
        Self {
            enabled: true,
            port: ports::MERCHANT_BACK_PORT,
            nginx_port: ports::MERCHANT_HTTPS_PORT,
            lan_port: None,
            public_host: None,
            public_base_url: None,
            http_port: ports::MERCHANT_HTTP_PORT,
            lan_ssl: true,
            ssl: true,
            ssl_mode: None,
            ssl_cert_path: None,
            ssl_key_path: None,
            remote_dir: "/var/www/pg-merchant".to_owned(),
            pay_rate_limit_max: 120,
        }
    }
}

/// `[services.edges]`: the three mTLS edge BFFs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Edges {
    /// Whether the edge tier is deployed at all.
    pub enabled: bool,
    /// Implementation: `rs` (the TypeScript implementation is retired; per-tier `ts` is historical).
    #[serde(rename = "impl")]
    pub implementation: ImplKind,
    /// Instances of each edge per host.
    pub replicas: u16,
    /// Worker list (unused by the edges; kept so every service has the same shape).
    pub workers: Vec<String>,
    /// Admin portal.
    pub admin: AdminEdge,
    /// Merchant portal.
    pub merchant: PublicEdge,
    /// Checkout portal.
    pub checkout: PublicEdge,
}

impl Default for Edges {
    fn default() -> Self {
        Self {
            enabled: true,
            implementation: ImplKind::Rs,
            replicas: 1,
            workers: Vec::new(),
            admin: AdminEdge::default(),
            merchant: PublicEdge {
                port: ports::MERCHANT_BACK_PORT,
                lan_port: Some(ports::MERCHANT_LAN_PORT),
                ..PublicEdge::default()
            },
            checkout: PublicEdge {
                port: ports::CHECKOUT_BACK_PORT,
                lan_port: Some(ports::CHECKOUT_LAN_PORT),
                remote_dir: "/var/www/pg-checkout".to_owned(),
                ..PublicEdge::default()
            },
        }
    }
}

/// Persistence backend of the Fake Rails emulator.
///
/// Deployed environments and local launchers use the dedicated PostgreSQL 18 database
/// (`postgres`, mandatory in production). The embedded SQLite store is retained only for
/// single-process unit tests and explicit non-deployed development runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FakeRailsStoreMode {
    /// Dedicated PostgreSQL 18 database (`FAKE_RAILS_STORE=postgres`).
    #[default]
    Postgres,
    /// Embedded single-process SQLite file (`FAKE_RAILS_STORE=sqlite`); refused in production.
    Sqlite,
}

impl FakeRailsStoreMode {
    /// Environment value spelling (`postgres` | `sqlite`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Sqlite => "sqlite",
        }
    }
}

/// `[services.fake-rails]`: the Fake Payment Rails emulator (mandatory infrastructure).
///
/// Since v39/Fake Rails redesign the emulator runs in every deployment including production; the
/// Sandbox plane exclusively talks to it and production adds TLS/HTTPS, narrow tester-allowlist
/// and explicit secret requirements. `allow_in_production` remains parseable for old documents
/// but is deprecated and ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct FakeRailsService {
    /// Whether Fake Rails is deployed (mandatory: validation refuses `false`).
    pub enabled: bool,
    /// Implementation: `rs` (the TypeScript implementation is retired; `ts` is historical).
    #[serde(rename = "impl")]
    pub implementation: ImplKind,
    /// Backend listener (4104, loopback).
    pub port: u16,
    /// nginx listener (8444).
    pub nginx_port: u16,
    /// Instances per host / replica hosts.
    pub replicas: u16,
    /// Worker list (unused).
    pub workers: Vec<String>,
    /// Deprecated and ignored (`FAKE_RAILS_ALLOW_IN_PRODUCTION`). Fake Rails is mandatory in every
    /// environment; production is accepted when the hardening checks pass. Kept so historical
    /// configurations parse; validation emits a deprecation warning when it is `true`.
    pub allow_in_production: bool,
    /// Public hostname of the tester portal.
    pub public_host: Option<String>,
    /// Release tree on the Fake Rails host (TS `FAKE_RAILS_REMOTE_DIR`).
    pub remote_dir: String,
    /// Serve the Fake Rails vhost over TLS (`FAKE_RAILS_SSL`).
    pub ssl: bool,
    /// TLS posture of the Fake Rails vhost (TS `FAKE_RAILS_SSL_MODE`, default `self_signed`).
    pub ssl_mode: TlsMode,
    /// Base URL the core uses to reach Fake Rails (TS `FAKE_RAILS_PUBLIC_BASE_URL`).
    pub public_base_url: String,
    /// Client CIDRs allowed on the Fake Rails listener (`FAKE_RAILS_ALLOWED_CIDRS`).
    pub allowed_cidrs: Vec<String>,
    /// Host headers accepted by Fake Rails (`FAKE_RAILS_ALLOWED_HOSTS`).
    pub allowed_hosts: Vec<String>,
    /// Tester portal administrator (`FAKE_RAILS_ADMIN_USER`).
    pub admin_user: Option<String>,
    /// Reference to the tester portal password (`FAKE_RAILS_ADMIN_PASSWORD`).
    pub admin_password: Option<String>,
    /// Reference to the portal JWT signing secret (`FAKE_RAILS_JWT_SECRET`).
    pub jwt_secret: Option<String>,
    /// Reference to the synthetic-seeder token (`FAKE_RAILS_SEEDER_TOKEN`).
    pub seeder_token: Option<String>,
    /// Reference to the Sandbox control-plane token (`FAKE_RAILS_CONTROL_TOKEN`).
    pub control_token: Option<String>,
    /// Legacy single-host SSH address (`FAKE_RAILS_SSH_HOST`); `None` uses `hosts[]`.
    pub ssh_host: Option<String>,
    /// Legacy single-host SSH port (`FAKE_RAILS_SSH_PORT`).
    pub ssh_port: u16,
    /// Legacy single-host SSH account (`FAKE_RAILS_SSH_USER`).
    pub ssh_user: String,
    /// Legacy single-host LAN address (`FAKE_RAILS_PRIVATE_IP`).
    pub private_ip: Option<String>,
    /// Persistence backend (`FAKE_RAILS_STORE`): dedicated PostgreSQL in deploys, SQLite only
    /// for explicit non-deployed development/tests. Production refuses `sqlite`.
    pub store_mode: FakeRailsStoreMode,
    /// Dedicated Fake Rails database name (`FAKE_RAILS_DB_NAME`, default `payment_gateway_fake_rails`).
    pub database_name: String,
    /// Dedicated Fake Rails owner/login role (`FAKE_RAILS_DB_USER`, default `gw_fake_rails`).
    pub database_user: String,
    /// Reference to the Fake Rails database password (`secret:<name>`).
    pub database_password: Option<String>,
    /// Optional explicit PostgreSQL host for the Fake Rails database (default: the primary
    /// PostgreSQL host / `database.host`). The database is separate from Live and Sandbox.
    pub database_host: Option<String>,
    /// Optional explicit PostgreSQL port for the Fake Rails database (default: `database.port`).
    pub database_port: Option<u16>,
    /// Maximum pooled database connections of the Fake Rails service (`FAKE_RAILS_DB_POOL_SIZE`).
    pub database_pool_size: u16,
    /// Optional explicit DSN reference (`FAKE_RAILS_DATABASE_URL`, `secret:<name>`); overrides
    /// the composed host/port/user/password/name URL.
    pub database_url: Option<String>,
    /// Require provider authentication on Fake Rails APIs (`FAKE_RAILS_REQUIRE_PROVIDER_AUTH`).
    /// Mandatory in every deployed environment; validation rejects `false`.
    pub require_provider_auth: bool,
    /// Reference to the bootstrap provider API key (`FAKE_RAILS_PROVIDER_API_KEY`).
    pub provider_api_key: Option<String>,
    /// Reference to the bootstrap provider API secret (`FAKE_RAILS_PROVIDER_API_SECRET`).
    pub provider_api_secret: Option<String>,
    /// Reference to the persistent PKCS#8 RSA-2048 webhook signing key
    /// (`FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY`), delivered to Fake Rails as a `LoadCredential`
    /// PEM file and exported through `FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH`. Required in
    /// production; auto-generated in non-production when `AUTO_GENERATE_MISSING_SECRETS=true`.
    pub webhook_rsa_private_key: Option<String>,
    /// Optional custom TLS certificate path for the tester/provider vhost
    /// (`FAKE_RAILS_SSL_CERT_PATH`). Empty uses the PKI-issued `fake-rails{,-server}` material.
    pub ssl_cert_path: Option<String>,
    /// Optional custom TLS key path (`FAKE_RAILS_SSL_KEY_PATH`); must pair with `ssl_cert_path`.
    pub ssl_key_path: Option<String>,
}

impl Default for FakeRailsService {
    fn default() -> Self {
        Self {
            enabled: true,
            implementation: ImplKind::Rs,
            port: ports::FAKE_RAILS_BACK_PORT,
            nginx_port: ports::FAKE_RAILS_NGINX_PORT,
            replicas: 1,
            workers: Vec::new(),
            allow_in_production: false,
            public_host: None,
            remote_dir: "/var/www/pg-fake-rails".to_owned(),
            ssl: false,
            ssl_mode: TlsMode::SelfSigned,
            public_base_url: "http://127.0.0.1:8444".to_owned(),
            allowed_cidrs: vec![
                "127.0.0.1/32".to_owned(),
                "10.0.0.0/8".to_owned(),
                "192.168.0.0/16".to_owned(),
            ],
            allowed_hosts: vec!["127.0.0.1".to_owned(), "localhost".to_owned()],
            admin_user: None,
            admin_password: None,
            jwt_secret: None,
            seeder_token: None,
            control_token: None,
            ssh_host: None,
            ssh_port: 22,
            ssh_user: "ubuntu".to_owned(),
            private_ip: None,
            store_mode: FakeRailsStoreMode::Postgres,
            database_name: "payment_gateway_fake_rails".to_owned(),
            database_user: "gw_fake_rails".to_owned(),
            database_password: None,
            database_host: None,
            database_port: None,
            database_pool_size: 16,
            database_url: None,
            require_provider_auth: true,
            provider_api_key: None,
            provider_api_secret: None,
            webhook_rsa_private_key: None,
            ssl_cert_path: None,
            ssl_key_path: None,
        }
    }
}

/// `[services.backup]`: the backup daemon service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct BackupService {
    /// Whether the daemon is deployed.
    pub enabled: bool,
    /// Implementation: `rs` (the TypeScript implementation is retired; `ts` is historical).
    #[serde(rename = "impl")]
    pub implementation: ImplKind,
    /// Control-plane listener (4090, mTLS).
    pub port: u16,
    /// Instances per host.
    pub replicas: u16,
    /// Worker list (unused).
    pub workers: Vec<String>,
}

impl Default for BackupService {
    fn default() -> Self {
        Self {
            enabled: false,
            implementation: ImplKind::Rs,
            port: ports::BACKUP_DAEMON_PORT,
            replicas: 1,
            workers: Vec::new(),
        }
    }
}

/// `[services.object-storage]`: the shared vault daemon service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct ObjectStorageService {
    /// Whether the daemon is deployed.
    pub enabled: bool,
    /// Implementation: `rs` (the TypeScript implementation is retired; `ts` is historical).
    #[serde(rename = "impl")]
    pub implementation: ImplKind,
    /// mTLS listener (4095).
    pub port: u16,
    /// Instances per host (one).
    pub replicas: u16,
    /// Worker list (unused).
    pub workers: Vec<String>,
}

impl Default for ObjectStorageService {
    fn default() -> Self {
        Self {
            enabled: false,
            implementation: ImplKind::Rs,
            port: ports::OBJECT_STORAGE_PORT,
            replicas: 1,
            workers: Vec::new(),
        }
    }
}

/// `[services]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Services {
    /// Live core.
    pub core: CoreService,
    /// Edge BFFs.
    pub edges: Edges,
    /// Fake Rails.
    pub fake_rails: FakeRailsService,
    /// Backup daemon.
    pub backup: BackupService,
    /// Object storage daemon.
    pub object_storage: ObjectStorageService,
}

/// `[database]`: the relational database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Database {
    /// Managed by pgctl or external.
    pub mode: DatabaseMode,
    /// Database host (private IP or DNS). Required for `managed`; parsed from `DATABASE_URL` for
    /// `external` when the importer can.
    pub host: Option<String>,
    /// PostgreSQL listener (5432).
    pub port: u16,
    /// Database name.
    pub name: String,
    /// Owner role; runs migrations and seeds only (TS `PG_DB_USER`).
    pub owner_role: String,
    /// Application role; a plain LOGIN member of `pgw_app` (TS `PG_APP_USER`).
    pub app_role: String,
    /// Dedicated background worker role (scoped `BYPASSRLS`, `PG_WORKER_USER`).
    pub worker_role: String,
    /// Streaming replication role (TS `PG_REPLICATION_USER`).
    pub replication_role: String,
    /// Reference to the owner password (`secret:<name>`), never the value.
    pub owner_password: Option<String>,
    /// Reference to the application password.
    pub app_password: Option<String>,
    /// Reference to the worker password (`PG_WORKER_PASSWORD`).
    pub worker_password: Option<String>,
    /// Reference to the replication password.
    pub replication_password: Option<String>,
    /// Reference to an externally managed `DATABASE_URL` (it carries a password).
    pub url: Option<String>,
    /// PgBouncer in front of the cluster (TS `PGBOUNCER_ENABLED`).
    pub pgbouncer: bool,
    /// PgBouncer listener (6432).
    pub pgbouncer_port: u16,
    /// PgBouncer default pool size (`PGBOUNCER_DEFAULT_POOL_SIZE`).
    pub pgbouncer_default_pool_size: u16,
    /// PgBouncer maximum client connections (`PGBOUNCER_MAX_CLIENT_CONN`).
    pub pgbouncer_max_client_conn: u32,
    /// PgBouncer prepared-statement cache (`PGBOUNCER_MAX_PREPARED_STATEMENTS`).
    pub pgbouncer_max_prepared_statements: u16,
    /// TLS to PostgreSQL/PgBouncer. A managed cluster is `hostssl`-only, so this must be `true`.
    /// Kept for compatibility: `true` means [`DatabaseTlsMode::Managed`] unless `tls_mode` is set.
    pub tls: bool,
    /// Explicit client TLS posture (`DATABASE_TLS_MODE`). `None` derives from [`Self::tls`]:
    /// `true` -> `managed`, `false` -> `off` (the historical behaviour).
    pub tls_mode: Option<DatabaseTlsMode>,
    /// Operator CA bundle for `external` TLS: an absolute path on the connecting hosts
    /// (`DATABASE_CA_CERT`). Ignored in `managed` mode and unused when the host root store is used.
    pub ca_cert: Option<String>,
    /// Operator client certificate for `external` mTLS: an absolute host path
    /// (`DATABASE_CLIENT_CERT`). Requires [`Self::client_key`].
    pub client_cert: Option<String>,
    /// Operator client private key for `external` mTLS: an absolute host path
    /// (`DATABASE_CLIENT_KEY`). Requires [`Self::client_cert`].
    pub client_key: Option<String>,
    /// Explicit libpq `sslmode` (`DATABASE_SSL_MODE`/`PG_SSL_MODE`): `disable`, `allow`, `prefer`,
    /// `require`, `verify-ca` or `verify-full`. `None` derives it from the effective TLS mode:
    /// managed `verify-full`; external `verify-full` with a CA else `require`; off `prefer`.
    pub sslmode: Option<String>,
    /// Legacy `DB_MANAGE_VIA_SSH` flag (an externally managed server reached over SSH).
    pub legacy_manage_via_ssh: bool,
    /// Explicit session-safe endpoint (`LEADER_ELECTION_DATABASE_URL`): a `secret:<name>` reference
    /// when it carries credentials, otherwise the literal credential-free URL.
    pub leader_election_url: Option<String>,
    /// PostgreSQL major version (`PG_VERSION`).
    pub pg_version: String,
    /// SSH account for PostgreSQL hosts (`PG_SSH_USER`, a default for `hosts[]`).
    pub pg_ssh_user: String,
    /// SSH port for PostgreSQL hosts (`PG_SSH_PORT`, a default for `hosts[]`).
    pub pg_ssh_port: u16,
    /// PostgreSQL data directory override (`PG_DATA_DIR`); empty derives the versioned default.
    pub pg_data_dir: Option<String>,
    /// Audit cluster data directory for WAL-G (`PG_AUDIT_DATA_DIR`).
    pub pg_audit_data_dir: Option<String>,
    /// PostgreSQL I/O method (`PG_IO_METHOD`).
    pub pg_io_method: PgIoMethod,
    /// Node RAM in GB, used to derive PostgreSQL memory settings (`PG_RAM_GB`).
    pub pg_ram_gb: Option<u16>,
    /// Opt in to wiping and re-cloning a replica in recovery (`PG_REPLICA_REBUILD`).
    pub pg_replica_rebuild: bool,
}

impl Default for Database {
    fn default() -> Self {
        Self {
            mode: DatabaseMode::External,
            host: None,
            port: ports::POSTGRES_PORT,
            name: "payment_gateway_prod".to_owned(),
            owner_role: "gw_core_user".to_owned(),
            app_role: "pgw_app_login".to_owned(),
            worker_role: "pgw_worker_login".to_owned(),
            replication_role: "gw_replicator".to_owned(),
            owner_password: None,
            app_password: None,
            worker_password: None,
            replication_password: None,
            url: None,
            pgbouncer: false,
            pgbouncer_port: ports::PGBOUNCER_PORT,
            pgbouncer_default_pool_size: 50,
            pgbouncer_max_client_conn: 2_000,
            pgbouncer_max_prepared_statements: 256,
            tls: false,
            tls_mode: None,
            ca_cert: None,
            client_cert: None,
            client_key: None,
            sslmode: None,
            legacy_manage_via_ssh: true,
            leader_election_url: None,
            pg_version: "18".to_owned(),
            pg_ssh_user: "ubuntu".to_owned(),
            pg_ssh_port: 22,
            pg_data_dir: None,
            pg_audit_data_dir: None,
            pg_io_method: PgIoMethod::Worker,
            pg_ram_gb: None,
            pg_replica_rebuild: false,
        }
    }
}

impl Database {
    #[must_use]
    pub fn is_managed(&self) -> bool {
        self.mode.is_managed()
    }

    /// Effective client TLS posture: an explicit `tls_mode`, else the legacy `tls` boolean.
    #[must_use]
    pub fn effective_tls_mode(&self) -> DatabaseTlsMode {
        self.tls_mode.unwrap_or(if self.tls {
            DatabaseTlsMode::Managed
        } else {
            DatabaseTlsMode::Off
        })
    }

    /// True when the client link carries TLS (any mode except [`DatabaseTlsMode::Off`]).
    #[must_use]
    pub fn tls_enabled(&self) -> bool {
        self.effective_tls_mode() != DatabaseTlsMode::Off
    }

    /// Effective libpq `sslmode` used by runtime URLs, migrations and the backup daemon.
    #[must_use]
    pub fn effective_sslmode(&self) -> &str {
        if let Some(mode) = self
            .sslmode
            .as_deref()
            .map(str::trim)
            .filter(|mode| !mode.is_empty())
        {
            return mode;
        }
        let has_ca = self
            .ca_cert
            .as_deref()
            .is_some_and(|ca| !ca.trim().is_empty());
        match self.effective_tls_mode() {
            DatabaseTlsMode::Managed => "verify-full",
            DatabaseTlsMode::External if has_ca => "verify-full",
            DatabaseTlsMode::External => "require",
            DatabaseTlsMode::Off => "prefer",
        }
    }

    /// The application role actually used: the app role when its password is configured, else the
    /// owner (legacy single-role mode; the deploy warns). Port of `applicationCredentials`.
    #[must_use]
    pub fn effective_app_role(&self) -> &str {
        if self.app_password.is_some() {
            &self.app_role
        } else {
            &self.owner_role
        }
    }
}

/// `[redis]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Redis {
    /// Whether the cache/velocity tier is deployed or configured.
    pub enabled: bool,
    /// Redis host.
    pub host: Option<String>,
    /// Redis listener (6379).
    pub port: u16,
    /// Logical database index.
    pub db: u8,
    /// TLS (`rediss://`).
    pub tls: bool,
    /// Reference to the ACL/`requirepass` secret.
    pub password: Option<String>,
    /// Let pgctl install/manage the cache tier (`REDIS_MANAGE_VIA_SSH`).
    pub manage_via_ssh: bool,
    /// `maxmemory` setting (`REDIS_MAXMEMORY`, e.g. `4gb`).
    pub maxmemory: String,
    /// SSH account for Redis hosts (`REDIS_SSH_USER`, a default for `hosts[]`).
    pub ssh_user: String,
    /// SSH port for Redis hosts (`REDIS_SSH_PORT`, a default for `hosts[]`).
    pub ssh_port: u16,
}

impl Default for Redis {
    fn default() -> Self {
        Self {
            enabled: false,
            host: None,
            port: ports::REDIS_PORT,
            db: 0,
            tls: false,
            password: None,
            manage_via_ssh: false,
            maxmemory: "4gb".to_owned(),
            ssh_user: "ubuntu".to_owned(),
            ssh_port: 22,
        }
    }
}

/// `[audit_database]`: the dedicated tamper-evident audit database (TS `AUDIT_DB_*`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct AuditDatabase {
    /// Let pgctl provision the cluster (`AUDIT_DB_MANAGE_VIA_SSH`).
    pub manage_via_ssh: bool,
    /// Database name (`AUDIT_DB_NAME`).
    pub name: String,
    /// Writer role (`AUDIT_DB_USER`).
    pub user: String,
    /// Reference to the writer password (`AUDIT_DB_PASSWORD`).
    pub password: Option<String>,
    /// SSH account for the audit host (`AUDIT_DB_SSH_USER`, a default for `hosts[]`).
    pub ssh_user: String,
    /// SSH port for the audit host (`AUDIT_DB_SSH_PORT`, a default for `hosts[]`).
    pub ssh_port: u16,
}

impl Default for AuditDatabase {
    fn default() -> Self {
        Self {
            manage_via_ssh: false,
            name: "pg_audit_db".to_owned(),
            user: "gw_audit_writer".to_owned(),
            password: None,
            ssh_user: "ubuntu".to_owned(),
            ssh_port: 22,
        }
    }
}

/// `[log_database]`: the dedicated operational/step log database (TS `LOG_DB_*`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct LogDatabase {
    /// Let pgctl provision the cluster (`LOG_DB_MANAGE_VIA_SSH`).
    pub manage_via_ssh: bool,
    /// Database name (`LOG_DB_NAME`).
    pub name: String,
    /// Writer role (`LOG_DB_USER`).
    pub user: String,
    /// Reference to the writer password (`LOG_DB_PASSWORD`).
    pub password: Option<String>,
    /// SSH account for the log host (`LOG_DB_SSH_USER`, a default for `hosts[]`).
    pub ssh_user: String,
    /// SSH port for the log host (`LOG_DB_SSH_PORT`, a default for `hosts[]`).
    pub ssh_port: u16,
    /// Months of operational logs retained (`LOG_RETENTION_MONTHS`).
    pub retention_months: u16,
}

impl Default for LogDatabase {
    fn default() -> Self {
        Self {
            manage_via_ssh: false,
            name: "pg_logs_db".to_owned(),
            user: "gw_log_writer".to_owned(),
            password: None,
            ssh_user: "ubuntu".to_owned(),
            ssh_port: 22,
            retention_months: 12,
        }
    }
}

/// SMTP settings (port of the `SMTP_*` keys).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Smtp {
    /// SMTP host; required when email is enabled.
    pub host: Option<String>,
    /// SMTP port (587 for STARTTLS, 465 for implicit TLS).
    pub port: u16,
    /// Security mode.
    pub security: SmtpSecurity,
    /// SMTP username.
    pub user: Option<String>,
    /// Reference to the SMTP password (`SMTP_PASSWORD`).
    pub password: Option<String>,
    /// Envelope sender; required when email is enabled.
    pub from_email: Option<String>,
    /// Display name of the sender.
    pub from_name: String,
    /// Optional Reply-To address.
    pub reply_to: Option<String>,
    /// Per-send timeout (`SMTP_TIMEOUT_MS`).
    pub timeout_ms: u32,
    /// Allow plaintext SMTP (development only).
    pub allow_insecure: bool,
}

impl Default for Smtp {
    fn default() -> Self {
        Self {
            host: None,
            port: 587,
            security: SmtpSecurity::Starttls,
            user: None,
            password: None,
            from_email: None,
            from_name: "Payment Gateway".to_owned(),
            reply_to: None,
            timeout_ms: 10_000,
            allow_insecure: false,
        }
    }
}

/// SMS aggregator settings (port of the `SMS_*` keys).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Sms {
    /// Signed webhook endpoint; required when SMS is enabled.
    pub webhook_url: Option<String>,
    /// Reference to the webhook signing secret (`SMS_WEBHOOK_SECRET`).
    pub webhook_secret: Option<String>,
    /// Sender id presented to the aggregator.
    pub sender_id: Option<String>,
    /// Per-send timeout (`SMS_TIMEOUT_MS`).
    pub timeout_ms: u32,
}

impl Default for Sms {
    fn default() -> Self {
        Self {
            webhook_url: None,
            webhook_secret: None,
            sender_id: None,
            timeout_ms: 10_000,
        }
    }
}

/// Google sign-in settings (port of the `GOOGLE_*` keys).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields, default)]
pub struct GoogleAuth {
    /// Enable Google sign-in.
    pub enabled: bool,
    /// OAuth client id.
    pub client_id: Option<String>,
    /// Reference to the OAuth client secret (`GOOGLE_CLIENT_SECRET`).
    pub client_secret: Option<String>,
    /// Optional Google Workspace domain restriction.
    pub hosted_domain: Option<String>,
    /// Exact registered redirect URI.
    pub redirect_uri: Option<String>,
}

/// `[communication]`: email-primary/SMS-secondary first-run bootstrap (schema v46).
///
/// These values seed Platform Settings; an administrator saving `communication.email`,
/// `communication.sms` or `auth.google` wins over this file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Communication {
    /// Bootstrap the communication channels on first run (`COMMUNICATION_BOOTSTRAP_ENABLED`).
    pub bootstrap_enabled: bool,
    /// Email channel enabled (`COMMUNICATION_EMAIL_ENABLED`).
    pub email_enabled: bool,
    /// SMTP transport.
    pub smtp: Smtp,
    /// SMS channel enabled (`COMMUNICATION_SMS_ENABLED`).
    pub sms_enabled: bool,
    /// SMS transport.
    pub sms: Sms,
    /// Google sign-in.
    pub google: GoogleAuth,
    /// Fallback recipient for "communication unconfigured" alerts.
    pub platform_alert_email: Option<String>,
    /// Fallback phone for the same alerts.
    pub platform_alert_sms: Option<String>,
}

impl Default for Communication {
    fn default() -> Self {
        Self {
            bootstrap_enabled: true,
            email_enabled: false,
            smtp: Smtp::default(),
            sms_enabled: false,
            sms: Sms::default(),
            google: GoogleAuth::default(),
            platform_alert_email: None,
            platform_alert_sms: None,
        }
    }
}

/// `[object_storage]`: settings of the shared vault (not the service entry).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct ObjectStorage {
    /// Bind address; empty means the node's private IP (TS `OBJECT_STORAGE_DAEMON_BIND_HOST`).
    pub bind: String,
    /// Vault root; must stay under `/var/lib/pg-object-storage/` (TS `objectStorageDir`).
    pub root: String,
    /// Reference to the LIVE plane KEK keyring (`secret:<name>`); required in production.
    pub live_kek: Option<String>,
    /// Reference to the SANDBOX plane KEK keyring (`secret:<name>`); required in production and
    /// must be distinct from `live_kek`.
    pub sandbox_kek: Option<String>,
    /// Legacy shared KEK keyring reference (`secret:<name>`). Kept for non-production/local
    /// compatibility only; production validation requires `live_kek` and `sandbox_kek`.
    pub kek: Option<String>,
    /// Active KEK version inside the keyring.
    pub active_kek_version: u32,
    /// Allow plaintext HTTP to the daemon (development only).
    pub allow_insecure_http: bool,
    /// mTLS client CNs allowed to call the daemon.
    pub allowed_client_cns: Vec<String>,
    /// Days a trashed object is kept.
    pub trash_retention_days: u32,
    /// Hours before an unreferenced object is collected.
    pub gc_grace_hours: u32,
    /// Let pgctl install/manage the daemon (`OBJECT_STORAGE_MANAGE_VIA_SSH`).
    pub manage_via_ssh: bool,
    /// Directory holding the daemon certificates (`OBJECT_STORAGE_DAEMON_CERT_DIR`).
    pub daemon_cert_dir: String,
    /// Core's timeout for daemon calls (`OBJECT_STORAGE_DAEMON_TIMEOUT_MS`).
    pub daemon_timeout_ms: u32,
    /// Legacy single-host SSH account (`OBJECT_STORAGE_SSH_USER`).
    pub ssh_user: String,
    /// Legacy single-host SSH port (`OBJECT_STORAGE_SSH_PORT`).
    pub ssh_port: u16,
}

impl ObjectStorage {
    /// Effective secret reference for the LIVE plane KEK.
    ///
    /// The explicit per-plane reference wins; the legacy shared [`Self::kek`] is retained as a
    /// non-production fallback only (production validation refuses it when `live_kek` is absent).
    #[must_use]
    pub fn live_kek_reference(&self) -> Option<&str> {
        self.live_kek.as_deref().or(self.kek.as_deref())
    }

    /// Effective secret reference for the SANDBOX plane KEK. Never falls back to `live_kek`: the
    /// two planes must not share key material. The legacy shared [`Self::kek`] is a non-production
    /// fallback only.
    #[must_use]
    pub fn sandbox_kek_reference(&self) -> Option<&str> {
        self.sandbox_kek.as_deref().or(self.kek.as_deref())
    }
}

impl Default for ObjectStorage {
    fn default() -> Self {
        Self {
            bind: String::new(),
            root: "/var/lib/pg-object-storage/vault".to_owned(),
            live_kek: None,
            sandbox_kek: None,
            kek: None,
            active_kek_version: 1,
            allow_insecure_http: false,
            allowed_client_cns: vec![
                "object-storage-live-client".to_owned(),
                "object-storage-sandbox-client".to_owned(),
                "object-storage-client".to_owned(),
                "backup-client".to_owned(),
                "backup-daemon".to_owned(),
            ],
            trash_retention_days: 7,
            gc_grace_hours: 24,
            manage_via_ssh: false,
            daemon_cert_dir: "/var/lib/pg-object-storage/shared/certs".to_owned(),
            daemon_timeout_ms: 30_000,
            ssh_user: "ubuntu".to_owned(),
            ssh_port: 22,
        }
    }
}

/// Backup schedule (cron in `Africa/Tripoli` local time, as the daemon accepts).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct BackupSchedule {
    /// Full base backup.
    pub full: String,
    /// Incremental/delta backup.
    pub incremental: String,
    /// Restore drill.
    pub drill: String,
}

impl Default for BackupSchedule {
    fn default() -> Self {
        Self {
            full: "0 2 * * 0".to_owned(),
            incremental: "0 2 * * 1-6".to_owned(),
            drill: "0 4 * * 0".to_owned(),
        }
    }
}

/// Retention policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct BackupRetention {
    /// Full backups kept.
    pub full_count: u32,
    /// Days of WAL kept.
    pub wal_days: u32,
}

impl Default for BackupRetention {
    fn default() -> Self {
        Self {
            full_count: 8,
            wal_days: 14,
        }
    }
}

/// Managed MinIO settings (port of the `BACKUP_MINIO_*` keys).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Minio {
    /// Dedicated data directory (never a system path).
    pub data_dir: String,
    /// Console listener (the S3 API keeps the endpoint port).
    pub console_port: u16,
    /// Optional http(s):// or file:// URL of an operator-hosted MinIO binary.
    pub binary_url: String,
    /// Pinned MinIO release tag (or `latest`).
    pub version: String,
}

impl Default for Minio {
    fn default() -> Self {
        Self {
            data_dir: "/var/lib/minio/data".to_owned(),
            console_port: ports::MINIO_CONSOLE_PORT,
            binary_url: String::new(),
            version: "latest".to_owned(),
        }
    }
}

/// `[backup]`: engine and repositories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Backup {
    /// Engine; `auto` resolves to `pg-native`.
    pub engine: BackupEngine,
    /// Local repository of the pg-native engine.
    pub local_repo: String,
    /// S3 endpoint (empty keeps a local-repo-only pg-native setup).
    pub endpoint: Option<String>,
    /// S3 bucket/path (`s3://bucket/prefix`).
    pub bucket: Option<String>,
    /// Who runs the object store.
    pub s3_mode: S3Mode,
    /// Access-key reference.
    pub access_key: Option<String>,
    /// Secret-key reference.
    pub secret_key: Option<String>,
    /// Allow plaintext HTTP to the backup daemon API (development only).
    ///
    /// This is the daemon's mTLS protocol, not the object store: the TS engine has two
    /// independent switches (`BACKUP_ALLOW_INSECURE_HTTP` and
    /// `BACKUP_S3_ALLOW_INSECURE_HTTP`). Conflating them made a managed MinIO (HTTP-only)
    /// impossible in production, where the daemon flag must be false.
    pub allow_insecure_http: bool,
    /// Allow plaintext HTTP to the S3/MinIO endpoint (a managed MinIO is HTTP-only).
    pub s3_allow_insecure_http: bool,
    /// Certificate CNs allowed on the daemon control plane (`BACKUP_ALLOWED_CLIENT_CNS`).
    pub allowed_client_cns: Vec<String>,
    /// Certificate CNs allowed on the WAL-only listener (`BACKUP_WAL_CLIENT_CNS`).
    pub wal_client_cns: Vec<String>,
    /// Schedule.
    pub schedule: BackupSchedule,
    /// Retention.
    pub retention: BackupRetention,
    /// Core's timeout for daemon control calls (`BACKUP_DAEMON_TIMEOUT_MS`).
    pub daemon_timeout_ms: u32,
    /// Backup compression algorithm (`BACKUP_COMPRESSION`).
    pub compression: BackupCompression,
    /// Managed MinIO settings.
    pub minio: Minio,
    /// Per-target core S3 prefix; empty derives `<bucket>/postgres_core`.
    pub core_s3_prefix: String,
    /// Per-target audit S3 prefix; empty derives `<bucket>/audit_db`.
    pub audit_s3_prefix: String,
    /// Off-site mirror target (`user@host:/path`, `BACKUP_SECONDARY_SSH_TARGET`).
    pub secondary_ssh_target: String,
    /// Delete files absent from the source when mirroring (`BACKUP_SECONDARY_MIRROR_DELETE`).
    pub secondary_mirror_delete: bool,
    /// WAL archive lag that raises an alert, in seconds (`BACKUP_ALERT_LAG_SECONDS`).
    pub alert_lag_seconds: u32,
    /// Let the daemon's scheduler own the cron entries (deploy.env `BACKUP_SCHEDULER_ENABLED`; the
    /// daemon env key is `SCHEDULER_ENABLED`).
    pub scheduler_enabled: bool,
    /// Scheduler tick (deploy.env `BACKUP_SCHEDULER_TICK_MS`; daemon env key `SCHEDULER_TICK_MS`).
    pub scheduler_tick_ms: u32,
    /// Daemon bind address; empty means the backup node's private IP.
    pub daemon_bind_host: String,
    /// Directory holding the daemon certificates (`BACKUP_DAEMON_CERT_DIR`).
    pub daemon_cert_dir: String,
    /// Encrypted backup catalog path (`BACKUP_CATALOG_PATH`).
    pub catalog_path: String,
    /// libpq password file used by pg-native (`BACKUP_PGPASSFILE`).
    pub pgpassfile: String,
    /// Restore-drill scratch root (`BACKUP_SCRATCH_DIR`).
    pub scratch_dir: String,
    /// Restore-drill scratch root for the audit cluster; empty derives `<scratch_dir>/audit`.
    pub scratch_audit_dir: Option<String>,
    /// Restore-drill scratch PostgreSQL port (`BACKUP_SCRATCH_PORT`).
    pub scratch_port: u16,
    /// Restore-drill scratch audit port (`BACKUP_SCRATCH_AUDIT_PORT`).
    pub scratch_audit_port: u16,
    /// Per-command timeout (`BACKUP_COMMAND_TIMEOUT_MS`).
    pub command_timeout_ms: u32,
    /// WAL-G executable (`BACKUP_WALG_BIN`).
    pub walg_bin: String,
    /// Pinned WAL-G release (`BACKUP_WALG_VERSION`).
    pub walg_version: String,
    /// Pinned WAL-G release asset (`BACKUP_WALG_ASSET`).
    pub walg_asset: String,
    /// SHA-256 of the WAL-G release asset; required to download (`BACKUP_WALG_SHA256`).
    pub walg_sha256: Option<String>,
    /// Barman executable (`BACKUP_BARMAN_BIN`).
    pub barman_bin: String,
    /// Barman cloud executable (`BACKUP_BARMAN_CLOUD_BIN`).
    pub barman_cloud_bin: String,
    /// Pinned Barman release (`BACKUP_BARMAN_VERSION`).
    pub barman_version: String,
    /// Barman server name of the audit target; empty uses the audit database name.
    pub barman_audit_server: String,
    /// `redis-cli` used by the Redis target (`BACKUP_REDIS_CLI_BIN`).
    pub redis_cli_bin: String,
    /// Reference to the AES-256 backup key (`BACKUP_ENCRYPTION_KEY_HEX`).
    pub encryption_key: Option<String>,
    /// Legacy single-host SSH account (`BACKUP_SSH_USER`).
    pub ssh_user: String,
    /// Legacy single-host SSH port (`BACKUP_SSH_PORT`).
    pub ssh_port: u16,
}

impl Default for Backup {
    fn default() -> Self {
        Self {
            engine: BackupEngine::PgNative,
            local_repo: "/var/lib/pg-backup/repo".to_owned(),
            endpoint: None,
            bucket: None,
            s3_mode: S3Mode::Auto,
            access_key: None,
            secret_key: None,
            allow_insecure_http: false,
            s3_allow_insecure_http: false,
            allowed_client_cns: vec!["backup-client".to_owned()],
            wal_client_cns: vec!["wal-archive-client".to_owned()],
            schedule: BackupSchedule::default(),
            retention: BackupRetention::default(),
            daemon_timeout_ms: 15_000,
            compression: BackupCompression::Zstd,
            minio: Minio::default(),
            core_s3_prefix: String::new(),
            audit_s3_prefix: String::new(),
            secondary_ssh_target: String::new(),
            secondary_mirror_delete: false,
            alert_lag_seconds: 300,
            scheduler_enabled: true,
            scheduler_tick_ms: 30_000,
            daemon_bind_host: String::new(),
            daemon_cert_dir: "/var/lib/pg-backup/shared/certs".to_owned(),
            catalog_path: "/var/lib/pg-backup/catalog.json".to_owned(),
            pgpassfile: "/var/lib/pg-backup/.pgpass".to_owned(),
            scratch_dir: "/var/lib/pg-backup/scratch".to_owned(),
            scratch_audit_dir: None,
            scratch_port: ports::BACKUP_SCRATCH_PORT,
            scratch_audit_port: ports::BACKUP_SCRATCH_AUDIT_PORT,
            command_timeout_ms: 1_800_000,
            walg_bin: "wal-g".to_owned(),
            walg_version: "3.0.9".to_owned(),
            walg_asset: "wal-g-pg-24.04-amd64".to_owned(),
            walg_sha256: None,
            barman_bin: "barman".to_owned(),
            barman_cloud_bin: "barman-cloud-backup".to_owned(),
            barman_version: "3.10.1".to_owned(),
            barman_audit_server: String::new(),
            redis_cli_bin: "redis-cli".to_owned(),
            encryption_key: None,
            ssh_user: "ubuntu".to_owned(),
            ssh_port: 22,
        }
    }
}

/// `[secrets]`: where the encrypted store lives and how services receive values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Secrets {
    /// `age`-encrypted store path.
    pub age_file: Option<String>,
    /// Deliver through systemd `LoadCredential=` (AD-13) instead of an env file.
    pub systemd_credentials: bool,
}

impl Default for Secrets {
    fn default() -> Self {
        Self {
            age_file: None,
            systemd_credentials: true,
        }
    }
}

/// `[network]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Network {
    /// Proxy addresses whose `x-forwarded-*` headers are trusted (TS `TRUSTED_PROXY_CIDRS`).
    pub trusted_proxies: Vec<String>,
    /// Exact CORS origins (scheme://host[:port], no path).
    pub cors_origins: Vec<String>,
    /// LAN allowlist for admin/merchant/checkout LAN vhosts (TS `LAN_ALLOWED_CIDRS`).
    pub lan_allowlist: Vec<String>,
    /// SSH management allowlist (TS `SSH_ALLOWED_CIDRS`). Empty falls back to `lan_allowlist`
    /// for backward compatibility.
    pub ssh_allowlist: Vec<String>,
    /// Explicit edge -> core upstream list (must be `https://`).
    pub core_back_urls: Vec<String>,
    /// Explicit edge -> sandbox core upstream list.
    pub sandbox_core_back_urls: Vec<String>,
    /// Render and apply the pgctl nftables ruleset (`FIREWALL_ENABLED`). A kernel without
    /// `nf_conntrack_netlink` rejects the `ct state` rule, so a local test host may disable it.
    pub firewall_enabled: bool,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            trusted_proxies: vec!["127.0.0.1/32".to_owned(), "::1/128".to_owned()],
            cors_origins: Vec::new(),
            lan_allowlist: vec![
                "127.0.0.1/32".to_owned(),
                "::1/128".to_owned(),
                "10.0.0.0/8".to_owned(),
                "172.16.0.0/12".to_owned(),
                "192.168.0.0/16".to_owned(),
            ],
            ssh_allowlist: Vec::new(),
            core_back_urls: Vec::new(),
            sandbox_core_back_urls: Vec::new(),
            firewall_enabled: true,
        }
    }
}

/// `[tls]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Tls {
    /// Public TLS posture.
    pub mode: TlsMode,
    /// Domains the ACME certificate must cover; every public host must appear here.
    pub certbot_domains: Vec<String>,
    /// Internal PKI directory (CA, leaves, CRL).
    pub pki_dir: String,
    /// Replace the CA and every leaf on the next apply (TS `ROTATE_MTLS_CERTS`).
    pub rotate: bool,
    /// Leaf lifetime in days (TS `MTLS_VALIDITY_DAYS`).
    pub leaf_days: u16,
    /// Re-issue leaves inside this window with the same CA; 0 disables (TS `MTLS_RENEW_WITHIN_DAYS`).
    pub renew_within_days: u16,
}

impl Default for Tls {
    fn default() -> Self {
        Self {
            mode: TlsMode::Certbot,
            certbot_domains: Vec::new(),
            pki_dir: "/etc/pg/pki".to_owned(),
            rotate: false,
            leaf_days: 90,
            renew_within_days: 30,
        }
    }
}

/// `[sandbox]`: the parallel execution plane (mandatory infrastructure).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Sandbox {
    /// Whether the sandbox core and database are deployed (mandatory: validation refuses `false`).
    pub enabled: bool,
    /// Sandbox database; must differ from `database.name`.
    pub db_name: String,
    /// Host name, private IP or DNS of the sandbox core host; empty means the first core host
    /// (the TS `sandboxNode` fallback to `CORE_NODES[0]`). The host may be a dedicated machine
    /// that does not carry the `core` role; the planner and firewall/PKI treat it as a core-plane
    /// host.
    pub host: Option<String>,
    /// Sandbox core release tree; must differ from `services.core.remote_dir`
    /// (TS `SANDBOX_REMOTE_DIR`).
    pub remote_dir: String,
    /// Automatically run `pgctl sandbox sync` during `pgctl up` when sandbox is enabled.
    pub auto_sync_on_deploy: bool,
}

impl Default for Sandbox {
    fn default() -> Self {
        Self {
            enabled: true,
            db_name: "payment_gateway_sandbox".to_owned(),
            host: None,
            remote_dir: "/var/www/pg-core-sandbox".to_owned(),
            auto_sync_on_deploy: false,
        }
    }
}

/// `[seed]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Seed {
    /// Synthetic history volume.
    pub profile: SeedProfile,
    /// Run the base seed (GL accounts, settings, templates, blueprints).
    pub run_base: bool,
    /// Run the synthetic history seed (requires Fake Rails and a test server).
    pub run_synthetic: bool,
    /// Explicit opt-in on an attested non-production testing server Live database: provision the
    /// 20 emulated Fake Rails provider integrations into the Live database before synthetic
    /// seeding/UAT. Never permitted in production (`SEED_TESTING_LIVE_EMULATORS`).
    pub testing_live_emulators: bool,
    /// Point the seeded gateways at Fake Rails (`SEED_FAKE_RAILS_BLUEPRINTS`).
    pub fake_rails_blueprints: bool,
    /// Verify and mark an interrupted existing synthetic history instead of generating a second
    /// one (`SYNTHETIC_SEED_FINALIZE_EXISTING`).
    pub finalize_existing: bool,
    /// Synthetic history key (`SYNTHETIC_SEED_KEY`); a different key refuses to reseed a database.
    pub key: String,
    /// Years of synthetic history to generate (`SYNTHETIC_YEARS_SPAN`, 0.5..10); kept as text so the
    /// document round-trips exactly and never uses a floating-point type.
    pub years_span: String,
}

impl Default for Seed {
    fn default() -> Self {
        Self {
            profile: SeedProfile::Compact,
            run_base: false,
            run_synthetic: false,
            testing_live_emulators: false,
            fake_rails_blueprints: true,
            finalize_existing: false,
            key: "libya-pg-2023-2026".to_owned(),
            years_span: "3.5".to_owned(),
        }
    }
}

/// Prometheus listener of the optional monitoring stack (D5-T07).
pub const PROMETHEUS_PORT: u16 = 9090;
/// Alertmanager listener.
pub const ALERTMANAGER_PORT: u16 = 9093;
/// Grafana listener (loopback or LAN, never public).
pub const GRAFANA_PORT: u16 = 3000;
/// `node_exporter` listener.
pub const NODE_EXPORTER_PORT: u16 = 9100;
/// `postgres_exporter` listener.
pub const POSTGRES_EXPORTER_PORT: u16 = 9187;
/// `redis_exporter` listener (operator-provided binary).
pub const REDIS_EXPORTER_PORT: u16 = 9121;
/// Loopback metrics listener of `core-rs` (`METRICS_BIND`, S-OPS-02).
pub const CORE_METRICS_PORT: u16 = 9600;

/// Alert severity, rendered as the `severity` label of a Prometheus rule.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum AlertSeverity {
    /// Paging: the money path or its evidence is at risk.
    Critical,
    /// Ticket: degraded, but the money path still settles.
    Warning,
    /// Recorded for dashboards and the weekly review.
    Info,
}

impl AlertSeverity {
    /// The label value written to the rule (`critical`, `warning`, `info`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }
}

/// One operator-supplied Prometheus alert rule appended to the baseline money-path set.
///
/// The baseline set ships with `pgctl` (core down, ledger checkpoint age, outbox backlog, backup
/// age, WAL lag, open route breakers, shard parity). This table adds site-specific rules without
/// editing the rendered file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct AlertRuleConfig {
    /// Alert name (`[A-Za-z_][A-Za-z0-9_]*`, unique among the inline rules).
    pub name: String,
    /// PromQL expression; single line, no secret.
    pub expr: String,
    /// `for:` of the rule, in seconds (0 renders `0s`).
    pub for_seconds: u32,
    /// Severity label.
    pub severity: AlertSeverity,
    /// One-line `annotations.summary`.
    pub summary: String,
}

impl Default for AlertRuleConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            expr: String::new(),
            for_seconds: 300,
            severity: AlertSeverity::Warning,
            summary: String::new(),
        }
    }
}

/// `[observability.prometheus]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Prometheus {
    /// Host override; empty uses `[observability] host`.
    pub host: Option<String>,
    /// Listener (9090, LAN only).
    pub port: u16,
    /// TSDB retention (`15d`, `6h`, `1y`); Prometheus time syntax.
    pub retention: String,
    /// `global.scrape_interval` in seconds.
    pub scrape_interval_seconds: u32,
    /// `global.evaluation_interval` in seconds.
    pub evaluation_interval_seconds: u32,
    /// Port of the loopback `/metrics` listener of `core-rs` (`METRICS_BIND`, S-OPS-02).
    pub core_metrics_port: u16,
}

impl Default for Prometheus {
    fn default() -> Self {
        Self {
            host: None,
            port: PROMETHEUS_PORT,
            retention: "30d".to_owned(),
            scrape_interval_seconds: 15,
            evaluation_interval_seconds: 30,
            core_metrics_port: CORE_METRICS_PORT,
        }
    }
}

/// `[observability.alertmanager]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Alertmanager {
    /// Host override; empty uses `[observability] host`.
    pub host: Option<String>,
    /// Listener (9093, LAN only).
    pub port: u16,
}

impl Default for Alertmanager {
    fn default() -> Self {
        Self {
            host: None,
            port: ALERTMANAGER_PORT,
        }
    }
}

/// `[observability.grafana]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Grafana {
    /// Host override; empty uses `[observability] host`.
    pub host: Option<String>,
    /// Listener (3000, LAN or loopback, never public).
    pub port: u16,
    /// Initial administrator account (`GF_SECURITY_ADMIN_USER`).
    pub admin_user: String,
    /// Reference to the administrator password (`secret:<name>`), delivered as a systemd
    /// credential; never the value.
    pub admin_password: Option<String>,
}

impl Default for Grafana {
    fn default() -> Self {
        Self {
            host: None,
            port: GRAFANA_PORT,
            admin_user: "admin".to_owned(),
            admin_password: None,
        }
    }
}

/// `[observability.node_exporter]`: one exporter per host, planned on every host by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct NodeExporter {
    /// Whether `node_exporter` is deployed.
    pub enabled: bool,
    /// Listener (9100).
    pub port: u16,
    /// Hosts to place it on (names, addresses or private IPs); empty means every host.
    pub hosts: Vec<String>,
}

impl Default for NodeExporter {
    fn default() -> Self {
        Self {
            enabled: true,
            port: NODE_EXPORTER_PORT,
            hosts: Vec::new(),
        }
    }
}

/// `[observability.postgres_exporter]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PostgresExporter {
    /// Whether `postgres_exporter` is deployed.
    pub enabled: bool,
    /// Host override; empty uses the PostgreSQL primary host.
    pub host: Option<String>,
    /// Listener (9187).
    pub port: u16,
    /// Reference to the read-only DSN (`secret:<name>`), delivered as a systemd credential.
    pub data_source: Option<String>,
}

impl Default for PostgresExporter {
    fn default() -> Self {
        Self {
            enabled: true,
            host: None,
            port: POSTGRES_EXPORTER_PORT,
            data_source: None,
        }
    }
}

/// `[observability.redis_exporter]`: scrape target of an operator-provided exporter.
///
/// `pgctl` does not install this binary in D5-T07 (it is not one of the five managed components),
/// so it is disabled by default. When enabled, Prometheus scrapes it and `pgctl` opens its port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct RedisExporter {
    /// Whether the exporter exists and is scraped.
    pub enabled: bool,
    /// Host override; empty uses the Redis host.
    pub host: Option<String>,
    /// Listener (9121).
    pub port: u16,
}

impl Default for RedisExporter {
    fn default() -> Self {
        Self {
            enabled: false,
            host: None,
            port: REDIS_EXPORTER_PORT,
        }
    }
}

/// `[observability]`: the optional Prometheus + Alertmanager + Grafana stack (D5-T07).
///
/// Disabled by default: a deployment without it is unchanged. When enabled, the planner adds the
/// monitor services, the plan renders their files and units, and the plan reports the ports the
/// firewall must allow to the LAN.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Observability {
    /// Whether the monitoring stack is deployed.
    pub enabled: bool,
    /// Monitor node: a `[[hosts]]` name, address or private IP. Required when enabled.
    pub host: Option<String>,
    /// Prometheus.
    pub prometheus: Prometheus,
    /// Alertmanager.
    pub alertmanager: Alertmanager,
    /// Grafana.
    pub grafana: Grafana,
    /// `node_exporter` on every host.
    pub node_exporter: NodeExporter,
    /// `postgres_exporter` beside the primary.
    pub postgres_exporter: PostgresExporter,
    /// Operator-provided `redis_exporter` scrape target.
    pub redis_exporter: RedisExporter,
    /// Absolute path of an operator rule file on the monitor host (added to `rule_files`).
    pub alert_rules_path: Option<String>,
    /// Extra alert rules appended after the baseline money-path set.
    pub alert_rules: Vec<AlertRuleConfig>,
}

/// The whole `pgctl.toml` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PgctlConfig {
    /// Document version; must be [`CONFIG_VERSION`].
    pub version: u32,
    /// Installation identity and lifecycle.
    pub deployment: Deployment,
    /// The fleet.
    pub hosts: Vec<Host>,
    /// Service settings.
    pub services: Services,
    /// Relational database.
    pub database: Database,
    /// Dedicated tamper-evident audit database.
    pub audit_database: AuditDatabase,
    /// Dedicated operational/step log database.
    pub log_database: LogDatabase,
    /// Redis.
    pub redis: Redis,
    /// Communication bootstrap (email/SMS/Google sign-in).
    pub communication: Communication,
    /// Shared object storage.
    pub object_storage: ObjectStorage,
    /// Backup engine.
    pub backup: Backup,
    /// Secret-store settings.
    pub secrets: Secrets,
    /// Network policy.
    pub network: Network,
    /// TLS/PKI.
    pub tls: Tls,
    /// Sandbox plane.
    pub sandbox: Sandbox,
    /// Optional observability stack (Prometheus, Alertmanager, Grafana, exporters).
    pub observability: Observability,
    /// Seeding.
    pub seed: Seed,
    /// Unified storage provisioner configuration (`[storage.*]`).
    #[serde(
        default,
        skip_serializing_if = "crate::storage_model::StorageOverrides::is_empty"
    )]
    pub storage: crate::storage_model::StorageOverrides,
    /// Hardware-aware resource allocation & worker tuning (`[resources]`).
    #[serde(default)]
    pub resources: crate::storage_model::ResourcePolicyConfig,
    /// Idempotent initial administrator creation (`[admin_bootstrap]`).
    #[serde(default)]
    pub admin_bootstrap: crate::storage_model::AdminBootstrapConfig,
    /// Optional UAT Studio deployment (`[uat_studio]`, non-production only).
    #[serde(default)]
    pub uat_studio: crate::storage_model::UatStudioConfig,
    /// Optional local SMTP + web mail sink (`[mail_sink]`, non-production only).
    #[serde(default)]
    pub mail_sink: crate::storage_model::MailSinkConfig,
    /// Automated Certbot issuance settings (`[certbot]`).
    #[serde(default)]
    pub certbot: crate::storage_model::CertbotConfig,
    /// Control-host deployment state backup, Google Drive mirror & pre-deploy restore drill policy.
    #[serde(default)]
    pub state_backup: StateBackupConfig,
    /// Imported `deploy.env` keys that have no TOML home, persisted verbatim under `[extra]` so
    /// an import loses nothing. Never carries a secret value (the importer reports those names
    /// separately, and `pgctl config import --secrets-out` writes their values to a 0600 file).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(skip)]
    pub extra: BTreeMap<String, String>,
}

impl Default for PgctlConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            deployment: Deployment::default(),
            hosts: Vec::new(),
            services: Services::default(),
            database: Database::default(),
            audit_database: AuditDatabase::default(),
            log_database: LogDatabase::default(),
            redis: Redis::default(),
            communication: Communication::default(),
            object_storage: ObjectStorage::default(),
            backup: Backup::default(),
            secrets: Secrets::default(),
            network: Network::default(),
            tls: Tls::default(),
            sandbox: Sandbox::default(),
            observability: Observability::default(),
            seed: Seed::default(),
            storage: crate::storage_model::StorageOverrides::default(),
            resources: crate::storage_model::ResourcePolicyConfig::default(),
            admin_bootstrap: crate::storage_model::AdminBootstrapConfig::default(),
            uat_studio: crate::storage_model::UatStudioConfig::default(),
            mail_sink: crate::storage_model::MailSinkConfig::default(),
            certbot: crate::storage_model::CertbotConfig::default(),
            state_backup: StateBackupConfig::default(),
            extra: BTreeMap::new(),
        }
    }
}

/// How `pgctl` authenticates to Google Drive API v3.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum GdriveAuthMode {
    /// Infer from configured fields: Service Account if JSON path/secret is set, else OAuth refresh token.
    #[default]
    Auto,
    /// Google Cloud Service Account JSON key (`RS256` JWT assertion exchange).
    ServiceAccount,
    /// OAuth 2.0 Client ID + Client Secret + Refresh Token (`pgctl state gdrive-auth`).
    OauthRefreshToken,
}

impl GdriveAuthMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::ServiceAccount => "service-account",
            Self::OauthRefreshToken => "oauth-refresh-token",
        }
    }
}

/// `[state_backup.gdrive]`: mandatory off-device Google Drive mirror settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct GdriveBackupConfig {
    /// Credential flow (`auto`, `service-account`, `oauth-refresh-token`).
    pub auth_mode: GdriveAuthMode,
    /// Target Google Drive folder ID (Shared Drive folder or personal Drive folder).
    pub folder_id: Option<String>,
    /// Number of encrypted state bundles retained in Google Drive for this `deployment.name` (`0` = keep all).
    pub retention_count: u32,
    /// Path on the control host to a `0600` Google Cloud Service Account JSON file.
    pub service_account_json_path: Option<String>,
    /// `secret:<name>` reference holding inline Service Account JSON (useful for CI secrets).
    pub service_account_json: Option<String>,
    /// OAuth 2.0 Client ID (non-secret identifier).
    pub oauth_client_id: Option<String>,
    /// `secret:<name>` reference to the OAuth 2.0 Client Secret.
    pub oauth_client_secret: Option<String>,
    /// `secret:<name>` reference to the OAuth 2.0 Refresh Token.
    pub oauth_refresh_token: Option<String>,
    /// Non-production test seam overriding Google API/OAuth base URLs.
    /// Hard-refused when `deployment.environment == Production`.
    pub endpoint_override: Option<String>,
}

impl Default for GdriveBackupConfig {
    fn default() -> Self {
        Self {
            auth_mode: GdriveAuthMode::Auto,
            folder_id: None,
            retention_count: 30,
            service_account_json_path: None,
            service_account_json: None,
            oauth_client_id: None,
            oauth_client_secret: None,
            oauth_refresh_token: None,
            endpoint_override: None,
        }
    }
}

/// `[state_backup]`: control-host deployment environment backup & pre-deploy restore drill policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct StateBackupConfig {
    /// Enabled by default in ALL environments (`production`, `staging`, `development`, `test`).
    /// Setting `false` is a validation error in `production`.
    pub enabled: bool,
    /// Local directory on the operator device receiving `<stem>.tar.zst.age` (`0600`) + `.receipt.json`.
    /// Defaults (when `None`) to `<config_parent_dir>/.pgctl-backups/<deployment.name>`.
    pub local_dir: Option<String>,
    /// Number of encrypted bundles retained locally (minimum `1`, default `20`).
    pub local_retention_count: u32,
    /// `secret:<name>` reference to the memorable passphrase used with `age::scrypt`.
    pub passphrase: Option<String>,
    /// Require a passing live `backup-daemon-rs` backup + scratch restore drill before `update` deploys.
    /// Defaults to `true`; setting `false` is a validation error in `production`.
    pub require_server_drill_on_update: bool,
    /// Maximum receipt age (hours) eligible for `--fast` reuse when control-host state hash is unchanged.
    pub fast_reuse_max_age_hours: u32,
    /// Google Drive off-device mirror configuration.
    pub gdrive: GdriveBackupConfig,
}

impl Default for StateBackupConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            local_dir: None,
            local_retention_count: 20,
            passphrase: None,
            require_server_drill_on_update: true,
            fast_reuse_max_age_hours: 24,
            gdrive: GdriveBackupConfig::default(),
        }
    }
}

impl PgctlConfig {
    /// A document with every default applied and the current version stamp.
    #[must_use]
    pub fn new(environment: Environment) -> Self {
        Self {
            version: CONFIG_VERSION,
            deployment: Deployment {
                environment,
                ..Deployment::default()
            },
            ..Self::default()
        }
    }

    #[must_use]
    pub fn is_production(&self) -> bool {
        self.deployment.environment.is_production()
    }

    /// True when either the canonical `deployment.testing_server` flag or the deprecated legacy
    /// `services.core.is_test_server` alias declares a testing server. Unlike
    /// [`PgctlConfig::is_testing_server`] this is the raw designation: production validation uses
    /// it to refuse the flag before any attestation is generated or signed.
    #[must_use]
    pub fn testing_server_designated(&self) -> bool {
        self.deployment.testing_server || self.services.core.is_test_server
    }

    /// Effective testing-server designation: non-production only. Production never activates a
    /// testing server even when a caller passes a forged boolean (defense in depth shared with
    /// `pg-provider-policy`), and validation rejects the configuration before deploy.
    #[must_use]
    pub fn is_testing_server(&self) -> bool {
        self.testing_server_designated() && !self.is_production()
    }

    /// Host entry that carries the Sandbox core (`sandbox.host` matched by name, address or
    /// private IP; otherwise the first host with the `core` role).
    #[must_use]
    pub fn sandbox_core_host(&self) -> Option<&Host> {
        if let Some(wanted) = self
            .sandbox
            .host
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if let Some(host) = self.hosts.iter().find(|host| {
                host.name == wanted || host.address == wanted || host.private_ip == wanted
            }) {
                return Some(host);
            }
        }
        self.first_core_host()
    }

    /// Hosts that run a core plane process (Live `core` role hosts plus the resolved Sandbox core
    /// host). A dedicated Sandbox host may carry no role at all; it is included by name. Used by
    /// firewall, Nginx `/control` allowlists and PKI/client credential mapping so a separate
    /// Sandbox machine is never locked out.
    #[must_use]
    pub fn core_plane_hosts(&self) -> Vec<&Host> {
        let mut hosts: Vec<&Host> = self.hosts_with_role(Role::Core);
        if let Some(sandbox) = self.sandbox_core_host() {
            if !hosts.iter().any(|host| host.name == sandbox.name) {
                hosts.push(sandbox);
            }
        }
        hosts
    }

    /// Names of the hosts that run a core plane process (Live + Sandbox).
    #[must_use]
    pub fn core_plane_host_names(&self) -> Vec<String> {
        self.core_plane_hosts()
            .into_iter()
            .map(|host| host.name.clone())
            .collect()
    }

    /// True when the object storage tier is part of the deployment (service entry or a host role).
    #[must_use]
    pub fn object_storage_active(&self) -> bool {
        self.services.object_storage.enabled
            || self
                .hosts
                .iter()
                .any(|host| host.has_role(Role::ObjectStorage))
    }

    /// True when the backup daemon is part of the deployment.
    #[must_use]
    pub fn backup_active(&self) -> bool {
        self.services.backup.enabled || self.hosts.iter().any(|host| host.has_role(Role::Backup))
    }

    /// Hosts carrying a role, in document order.
    #[must_use]
    pub fn hosts_with_role(&self, role: Role) -> Vec<&Host> {
        self.hosts
            .iter()
            .filter(|host| host.has_role(role))
            .collect()
    }

    /// First host carrying a role.
    #[must_use]
    pub fn first_host_with_role(&self, role: Role) -> Option<&Host> {
        self.hosts.iter().find(|host| host.has_role(role))
    }

    /// The first core host: where the sandbox core runs unless placed elsewhere (TS
    /// `sandboxNode` falls back to `CORE_NODES[0]`).
    #[must_use]
    pub fn first_core_host(&self) -> Option<&Host> {
        self.first_host_with_role(Role::Core)
    }

    /// Every enabled listener with its TOML path, used by the collision check and the planner.
    ///
    /// Nginx public listeners are excluded: `merchant` and `checkout` legitimately share 80/443
    /// (they are told apart by `server_name`, exactly as the TS validator documents).
    #[must_use]
    pub fn backend_listeners(&self) -> Vec<(u16, String)> {
        let mut listeners = Vec::new();
        if self.services.core.enabled {
            listeners.push((self.services.core.port, "services.core.port".to_owned()));
            if self.sandbox.enabled {
                listeners.push((
                    self.services.core.sandbox_port,
                    "services.core.sandbox_port".to_owned(),
                ));
            }
        }
        let edges = &self.services.edges;
        if edges.enabled {
            if edges.admin.enabled {
                listeners.push((edges.admin.port, "services.edges.admin.port".to_owned()));
            }
            if edges.merchant.enabled {
                listeners.push((
                    edges.merchant.port,
                    "services.edges.merchant.port".to_owned(),
                ));
            }
            if edges.checkout.enabled {
                listeners.push((
                    edges.checkout.port,
                    "services.edges.checkout.port".to_owned(),
                ));
            }
        }
        if self.services.fake_rails.enabled {
            listeners.push((
                self.services.fake_rails.port,
                "services.fake_rails.port".to_owned(),
            ));
        }
        if self.backup_active() {
            listeners.push((self.services.backup.port, "services.backup.port".to_owned()));
        }
        if self.object_storage_active() {
            listeners.push((
                self.services.object_storage.port,
                "services.object_storage.port".to_owned(),
            ));
        }
        let postgres_listeners = self
            .hosts
            .iter()
            .any(|host| host.roles.iter().any(|role| role.is_postgres_family()))
            || self.database.host.is_some()
            || self.database.is_managed();
        if postgres_listeners {
            listeners.push((self.database.port, "database.port".to_owned()));
        }
        if self.database.pgbouncer {
            listeners.push((
                self.database.pgbouncer_port,
                "database.pgbouncer_port".to_owned(),
            ));
        }
        if self.redis.enabled {
            listeners.push((self.redis.port, "redis.port".to_owned()));
        }
        if self.uat_studio.enabled {
            listeners.push((self.uat_studio.port, "uat_studio.port".to_owned()));
        }
        if self.mail_sink.enabled {
            listeners.push((self.mail_sink.smtp_port, "mail_sink.smtp_port".to_owned()));
            listeners.push((self.mail_sink.http_port, "mail_sink.http_port".to_owned()));
        }
        let observability = &self.observability;
        if observability.enabled {
            listeners.push((
                observability.prometheus.port,
                "observability.prometheus.port".to_owned(),
            ));
            listeners.push((
                observability.prometheus.core_metrics_port,
                "observability.prometheus.core_metrics_port".to_owned(),
            ));
            listeners.push((
                observability.alertmanager.port,
                "observability.alertmanager.port".to_owned(),
            ));
            listeners.push((
                observability.grafana.port,
                "observability.grafana.port".to_owned(),
            ));
            if observability.node_exporter.enabled {
                listeners.push((
                    observability.node_exporter.port,
                    "observability.node_exporter.port".to_owned(),
                ));
            }
            if observability.postgres_exporter.enabled {
                listeners.push((
                    observability.postgres_exporter.port,
                    "observability.postgres_exporter.port".to_owned(),
                ));
            }
            if observability.redis_exporter.enabled {
                listeners.push((
                    observability.redis_exporter.port,
                    "observability.redis_exporter.port".to_owned(),
                ));
            }
        }
        listeners
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_reproduce_the_ts_engine() {
        let config = PgctlConfig::default();
        assert_eq!(config.deployment.environment, Environment::Production);
        assert_eq!(config.deployment.mode, DeployMode::Auto);
        assert_eq!(config.deployment.keep_releases, 5);
        assert_eq!(config.services.core.port, 4000);
        assert_eq!(config.services.core.sandbox_port, 4005);
        assert_eq!(config.services.core.remote_dir, "/var/www/pg-core");
        assert_eq!(config.services.core.storage_shard_count, 16);
        assert_eq!(config.services.core.read_replica_max_lag_ms, 2_000);
        assert_eq!(config.services.core.kyb_scanner_mode, KybScannerMode::Eicar);
        assert_eq!(config.services.core.kyb_rescan_days, 30);
        assert_eq!(config.services.core.base_currency, "LYD");
        assert_eq!(config.services.core.gateway_timezone, "Africa/Tripoli");
        assert!(!config.services.core.is_test_server);
        assert_eq!(config.deployment.rolling_batch_size, 1);
        assert_eq!(config.deployment.bun_version, "1.4.4");
        assert_eq!(config.deployment.bun_sha256, None);
        assert!(config.services.edges.admin.ssl);
        assert_eq!(config.services.edges.admin.remote_dir, "/var/www/pg-admin");
        assert_eq!(config.services.edges.admin.show_checklists, None);
        assert!(config.services.edges.admin.show_snapshot_export_checklist);
        assert!(config.services.edges.admin.show_help_panels);
        assert_eq!(config.services.edges.merchant.http_port, 80);
        assert!(config.services.edges.merchant.lan_ssl);
        assert_eq!(
            config.services.edges.merchant.remote_dir,
            "/var/www/pg-merchant"
        );
        assert_eq!(
            config.services.edges.checkout.remote_dir,
            "/var/www/pg-checkout"
        );
        assert_eq!(config.services.edges.checkout.pay_rate_limit_max, 120);
        assert_eq!(
            config.services.fake_rails.public_base_url,
            "http://127.0.0.1:8444"
        );
        assert_eq!(config.services.fake_rails.ssl_mode, TlsMode::SelfSigned);
        assert_eq!(config.services.fake_rails.ssh_port, 22);
        assert_eq!(config.database.pg_version, "18");
        assert_eq!(config.database.pg_io_method, PgIoMethod::Worker);
        assert_eq!(config.database.pgbouncer_default_pool_size, 50);
        assert_eq!(config.database.pgbouncer_max_client_conn, 2_000);
        assert_eq!(config.audit_database.name, "pg_audit_db");
        assert_eq!(config.log_database.name, "pg_logs_db");
        assert_eq!(config.log_database.retention_months, 12);
        assert_eq!(config.redis.maxmemory, "4gb");
        assert_eq!(config.backup.compression, BackupCompression::Zstd);
        assert_eq!(config.backup.daemon_timeout_ms, 15_000);
        assert_eq!(config.backup.minio.console_port, 9001);
        assert_eq!(config.backup.allowed_client_cns, vec!["backup-client"]);
        assert_eq!(config.backup.wal_client_cns, vec!["wal-archive-client"]);
        assert_eq!(config.communication.smtp.port, 587);
        assert_eq!(config.communication.smtp.security, SmtpSecurity::Starttls);
        assert_eq!(config.sandbox.remote_dir, "/var/www/pg-core-sandbox");
        assert!(config.seed.fake_rails_blueprints);
        assert_eq!(config.seed.key, "libya-pg-2023-2026");
        assert_eq!(config.seed.years_span, "3.5");
        assert!(!config.seed.testing_live_emulators);
        assert_eq!(config.services.edges.admin.port, 4101);
        assert_eq!(config.services.edges.merchant.port, 4102);
        assert_eq!(config.services.edges.checkout.port, 4103);
        assert_eq!(config.services.edges.merchant.lan_port, Some(8081));
        assert_eq!(config.services.edges.checkout.lan_port, Some(8082));
        assert_eq!(config.services.fake_rails.port, 4104);
        assert_eq!(config.services.fake_rails.nginx_port, 8444);
        assert_eq!(config.services.backup.port, 4090);
        assert_eq!(config.services.object_storage.port, 4095);
        assert_eq!(config.database.port, 5432);
        assert_eq!(config.database.pgbouncer_port, 6432);
        assert_eq!(config.redis.port, 6379);
        assert_eq!(config.backup.engine, BackupEngine::PgNative);
        assert_eq!(config.tls.mode, TlsMode::Certbot);
        assert_eq!(config.seed.profile, SeedProfile::Compact);
        assert!(PgctlConfig::default().is_production());
    }

    #[test]
    fn database_tls_mode_defaults_to_managed_for_the_legacy_tls_boolean() {
        let mut database = Database::default();
        assert_eq!(database.effective_tls_mode(), DatabaseTlsMode::Off);
        assert!(!database.tls_enabled());
        assert_eq!(database.effective_sslmode(), "prefer");

        database.tls = true;
        assert_eq!(database.effective_tls_mode(), DatabaseTlsMode::Managed);
        assert!(database.tls_enabled());
        assert_eq!(database.effective_sslmode(), "verify-full");

        database.tls_mode = Some(DatabaseTlsMode::External);
        assert_eq!(database.effective_sslmode(), "require");
        database.ca_cert = Some("/etc/pg/external/ca.crt".to_owned());
        assert_eq!(database.effective_sslmode(), "verify-full");
        database.sslmode = Some("verify-ca".to_owned());
        assert_eq!(database.effective_sslmode(), "verify-ca");

        database.tls_mode = Some(DatabaseTlsMode::Off);
        database.sslmode = None;
        assert!(!database.tls_enabled());
        assert_eq!(database.effective_sslmode(), "prefer");
    }

    #[test]
    fn toml_round_trip_preserves_every_field() {
        let mut config = PgctlConfig::new(Environment::Development);
        config.deployment.name = "lab".to_owned();
        config.deployment.release = Some("2026.11.28".to_owned());
        config.hosts.push(Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            roles: vec![Role::Core, Role::Pgbouncer],
            private_ip: "10.0.0.11".to_owned(),
            public_ip: "203.0.113.11".to_owned(),
            service_port: Some(4000),
            ..Host::default()
        });
        config.services.core.implementation = ImplKind::Both;
        config.services.core.base_currency = "USD".to_owned();
        config.services.core.kyb_scanner_mode = KybScannerMode::Clamd;
        config.services.core.kyb_clamd_address = "127.0.0.1:3310".to_owned();
        config.services.edges.admin.show_checklists = Some(false);
        config.services.edges.merchant.ssl_mode = Some(TlsMode::Custom);
        config.services.edges.checkout.pay_rate_limit_max = 240;
        config.services.fake_rails.ssl = true;
        config.services.fake_rails.allowed_hosts = vec!["fakerails.internal".to_owned()];
        config.audit_database.name = "audit_lab".to_owned();
        config.log_database.retention_months = 24;
        config.redis.maxmemory = "2gb".to_owned();
        config.communication.smtp.security = SmtpSecurity::Tls;
        config.communication.smtp.password = Some("secret:smtp_password".to_owned());
        config.backup.compression = BackupCompression::Brotli;
        config.backup.walg_sha256 = Some("a".repeat(64));
        config.backup.scratch_audit_dir = Some("/var/lib/pg-backup/scratch/audit".to_owned());
        config.object_storage.daemon_timeout_ms = 45_000;
        config.seed.years_span = "5.5".to_owned();
        config.database.mode = DatabaseMode::Managed;
        config.database.owner_password = Some("secret:pg_db_password".to_owned());
        config.redis.enabled = true;
        config.object_storage.kek = Some("secret:object_storage_kek_keyring".to_owned());
        config.backup.engine = BackupEngine::Auto;
        config.sandbox.enabled = true;
        config.seed.profile = SeedProfile::Standard;
        config
            .extra
            .insert("FUTURE_ADMIN_FLAG".to_owned(), "true".to_owned());

        let text = toml::to_string_pretty(&config).expect("serialisable");
        assert!(text.contains("impl = \"both\""), "{text}");
        let parsed: PgctlConfig = toml::from_str(&text).expect("parsable");
        // Imported keys with no TOML home round-trip under `[extra]`: an import is lossless.
        assert_eq!(parsed, config);
        assert!(text.contains("[extra]"), "{text}");
        assert!(text.contains("FUTURE_ADMIN_FLAG"), "{text}");
    }

    #[test]
    fn unknown_keys_are_rejected_at_every_level() {
        let unknown_top = "version = 1\nmodee = \"auto\"\n";
        let error = toml::from_str::<PgctlConfig>(unknown_top).expect_err("unknown top-level key");
        assert!(error.to_string().contains("modee"), "{error}");

        let unknown_nested = "version = 1\n[services.core]\nprot = 4000\n";
        let error = toml::from_str::<PgctlConfig>(unknown_nested).expect_err("unknown nested key");
        assert!(error.to_string().contains("prot"), "{error}");

        let typo_in_host =
            "version = 1\n[[hosts]]\nname = \"a\"\naddress = \"10.0.0.1\"\nrols = [\"core\"]\n";
        let error = toml::from_str::<PgctlConfig>(typo_in_host).expect_err("unknown host key");
        assert!(error.to_string().contains("rols"), "{error}");
    }

    #[test]
    fn empty_document_is_valid_and_production_by_default() {
        let config: PgctlConfig = toml::from_str("").expect("empty document");
        assert!(config.is_production());
        assert_eq!(config.version, CONFIG_VERSION);
    }

    #[test]
    fn roles_serialise_in_kebab_case() {
        let text = toml::to_string(&Host {
            roles: vec![Role::FakeRails, Role::PgPrimary, Role::ObjectStorage],
            ..Host::default()
        })
        .expect("serialisable");
        assert!(text.contains("\"fake-rails\""), "{text}");
        assert!(text.contains("\"pg-primary\""), "{text}");
        assert!(text.contains("\"object-storage\""), "{text}");
    }

    #[test]
    fn app_role_falls_back_to_owner_without_password() {
        let mut database = Database::default();
        assert_eq!(database.effective_app_role(), "gw_core_user");
        database.app_password = Some("secret:pg_app_password".to_owned());
        assert_eq!(database.effective_app_role(), "pgw_app_login");
    }

    #[test]
    fn auto_backup_engine_resolves_to_pg_native() {
        assert_eq!(BackupEngine::Auto.effective(), BackupEngine::PgNative);
        assert_eq!(BackupEngine::Auto.as_str(), "pg-native");
        assert_eq!(BackupEngine::WalG.as_str(), "wal-g");
    }

    #[test]
    fn object_storage_activity_considers_service_and_role() {
        let mut config = PgctlConfig::default();
        assert!(!config.object_storage_active());
        config.services.object_storage.enabled = true;
        assert!(config.object_storage_active());
        config.services.object_storage.enabled = false;
        config.hosts.push(Host {
            name: "obj-1".to_owned(),
            roles: vec![Role::ObjectStorage],
            ..Host::default()
        });
        assert!(config.object_storage_active());
    }

    #[test]
    fn backend_listeners_track_enabled_services_only() {
        let mut config = PgctlConfig::default();
        config.services.fake_rails.enabled = false;
        config.database.pgbouncer = false;
        let ports: Vec<u16> = config
            .backend_listeners()
            .into_iter()
            .map(|(port, _)| port)
            .collect();
        assert!(ports.contains(&4000));
        assert!(ports.contains(&4101));
        assert!(!ports.contains(&4104));
        assert!(!ports.contains(&6432));
    }

    #[test]
    fn observability_defaults_are_disabled_and_on_the_standard_ports() {
        let config = PgctlConfig::default();
        assert!(!config.observability.enabled);
        assert!(config.observability.host.is_none());
        assert_eq!(config.observability.prometheus.port, PROMETHEUS_PORT);
        assert_eq!(config.observability.prometheus.retention, "30d");
        assert_eq!(config.observability.prometheus.scrape_interval_seconds, 15);
        assert_eq!(
            config.observability.prometheus.evaluation_interval_seconds,
            30
        );
        assert_eq!(
            config.observability.prometheus.core_metrics_port,
            CORE_METRICS_PORT
        );
        assert_eq!(config.observability.alertmanager.port, ALERTMANAGER_PORT);
        assert_eq!(config.observability.grafana.port, GRAFANA_PORT);
        assert_eq!(config.observability.grafana.admin_user, "admin");
        assert!(config.observability.grafana.admin_password.is_none());
        assert!(config.observability.node_exporter.enabled);
        assert_eq!(config.observability.node_exporter.port, NODE_EXPORTER_PORT);
        assert!(config.observability.node_exporter.hosts.is_empty());
        assert!(config.observability.postgres_exporter.enabled);
        assert_eq!(
            config.observability.postgres_exporter.port,
            POSTGRES_EXPORTER_PORT
        );
        assert!(!config.observability.redis_exporter.enabled);
        assert_eq!(
            config.observability.redis_exporter.port,
            REDIS_EXPORTER_PORT
        );
        assert!(config.observability.alert_rules.is_empty());
        assert!(config.observability.alert_rules_path.is_none());
        assert_eq!(
            AlertSeverity::Critical.as_str(),
            "critical",
            "the severity label is the Prometheus spelling"
        );
    }

    #[test]
    fn observability_ports_join_the_listener_table_only_when_enabled() {
        let mut config = PgctlConfig::default();
        let ports = |config: &PgctlConfig| -> Vec<u16> {
            config
                .backend_listeners()
                .into_iter()
                .map(|(port, _)| port)
                .collect()
        };
        assert!(!ports(&config).contains(&PROMETHEUS_PORT));
        config.observability.enabled = true;
        let enabled = ports(&config);
        for expected in [
            PROMETHEUS_PORT,
            ALERTMANAGER_PORT,
            GRAFANA_PORT,
            NODE_EXPORTER_PORT,
            POSTGRES_EXPORTER_PORT,
            CORE_METRICS_PORT,
        ] {
            assert!(enabled.contains(&expected), "{expected} is missing");
        }
        assert!(!enabled.contains(&REDIS_EXPORTER_PORT));
        config.observability.redis_exporter.enabled = true;
        assert!(ports(&config).contains(&REDIS_EXPORTER_PORT));
    }

    /// Field contract of the deploy plans in `pg-deploy-plan` (MinIO, backup daemon, Nginx,
    /// observability). A removed or renamed field fails to compile there; this test fails if the
    /// serialized document stops carrying a key those plans read.
    #[test]
    fn provision_plan_field_contract_is_modelled() {
        let mut config = PgctlConfig::default();
        config.backup.endpoint = Some("https://10.0.0.60:9000".to_owned());
        config.backup.bucket = Some("s3://pg-backups".to_owned());
        config.backup.access_key = Some("secret:backup_s3_access_key".to_owned());
        config.backup.secret_key = Some("secret:backup_s3_secret_key".to_owned());
        config.backup.encryption_key = Some("secret:backup_encryption_key".to_owned());
        config.backup.walg_sha256 = Some("00".repeat(32));
        config.backup.scratch_audit_dir = Some("/var/lib/pg-backup/scratch/audit".to_owned());
        config.observability.enabled = true;
        config.observability.grafana.admin_password = Some("secret:grafana".to_owned());
        config.observability.postgres_exporter.data_source = Some("secret:dsn".to_owned());
        config.observability.alert_rules_path = Some("/etc/prometheus/rules/pg.yml".to_owned());
        let text = toml::to_string(&config).expect("serialize");
        for key in [
            "s3_mode",
            "s3_allow_insecure_http",
            "endpoint",
            "bucket",
            "access_key",
            "secret_key",
            "local_repo",
            "catalog_path",
            "scratch_dir",
            "scratch_audit_dir",
            "pgpassfile",
            "encryption_key",
            "daemon_bind_host",
            "daemon_cert_dir",
            "data_dir",
            "console_port",
            "binary_url",
            "wal_days",
            "full_count",
            "walg_sha256",
            "walg_bin",
        ] {
            assert!(text.contains(key), "missing backup field {key}");
        }
        for key in [
            "observability",
            "prometheus",
            "alertmanager",
            "grafana",
            "admin_password",
            "postgres_exporter",
            "data_source",
            "node_exporter",
            "redis_exporter",
            "alert_rules_path",
            "core_metrics_port",
            "retention",
            "scrape_interval_seconds",
        ] {
            assert!(text.contains(key), "missing observability field {key}");
        }
    }
}
