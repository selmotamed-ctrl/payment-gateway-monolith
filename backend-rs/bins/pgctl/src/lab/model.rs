//! Lab description model, loader and validation.
//!
//! The document is the same shape as `deploy/test-matrix/machines.*.json`, with two additions the
//! Rust harness needs: per-machine SSH credentials (a lab may mix a passwordless controller with a
//! locked-down storage host) and an optional `release` section. It is accepted as JSON or TOML; the
//! canonical form is JSON because the committed TypeScript examples are JSON.
//!
//! Security rules carried over from the TypeScript schema:
//!
//! - no literal secret in the document: every password is an environment-variable *name*
//!   (`passwordEnv`, `accessKeyEnv`, `secretKeyEnv`), and a key that looks like a secret and does
//!   not end in `Env` is rejected before schema validation so the error explains the fix;
//! - at most one `controller` machine, unique ids/addresses/private IPs, and the roles a topology
//!   needs (`core`, `storage`, `cache`, `logs`, `backup`, `object`) must exist;
//! - absolute paths for the disposable-lab marker and the vault, because teardown deletes beneath
//!   them.
//!
//! Nothing in this module connects to a host or reads a secret value.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Version of the lab document this build understands.
pub const LAB_SCHEMA_VERSION: u32 = 1;

/// Default file that marks a host as disposable lab hardware.
pub const DEFAULT_MARKER_FILE: &str = "/etc/pg-lab-matrix";

/// Default SSH key path (the operator authorises it once with `ssh-copy-id`).
pub const DEFAULT_SSH_KEY: &str = "~/.ssh/id_ed25519_pg_lab";

/// Role a machine may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LabRole {
    /// Runs the harness; at most one. Purely informational for the plan.
    #[serde(rename = "controller")]
    Controller,
    /// Core application nodes (TS `app`).
    #[serde(rename = "core", alias = "app")]
    Core,
    /// Edge BFF/SPA nodes (admin, merchant, checkout).
    #[serde(rename = "edge")]
    Edge,
    /// PostgreSQL primary/replica machines (TS `db`).
    #[serde(rename = "storage", alias = "db")]
    Storage,
    /// Redis/Valkey.
    #[serde(rename = "cache")]
    Cache,
    /// Audit and log databases.
    #[serde(rename = "logs")]
    Logs,
    /// Backup daemon / local backup repository.
    #[serde(rename = "backup")]
    Backup,
    /// Shared object-storage vault daemon (TS `object-store`).
    #[serde(rename = "object", alias = "object-store")]
    Object,
    /// Secondary SSH backup vault.
    #[serde(rename = "vault")]
    Vault,
    /// Fake Payment Rails emulator.
    #[serde(rename = "fake-rails")]
    FakeRails,
}

impl LabRole {
    /// The canonical spelling used in reports and on the command line.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Controller => "controller",
            Self::Core => "core",
            Self::Edge => "edge",
            Self::Storage => "storage",
            Self::Cache => "cache",
            Self::Logs => "logs",
            Self::Backup => "backup",
            Self::Object => "object",
            Self::Vault => "vault",
            Self::FakeRails => "fake-rails",
        }
    }

    /// Every role, in declaration order (stable plan output).
    #[must_use]
    pub fn all() -> [Self; 10] {
        [
            Self::Controller,
            Self::Core,
            Self::Edge,
            Self::Storage,
            Self::Cache,
            Self::Logs,
            Self::Backup,
            Self::Object,
            Self::Vault,
            Self::FakeRails,
        ]
    }
}

impl fmt::Display for LabRole {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Scenario the harness can execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScenarioKind {
    /// Bootstrap the topology (and install the configured release) then run the gates.
    Deploy,
    /// Bootstrap again and assert the provisioners report no change (convergence).
    NoOpRedeploy,
    /// Provision only PostgreSQL, PgBouncer, Redis and the audit/log databases.
    StorageOnly,
    /// Trigger a full backup and a restore drill on the backup daemon.
    BackupRestore,
    /// Compare the object-storage control plane with the vault and the backup copy.
    ObjectStorageParity,
    /// Restart every service unit one at a time and verify health after each.
    RollingRestart,
    /// Pin the SSH host keys of every machine.
    Pin,
    /// Inject the configured chaos fault and verify detection and recovery.
    Chaos,
    /// Stop the PostgreSQL primary (destructive) and verify detection and recovery.
    HostLoss,
}

impl ScenarioKind {
    /// The canonical spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deploy => "deploy",
            Self::NoOpRedeploy => "no-op-redeploy",
            Self::StorageOnly => "storage-only",
            Self::BackupRestore => "backup-restore",
            Self::ObjectStorageParity => "object-storage-parity",
            Self::RollingRestart => "rolling-restart",
            Self::Pin => "pin",
            Self::Chaos => "chaos",
            Self::HostLoss => "host-loss",
        }
    }

    /// Every scenario, in the safe order the runner uses.
    #[must_use]
    pub fn all() -> [Self; 9] {
        [
            Self::Pin,
            Self::Deploy,
            Self::StorageOnly,
            Self::NoOpRedeploy,
            Self::BackupRestore,
            Self::ObjectStorageParity,
            Self::RollingRestart,
            Self::Chaos,
            Self::HostLoss,
        ]
    }

    /// True for a scenario that stops a live service destructively.
    #[must_use]
    pub fn is_destructive(self) -> bool {
        matches!(self, Self::HostLoss)
    }
}

impl fmt::Display for ScenarioKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for ScenarioKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase().replace('_', "-");
        ScenarioKind::all()
            .into_iter()
            .find(|scenario| scenario.as_str() == normalized)
            .ok_or_else(|| {
                format!(
                    "unknown scenario '{value}'; expected one of {}",
                    ScenarioKind::all()
                        .iter()
                        .map(|scenario| scenario.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
    }
}

/// Topology family: a placement rule, not a fixed host list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TopologyFamily {
    /// Every tier on one machine.
    SingleHost,
    /// Compute on one machine, storage on another.
    Split,
    /// PostgreSQL primary plus streaming replicas.
    Replicated,
    /// Public edge in the DMZ, private core/storage.
    Dmz,
    /// Every app machine carries every compute tier.
    Mesh,
    /// Mesh deployed rolling; the scale gate stops half the core/checkout nodes.
    Scale,
    /// Mesh with the chaos scenario enabled.
    Chaos,
}

impl TopologyFamily {
    /// The canonical spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SingleHost => "single-host",
            Self::Split => "split",
            Self::Replicated => "replicated",
            Self::Dmz => "dmz",
            Self::Mesh => "mesh",
            Self::Scale => "scale",
            Self::Chaos => "chaos",
        }
    }

    /// Every family, in derivation order.
    #[must_use]
    pub fn all() -> [Self; 7] {
        [
            Self::SingleHost,
            Self::Split,
            Self::Replicated,
            Self::Dmz,
            Self::Mesh,
            Self::Scale,
            Self::Chaos,
        ]
    }

    /// Default shard width: compact layouts get 16, distributed ones 32.
    #[must_use]
    pub fn default_shards(self) -> u16 {
        match self {
            Self::SingleHost | Self::Split | Self::Dmz => 16,
            Self::Replicated | Self::Mesh | Self::Scale | Self::Chaos => 32,
        }
    }
}

impl fmt::Display for TopologyFamily {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Severity of a validation finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    /// Blocks every command except `plan` (informational rendering).
    Error,
    /// The command runs; the operator should fix it.
    Warning,
    /// An explanation, never a problem.
    Note,
}

impl Severity {
    /// The canonical spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Note => "note",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One validation finding. `code` is stable for scripts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LabProblem {
    /// Stable code (`LAB_ROLE_MISSING`, ...).
    pub code: String,
    /// Document path (`machines[0].id`).
    pub path: String,
    /// Operator-facing message. Never carries a secret value.
    pub message: String,
    /// Severity.
    pub severity: Severity,
}

impl LabProblem {
    /// An error finding.
    #[must_use]
    pub fn error(code: &str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            path: path.into(),
            message: message.into(),
            severity: Severity::Error,
        }
    }

    /// A warning finding.
    #[must_use]
    pub fn warning(code: &str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            path: path.into(),
            message: message.into(),
            severity: Severity::Warning,
        }
    }

    /// An informational note.
    #[must_use]
    pub fn note(code: &str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            path: path.into(),
            message: message.into(),
            severity: Severity::Note,
        }
    }

    /// True for a blocking finding.
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }

    /// `severity code: message (path)`.
    #[must_use]
    pub fn render(&self) -> String {
        format!(
            "{} {}: {} ({})",
            self.severity.as_str(),
            self.code,
            self.message,
            self.path
        )
    }
}

/// Every failure the lab harness reports. Messages never carry a secret value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabError {
    /// The document could not be read or parsed.
    Config {
        /// File path or `<inline>`.
        path: String,
        /// Parser message.
        message: String,
    },
    /// A validation finding blocks the command.
    Invalid {
        /// Stable code.
        code: String,
        /// Document path.
        path: String,
        /// Explanation.
        message: String,
    },
    /// A host named by the document is unknown to the runner.
    UnknownMachine {
        /// Machine id or address.
        machine: String,
    },
    /// SSH/transport failure.
    Transport {
        /// Machine id.
        machine: String,
        /// Redacted message.
        message: String,
    },
    /// A remote command failed.
    Command {
        /// Machine id.
        machine: String,
        /// Redacted message.
        message: String,
    },
    /// Local file IO.
    Io {
        /// Path.
        path: String,
        /// OS message.
        message: String,
    },
    /// A precondition is not satisfied (host key not pinned, destructive opt-in missing, ...).
    Precondition {
        /// Explanation.
        message: String,
    },
}

impl LabError {
    /// A configuration error.
    #[must_use]
    pub fn config(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Config {
            path: path.into(),
            message: message.into(),
        }
    }

    /// A blocking validation finding as an error.
    #[must_use]
    pub fn invalid(path: impl Into<String>, code: &str, message: impl Into<String>) -> Self {
        Self::Invalid {
            code: code.to_owned(),
            path: path.into(),
            message: message.into(),
        }
    }

    /// A transport error for one machine.
    #[must_use]
    pub fn transport(machine: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Transport {
            machine: machine.into(),
            message: message.into(),
        }
    }

    /// A precondition failure.
    #[must_use]
    pub fn precondition(message: impl Into<String>) -> Self {
        Self::Precondition {
            message: message.into(),
        }
    }

    /// Stable code for scripting.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Config { .. } => "LAB_CONFIG",
            Self::Invalid { .. } => "LAB_INVALID",
            Self::UnknownMachine { .. } => "LAB_UNKNOWN_MACHINE",
            Self::Transport { .. } => "LAB_TRANSPORT",
            Self::Command { .. } => "LAB_COMMAND",
            Self::Io { .. } => "LAB_IO",
            Self::Precondition { .. } => "LAB_PRECONDITION",
        }
    }
}

impl fmt::Display for LabError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config { path, message } => write!(formatter, "{path}: {message}"),
            Self::Invalid {
                code,
                path,
                message,
            } => write!(formatter, "{code} at {path}: {message}"),
            Self::UnknownMachine { machine } => {
                write!(formatter, "host '{machine}' is not declared in the lab")
            }
            Self::Transport { machine, message } => {
                write!(formatter, "transport to {machine}: {message}")
            }
            Self::Command { machine, message } => write!(formatter, "{machine}: {message}"),
            Self::Io { path, message } => write!(formatter, "{path}: {message}"),
            Self::Precondition { message } => formatter.write_str(message),
        }
    }
}

impl std::error::Error for LabError {}

/// How the harness authenticates to a machine's sudo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case")]
pub enum SudoMode {
    /// Passwordless sudo (recommended for lab hosts).
    #[default]
    Nopasswd,
    /// Read the password from this environment variable (never from the document).
    Password {
        /// Environment variable name.
        #[serde(rename = "passwordEnv")]
        password_env: String,
    },
}

impl SudoMode {
    /// The environment variable that holds the password, when one is required.
    #[must_use]
    pub fn password_env(&self) -> Option<&str> {
        match self {
            Self::Nopasswd => None,
            Self::Password { password_env } => Some(password_env),
        }
    }
}

/// `lab` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabMeta {
    /// Installation name (`[a-z][a-z0-9-]{0,40}`).
    pub name: String,
    /// File that marks a host as disposable lab hardware.
    #[serde(default = "default_marker_file")]
    pub marker_file: String,
    /// Allowed LAN CIDRs for edge listeners. Empty = each machine's private IP /32.
    #[serde(default)]
    pub lan_cidrs: Vec<String>,
}

/// `ssh` defaults shared by every machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabSsh {
    /// POSIX account used for SSH and sudo.
    pub user: String,
    /// Default SSH port.
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    /// Private key path on the controller (never a key value).
    #[serde(default = "default_ssh_key")]
    pub key_path: String,
    /// Create an unencrypted Ed25519 key when missing (the public key still needs authorising).
    #[serde(default)]
    pub generate_key_if_missing: bool,
    /// Sudo mode.
    #[serde(default)]
    pub sudo: SudoMode,
}

impl Default for LabSsh {
    fn default() -> Self {
        Self {
            user: "lab".to_owned(),
            port: default_ssh_port(),
            key_path: default_ssh_key(),
            generate_key_if_missing: false,
            sudo: SudoMode::Nopasswd,
        }
    }
}

/// Per-machine capacity for co-located compute instances.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MachineCapacity {
    /// Maximum instances of one compute tier on this machine.
    #[serde(default = "default_max_nodes")]
    pub max_nodes_per_tier: u8,
}

impl Default for MachineCapacity {
    fn default() -> Self {
        Self {
            max_nodes_per_tier: default_max_nodes(),
        }
    }
}

/// One declared machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabMachine {
    /// Stable id used in topology ids and reports.
    pub id: String,
    /// Address the controller uses for SSH.
    pub address: String,
    /// LAN address services bind to; defaults to `address`.
    #[serde(default)]
    pub private_ip: Option<String>,
    /// Overrides `ssh.port` for this machine.
    #[serde(default)]
    pub ssh_port: Option<u16>,
    /// Overrides `ssh.user` for this machine.
    #[serde(default)]
    pub ssh_user: Option<String>,
    /// Overrides `ssh.keyPath` for this machine.
    #[serde(default)]
    pub ssh_key_path: Option<String>,
    /// Reads this machine's sudo password from an environment variable.
    #[serde(default)]
    pub sudo_password_env: Option<String>,
    /// Capabilities the topology generator may place here.
    pub roles: Vec<LabRole>,
    /// Free-form labels copied into reports.
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    /// Placement capacity.
    #[serde(default)]
    pub capacity: MachineCapacity,
}

impl LabMachine {
    /// LAN address services bind to.
    #[must_use]
    pub fn private_ip(&self) -> &str {
        self.private_ip.as_deref().unwrap_or(&self.address)
    }

    /// True when the machine carries `role`.
    #[must_use]
    pub fn has_role(&self, role: LabRole) -> bool {
        self.roles.contains(&role)
    }
}

/// S3-compatible object store used by the backup engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObjectStoreService {
    /// Machine that runs the store.
    pub machine: String,
    /// Listener.
    #[serde(default = "default_object_store_port")]
    pub port: u16,
    /// Bucket.
    #[serde(default = "default_bucket")]
    pub bucket: String,
    /// Install/start the store during bootstrap.
    #[serde(default = "default_true")]
    pub provision: bool,
    /// Environment variable with the S3 access key (required when `provision=false`).
    #[serde(default)]
    pub access_key_env: Option<String>,
    /// Environment variable with the S3 secret key (required when `provision=false`).
    #[serde(default)]
    pub secret_key_env: Option<String>,
}

/// Secondary SSH backup vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VaultService {
    /// Machine that receives the secondary copies.
    pub machine: String,
    /// Absolute base path.
    #[serde(default = "default_vault_path")]
    pub base_path: String,
}

/// `services` section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabServices {
    /// S3-compatible store. Required: every topology enables the backup engine.
    #[serde(default)]
    pub object_store: Option<ObjectStoreService>,
    /// Optional secondary SSH vault.
    #[serde(default)]
    pub vault: Option<VaultService>,
}

/// Topology selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabTopologies {
    /// Families to derive.
    #[serde(default = "default_families")]
    pub families: Vec<TopologyFamily>,
    /// Restrict to these topology ids or aliases (empty = every derived topology).
    #[serde(default)]
    pub include: Vec<String>,
    /// Topology ids or aliases to drop.
    #[serde(default)]
    pub exclude: Vec<String>,
    /// Cap the variants generated per family.
    #[serde(default)]
    pub max_per_family: Option<usize>,
    /// Force `STORAGE_SHARD_COUNT`.
    #[serde(default)]
    pub shard_count: Option<u16>,
}

impl Default for LabTopologies {
    fn default() -> Self {
        Self {
            families: default_families(),
            include: Vec::new(),
            exclude: Vec::new(),
            max_per_family: None,
            shard_count: None,
        }
    }
}

/// Intensity preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IntensityPreset {
    /// 10 s / 20 TPS / core gates — a smoke run on a laptop.
    Smoke,
    /// 60 s / 200 TPS / every gate — the default.
    #[default]
    Standard,
    /// 300 s / 500 TPS / chaos armed — certification-style load.
    Stress,
    /// Standard load with the chaos fault enabled.
    Chaos,
}

impl IntensityPreset {
    /// The canonical spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Smoke => "smoke",
            Self::Standard => "standard",
            Self::Stress => "stress",
            Self::Chaos => "chaos",
        }
    }

    /// Every preset.
    #[must_use]
    pub fn all() -> [Self; 4] {
        [Self::Smoke, Self::Standard, Self::Stress, Self::Chaos]
    }
}

impl fmt::Display for IntensityPreset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for IntensityPreset {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase();
        IntensityPreset::all()
            .into_iter()
            .find(|preset| preset.as_str() == normalized)
            .ok_or_else(|| {
                format!(
                    "unknown intensity preset '{value}'; expected one of {}",
                    IntensityPreset::all()
                        .iter()
                        .map(|preset| preset.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
    }
}

/// Optional intensity overrides (unknown keys are rejected).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntensityOverrides {
    /// Steady-state duration.
    #[serde(default)]
    pub duration_sec: Option<u64>,
    /// Linear ramp before the steady window.
    #[serde(default)]
    pub ramp_up_sec: Option<u64>,
    /// Offered requests per second.
    #[serde(default)]
    pub target_tps: Option<u32>,
    /// Maximum in-flight requests.
    #[serde(default)]
    pub concurrency: Option<u32>,
    /// Per-request timeout.
    #[serde(default)]
    pub request_timeout_ms: Option<u64>,
    /// Admin list reads used by the routing gate.
    #[serde(default)]
    pub read_samples: Option<u32>,
    /// Time allowed for a full backup.
    #[serde(default)]
    pub backup_timeout_sec: Option<u64>,
    /// Time allowed for queues to drain.
    #[serde(default)]
    pub queue_drain_sec: Option<u64>,
    /// Time allowed for checkouts to succeed again after a fault.
    #[serde(default)]
    pub recovery_sec: Option<u64>,
    /// Deploy+gate attempts per topology.
    #[serde(default)]
    pub attempts: Option<u8>,
    /// Chaos knobs.
    #[serde(default)]
    pub chaos: Option<ChaosOverrides>,
}

/// Chaos knobs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChaosOverrides {
    /// Enable fault injection.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// Permit destructive faults (`host-loss`).
    #[serde(default)]
    pub allow_destructive: Option<bool>,
    /// How long the target stays down.
    #[serde(default)]
    pub down_sec: Option<u64>,
    /// Faults to inject.
    #[serde(default)]
    pub faults: Option<Vec<ChaosFaultKind>>,
}

/// A fault the chaos scenario can inject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChaosFaultKind {
    /// Graceful restart of the last core unit.
    #[default]
    CoreRestart,
    /// SIGKILL + stop of the last core unit.
    CoreKill,
    /// Stop Redis.
    RedisStop,
    /// Stop the PostgreSQL primary.
    PgStop,
}

impl ChaosFaultKind {
    /// The canonical spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CoreRestart => "core-restart",
            Self::CoreKill => "core-kill",
            Self::RedisStop => "redis-stop",
            Self::PgStop => "pg-stop",
        }
    }
}

/// `intensity` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntensitySpec {
    /// Preset name.
    #[serde(default)]
    pub preset: IntensityPreset,
    /// Overrides applied on top of the preset.
    #[serde(default)]
    pub overrides: IntensityOverrides,
}

impl Default for IntensitySpec {
    fn default() -> Self {
        Self {
            preset: IntensityPreset::Standard,
            overrides: IntensityOverrides::default(),
        }
    }
}

/// TLS material the harness uses for read-only probes (mTLS health endpoints).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabTls {
    /// Internal PKI directory (controller side).
    #[serde(default = "default_pki_dir")]
    pub pki_dir: String,
    /// CA certificate for `curl --cacert` (path on the controller).
    #[serde(default)]
    pub ca_cert_path: Option<String>,
    /// Client certificate for mTLS probes.
    #[serde(default)]
    pub client_cert_path: Option<String>,
    /// Client private key for mTLS probes.
    #[serde(default)]
    pub client_key_path: Option<String>,
    /// Use HTTPS for internal probes.
    #[serde(default)]
    pub https: bool,
}

impl Default for LabTls {
    fn default() -> Self {
        Self {
            pki_dir: default_pki_dir(),
            ca_cert_path: None,
            client_cert_path: None,
            client_key_path: None,
            https: false,
        }
    }
}

impl LabTls {
    /// True when every mTLS probe file is configured.
    #[must_use]
    pub fn mtls_configured(&self) -> bool {
        self.client_cert_path.is_some()
            && self.client_key_path.is_some()
            && self.ca_cert_path.is_some()
    }
}

/// Optional release rollout performed by `bootstrap`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabRelease {
    /// Release archive (`.tar.zst`) on the controller.
    pub archive: String,
    /// Manifest that describes the archive.
    pub manifest: String,
    /// Minimum database schema the release accepts.
    #[serde(default)]
    pub min_schema: Option<u32>,
}

/// Unit-name overrides for the Rust stack (the TypeScript units differ).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabUnitNames {
    /// Core unit (`pg-core-back` in the TS deployment).
    #[serde(default = "default_core_unit")]
    pub core: String,
    /// PostgreSQL unit or cluster unit.
    #[serde(default = "default_postgres_unit")]
    pub postgres: String,
    /// PgBouncer unit.
    #[serde(default = "default_pgbouncer_unit")]
    pub pgbouncer: String,
    /// Redis unit.
    #[serde(default = "default_redis_unit")]
    pub redis: String,
    /// Backup daemon unit.
    #[serde(default = "default_backup_unit")]
    pub backup: String,
    /// Object-storage daemon unit.
    #[serde(default = "default_object_unit")]
    pub object_storage: String,
}

impl Default for LabUnitNames {
    fn default() -> Self {
        Self {
            core: default_core_unit(),
            postgres: default_postgres_unit(),
            pgbouncer: default_pgbouncer_unit(),
            redis: default_redis_unit(),
            backup: default_backup_unit(),
            object_storage: default_object_unit(),
        }
    }
}

/// The lab description.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabDocument {
    /// Optional `$schema` pointer (ignored by the harness and the hash).
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Document version.
    #[serde(default = "default_version")]
    pub version: u32,
    /// Lab identity.
    pub lab: LabMeta,
    /// SSH defaults.
    pub ssh: LabSsh,
    /// Declared machines.
    pub machines: Vec<LabMachine>,
    /// Service placements.
    #[serde(default)]
    pub services: LabServices,
    /// Topology selection.
    #[serde(default)]
    pub topologies: LabTopologies,
    /// Intensity preset and overrides.
    #[serde(default)]
    pub intensity: IntensitySpec,
    /// Scenarios `pgctl lab run` executes (default: `deploy`).
    #[serde(default = "default_scenarios")]
    pub scenarios: Vec<ScenarioKind>,
    /// Probe TLS material.
    #[serde(default)]
    pub tls: LabTls,
    /// Optional release archive installed by `bootstrap`.
    #[serde(default)]
    pub release: Option<LabRelease>,
    /// Unit names of the running stack.
    #[serde(default)]
    pub units: LabUnitNames,
}

impl LabDocument {
    /// Find a machine by id.
    #[must_use]
    pub fn machine(&self, id: &str) -> Option<&LabMachine> {
        self.machines.iter().find(|machine| machine.id == id)
    }

    /// Find a machine by SSH address or private IP.
    #[must_use]
    pub fn machine_by_host(&self, host: &str) -> Option<&LabMachine> {
        self.machines
            .iter()
            .find(|machine| machine.address == host || machine.private_ip() == host)
    }

    /// Resolve a machine by id, address or private IP.
    pub fn resolve_machine(&self, host: &str) -> Result<&LabMachine, LabError> {
        self.machine(host)
            .or_else(|| self.machine_by_host(host))
            .ok_or_else(|| LabError::UnknownMachine {
                machine: host.to_owned(),
            })
    }

    /// Every machine carrying `role`.
    #[must_use]
    pub fn with_role(&self, role: LabRole) -> Vec<&LabMachine> {
        self.machines
            .iter()
            .filter(|machine| machine.has_role(role))
            .collect()
    }

    /// First machine carrying `role`.
    #[must_use]
    pub fn first_with_role(&self, role: LabRole) -> Option<&LabMachine> {
        self.machines.iter().find(|machine| machine.has_role(role))
    }

    /// SSH user for a machine (per-machine override or the global default).
    #[must_use]
    pub fn ssh_user<'a>(&'a self, machine: &'a LabMachine) -> &'a str {
        machine.ssh_user.as_deref().unwrap_or(&self.ssh.user)
    }

    /// SSH port for a machine.
    #[must_use]
    pub fn ssh_port(&self, machine: &LabMachine) -> u16 {
        machine.ssh_port.unwrap_or(self.ssh.port)
    }

    /// Private key path for a machine.
    #[must_use]
    pub fn ssh_key<'a>(&'a self, machine: &'a LabMachine) -> &'a str {
        machine
            .ssh_key_path
            .as_deref()
            .unwrap_or(&self.ssh.key_path)
    }

    /// Sudo password environment variable for a machine.
    #[must_use]
    pub fn sudo_env<'a>(&'a self, machine: &'a LabMachine) -> Option<&'a str> {
        machine
            .sudo_password_env
            .as_deref()
            .or_else(|| self.ssh.sudo.password_env())
    }

    /// Roles a topology requires.
    #[must_use]
    pub fn required_roles() -> [LabRole; 6] {
        [
            LabRole::Core,
            LabRole::Storage,
            LabRole::Cache,
            LabRole::Logs,
            LabRole::Backup,
            LabRole::Object,
        ]
    }
}

fn default_version() -> u32 {
    LAB_SCHEMA_VERSION
}

fn default_marker_file() -> String {
    DEFAULT_MARKER_FILE.to_owned()
}

fn default_ssh_key() -> String {
    DEFAULT_SSH_KEY.to_owned()
}

fn default_ssh_port() -> u16 {
    22
}

fn default_max_nodes() -> u8 {
    3
}

fn default_true() -> bool {
    true
}

fn default_bucket() -> String {
    "pg-backups-test".to_owned()
}

fn default_object_store_port() -> u16 {
    9000
}

fn default_vault_path() -> String {
    "/var/backups/pg-lab-vault".to_owned()
}

fn default_pki_dir() -> String {
    "/etc/pg/pki".to_owned()
}

fn default_families() -> Vec<TopologyFamily> {
    TopologyFamily::all().to_vec()
}

fn default_scenarios() -> Vec<ScenarioKind> {
    vec![ScenarioKind::Deploy]
}

fn default_core_unit() -> String {
    "pg-core-back".to_owned()
}

fn default_postgres_unit() -> String {
    "postgresql@18-main".to_owned()
}

fn default_pgbouncer_unit() -> String {
    "pgbouncer".to_owned()
}

fn default_redis_unit() -> String {
    "redis-server".to_owned()
}

fn default_backup_unit() -> String {
    "pg-backup-daemon".to_owned()
}

fn default_object_unit() -> String {
    "pg-object-storage".to_owned()
}

/// True when a JSON/TOML key names a secret value rather than a reference.
#[must_use]
pub fn looks_secret_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.ends_with("env") {
        return false;
    }
    lower.contains("password")
        || lower.contains("passwd")
        || lower.contains("secret")
        || lower.contains("token")
        || lower.contains("privatekey")
        || lower.contains("private-key")
        || lower.contains("private_key")
        || lower.contains("credential")
        || lower.ends_with("key")
}

/// Reject literal secrets before schema validation, so the error explains the fix.
#[must_use]
pub fn find_literal_secrets(value: &Value) -> Vec<LabProblem> {
    let mut problems = Vec::new();
    scan_secrets(value, "", &mut problems);
    problems
}

fn scan_secrets(value: &Value, path: &str, problems: &mut Vec<LabProblem>) {
    match value {
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                scan_secrets(entry, &format!("{path}[{index}]"), problems);
            }
        }
        Value::Object(map) => {
            for (key, entry) in map {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                if looks_secret_key(key) {
                    problems.push(LabProblem::error(
                        "LAB_LITERAL_SECRET",
                        child,
                        format!(
                            "literal secrets are not allowed; reference an environment variable instead (e.g. \"{key}Env\")"
                        ),
                    ));
                } else {
                    scan_secrets(entry, &child, problems);
                }
            }
        }
        _ => {}
    }
}

/// Read a JSON or TOML lab document, rejecting literal secrets first.
pub fn load_lab_document(path: &Path) -> Result<LabDocument, LabError> {
    let text = std::fs::read_to_string(path).map_err(|error| LabError::Io {
        path: path.display().to_string(),
        message: error.to_string(),
    })?;
    parse_lab_document(&text, &path.display().to_string(), is_toml(path))
}

/// Parse a document from text. `toml` selects the parser; the secret scan is identical.
pub fn parse_lab_document(text: &str, source: &str, toml: bool) -> Result<LabDocument, LabError> {
    let raw: Value = if toml {
        let parsed: toml::Value = toml::from_str(text)
            .map_err(|error| LabError::config(source, format!("not valid TOML: {error}")))?;
        serde_json::to_value(parsed)
            .map_err(|error| LabError::config(source, format!("cannot inspect TOML: {error}")))?
    } else {
        serde_json::from_str(text)
            .map_err(|error| LabError::config(source, format!("not valid JSON: {error}")))?
    };
    let problems = find_literal_secrets(&raw);
    if let Some(first) = problems.first() {
        return Err(LabError::invalid(
            first.path.clone(),
            &first.code,
            first.message.clone(),
        ));
    }
    if toml {
        toml::from_str(text)
            .map_err(|error| LabError::config(source, format!("invalid lab document: {error}")))
    } else {
        serde_json::from_str(text)
            .map_err(|error| LabError::config(source, format!("invalid lab document: {error}")))
    }
}

/// True when a path should be parsed as TOML.
#[must_use]
pub fn is_toml(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("toml"))
}

/// Validate a document. Errors block; warnings explain.
#[must_use]
pub fn validate_document(doc: &LabDocument) -> Vec<LabProblem> {
    let mut problems = Vec::new();
    if doc.version != LAB_SCHEMA_VERSION {
        problems.push(LabProblem::error(
            "LAB_VERSION",
            "version",
            format!(
                "unsupported document version {} (expected {LAB_SCHEMA_VERSION})",
                doc.version
            ),
        ));
    }
    if !is_lower_slug(&doc.lab.name, 40) {
        problems.push(LabProblem::error(
            "LAB_NAME",
            "lab.name",
            "must be lowercase letters, digits or '-', start with a letter, at most 40 characters",
        ));
    }
    if !doc.lab.marker_file.starts_with('/') {
        problems.push(LabProblem::error(
            "LAB_MARKER_PATH",
            "lab.markerFile",
            "must be an absolute path: teardown refuses hosts without this marker",
        ));
    }
    if doc.ssh.user.trim().is_empty() {
        problems.push(LabProblem::error(
            "LAB_SSH_USER",
            "ssh.user",
            "must name the POSIX account used for SSH and sudo",
        ));
    }
    if doc.ssh.port == 0 {
        problems.push(LabProblem::error("LAB_SSH_PORT", "ssh.port", "1-65535"));
    }
    if doc.ssh.key_path.trim().is_empty() {
        problems.push(LabProblem::error(
            "LAB_SSH_KEY",
            "ssh.keyPath",
            "must name a private key path (passphrase-protected keys need ssh-agent)",
        ));
    }
    if let SudoMode::Password { password_env } = &doc.ssh.sudo {
        if password_env.trim().is_empty() {
            problems.push(LabProblem::error(
                "LAB_SUDO_ENV",
                "ssh.sudo.passwordEnv",
                "must name an environment variable",
            ));
        }
    }
    if doc.machines.is_empty() {
        problems.push(LabProblem::error(
            "LAB_MACHINES",
            "machines",
            "at least one machine is required",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut addresses = BTreeMap::new();
    let mut private_ips = BTreeMap::new();
    for (index, machine) in doc.machines.iter().enumerate() {
        let path = format!("machines[{index}]");
        if !is_lower_slug(&machine.id, 31) {
            problems.push(LabProblem::error(
                "LAB_MACHINE_ID",
                format!("{path}.id"),
                "must be lowercase letters, digits or '-', start with a letter, at most 31 characters",
            ));
        }
        if !ids.insert(machine.id.clone()) {
            problems.push(LabProblem::error(
                "LAB_MACHINE_DUPLICATE",
                format!("{path}.id"),
                format!("duplicate machine id '{}'", machine.id),
            ));
        }
        if machine.address.trim().is_empty() {
            problems.push(LabProblem::error(
                "LAB_MACHINE_ADDRESS",
                format!("{path}.address"),
                "must be the SSH address",
            ));
        } else if let Some(prior) = addresses.insert(machine.address.clone(), machine.id.clone()) {
            problems.push(LabProblem::error(
                "LAB_MACHINE_ADDRESS_DUPLICATE",
                format!("{path}.address"),
                format!("address {} is already used by '{}'", machine.address, prior),
            ));
        }
        if machine.private_ip().trim().is_empty() {
            problems.push(LabProblem::error(
                "LAB_MACHINE_PRIVATE_IP",
                format!("{path}.privateIp"),
                "must be a LAN address",
            ));
        } else if let Some(prior) =
            private_ips.insert(machine.private_ip().to_owned(), machine.id.clone())
        {
            problems.push(LabProblem::error(
                "LAB_MACHINE_PRIVATE_IP_DUPLICATE",
                format!("{path}.privateIp"),
                format!(
                    "privateIp {} is already used by '{}'",
                    machine.private_ip(),
                    prior
                ),
            ));
        }
        if machine.roles.is_empty() {
            problems.push(LabProblem::error(
                "LAB_ROLE_EMPTY",
                format!("{path}.roles"),
                "a machine must carry at least one role",
            ));
        }
        let unique: BTreeSet<LabRole> = machine.roles.iter().copied().collect();
        if unique.len() != machine.roles.len() {
            problems.push(LabProblem::error(
                "LAB_ROLE_DUPLICATE",
                format!("{path}.roles"),
                "roles contain duplicates",
            ));
        }
        if machine.capacity.max_nodes_per_tier == 0 || machine.capacity.max_nodes_per_tier > 8 {
            problems.push(LabProblem::error(
                "LAB_CAPACITY",
                format!("{path}.capacity.maxNodesPerTier"),
                "must be 1-8",
            ));
        }
        if let Some(port) = machine.ssh_port {
            if port == 0 {
                problems.push(LabProblem::error(
                    "LAB_SSH_PORT",
                    format!("{path}.sshPort"),
                    "1-65535",
                ));
            }
        }
        if let Some(env) = &machine.sudo_password_env {
            if env.trim().is_empty() {
                problems.push(LabProblem::error(
                    "LAB_SUDO_ENV",
                    format!("{path}.sudoPasswordEnv"),
                    "must name an environment variable",
                ));
            }
        }
    }
    let controllers = doc.with_role(LabRole::Controller);
    if controllers.len() > 1 {
        problems.push(LabProblem::error(
            "LAB_CONTROLLER_COUNT",
            "machines",
            format!(
                "at most one machine may have role 'controller' (found {})",
                controllers
                    .iter()
                    .map(|machine| machine.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    for role in LabDocument::required_roles() {
        if doc.first_with_role(role).is_none() {
            problems.push(LabProblem::error(
                "LAB_ROLE_MISSING",
                "machines",
                format!(
                    "at least one machine needs role '{}' ({})",
                    role.as_str(),
                    role_reason(role)
                ),
            ));
        }
    }
    if doc.first_with_role(LabRole::Edge).is_none() {
        problems.push(LabProblem::warning(
            "LAB_EDGE_DERIVED",
            "machines",
            "no machine carries role 'edge'; the edge BFFs are co-located with the core nodes",
        ));
    }
    if doc.first_with_role(LabRole::FakeRails).is_none() {
        problems.push(LabProblem::warning(
            "LAB_FAKE_RAILS_DERIVED",
            "machines",
            "no machine carries role 'fake-rails'; Fake Rails is co-located with the last core machine",
        ));
    }
    match &doc.services.object_store {
        None => problems.push(LabProblem::error(
            "LAB_OBJECT_STORE_REQUIRED",
            "services.objectStore",
            "every topology enables the backup engine, which needs an S3 endpoint",
        )),
        Some(store) => {
            match doc.machine(&store.machine) {
                None => problems.push(LabProblem::error(
                    "LAB_SERVICE_MACHINE",
                    "services.objectStore.machine",
                    format!("unknown machine '{}'", store.machine),
                )),
                Some(machine) if !machine.has_role(LabRole::Object) => {
                    problems.push(LabProblem::error(
                        "LAB_SERVICE_ROLE",
                        "services.objectStore.machine",
                        format!("machine '{}' must carry role 'object'", store.machine),
                    ));
                }
                Some(_) => {}
            }
            if !store.provision
                && (store.access_key_env.is_none() || store.secret_key_env.is_none())
            {
                problems.push(LabProblem::error(
                    "LAB_OBJECT_STORE_ENV",
                    "services.objectStore",
                    "accessKeyEnv and secretKeyEnv are required when provision=false",
                ));
            }
        }
    }
    if let Some(vault) = &doc.services.vault {
        match doc.machine(&vault.machine) {
            None => problems.push(LabProblem::error(
                "LAB_SERVICE_MACHINE",
                "services.vault.machine",
                format!("unknown machine '{}'", vault.machine),
            )),
            Some(machine) if !machine.has_role(LabRole::Vault) => {
                problems.push(LabProblem::error(
                    "LAB_SERVICE_ROLE",
                    "services.vault.machine",
                    format!("machine '{}' must carry role 'vault'", vault.machine),
                ));
            }
            Some(_) => {}
        }
        if !vault.base_path.starts_with('/') {
            problems.push(LabProblem::error(
                "LAB_VAULT_PATH",
                "services.vault.basePath",
                "must be an absolute path",
            ));
        }
    }
    if doc.topologies.families.is_empty() {
        problems.push(LabProblem::error(
            "LAB_FAMILIES",
            "topologies.families",
            "select at least one family",
        ));
    }
    let mut families = BTreeSet::new();
    for family in &doc.topologies.families {
        if !families.insert(*family) {
            problems.push(LabProblem::warning(
                "LAB_FAMILY_DUPLICATE",
                "topologies.families",
                format!("family '{}' is listed twice", family),
            ));
        }
    }
    if let Some(max) = doc.topologies.max_per_family {
        if max == 0 || max > 64 {
            problems.push(LabProblem::error(
                "LAB_MAX_PER_FAMILY",
                "topologies.maxPerFamily",
                "must be 1-64",
            ));
        }
    }
    if let Some(shards) = doc.topologies.shard_count {
        if shards == 0 || shards > 256 {
            problems.push(LabProblem::error(
                "LAB_SHARD_COUNT",
                "topologies.shardCount",
                "must be 1-256",
            ));
        }
    }
    let mut scenarios = BTreeSet::new();
    for scenario in &doc.scenarios {
        if !scenarios.insert(*scenario) {
            problems.push(LabProblem::warning(
                "LAB_SCENARIO_DUPLICATE",
                "scenarios",
                format!("scenario '{}' is listed twice", scenario),
            ));
        }
    }
    if doc.scenarios.is_empty() {
        problems.push(LabProblem::error(
            "LAB_SCENARIO_EMPTY",
            "scenarios",
            "select at least one scenario",
        ));
    }
    validate_intensity(doc, &mut problems);
    if let Some(release) = &doc.release {
        if release.archive.trim().is_empty() || release.manifest.trim().is_empty() {
            problems.push(LabProblem::error(
                "LAB_RELEASE_PATHS",
                "release",
                "archive and manifest are required",
            ));
        }
    }
    problems
}

fn role_reason(role: LabRole) -> &'static str {
    match role {
        LabRole::Controller => "the harness",
        LabRole::Core => "core/admin/merchant/checkout/fake-rails nodes",
        LabRole::Edge => "the edge BFFs",
        LabRole::Storage => "the PostgreSQL primary",
        LabRole::Cache => "Redis",
        LabRole::Logs => "the audit and log databases",
        LabRole::Backup => "the backup daemon",
        LabRole::Object => "the shared object-storage vault",
        LabRole::Vault => "the secondary SSH backup copies",
        LabRole::FakeRails => "the Fake Rails emulator",
    }
}

fn validate_intensity(doc: &LabDocument, problems: &mut Vec<LabProblem>) {
    let overrides = &doc.intensity.overrides;
    if let Some(duration) = overrides.duration_sec {
        if duration == 0 || duration > 86_400 {
            problems.push(LabProblem::error(
                "LAB_INTENSITY_DURATION",
                "intensity.overrides.durationSec",
                "must be 1-86400",
            ));
        }
    }
    if let Some(ramp) = overrides.ramp_up_sec {
        if ramp > 3_600 {
            problems.push(LabProblem::error(
                "LAB_INTENSITY_RAMP",
                "intensity.overrides.rampUpSec",
                "must be 0-3600",
            ));
        }
    }
    if let Some(tps) = overrides.target_tps {
        if tps == 0 || tps > 100_000 {
            problems.push(LabProblem::error(
                "LAB_INTENSITY_TPS",
                "intensity.overrides.targetTps",
                "must be 1-100000",
            ));
        }
    }
    if let Some(concurrency) = overrides.concurrency {
        if concurrency == 0 || concurrency > 10_000 {
            problems.push(LabProblem::error(
                "LAB_INTENSITY_CONCURRENCY",
                "intensity.overrides.concurrency",
                "must be 1-10000",
            ));
        }
    }
    if let Some(attempts) = overrides.attempts {
        if attempts == 0 || attempts > 5 {
            problems.push(LabProblem::error(
                "LAB_INTENSITY_ATTEMPTS",
                "intensity.overrides.attempts",
                "must be 1-5",
            ));
        }
    }
    if let Some(chaos) = &overrides.chaos {
        if let Some(down) = chaos.down_sec {
            if down > 3_600 {
                problems.push(LabProblem::error(
                    "LAB_CHAOS_DOWN",
                    "intensity.overrides.chaos.downSec",
                    "must be 0-3600",
                ));
            }
        }
    }
}

fn is_lower_slug(value: &str, max: usize) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    value.len() <= max
        && value
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

/// Key-sorted canonical JSON, excluding `$schema` (formatting-insensitive identity).
#[must_use]
pub fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Array(entries) => Value::Array(entries.iter().map(canonical_json).collect()),
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for key in keys {
                if key == "$schema" {
                    continue;
                }
                if let Some(entry) = map.get(key) {
                    out.insert(key.clone(), canonical_json(entry));
                }
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Lowercase hex SHA-256 over the canonical JSON of a value.
#[must_use]
pub fn hash_value(value: &Value) -> String {
    let bytes = serde_json::to_vec(&canonical_json(value)).unwrap_or_default();
    crate::util::sha256_bytes(&bytes)
}

/// Lowercase hex SHA-256 identity of a lab document.
#[must_use]
pub fn document_hash(doc: &LabDocument) -> String {
    match serde_json::to_value(doc) {
        Ok(value) => hash_value(&value),
        Err(_) => String::new(),
    }
}

/// Resolve the sudo password of a machine from the caller-provided environment map.
///
/// Fail closed: a named variable that is unset is an error, never a silent fallback.
pub fn resolve_sudo_password(
    doc: &LabDocument,
    machine: &LabMachine,
    env: &BTreeMap<String, String>,
) -> Result<Option<String>, LabError> {
    match doc.sudo_env(machine) {
        None => Ok(None),
        Some(name) => match env.get(name) {
            Some(value) if !value.is_empty() => Ok(Some(value.clone())),
            _ => Err(LabError::precondition(format!(
                "machine '{}' needs sudo password variable {name}, which is not set; export it or switch the lab to sudo mode \"nopasswd\"",
                machine.id
            ))),
        },
    }
}

/// Collect every secret value the harness knows, for redaction.
#[must_use]
pub fn secret_values(doc: &LabDocument, env: &BTreeMap<String, String>) -> Vec<String> {
    let mut values = Vec::new();
    for machine in &doc.machines {
        if let Some(name) = doc.sudo_env(machine) {
            if let Some(value) = env.get(name) {
                values.push(value.clone());
            }
        }
    }
    if let Some(store) = &doc.services.object_store {
        for name in [
            store.access_key_env.as_deref(),
            store.secret_key_env.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(value) = env.get(name) {
                values.push(value.clone());
            }
        }
    }
    values.retain(|value| value.len() >= 6);
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
    {
      "version": 1,
      "lab": { "name": "unit-lab" },
      "ssh": { "user": "lab", "keyPath": "~/.ssh/id_ed25519_pg_lab" },
      "machines": [
        {
          "id": "vm1",
          "address": "10.0.0.11",
          "roles": ["controller", "core", "edge", "storage", "cache", "logs", "backup", "object", "fake-rails"],
          "capacity": { "maxNodesPerTier": 2 }
        }
      ],
      "services": { "objectStore": { "machine": "vm1", "provision": false, "accessKeyEnv": "LAB_S3_KEY", "secretKeyEnv": "LAB_S3_SECRET" } }
    }
    "#;

    fn minimal_document() -> LabDocument {
        parse_lab_document(MINIMAL, "test", false).expect("parse")
    }

    #[test]
    fn a_minimal_document_parses_with_defaults() {
        let doc = minimal_document();
        assert_eq!(doc.version, LAB_SCHEMA_VERSION);
        assert_eq!(doc.lab.marker_file, DEFAULT_MARKER_FILE);
        assert_eq!(doc.scenarios, vec![ScenarioKind::Deploy]);
        assert_eq!(doc.intensity.preset, IntensityPreset::Standard);
        assert_eq!(doc.topologies.families.len(), TopologyFamily::all().len());
        assert_eq!(doc.machines[0].private_ip(), "10.0.0.11");
        assert!(validate_document(&doc)
            .iter()
            .all(|problem| !problem.is_error()));
    }

    #[test]
    fn toml_documents_parse() {
        let text = r#"
version = 1
[lab]
name = "toml-lab"

[ssh]
user = "lab"
keyPath = "~/.ssh/lab"

[[machines]]
id = "vm1"
address = "10.0.0.12"
roles = ["core", "storage", "cache", "logs", "backup", "object"]

[services.objectStore]
machine = "vm1"
"#;
        let doc = parse_lab_document(text, "lab.toml", true).expect("toml");
        assert_eq!(doc.lab.name, "toml-lab");
        assert!(doc.machines[0].has_role(LabRole::Object));
        assert!(!is_toml(Path::new("machines.json")));
        assert!(is_toml(Path::new("machines.TOML")));
    }

    #[test]
    fn literal_secrets_are_rejected_before_schema_validation() {
        let text = MINIMAL.replacen(
            "\"machine\": \"vm1\"",
            "\"machine\": \"vm1\", \"secretKey\": \"oops\"",
            1,
        );
        let error = parse_lab_document(&text, "test", false).expect_err("literal secret");
        assert_eq!(error.code(), "LAB_INVALID");
        assert!(error.to_string().contains("services.objectStore.secretKey"));
    }

    #[test]
    fn secret_reference_keys_are_allowed() {
        assert!(!looks_secret_key("passwordEnv"));
        assert!(!looks_secret_key("accessKeyEnv"));
        assert!(!looks_secret_key("sshKeyPath"));
        assert!(looks_secret_key("clientSecret"));
        assert!(looks_secret_key("privateKey"));
        assert!(looks_secret_key("KMS_MASTER_KEY"));
        assert!(looks_secret_key("token"));
    }

    #[test]
    fn duplicate_machines_addresses_and_controller_count_are_reported() {
        let mut doc = minimal_document();
        let mut second = doc.machines[0].clone();
        second.id = "vm2".to_owned();
        second.private_ip = None;
        doc.machines.push(second);
        let problems = validate_document(&doc);
        assert!(problems
            .iter()
            .any(|problem| problem.code == "LAB_MACHINE_ADDRESS_DUPLICATE"));
        assert!(problems
            .iter()
            .any(|problem| problem.code == "LAB_MACHINE_PRIVATE_IP_DUPLICATE"));
        assert!(problems
            .iter()
            .any(|problem| problem.code == "LAB_CONTROLLER_COUNT"));
    }

    #[test]
    fn a_missing_required_role_blocks_the_document() {
        let mut doc = minimal_document();
        doc.machines[0]
            .roles
            .retain(|role| *role != LabRole::Backup);
        let problems = validate_document(&doc);
        let missing = problems
            .iter()
            .find(|problem| problem.code == "LAB_ROLE_MISSING")
            .expect("missing role");
        assert!(missing.message.contains("backup"));
    }

    #[test]
    fn the_object_store_must_exist_and_use_the_object_role() {
        let mut doc = minimal_document();
        doc.services.object_store = None;
        assert!(validate_document(&doc)
            .iter()
            .any(|problem| problem.code == "LAB_OBJECT_STORE_REQUIRED"));

        let mut doc = minimal_document();
        doc.machines[0]
            .roles
            .retain(|role| *role != LabRole::Object);
        assert!(validate_document(&doc)
            .iter()
            .any(|problem| problem.code == "LAB_SERVICE_ROLE"));
    }

    #[test]
    fn an_external_object_store_needs_environment_references() {
        let mut doc = minimal_document();
        if let Some(store) = &mut doc.services.object_store {
            store.access_key_env = None;
        }
        assert!(validate_document(&doc)
            .iter()
            .any(|problem| problem.code == "LAB_OBJECT_STORE_ENV"));
    }

    #[test]
    fn scenario_and_intensity_validation_is_strict() {
        let mut doc = minimal_document();
        doc.scenarios = vec![ScenarioKind::Deploy, ScenarioKind::Deploy];
        doc.intensity.overrides.attempts = Some(9);
        doc.intensity.overrides.target_tps = Some(0);
        let problems = validate_document(&doc);
        assert!(problems
            .iter()
            .any(|problem| problem.code == "LAB_SCENARIO_DUPLICATE"));
        assert!(problems
            .iter()
            .any(|problem| problem.code == "LAB_INTENSITY_ATTEMPTS"));
        assert!(problems
            .iter()
            .any(|problem| problem.code == "LAB_INTENSITY_TPS"));
    }

    #[test]
    fn sudo_passwords_are_resolved_from_the_environment_or_fail_closed() {
        let mut doc = minimal_document();
        doc.ssh.sudo = SudoMode::Password {
            password_env: "LAB_SUDO".to_owned(),
        };
        let machine = doc.machines[0].clone();
        let error = resolve_sudo_password(&doc, &machine, &BTreeMap::new()).expect_err("unset");
        assert_eq!(error.code(), "LAB_PRECONDITION");
        let env = BTreeMap::from([("LAB_SUDO".to_owned(), "hunter2".to_owned())]);
        assert_eq!(
            resolve_sudo_password(&doc, &machine, &env).expect("resolved"),
            Some("hunter2".to_owned())
        );
        assert!(secret_values(&doc, &env).contains(&"hunter2".to_owned()));
    }

    #[test]
    fn canonical_json_is_key_sorted_and_ignores_the_schema_pointer() {
        let value = serde_json::json!({
            "$schema": "x",
            "b": 1,
            "a": { "d": 2, "c": [ { "z": 1, "y": 2 } ] }
        });
        let rendered = serde_json::to_string(&canonical_json(&value)).expect("json");
        assert_eq!(rendered, r#"{"a":{"c":[{"y":2,"z":1}],"d":2},"b":1}"#);
        assert_eq!(hash_value(&value).len(), 64);
    }

    #[test]
    fn role_aliases_match_the_typescript_schema() {
        let role: LabRole = serde_json::from_str("\"app\"").expect("app alias");
        assert_eq!(role, LabRole::Core);
        let role: LabRole = serde_json::from_str("\"object-store\"").expect("object alias");
        assert_eq!(role, LabRole::Object);
        assert_eq!(ScenarioKind::NoOpRedeploy.as_str(), "no-op-redeploy");
        assert!(ScenarioKind::HostLoss.is_destructive());
    }

    #[test]
    fn machine_lookup_accepts_id_address_and_private_ip() {
        let doc = minimal_document();
        assert_eq!(doc.resolve_machine("vm1").expect("id").id, "vm1");
        assert_eq!(doc.resolve_machine("10.0.0.11").expect("address").id, "vm1");
        assert_eq!(
            doc.resolve_machine("nope").expect_err("unknown").code(),
            "LAB_UNKNOWN_MACHINE"
        );
    }
}
