//! `pgctl local up|status|smoke` — local supervisor and loopback listener probe (D6-T03).
//!
//! `local up` renders the per-service `config.env` of the planned Rust services into a private
//! per-run state directory, preflights the listeners (never killing an unknown process), starts
//! the services in dependency order, waits for each listener, records pid files/logs and
//! supervises them: on Ctrl-C, SIGTERM or SIGHUP it stops every child it started in reverse
//! order. It is the Rust counterpart of `scripts/codespaces-start.sh`, driven by `pgctl.toml`
//! instead of a shell script.
//!
//! `local status` keeps the loopback listener table and adds the supervised pid state when the
//! state directory exists. `local smoke` remains the fail-on-down listener probe.
//!
//! The command is deliberately conservative:
//!
//! - it only starts services whose planned `impl` is `rs` (the TypeScript implementation is
//!   retired and is never started, whatever a historical document says);
//! - it only starts services planned on a loopback address (a remote service is not a local one);
//! - it resolves every `secret:<name>` reference through the `pgctl secrets` store and never
//!   prints a value (only names and paths);
//! - a pid file is trusted only when the process command line matches the recorded binary, so a
//!   recycled pid is cleaned without being signalled;
//! - a second `up` for an already-running profile reports the running services and exits 0
//!   without spawning duplicates.
//!
//! `up` prints progress as it runs (a supervisor cannot buffer its output until Ctrl-C) and returns
//! the final exit code through [`Report`]. All other commands keep the pure `Report` contract.
//!
//! Environment overrides: `PGCTL_LOCAL_BIN_DIR` (compiled Rust binaries),
//! `PGCTL_LOCAL_STATE_DIR` (state root), `PGCTL_LOCAL_READY_TIMEOUT_MS` (startup wait) and
//! `PGCTL_LOCAL_STOP_TIMEOUT_MS` (graceful-stop budget). The defaults are the repository
//! `target/{release,debug}`, `<repo>/.local/pgctl`, 60 s and 10 s.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pg_deploy_config::{
    load_toml_file, validate, Backup, ConfigProblem, DatabaseTlsMode, ImplKind, ObjectStorage,
    PgctlConfig, Role,
};
use pg_deploy_plan::{plan, Plan, PlanWarning, PlannedService};

use crate::cli::{Cli, LocalCommand};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::redact;
use crate::util;

/// Schema of `<state>/run.json`.
pub const RUN_STATE_SCHEMA: u32 = 1;

/// Profile used when `--profile` is omitted.
const DEFAULT_PROFILE: &str = "core";

/// Default startup wait per service (`PGCTL_LOCAL_READY_TIMEOUT_MS` overrides it).
const DEFAULT_READY_TIMEOUT_MS: u64 = 60_000;

/// Default graceful-stop budget (`PGCTL_LOCAL_STOP_TIMEOUT_MS` overrides it).
const DEFAULT_STOP_TIMEOUT_MS: u64 = 10_000;

/// Hard cap for both timeouts, so a typo cannot hang a terminal forever.
const MAX_TIMEOUT_MS: u64 = 600_000;

/// Restore-drill scratch ports used when the configuration keeps the deploy defaults (55432/55433
/// are commonly occupied by a local test cluster).
const LOCAL_BACKUP_SCRATCH_PORT: u16 = 56432;
/// Audit restore-drill scratch port.
const LOCAL_BACKUP_SCRATCH_AUDIT_PORT: u16 = 56433;

/// How many log lines a startup failure quotes.
const LOG_TAIL_LINES: usize = 20;

/// How many bytes of a log file are read for a failure hint.
const LOG_TAIL_BYTES: u64 = 64 * 1024;

/// Probe result of one listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// Planned service name.
    pub service: String,
    /// Host address used for the connection.
    pub address: String,
    /// Listener port.
    pub port: u16,
    /// `Ok(())` when a TCP connection was accepted.
    pub result: Result<(), String>,
}

/// True when a planned host address is the local machine.
#[must_use]
pub fn is_loopback(address: &str) -> bool {
    let address = address.strip_prefix("local://").unwrap_or(address);
    matches!(address, "127.0.0.1" | "localhost" | "::1" | "[::1]" | "")
        || address.starts_with("127.")
}

/// Connect to one listener with a bounded timeout.
pub fn probe_listener(address: &str, port: u16, timeout: Duration) -> Result<(), String> {
    let address = normalize_host(address);
    let socket = match address.parse::<IpAddr>() {
        Ok(ip) => SocketAddr::new(ip, port),
        Err(_) => {
            let mut resolved = (address.as_str(), port)
                .to_socket_addrs()
                .map_err(|error| format!("{address}:{port}: {error}"))?;
            resolved
                .next()
                .ok_or_else(|| format!("{address}:{port} did not resolve"))?
        }
    };
    TcpStream::connect_timeout(&socket, timeout)
        .map(|_| ())
        .map_err(|error| format!("{socket}: {error}"))
}

/// Probe every loopback service of a planned document.
pub fn probe_plan(config: &PgctlConfig, timeout: Duration) -> Vec<Probe> {
    let desired = plan(config);
    let mut probes = Vec::new();
    for service in &desired.services {
        let Some(host) = desired.host(&service.host) else {
            continue;
        };
        if !is_loopback(&host.address) {
            continue;
        }
        probes.push(Probe {
            service: service.name.clone(),
            address: host.address.clone(),
            port: service.port,
            result: probe_listener(&host.address, service.port, timeout),
        });
    }
    probes.sort_by(|left, right| left.service.cmp(&right.service));
    probes
}

/// `pgctl local …`.
#[must_use]
pub fn run(cli: &Cli, command: &LocalCommand) -> Report {
    match command {
        LocalCommand::Up { profile } => run_up(cli, profile.as_deref()),
        LocalCommand::Smoke { file, timeout_ms } => run_probe(cli, file, *timeout_ms, true),
        LocalCommand::Status { file, timeout_ms } => run_status(cli, file, *timeout_ms),
        LocalCommand::Down => run_down(cli),
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Profiles, service classification and ordering
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// The local stack profiles (the same names as `scripts/codespaces-start.sh`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalProfile {
    /// Live core only (private mTLS API).
    Core,
    /// Live core, sandbox core, Fake Rails, merchant and checkout edges.
    MerchantDemo,
    /// Merchant demo plus the admin edge, the object-storage vault and the backup daemon.
    Full,
}

impl LocalProfile {
    /// Parse a profile name.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "core" => Ok(Self::Core),
            "merchant-demo" | "merchant" => Ok(Self::MerchantDemo),
            "full" => Ok(Self::Full),
            other => Err(format!(
                "unknown profile '{other}' (use: core, merchant-demo, full)"
            )),
        }
    }

    /// Stable spelling used in state files and output.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::MerchantDemo => "merchant-demo",
            Self::Full => "full",
        }
    }

    /// True when a planned service belongs to this profile.
    #[must_use]
    pub fn includes(self, service_name: &str) -> bool {
        let live_core = service_name.starts_with("pg-core-back");
        let sandbox_core = service_name.starts_with("pg-core-sandbox");
        let fake_rails = service_name.starts_with("pg-fake-rails-back");
        let merchant = service_name.starts_with("pg-merchant-back");
        let checkout = service_name.starts_with("pg-checkout-back");
        let admin = service_name.starts_with("pg-admin-back");
        let object_storage = service_name.starts_with("pg-object-storage-daemon");
        let backup = service_name.starts_with("pg-backup-daemon");
        match self {
            Self::Core => live_core,
            Self::MerchantDemo => live_core || sandbox_core || fake_rails || merchant || checkout,
            Self::Full => {
                live_core
                    || sandbox_core
                    || fake_rails
                    || admin
                    || merchant
                    || checkout
                    || object_storage
                    || backup
            }
        }
    }
}

/// What kind of Rust service a planned name denotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ServiceKind {
    FakeRails,
    ObjectStorage,
    LiveCore,
    SandboxCore,
    Backup,
    AdminEdge,
    MerchantEdge,
    CheckoutEdge,
}

impl ServiceKind {
    /// Rust binary that serves this kind.
    fn binary(self) -> &'static str {
        match self {
            Self::LiveCore | Self::SandboxCore => "core-rs",
            Self::AdminEdge => "admin-edge",
            Self::MerchantEdge => "merchant-edge",
            Self::CheckoutEdge => "checkout-edge",
            Self::FakeRails => "fake-rails-rs",
            Self::ObjectStorage => "object-storage-daemon-rs",
            Self::Backup => "backup-daemon-rs",
        }
    }

    /// Dependency-order tiebreaker (lower starts first).
    #[cfg(test)]
    fn rank(self) -> u8 {
        match self {
            Self::FakeRails => 10,
            Self::ObjectStorage => 20,
            Self::LiveCore => 30,
            Self::SandboxCore => 31,
            Self::Backup => 40,
            Self::AdminEdge | Self::MerchantEdge | Self::CheckoutEdge => 50,
        }
    }
}

/// Classify a planned service name.
fn classify(service: &PlannedService) -> Option<ServiceKind> {
    let name = service.name.as_str();
    if name.starts_with("pg-core-sandbox") {
        Some(ServiceKind::SandboxCore)
    } else if name.starts_with("pg-core-back") {
        Some(ServiceKind::LiveCore)
    } else if name.starts_with("pg-admin-back") {
        Some(ServiceKind::AdminEdge)
    } else if name.starts_with("pg-merchant-back") {
        Some(ServiceKind::MerchantEdge)
    } else if name.starts_with("pg-checkout-back") {
        Some(ServiceKind::CheckoutEdge)
    } else if name.starts_with("pg-fake-rails-back") {
        Some(ServiceKind::FakeRails)
    } else if name.starts_with("pg-object-storage-daemon") {
        Some(ServiceKind::ObjectStorage)
    } else if name.starts_with("pg-backup-daemon") {
        Some(ServiceKind::Backup)
    } else {
        None
    }
}

/// The Rust binary of a service, or `None` for a provisioner-managed service (PostgreSQL,
/// PgBouncer, Redis) or a historical TypeScript-only entry.
fn binary_for(service: &PlannedService) -> Option<&'static str> {
    if !matches!(service.impl_, ImplKind::Rs | ImplKind::Both) {
        return None;
    }
    classify(service).map(ServiceKind::binary)
}

/// Every planned service the profile names, including provisioner-managed components.
fn planned_profile_services(plan: &Plan, profile: LocalProfile) -> Vec<&PlannedService> {
    plan.services
        .iter()
        .filter(|service| profile.includes(&service.name))
        .collect()
}

/// The Rust services `local up` will supervise for a profile.
fn select_services(plan: &Plan, profile: LocalProfile) -> Vec<&PlannedService> {
    planned_profile_services(plan, profile)
        .into_iter()
        .filter(|service| binary_for(service).is_some())
        .collect()
}

/// Stable topological order: dependencies first, then the kind rank, then the name.
#[cfg(test)]
fn start_order<'a>(services: &[&'a PlannedService]) -> Vec<&'a PlannedService> {
    let mut index_by_name: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, service) in services.iter().enumerate() {
        index_by_name.insert(service.name.as_str(), index);
    }
    let mut indegree = vec![0_usize; services.len()];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); services.len()];
    for (index, service) in services.iter().enumerate() {
        for dependency in &service.depends_on {
            if let Some(&dependency_index) = index_by_name.get(dependency.as_str()) {
                indegree[index] += 1;
                dependents[dependency_index].push(index);
            }
        }
    }
    let mut ready: Vec<usize> = (0..services.len())
        .filter(|index| indegree[*index] == 0)
        .collect();
    let mut ordered: Vec<usize> = Vec::with_capacity(services.len());
    while !ready.is_empty() {
        ready.sort_by(|left, right| {
            let left_service = services[*left];
            let right_service = services[*right];
            classify(left_service)
                .map(ServiceKind::rank)
                .unwrap_or(u8::MAX)
                .cmp(
                    &classify(right_service)
                        .map(ServiceKind::rank)
                        .unwrap_or(u8::MAX),
                )
                .then_with(|| left_service.name.cmp(&right_service.name))
        });
        let index = ready.remove(0);
        ordered.push(index);
        for dependent in &dependents[index] {
            indegree[*dependent] = indegree[*dependent].saturating_sub(1);
            if indegree[*dependent] == 0 {
                ready.push(*dependent);
            }
        }
    }
    if ordered.len() < services.len() {
        // A cycle is a planner bug, not a reason to refuse to start: append deterministically.
        let mut remaining: Vec<usize> = (0..services.len())
            .filter(|index| !ordered.contains(index))
            .collect();
        remaining.sort_by(|left, right| services[*left].name.cmp(&services[*right].name));
        ordered.extend(remaining);
    }
    ordered.into_iter().map(|index| services[index]).collect()
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// State directory and run manifest
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// One service recorded in `<state>/run.json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunService {
    /// Planned service name.
    pub name: String,
    /// Rust binary file name (`core-rs`).
    pub binary: String,
    /// Absolute binary path used to start it (and to verify the pid later).
    pub binary_path: String,
    /// Process id of the supervisor's child.
    pub pid: u32,
    /// Listener host.
    pub host: String,
    /// Listener port.
    pub port: u16,
    /// Rendered `config.env` path (mode 0600).
    pub env_path: String,
    /// Service log path.
    pub log_path: String,
    /// When the service was started (Unix seconds).
    pub started_at_unix: u64,
}

/// `<state>/run.json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunState {
    /// Manifest schema ([`RUN_STATE_SCHEMA`]).
    pub schema: u32,
    /// Profile of the last `up` that wrote the manifest.
    pub profile: String,
    /// `pgctl.toml` used by that run.
    pub file: String,
    /// Supervisor process id (0 when no supervisor is running).
    pub supervisor_pid: u32,
    /// When the run started (Unix seconds).
    pub started_at_unix: u64,
    /// Services known to the state directory.
    pub services: Vec<RunService>,
}

impl RunState {
    /// Load the manifest; a missing file is `None`.
    fn load(path: &Path) -> Result<Option<Self>, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let state: Self = serde_json::from_str(&text)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                if state.schema != RUN_STATE_SCHEMA {
                    return Err(format!(
                        "{}: run state schema {} is not supported (expected {}); remove the file to start over",
                        path.display(),
                        state.schema,
                        RUN_STATE_SCHEMA
                    ));
                }
                Ok(Some(state))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }

    /// Save atomically with mode 0600.
    fn save(&self, path: &Path) -> Result<(), String> {
        let text = util::json_pretty(self).map_err(|error| error.to_string())?;
        util::write_atomic(path, text.as_bytes(), 0o600)
            .map_err(|error| format!("{}: {error}", path.display()))
    }
}

/// Private state directory of `pgctl local up`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalState {
    /// Root (`<repo>/.local/pgctl` by default).
    pub root: PathBuf,
}

impl LocalState {
    /// A state directory rooted at `root` (not created until [`LocalState::ensure`]).
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Create the directory tree (0700) and the local `.gitignore` (0600).
    fn ensure(&self) -> Result<(), String> {
        for directory in [
            self.root.clone(),
            self.root.join("pids"),
            self.root.join("logs"),
            self.root.join("env"),
            self.root.join("backup"),
            self.root.join("fake-rails-data"),
            self.root.join("object-storage"),
        ] {
            ensure_private_dir(&directory)?;
        }
        let ignore = self.root.join(".gitignore");
        if !ignore.exists() {
            util::write_atomic(&ignore, b"*\n", 0o600)
                .map_err(|error| format!("{}: {error}", ignore.display()))?;
        }
        Ok(())
    }

    /// Pid file of a service.
    #[must_use]
    pub fn pid_file(&self, service: &str) -> PathBuf {
        self.root
            .join("pids")
            .join(format!("{}.pid", util::sanitize_component(service)))
    }

    /// Log file of a service.
    #[must_use]
    pub fn log_file(&self, service: &str) -> PathBuf {
        self.root
            .join("logs")
            .join(format!("{}.log", util::sanitize_component(service)))
    }

    /// Rendered environment file of a service.
    #[must_use]
    pub fn env_file(&self, service: &str) -> PathBuf {
        self.root
            .join("env")
            .join(format!("{}.env", util::sanitize_component(service)))
    }

    /// The run manifest.
    #[must_use]
    pub fn run_file(&self) -> PathBuf {
        self.root.join("run.json")
    }

    /// The last profile (plain text, for humans).
    #[must_use]
    pub fn profile_file(&self) -> PathBuf {
        self.root.join("profile")
    }
}

/// Current directory, or `.` when it cannot be read.
fn current_dir_or_dot() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Walk up from `start` to the repository root (the directory holding `backend-rs/`).
fn detect_repo_root(start: &Path) -> PathBuf {
    let mut current = Some(start);
    while let Some(directory) = current {
        if directory.join("backend-rs/Cargo.toml").is_file() {
            return directory.to_path_buf();
        }
        if directory.join(".git").exists() && directory.join("backend-rs").is_dir() {
            return directory.to_path_buf();
        }
        current = directory.parent();
    }
    start.to_path_buf()
}

/// State root: `$PGCTL_LOCAL_STATE_DIR`, else `<repo>/.local/pgctl`.
fn default_state_root(repo_root: &Path) -> PathBuf {
    if let Some(value) = std::env::var_os("PGCTL_LOCAL_STATE_DIR") {
        if !value.is_empty() {
            return util::expand_tilde(Path::new(&value));
        }
    }
    repo_root.join(".local/pgctl")
}

/// Create a directory and force mode 0700.
fn ensure_private_dir(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|error| format!("{}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata =
            std::fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(path, permissions)
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

/// Write a private file atomically (0600).
fn write_private_file(path: &Path, text: &str) -> Result<(), String> {
    util::write_atomic(path, text.as_bytes(), 0o600)
        .map_err(|error| format!("{}: {error}", path.display()))
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Secret references
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// Resolves `secret:<name>` references without ever printing a value.
struct SecretResolver {
    values: BTreeMap<String, String>,
}

impl SecretResolver {
    fn new(values: BTreeMap<String, String>) -> Self {
        Self { values }
    }

    /// Load the store configured by `[secrets].age_file`, else the environment contract.
    fn load(config: &PgctlConfig) -> Result<Self, String> {
        let paths = match config
            .secrets
            .age_file
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty())
        {
            Some(path) => {
                crate::secrets::SecretsPaths::for_store(&util::expand_tilde(Path::new(path)))
            }
            None => crate::secrets::SecretsPaths::from_env(),
        };
        let values = crate::secrets::load_secret_map_from(&paths)
            .map_err(|error| format!("could not load the secrets store: {error}"))?;
        Ok(Self::new(values))
    }

    /// Resolve one reference (`secret:<name>` or a literal value).
    fn resolve(&self, reference: &str, what: &str) -> Result<String, String> {
        let value = match reference.strip_prefix("secret:") {
            Some(name) => {
                let name = name.trim().to_ascii_uppercase();
                self.values.get(&name).cloned().ok_or_else(|| {
                    format!(
                        "{what} references secret '{name}', which is not in the secrets store (pgctl secrets set {name})"
                    )
                })?
            }
            None => reference.to_owned(),
        };
        if value.contains('\0') {
            return Err(format!("{what} contains a NUL byte"));
        }
        Ok(value)
    }

    /// Resolve a required reference.
    fn require(&self, reference: Option<&str>, what: &str) -> Result<String, String> {
        let reference = reference
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                format!("{what} is required by this profile; set it to a secret:<name> reference in pgctl.toml")
            })?;
        let value = self.resolve(reference, what)?;
        if value.trim().is_empty() {
            return Err(format!("{what} resolves to an empty secret value"));
        }
        Ok(value)
    }

    /// Resolve an optional reference (an empty value counts as absent).
    fn optional(&self, reference: Option<&str>, what: &str) -> Result<Option<String>, String> {
        match reference.map(str::trim).filter(|value| !value.is_empty()) {
            Some(reference) => {
                let value = self.resolve(reference, what)?;
                Ok((!value.trim().is_empty()).then_some(value))
            }
            None => Ok(None),
        }
    }

    /// Every stored value long enough to be worth redacting from a log line.
    fn redaction_values(&self) -> Vec<String> {
        let mut values: Vec<String> = self
            .values
            .values()
            .filter(|value| value.len() >= 4)
            .cloned()
            .collect();
        // Longest first: a short secret that is a prefix of a longer one must not hide the tail.
        values.sort_by_key(|left| std::cmp::Reverse(left.len()));
        values
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Environment rendering
// ─────────────────────────────────────────────────────────────────────────────────────────────

type EnvMap = BTreeMap<String, String>;

/// Everything the env renderers and the supervisor need.
struct LocalContext {
    config: PgctlConfig,
    plan: Plan,
    profile: LocalProfile,
    repo_root: PathBuf,
    state: LocalState,
    cert_dir: PathBuf,
    bin_dir: PathBuf,
    secrets: SecretResolver,
    release: String,
    commit: String,
    config_path: PathBuf,
    started_at_unix: u64,
}

impl LocalContext {
    /// Absolute certificate path.
    fn cert(&self, file: &str) -> String {
        self.cert_dir.join(file).display().to_string()
    }

    /// True when a certificate file exists.
    fn cert_exists(&self, file: &str) -> bool {
        self.cert_dir.join(file).is_file()
    }

    /// Values that must never appear in a log line or an error.
    fn secret_values(&self) -> Vec<String> {
        self.secrets.redaction_values()
    }
}

/// One service ready to start.
struct LaunchSpec {
    service: PlannedService,
    kind: ServiceKind,
    host: String,
    binary: &'static str,
    binary_path: PathBuf,
    env: EnvMap,
    env_path: PathBuf,
    log_path: PathBuf,
    pid_path: PathBuf,
}

impl LaunchSpec {
    fn record(&self, pid: u32, started_at_unix: u64) -> RunService {
        RunService {
            name: self.service.name.clone(),
            binary: self.binary.to_owned(),
            binary_path: self.binary_path.display().to_string(),
            pid,
            host: self.host.clone(),
            port: self.service.port,
            env_path: self.env_path.display().to_string(),
            log_path: self.log_path.display().to_string(),
            started_at_unix,
        }
    }
}

/// A child process the supervisor started (and is therefore allowed to stop).
struct Supervised {
    record: RunService,
    child: Child,
}

/// The address peers and listeners use for a planned service.
fn service_address(plan: &Plan, service: &PlannedService) -> String {
    plan.host(&service.host)
        .map(|host| {
            if host.private_ip.trim().is_empty() {
                host.address.clone()
            } else {
                host.private_ip.clone()
            }
        })
        .unwrap_or_else(|| "127.0.0.1".to_owned())
}

/// Normalise a host for binding/probing (`local://`, brackets, `localhost`).
fn normalize_host(address: &str) -> String {
    let address = address.strip_prefix("local://").unwrap_or(address).trim();
    let address = address.trim_start_matches('[').trim_end_matches(']');
    if address.is_empty() || address.eq_ignore_ascii_case("localhost") {
        "127.0.0.1".to_owned()
    } else {
        address.to_owned()
    }
}

/// A bind address: loopback as planned, otherwise the loopback equivalent.
fn bind_host(address: &str) -> String {
    let normalized = normalize_host(address);
    if is_loopback(&normalized) {
        normalized
    } else {
        "127.0.0.1".to_owned()
    }
}

fn bool_text(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}

/// Percent-encode a PostgreSQL URL component.
fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(byte));
            }
            other => {
                out.push('%');
                out.push_str(&format!("{other:02X}"));
            }
        }
    }
    out
}

/// Build a `postgresql://` URL with encoded credentials.
fn build_database_url(
    user: &str,
    password: &str,
    host: &str,
    port: u16,
    name: &str,
    tls: bool,
) -> String {
    let user = percent_encode(user);
    let auth = if password.is_empty() {
        user
    } else {
        format!("{user}:{}", percent_encode(password))
    };
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    let query = if tls { "?sslmode=no-verify" } else { "" };
    format!(
        "postgresql://{auth}@{host}:{port}/{}{query}",
        percent_encode(name)
    )
}

/// The authority of a URL (`user:pass@host:port`).
fn url_authority(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Host of a URL.
fn url_host(url: &str) -> Option<String> {
    let authority = url_authority(url)?;
    let host_port = authority.rsplit('@').next()?;
    if let Some(rest) = host_port.strip_prefix('[') {
        return rest.split(']').next().map(str::to_owned);
    }
    host_port
        .split(':')
        .next()
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
}

/// Port of a URL.
fn url_port(url: &str) -> Option<u16> {
    let authority = url_authority(url)?;
    let host_port = authority.rsplit('@').next()?;
    if let Some(rest) = host_port.strip_prefix('[') {
        let after = rest.split_once(']')?.1;
        return after.strip_prefix(':')?.parse().ok();
    }
    host_port.rsplit_once(':')?.1.parse().ok()
}

/// `(host, port)` of an `http(s)://` or `redis(s)://` URL.
fn url_endpoint(url: &str) -> Option<(String, u16)> {
    let host = url_host(url)?;
    let port = match url_port(url) {
        Some(port) => port,
        None if url.starts_with("https://") => 443,
        None if url.starts_with("http://") => 80,
        None if url.starts_with("rediss://") => 6380,
        None if url.starts_with("redis://") => 6379,
        None => return None,
    };
    Some((host, port))
}

/// Replace the database name of a PostgreSQL URL, keeping the authority and query.
fn replace_database_name(url: &str, name: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let tail = &rest[authority_end..];
    let query = tail.find('?').map(|index| &tail[index..]).unwrap_or("");
    format!("{scheme}://{authority}/{}{query}", percent_encode(name))
}

/// The live/sandbox database endpoint.
struct DatabaseEndpoint {
    /// Live runtime URL (as configured, or built from the primary settings).
    url: String,
    host: String,
    direct_port: u16,
    runtime_port: u16,
    user: String,
    password: String,
    tls: bool,
    explicit: bool,
}

fn database_endpoint(ctx: &LocalContext) -> Result<DatabaseEndpoint, String> {
    let database = &ctx.config.database;
    if let Some(reference) = database
        .url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let url = ctx.secrets.resolve(reference, "database.url")?;
        let host = url_host(&url).unwrap_or_else(|| "127.0.0.1".to_owned());
        let port = url_port(&url).unwrap_or(if database.pgbouncer {
            database.pgbouncer_port
        } else {
            database.port
        });
        return Ok(DatabaseEndpoint {
            url,
            host,
            direct_port: port,
            runtime_port: port,
            user: String::new(),
            password: String::new(),
            tls: database.tls_enabled() || database.is_managed(),
            explicit: true,
        });
    }
    let host = database
        .host
        .clone()
        .or_else(|| {
            ctx.config
                .first_host_with_role(Role::PgPrimary)
                .map(|host| host.peer_address().to_owned())
        })
        .or_else(|| {
            ctx.config
                .first_host_with_role(Role::Db)
                .map(|host| host.peer_address().to_owned())
        })
        .ok_or_else(|| {
            "database.host (or database.url) is required by pgctl local up".to_owned()
        })?;
    let direct_port = database.port;
    let runtime_port = if database.pgbouncer {
        database.pgbouncer_port
    } else {
        direct_port
    };
    let user = database.effective_app_role().to_owned();
    let password = match (
        database.app_password.as_deref(),
        database.owner_password.as_deref(),
    ) {
        (Some(reference), _) if database.effective_app_role() == database.app_role.as_str() => {
            ctx.secrets.resolve(reference, "database.app_password")?
        }
        (_, Some(reference)) => ctx.secrets.resolve(reference, "database.owner_password")?,
        _ => String::new(),
    };
    let tls = database.tls_enabled() || database.is_managed();
    let url = build_database_url(&user, &password, &host, runtime_port, &database.name, tls);
    Ok(DatabaseEndpoint {
        url,
        host,
        direct_port,
        runtime_port,
        user,
        password,
        tls,
        explicit: false,
    })
}

fn database_replica_urls(ctx: &LocalContext) -> Result<Option<String>, String> {
    let endpoint = database_endpoint(ctx)?;
    if endpoint.explicit {
        // The explicit URL may carry credentials or a pooler alias that cannot be rewritten.
        return Ok(None);
    }
    let replicas = ctx.config.hosts_with_role(Role::PgReplica);
    if replicas.is_empty() {
        return Ok(None);
    }
    let urls: Vec<String> = replicas
        .iter()
        .map(|host| {
            let port = host.service_port.unwrap_or(ctx.config.database.port);
            build_database_url(
                &endpoint.user,
                &endpoint.password,
                host.peer_address(),
                port,
                &ctx.config.database.name,
                endpoint.tls,
            )
        })
        .collect();
    Ok(Some(urls.join(",")))
}

fn database_url_for(
    ctx: &LocalContext,
    endpoint: &DatabaseEndpoint,
    sandbox: bool,
) -> Result<String, String> {
    if !sandbox {
        return Ok(endpoint.url.clone());
    }
    if endpoint.explicit {
        return Ok(replace_database_name(
            &endpoint.url,
            &ctx.config.sandbox.db_name,
        ));
    }
    let database = &ctx.config.database;
    let name = if database.pgbouncer {
        "pgw_sandbox"
    } else {
        ctx.config.sandbox.db_name.as_str()
    };
    Ok(build_database_url(
        &endpoint.user,
        &endpoint.password,
        &endpoint.host,
        endpoint.runtime_port,
        name,
        endpoint.tls,
    ))
}

fn leader_election_url(ctx: &LocalContext, sandbox: bool) -> Result<Option<String>, String> {
    let database = &ctx.config.database;
    if let Some(reference) = database
        .leader_election_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(Some(
            ctx.secrets
                .resolve(reference, "database.leader_election_url")?,
        ));
    }
    let endpoint = database_endpoint(ctx)?;
    if endpoint.explicit {
        if database.pgbouncer {
            return Err(
                "database.leader_election_url is required when database.pgbouncer = true and database.url is set (use the session-pooled pgw_session alias)"
                    .to_owned(),
            );
        }
        return Ok(Some(if sandbox {
            replace_database_name(&endpoint.url, &ctx.config.sandbox.db_name)
        } else {
            endpoint.url.clone()
        }));
    }
    let (port, name) = if database.pgbouncer {
        (
            database.pgbouncer_port,
            if sandbox {
                "pgw_sandbox_session"
            } else {
                "pgw_session"
            },
        )
    } else {
        (
            endpoint.direct_port,
            if sandbox {
                ctx.config.sandbox.db_name.as_str()
            } else {
                database.name.as_str()
            },
        )
    };
    Ok(Some(build_database_url(
        &endpoint.user,
        &endpoint.password,
        &endpoint.host,
        port,
        name,
        endpoint.tls,
    )))
}

fn audit_database_url(ctx: &LocalContext) -> Result<Option<String>, String> {
    let Some(host) = ctx.config.first_host_with_role(Role::AuditDb) else {
        return Ok(None);
    };
    let password = ctx
        .secrets
        .optional(
            ctx.config.audit_database.password.as_deref(),
            "audit_database.password",
        )?
        .unwrap_or_default();
    let port = host.service_port.unwrap_or(ctx.config.database.port);
    Ok(Some(build_database_url(
        &ctx.config.audit_database.user,
        &password,
        host.peer_address(),
        port,
        &ctx.config.audit_database.name,
        ctx.config.database.tls_enabled() || ctx.config.database.is_managed(),
    )))
}

fn log_database_url(ctx: &LocalContext) -> Result<Option<String>, String> {
    let Some(host) = ctx.config.first_host_with_role(Role::LogDb) else {
        return Ok(None);
    };
    let password = ctx
        .secrets
        .optional(
            ctx.config.log_database.password.as_deref(),
            "log_database.password",
        )?
        .unwrap_or_default();
    let port = host.service_port.unwrap_or(ctx.config.database.port);
    Ok(Some(build_database_url(
        &ctx.config.log_database.user,
        &password,
        host.peer_address(),
        port,
        &ctx.config.log_database.name,
        ctx.config.database.tls_enabled() || ctx.config.database.is_managed(),
    )))
}

fn redis_url(ctx: &LocalContext) -> Result<Option<String>, String> {
    if !ctx.config.redis.enabled {
        return Ok(None);
    }
    let host = ctx
        .config
        .redis
        .host
        .clone()
        .or_else(|| {
            ctx.config
                .first_host_with_role(Role::Redis)
                .map(|host| host.peer_address().to_owned())
        })
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host
    };
    let password = ctx
        .secrets
        .optional(ctx.config.redis.password.as_deref(), "redis.password")?
        .map(|password| format!(":{}@", percent_encode(&password)))
        .unwrap_or_default();
    let scheme = if ctx.config.redis.tls {
        "rediss"
    } else {
        "redis"
    };
    let db = ctx.config.redis.db;
    Ok(Some(format!(
        "{scheme}://{password}{host}:{}/{db}",
        ctx.config.redis.port
    )))
}

/// The planned object-storage listener, if the vault is part of this deployment.
fn object_storage_endpoint(ctx: &LocalContext) -> Option<(String, u16)> {
    if !ctx.config.object_storage_active() {
        return None;
    }
    let service = ctx.plan.service("pg-object-storage-daemon");
    let host = service
        .map(|service| service_address(&ctx.plan, service))
        .or_else(|| {
            let configured = ctx.config.object_storage.bind.trim();
            if configured.is_empty() {
                None
            } else {
                Some(configured.to_owned())
            }
        })
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    let port = service
        .map(|service| service.port)
        .unwrap_or(ctx.config.services.object_storage.port);
    Some((host, port))
}

/// The planned backup-daemon listener, if the daemon is part of this deployment.
fn backup_endpoint(ctx: &LocalContext) -> Option<(String, u16)> {
    if !ctx.config.backup_active() {
        return None;
    }
    let service = ctx.plan.service("pg-backup-daemon");
    let host = service
        .map(|service| service_address(&ctx.plan, service))
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    let port = service
        .map(|service| service.port)
        .unwrap_or(ctx.config.services.backup.port);
    Some((host, port))
}

fn daemon_url(host: &str, port: u16, insecure: bool) -> String {
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    let scheme = if insecure { "http" } else { "https" };
    format!("{scheme}://{host}:{port}")
}

/// Local vault root: the state directory unless the operator configured another path.
fn local_object_storage_root(ctx: &LocalContext) -> String {
    let configured = ctx.config.object_storage.root.trim();
    if configured.is_empty() || configured == ObjectStorage::default().root.as_str() {
        ctx.state.root.join("object-storage").display().to_string()
    } else {
        util::expand_tilde(Path::new(configured))
            .display()
            .to_string()
    }
}

/// Local backup repository unless the operator configured another path.
fn local_backup_path(ctx: &LocalContext, configured: &str, default: &str, leaf: &str) -> String {
    if configured.trim().is_empty() || configured == default {
        ctx.state
            .root
            .join("backup")
            .join(leaf)
            .display()
            .to_string()
    } else {
        util::expand_tilde(Path::new(configured))
            .display()
            .to_string()
    }
}

/// The inbound URL Fake Rails uses to call the checkout edge.
fn core_inbound_base_url(ctx: &LocalContext) -> String {
    let checkout = ctx.plan.services.iter().find(|service| {
        service.name.starts_with("pg-checkout-back") && !service.name.contains("nginx")
    });
    match checkout {
        Some(service) => format!(
            "http://{}:{}/api/v1/inbound",
            service_address(&ctx.plan, service),
            service.port
        ),
        None => format!("http://127.0.0.1:{}/api/v1/inbound", 4103),
    }
}

fn core_back_urls(ctx: &LocalContext, service: &PlannedService, sandbox: bool) -> Vec<String> {
    let planned = if sandbox {
        &service.sandbox_upstreams
    } else {
        &service.upstreams
    };
    if !planned.is_empty() {
        return planned.clone();
    }
    let configured = if sandbox {
        &ctx.config.network.sandbox_core_back_urls
    } else {
        &ctx.config.network.core_back_urls
    };
    if !configured.is_empty() {
        return configured.clone();
    }
    // Derive from the planned core of that plane.
    ctx.plan
        .services
        .iter()
        .filter(|candidate| {
            matches!(
                (sandbox, classify(candidate)),
                (false, Some(ServiceKind::LiveCore)) | (true, Some(ServiceKind::SandboxCore))
            )
        })
        .map(|candidate| {
            format!(
                "https://{}:{}",
                service_address(&ctx.plan, candidate),
                candidate.port
            )
        })
        .collect()
}

/// A comma-separated CIDR list that always keeps loopback (nginx proxies from it).
fn cidr_list(values: &[String]) -> String {
    let mut set: BTreeSet<&str> = values.iter().map(String::as_str).collect();
    set.insert("127.0.0.1/32");
    set.insert("::1/128");
    set.into_iter().collect::<Vec<_>>().join(",")
}

/// Render the environment of one service.
/// True when a string is a valid environment variable name (`[A-Za-z_][A-Za-z0-9_]*`).
fn is_env_key(key: &str) -> bool {
    let mut characters = key.chars();
    match characters.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

/// Validate every key/value before it reaches `Command::envs` (which panics on a NUL byte).
fn validate_env(env: &EnvMap) -> Result<(), String> {
    for (key, value) in env {
        if !is_env_key(key) {
            return Err(format!(
                "{key} is not a valid environment variable name ([A-Za-z_][A-Za-z0-9_]*)"
            ));
        }
        if value.contains('\0') {
            return Err(format!("{key} contains a NUL byte"));
        }
    }
    Ok(())
}

fn render_env(
    ctx: &LocalContext,
    service: &PlannedService,
    kind: ServiceKind,
) -> Result<EnvMap, String> {
    let mut env = EnvMap::new();
    for (key, value) in &ctx.config.extra {
        if !is_env_key(key) {
            return Err(format!(
                "[extra].{key} is not a valid environment variable name ([A-Za-z_][A-Za-z0-9_]*)"
            ));
        }
        if value.contains('\0') {
            return Err(format!("[extra].{key} contains a NUL byte"));
        }
        env.insert(key.clone(), value.clone());
    }
    let specific = match kind {
        ServiceKind::LiveCore => core_env(ctx, service, false)?,
        ServiceKind::SandboxCore => core_env(ctx, service, true)?,
        ServiceKind::AdminEdge => edge_env(ctx, service, EdgeRole::Admin)?,
        ServiceKind::MerchantEdge => edge_env(ctx, service, EdgeRole::Merchant)?,
        ServiceKind::CheckoutEdge => edge_env(ctx, service, EdgeRole::Checkout)?,
        ServiceKind::FakeRails => fake_rails_env(ctx, service)?,
        ServiceKind::ObjectStorage => object_storage_env(ctx, service)?,
        ServiceKind::Backup => backup_env(ctx, service)?,
    };
    env.extend(specific);
    // S-OPS-02: the Rust services listen on a loopback metrics socket when the observability
    // stack is deployed. The systemd renderer adds the same variable to the unit; local runs read
    // it from config.env.
    if service.impl_ == pg_deploy_config::ImplKind::Rs {
        if let Some(bind) = pg_deploy_plan::metrics_bind_for(&ctx.config, &service.name) {
            env.insert("METRICS_BIND".to_owned(), bind);
        }
    }
    Ok(env)
}

fn core_env(ctx: &LocalContext, service: &PlannedService, sandbox: bool) -> Result<EnvMap, String> {
    let core = &ctx.config.services.core;
    let endpoint = database_endpoint(ctx)?;
    let mut env = EnvMap::new();
    env.insert("NODE_ENV".to_owned(), "production".to_owned());
    env.insert(
        "HOST".to_owned(),
        bind_host(&service_address(&ctx.plan, service)),
    );
    env.insert("PORT".to_owned(), service.port.to_string());
    env.insert(
        "NODE_ID".to_owned(),
        if sandbox {
            "sandbox-1".to_owned()
        } else {
            util::sanitize_component(&service.host)
        },
    );
    let resources = local_resource_plan(&ctx.config);
    insert_unless_extra(
        &mut env,
        &ctx.config.extra,
        "CORE_WORKERS",
        resources.pool_and_workers.core_workers.to_string(),
    );
    insert_unless_extra(
        &mut env,
        &ctx.config.extra,
        "SQLX_MAX_CONNECTIONS",
        resources.pool_and_workers.core_db_pool_max.to_string(),
    );
    insert_unless_extra(
        &mut env,
        &ctx.config.extra,
        "WORKER_SQLX_MAX_CONNECTIONS",
        resources.pool_and_workers.worker_db_pool_max.to_string(),
    );
    insert_unless_extra(
        &mut env,
        &ctx.config.extra,
        "REQUEST_LOG_STDOUT",
        "false".to_owned(),
    );
    env.insert("LOG_LEVEL".to_owned(), "info".to_owned());
    env.insert(
        "EXECUTION_PLANE".to_owned(),
        if sandbox { "SANDBOX" } else { "LIVE" }.to_owned(),
    );
    env.insert(
        format!(
            "OBJECT_STORAGE_{}_ACTIVE_KEK_VERSION",
            if sandbox { "SANDBOX" } else { "LIVE" }
        ),
        ctx.config.object_storage.active_kek_version.to_string(),
    );
    if sandbox {
        let live_base = ctx
            .config
            .network
            .core_back_urls
            .iter()
            .map(|url| url.trim().trim_end_matches('/').to_owned())
            .find(|url| !url.is_empty())
            .or_else(|| {
                ctx.plan
                    .services
                    .iter()
                    .find(|candidate| candidate.name.starts_with("pg-core-back"))
                    .map(|candidate| {
                        daemon_url(
                            &service_address(&ctx.plan, candidate),
                            candidate.port,
                            false,
                        )
                    })
            })
            .unwrap_or_else(|| format!("https://127.0.0.1:{}", ctx.config.services.core.port));
        env.insert(
            "LIVE_AUTH_INTROSPECT_URL".to_owned(),
            format!("{live_base}/internal/auth/introspect"),
        );
    }
    env.insert("APP_RELEASE".to_owned(), ctx.release.clone());
    env.insert("APP_COMMIT".to_owned(), ctx.commit.clone());
    env.insert(
        "DATABASE_URL".to_owned(),
        database_url_for(ctx, &endpoint, sandbox)?,
    );
    env.insert(
        "PGBOUNCER_ENABLED".to_owned(),
        bool_text(ctx.config.database.pgbouncer).to_owned(),
    );
    if let Some(url) = leader_election_url(ctx, sandbox)? {
        env.insert("LEADER_ELECTION_DATABASE_URL".to_owned(), url);
    }
    if !sandbox {
        if let Some(urls) = database_replica_urls(ctx)? {
            env.insert("DATABASE_REPLICA_URLS".to_owned(), urls);
        }
    }
    if !sandbox {
        if let Some(url) = audit_database_url(ctx)? {
            env.insert("AUDIT_DATABASE_URL".to_owned(), url);
        }
        if let Some(url) = log_database_url(ctx)? {
            env.insert("LOG_DATABASE_URL".to_owned(), url);
        }
    }
    if let Some(url) = redis_url(ctx)? {
        env.insert("REDIS_URL".to_owned(), url);
    }
    env.insert("MTLS_CA_CERT_PATH".to_owned(), ctx.cert("internal-ca.crt"));
    env.insert(
        "MTLS_SERVER_CERT_PATH".to_owned(),
        ctx.cert("core-back.crt"),
    );
    env.insert("MTLS_SERVER_KEY_PATH".to_owned(), ctx.cert("core-back.key"));
    if ctx.cert_exists("crl.pem") {
        env.insert("MTLS_CRL_PATH".to_owned(), ctx.cert("crl.pem"));
        env.insert("MTLS_RELOAD_SECONDS".to_owned(), "60".to_owned());
    } else {
        env.insert("MTLS_RELOAD_SECONDS".to_owned(), "0".to_owned());
    }
    env.insert(
        "KMS_MASTER_KEY".to_owned(),
        ctx.secrets.require(
            core.kms_master_key.as_deref(),
            "services.core.kms_master_key",
        )?,
    );
    if let Some(reference) = core
        .kms_keys_json
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        env.insert(
            "KMS_KEYS_JSON".to_owned(),
            ctx.secrets
                .require(Some(reference), "services.core.kms_keys_json")?,
        );
    }
    if let Some(reference) = core
        .session_signing_ed25519_seed
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        env.insert(
            "SESSION_SIGNING_ED25519_SEED".to_owned(),
            ctx.secrets.require(
                Some(reference),
                "services.core.session_signing_ed25519_seed",
            )?,
        );
    }
    env.insert(
        "SESSION_SIGNING_V2_ENABLED".to_owned(),
        bool_text(core.session_signing_v2_enabled).to_owned(),
    );
    if let Some(key_id) = core
        .session_signing_key_id
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        env.insert("SESSION_SIGNING_KEY_ID".to_owned(), key_id.to_owned());
    }
    if let Some(enabled) = core.session_refresh_tokens_enabled {
        env.insert(
            "SESSION_REFRESH_TOKENS_ENABLED".to_owned(),
            bool_text(enabled).to_owned(),
        );
    }
    env.insert(
        "SESSION_REFRESH_TTL_SECONDS".to_owned(),
        core.session_refresh_ttl_seconds.to_string(),
    );
    env.insert(
        "VAULT_V2_WRITE_ENABLED".to_owned(),
        bool_text(core.vault_v2_write_enabled).to_owned(),
    );
    if !core.vault_v2_active_versions.is_empty() {
        env.insert(
            "VAULT_V2_ACTIVE_VERSIONS".to_owned(),
            serde_json::to_string(&core.vault_v2_active_versions)
                .map_err(|error| format!("cannot encode VAULT_V2_ACTIVE_VERSIONS: {error}"))?,
        );
    }
    env.insert(
        "VAULT_V2_BOUND_AAD_ENABLED".to_owned(),
        bool_text(core.vault_v2_bound_aad_enabled).to_owned(),
    );
    env.insert(
        "STORAGE_SHARD_COUNT".to_owned(),
        core.storage_shard_count.to_string(),
    );
    env.insert("BASE_CURRENCY".to_owned(), core.base_currency.clone());
    env.insert(
        "READ_REPLICA_MAX_LAG_MS".to_owned(),
        core.read_replica_max_lag_ms.to_string(),
    );
    env.insert(
        "KYB_SCANNER_MODE".to_owned(),
        core.kyb_scanner_mode.as_str().to_owned(),
    );
    if core.kyb_scanner_mode == pg_deploy_config::KybScannerMode::Clamd {
        let address = if core.kyb_clamd_address.trim().is_empty() {
            "127.0.0.1:3310"
        } else {
            core.kyb_clamd_address.trim()
        };
        env.insert("KYB_CLAMD_ADDRESS".to_owned(), address.to_owned());
    }
    env.insert(
        "KYB_RESCAN_DAYS".to_owned(),
        core.kyb_rescan_days.to_string(),
    );
    env.insert("TRUST_PROXY".to_owned(), "false".to_owned());
    env.insert("WORKER_ENABLED".to_owned(), "true".to_owned());
    env.insert(
        "WORKER_BACKGROUND_JOBS_ENABLED".to_owned(),
        "true".to_owned(),
    );
    env.insert("LEDGER_STRICT_CONTEXT".to_owned(), "true".to_owned());
    // One shared pure policy (same function as the remote config.env renderer): the Sandbox
    // core gets the scoped Fake Rails environment/credentials; the Live core gets none, and an
    // attested non-production testing-server Live core gets only the testing-server flag and
    // the signed attestation.
    let policy = pg_deploy_config::core_provider_policy(&ctx.config, sandbox);
    env.insert(
        "DEPLOYMENT_NAME".to_owned(),
        ctx.config.deployment.name.clone(),
    );
    env.insert(
        "DEPLOYMENT_ENV".to_owned(),
        ctx.config.deployment.environment.as_str().to_owned(),
    );
    env.insert(
        "TESTING_SERVER".to_owned(),
        bool_text(policy.testing_server).to_owned(),
    );
    env.insert(
        "ALLOW_OFFICIAL_SANDBOX_ON_LIVE".to_owned(),
        bool_text(policy.allow_official_sandbox_on_live).to_owned(),
    );
    if policy.attestation_enabled {
        env.insert(
            "TESTING_SERVER_ATTESTATION".to_owned(),
            ctx.secrets.resolve(
                "secret:TESTING_SERVER_ATTESTATION",
                "TESTING_SERVER_ATTESTATION",
            )?,
        );
        env.insert(
            "TESTING_SERVER_ATTESTATION_PUBKEY".to_owned(),
            ctx.secrets.resolve(
                "secret:TESTING_SERVER_ATTESTATION_PUBKEY",
                "TESTING_SERVER_ATTESTATION_PUBKEY",
            )?,
        );
        // Fingerprint binding and rotation-overlap metadata rendered by `pgctl local up` exactly
        // like the remote `config.env`/`LoadCredential` pair.
        env.insert(
            "TESTING_SERVER_CONFIG_FINGERPRINT".to_owned(),
            pg_deploy_config::config_fingerprint(&ctx.config)
                .map_err(|error| format!("attestation fingerprint: {error}"))?,
        );
        if let Some(value) = ctx.secrets.optional(
            Some("secret:TESTING_SERVER_ATTESTATION_PUBKEYS"),
            "TESTING_SERVER_ATTESTATION_PUBKEYS",
        )? {
            env.insert("TESTING_SERVER_ATTESTATION_PUBKEYS".to_owned(), value);
        }
        if let Some(value) = ctx.secrets.optional(
            Some("secret:TESTING_SERVER_ATTESTATION_KEY_IDS"),
            "TESTING_SERVER_ATTESTATION_KEY_IDS",
        )? {
            env.insert("TESTING_SERVER_ATTESTATION_KEY_IDS".to_owned(), value);
        }
    }
    if sandbox {
        env.insert(
            "SANDBOX_DB_NAME".to_owned(),
            ctx.config.sandbox.db_name.clone(),
        );
    }
    let testing_server_live_egress = !sandbox && policy.testing_server;
    if policy.fake_rails_env_enabled || testing_server_live_egress {
        let fake_rails = &ctx.config.services.fake_rails;
        let local_base = fake_rails_endpoint(ctx)
            .map(|(host, port)| format!("http://{}:{port}", normalize_host(&host)));
        let public_base = if fake_rails.public_base_url.trim().is_empty() {
            local_base.clone().unwrap_or_default()
        } else {
            fake_rails
                .public_base_url
                .trim()
                .trim_end_matches('/')
                .to_owned()
        };
        if policy.fake_rails_env_enabled {
            env.insert("FAKE_RAILS_ENABLED".to_owned(), "true".to_owned());
        }
        env.insert("FAKE_RAILS_PUBLIC_BASE_URL".to_owned(), public_base);
        env.insert("ALLOW_FAKE_RAILS_HOSTS".to_owned(), "true".to_owned());
        // The browser-facing host list is operator configuration plus the public base URL host
        // and the planned loopback/peer host: a public test deployment reaches the tester portal
        // through nginx, not only on loopback.
        let mut allowed_hosts: Vec<String> = if fake_rails.allowed_hosts.is_empty() {
            vec!["127.0.0.1".to_owned(), "localhost".to_owned()]
        } else {
            fake_rails.allowed_hosts.clone()
        };
        let mut push_host = |value: &str| {
            let value = value.trim().trim_matches(|c| c == '[' || c == ']');
            if !value.is_empty() && !allowed_hosts.iter().any(|existing| existing == value) {
                allowed_hosts.push(value.to_owned());
            }
        };
        if let Some(host) = fake_rails.public_host.as_deref() {
            push_host(host);
        }
        if let Some(authority) = fake_rails.public_base_url.split("://").nth(1) {
            let authority = authority.split('/').next().unwrap_or(authority);
            let host = authority
                .rsplit_once('@')
                .map_or(authority, |(_, rest)| rest);
            let host = if let Some(rest) = host.strip_prefix('[') {
                rest.split(']').next().unwrap_or(rest)
            } else {
                host.rsplit_once(':').map_or(host, |(host, _)| host)
            };
            push_host(host);
        }
        if let Some((host, _)) = fake_rails_endpoint(ctx) {
            push_host(&normalize_host(&host));
        }
        env.insert(
            "FAKE_RAILS_ALLOWED_HOSTS".to_owned(),
            allowed_hosts.join(","),
        );
        let fake_rails_base = local_base.unwrap_or_else(|| fake_rails.public_base_url.clone());
        let insecure_http = policy.fake_rails_insecure_http_allowed
            && (fake_rails_base.trim_start().starts_with("http://")
                || fake_rails
                    .public_base_url
                    .trim_start()
                    .starts_with("http://"));
        if insecure_http {
            env.insert(
                "FAKE_RAILS_ALLOW_INSECURE_HTTP".to_owned(),
                "true".to_owned(),
            );
            env.insert("ALLOW_PRIVATE_OUTBOUND_HOSTS".to_owned(), "true".to_owned());
        }
        if policy.fake_rails_env_enabled {
            if let Some((host, port)) = fake_rails_endpoint(ctx) {
                env.insert(
                    "FAKE_RAILS_CONTROL_URL".to_owned(),
                    daemon_url(&host, port, true),
                );
            }
            if let Some(token) = ctx.secrets.optional(
                fake_rails.seeder_token.as_deref(),
                "services.fake_rails.seeder_token",
            )? {
                env.insert("FAKE_RAILS_SEEDER_TOKEN".to_owned(), token);
            }
            if let Some(token) = ctx.secrets.optional(
                fake_rails.control_token.as_deref(),
                "services.fake_rails.control_token",
            )? {
                env.insert("FAKE_RAILS_CONTROL_TOKEN".to_owned(), token);
            }
        }
    }
    if let Some((host, port)) = object_storage_endpoint(ctx) {
        env.insert(
            "OBJECT_STORAGE_DAEMON_URL".to_owned(),
            daemon_url(&host, port, ctx.config.object_storage.allow_insecure_http),
        );
        env.insert(
            "OBJECT_STORAGE_TLS_CA_PATH".to_owned(),
            ctx.cert("internal-ca.crt"),
        );
        let object_storage_leaf = if sandbox {
            "object-storage-sandbox-client"
        } else {
            "object-storage-live-client"
        };
        env.insert(
            "OBJECT_STORAGE_TLS_CLIENT_CERT_PATH".to_owned(),
            ctx.cert(&format!("{object_storage_leaf}.crt")),
        );
        env.insert(
            "OBJECT_STORAGE_TLS_CLIENT_KEY_PATH".to_owned(),
            ctx.cert(&format!("{object_storage_leaf}.key")),
        );
        env.insert(
            "OBJECT_STORAGE_DAEMON_TIMEOUT_MS".to_owned(),
            ctx.config.object_storage.daemon_timeout_ms.to_string(),
        );
        env.insert(
            "OBJECT_STORAGE_ROOT_DIR".to_owned(),
            local_object_storage_root(ctx),
        );
        env.insert(
            "OBJECT_STORAGE_ACTIVE_KEK_VERSION".to_owned(),
            ctx.config.object_storage.active_kek_version.to_string(),
        );
        env.insert(
            "OBJECT_STORAGE_TRASH_RETENTION_DAYS".to_owned(),
            ctx.config.object_storage.trash_retention_days.to_string(),
        );
        env.insert(
            "OBJECT_STORAGE_GC_GRACE_HOURS".to_owned(),
            ctx.config.object_storage.gc_grace_hours.to_string(),
        );
        // The Sandbox core is mandatory and shares the vault with the Live core, so a plane-local
        // orphan sweep would delete the other plane's active blobs.
        env.insert(
            "OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED".to_owned(),
            "false".to_owned(),
        );
        env.insert(
            "OBJECT_STORAGE_ALLOW_INSECURE_HTTP".to_owned(),
            bool_text(ctx.config.object_storage.allow_insecure_http).to_owned(),
        );
        env.insert("CLUSTER_CORE_NODE_COUNT".to_owned(), "1".to_owned());
        let (plane_ref, field, env_name) = if sandbox {
            (
                ctx.config.object_storage.sandbox_kek_reference(),
                "object_storage.sandbox_kek",
                "OBJECT_STORAGE_SANDBOX_KEK_KEYRING",
            )
        } else {
            (
                ctx.config.object_storage.live_kek_reference(),
                "object_storage.live_kek",
                "OBJECT_STORAGE_LIVE_KEK_KEYRING",
            )
        };
        let kek = ctx.secrets.require(plane_ref, field)?;
        env.insert(env_name.to_owned(), kek.clone());
        // Direct route readers still look up the legacy generic name; it is populated with the
        // same plane-specific key material, never the other plane's.
        env.insert("OBJECT_STORAGE_KEK_KEYRING".to_owned(), kek);
    }
    if !sandbox {
        if let Some((host, port)) = backup_endpoint(ctx) {
            env.insert(
                "BACKUP_DAEMON_URL".to_owned(),
                daemon_url(&host, port, ctx.config.backup.allow_insecure_http),
            );
            env.insert(
                "BACKUP_DAEMON_CA_CERT_PATH".to_owned(),
                ctx.cert("internal-ca.crt"),
            );
            env.insert(
                "BACKUP_DAEMON_CLIENT_CERT_PATH".to_owned(),
                ctx.cert("backup-client.crt"),
            );
            env.insert(
                "BACKUP_DAEMON_CLIENT_KEY_PATH".to_owned(),
                ctx.cert("backup-client.key"),
            );
            env.insert(
                "BACKUP_DAEMON_TIMEOUT_MS".to_owned(),
                ctx.config.backup.daemon_timeout_ms.to_string(),
            );
        }
    }
    communication_env(ctx, &mut env)?;
    Ok(env)
}

/// Render the communication bootstrap (`COMMUNICATION_*`, `SMTP_*`, `SMS_*`, `GOOGLE_*`).
///
/// The core reads these variables directly (they also seed the `communication.*` Platform
/// Settings on first boot). Without them a local core considers email unconfigured and refuses
/// merchant sign-in with `AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED`.
fn communication_env(ctx: &LocalContext, env: &mut EnvMap) -> Result<(), String> {
    let communication = &ctx.config.communication;
    env.insert(
        "COMMUNICATION_BOOTSTRAP_ENABLED".to_owned(),
        bool_text(communication.bootstrap_enabled).to_owned(),
    );
    env.insert(
        "COMMUNICATION_EMAIL_ENABLED".to_owned(),
        bool_text(communication.email_enabled).to_owned(),
    );
    if communication.email_enabled {
        if let Some(host) = communication
            .smtp
            .host
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            env.insert("SMTP_HOST".to_owned(), host.to_owned());
        }
        env.insert("SMTP_PORT".to_owned(), communication.smtp.port.to_string());
        env.insert(
            "SMTP_SECURITY".to_owned(),
            communication.smtp.security.as_str().to_owned(),
        );
        if let Some(user) = communication
            .smtp
            .user
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            env.insert("SMTP_USER".to_owned(), user.to_owned());
        }
        if let Some(password) = ctx.secrets.optional(
            communication.smtp.password.as_deref(),
            "communication.smtp.password",
        )? {
            env.insert("SMTP_PASSWORD".to_owned(), password);
        }
        if let Some(from) = communication
            .smtp
            .from_email
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            env.insert("SMTP_FROM_EMAIL".to_owned(), from.to_owned());
        }
        env.insert(
            "SMTP_FROM_NAME".to_owned(),
            communication.smtp.from_name.clone(),
        );
        if let Some(reply_to) = communication
            .smtp
            .reply_to
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            env.insert("SMTP_REPLY_TO".to_owned(), reply_to.to_owned());
        }
        env.insert(
            "SMTP_TIMEOUT_MS".to_owned(),
            communication.smtp.timeout_ms.to_string(),
        );
        env.insert(
            "SMTP_ALLOW_INSECURE".to_owned(),
            bool_text(communication.smtp.allow_insecure).to_owned(),
        );
    }
    env.insert(
        "COMMUNICATION_SMS_ENABLED".to_owned(),
        bool_text(communication.sms_enabled).to_owned(),
    );
    if communication.sms_enabled {
        if let Some(url) = communication
            .sms
            .webhook_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            env.insert("SMS_WEBHOOK_URL".to_owned(), url.to_owned());
        }
        if let Some(secret) = ctx.secrets.optional(
            communication.sms.webhook_secret.as_deref(),
            "communication.sms.webhook_secret",
        )? {
            env.insert("SMS_WEBHOOK_SECRET".to_owned(), secret);
        }
        if let Some(sender_id) = communication
            .sms
            .sender_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            env.insert("SMS_SENDER_ID".to_owned(), sender_id.to_owned());
        }
        env.insert(
            "SMS_TIMEOUT_MS".to_owned(),
            communication.sms.timeout_ms.to_string(),
        );
    }
    env.insert(
        "GOOGLE_AUTH_ENABLED".to_owned(),
        bool_text(communication.google.enabled).to_owned(),
    );
    if communication.google.enabled {
        if let Some(client_id) = communication
            .google
            .client_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            env.insert("GOOGLE_CLIENT_ID".to_owned(), client_id.to_owned());
        }
        if let Some(secret) = ctx.secrets.optional(
            communication.google.client_secret.as_deref(),
            "communication.google.client_secret",
        )? {
            env.insert("GOOGLE_CLIENT_SECRET".to_owned(), secret);
        }
        if let Some(domain) = communication
            .google
            .hosted_domain
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            env.insert("GOOGLE_HOSTED_DOMAIN".to_owned(), domain.to_owned());
        }
        if let Some(redirect) = communication
            .google
            .redirect_uri
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            env.insert("GOOGLE_REDIRECT_URI".to_owned(), redirect.to_owned());
        }
    }
    if let Some(email) = communication
        .platform_alert_email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        env.insert("PLATFORM_ALERT_EMAIL".to_owned(), email.to_owned());
    }
    if let Some(phone) = communication
        .platform_alert_sms
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        env.insert("PLATFORM_ALERT_SMS".to_owned(), phone.to_owned());
    }
    Ok(())
}

/// Fake Rails listener of the plan, if any.
fn fake_rails_endpoint(ctx: &LocalContext) -> Option<(String, u16)> {
    let service = ctx
        .plan
        .services
        .iter()
        .find(|service| service.name.starts_with("pg-fake-rails-back"))?;
    Some((service_address(&ctx.plan, service), service.port))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EdgeRole {
    Admin,
    Merchant,
    Checkout,
}

impl EdgeRole {
    fn cert_stem(self) -> &'static str {
        match self {
            Self::Admin => "admin-back",
            Self::Merchant => "merchant-back",
            Self::Checkout => "checkout-back",
        }
    }
}

fn edge_env(
    ctx: &LocalContext,
    service: &PlannedService,
    role: EdgeRole,
) -> Result<EnvMap, String> {
    let mut env = EnvMap::new();
    let host = bind_host(&service_address(&ctx.plan, service));
    env.insert("NODE_ENV".to_owned(), "production".to_owned());
    env.insert("PORT".to_owned(), service.port.to_string());
    match role {
        EdgeRole::Admin => {
            env.insert("ADMIN_BIND_HOST".to_owned(), host);
            env.insert(
                "ADMIN_LAN_CIDRS".to_owned(),
                cidr_list(&ctx.config.network.lan_allowlist),
            );
        }
        EdgeRole::Merchant => {
            env.insert("BIND_HOST".to_owned(), host);
            env.insert("PG_LIVE_TOKEN_PREFIX".to_owned(), "pg_live_".to_owned());
        }
        EdgeRole::Checkout => {
            env.insert("BIND_HOST".to_owned(), host);
            env.insert(
                "CHECKOUT_FRONT_BASE_URL".to_owned(),
                pg_deploy_plan::service_env::checkout_front_base_url(&ctx.config, &ctx.plan),
            );
            env.insert(
                "CHECKOUT_FRONT_STATUS_PATH".to_owned(),
                "/pay/status".to_owned(),
            );
            env.insert(
                "PAY_RATE_LIMIT_MAX".to_owned(),
                ctx.config
                    .services
                    .edges
                    .checkout
                    .pay_rate_limit_max
                    .to_string(),
            );
        }
    }
    let live = core_back_urls(ctx, service, false);
    env.insert("CORE_BACK_URLS".to_owned(), live.join(","));
    env.insert(
        "CORE_BACK_URL".to_owned(),
        live.first().cloned().unwrap_or_default(),
    );
    let sandbox = core_back_urls(ctx, service, true);
    if !sandbox.is_empty() {
        env.insert("SANDBOX_CORE_BACK_URLS".to_owned(), sandbox.join(","));
        env.insert(
            "SANDBOX_CORE_BACK_URL".to_owned(),
            sandbox.first().cloned().unwrap_or_default(),
        );
    }
    env.insert("MTLS_CA_CERT_PATH".to_owned(), ctx.cert("internal-ca.crt"));
    env.insert(
        "MTLS_CLIENT_CERT_PATH".to_owned(),
        ctx.cert(&format!("{}-client.crt", role.cert_stem())),
    );
    env.insert(
        "MTLS_CLIENT_KEY_PATH".to_owned(),
        ctx.cert(&format!("{}-client.key", role.cert_stem())),
    );
    let resources = local_resource_plan(&ctx.config);
    insert_unless_extra(
        &mut env,
        &ctx.config.extra,
        "EDGE_WORKERS",
        resources.pool_and_workers.edge_workers.to_string(),
    );
    insert_unless_extra(
        &mut env,
        &ctx.config.extra,
        "REQUEST_LOG_STDOUT",
        "false".to_owned(),
    );
    env.insert(
        "TRUSTED_PROXY_CIDRS".to_owned(),
        cidr_list(&ctx.config.network.trusted_proxies),
    );
    Ok(env)
}

fn insert_unless_extra(
    env: &mut EnvMap,
    extra: &BTreeMap<String, String>,
    key: &str,
    value: String,
) {
    if !extra.contains_key(key) {
        env.insert(key.to_owned(), value);
    }
}

fn local_resource_plan(config: &PgctlConfig) -> pg_deploy_plan::resources::ResourcePlan {
    let cpu_cores = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4);
    let cpu_cores = u16::try_from(cpu_cores).unwrap_or(u16::MAX);
    let ram_total_mb = read_local_ram_total_mb().unwrap_or(0);
    local_resource_plan_with_hardware(config, cpu_cores, ram_total_mb)
}

fn local_resource_plan_with_hardware(
    config: &PgctlConfig,
    cpu_cores: u16,
    ram_total_mb: u64,
) -> pg_deploy_plan::resources::ResourcePlan {
    let mut telemetry = BTreeMap::new();
    for host in &config.hosts {
        telemetry.insert(
            host.name.clone(),
            pg_deploy_plan::telemetry::HostTelemetry {
                host: host.name.clone(),
                cpu_cores,
                ram_total_mb,
                ..pg_deploy_plan::telemetry::HostTelemetry::default()
            },
        );
    }
    pg_deploy_plan::resources::ResourcePlan::compute(config, &telemetry)
}

fn read_local_ram_total_mb() -> Option<u64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb = rest.split_whitespace().next()?.parse::<u64>().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

/// Persisted PKCS#8 RSA-2048 PEM key for Fake Rails RSA_SHA256 webhook signing.
///
/// Local launchers generate and persist the key under the state directory unless
/// `FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH` is supplied by the outer launcher (so a temporary
/// provider-seeding process and the supervised service share the same public key), or unless the
/// document references `FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY`, which is decoded and materialised
/// into the same 0600 file.
fn fake_rails_webhook_rsa_key_path(ctx: &LocalContext) -> Result<PathBuf, String> {
    let fake = &ctx.config.services.fake_rails;
    let default_parent = ctx.state.root.join("fake-rails-data");
    let explicit = std::env::var_os(pg_deploy_config::FAKE_RAILS_WEBHOOK_RSA_KEY_PATH_ENV)
        .filter(|value| !value.is_empty())
        .map(|value| util::expand_tilde(Path::new(&value)));
    let path = explicit
        .clone()
        .unwrap_or_else(|| default_parent.join("webhook-rsa-private-key.pem"));
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            if parent == default_parent || !parent.exists() {
                ensure_private_dir(parent)?;
            } else {
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
        }
    }
    if explicit.is_none() {
        if let Some(value) = ctx.secrets.optional(
            fake.webhook_rsa_private_key.as_deref(),
            "services.fake_rails.webhook_rsa_private_key",
        )? {
            let pem =
                pg_deploy_config::decode_fake_rails_webhook_rsa_key(&value).map_err(|reason| {
                    format!("services.fake_rails.webhook_rsa_private_key {reason}")
                })?;
            let current = std::fs::read_to_string(&path).ok();
            if current.as_deref() != Some(pem.as_str()) {
                write_private_file(&path, &pem)?;
            }
            return Ok(path);
        }
    }
    match std::fs::read_to_string(&path) {
        Ok(existing) if !existing.trim().is_empty() => {
            pg_deploy_config::validate_fake_rails_webhook_rsa_key_pem(&existing).map_err(
                |reason| format!("{}: Fake Rails webhook RSA key {reason}", path.display()),
            )?;
        }
        _ => {
            let pem = pg_deploy_config::generate_fake_rails_webhook_rsa_key_pem()
                .map_err(|error| format!("generate Fake Rails webhook RSA key: {error}"))?;
            write_private_file(&path, &pem)?;
        }
    }
    Ok(path)
}

fn fake_rails_env(ctx: &LocalContext, service: &PlannedService) -> Result<EnvMap, String> {
    let fake = &ctx.config.services.fake_rails;
    let data_dir = ctx.state.root.join("fake-rails-data");
    let host = bind_host(&service_address(&ctx.plan, service));
    let mut env = EnvMap::new();
    env.insert("NODE_ENV".to_owned(), "production".to_owned());
    env.insert("HOST".to_owned(), host.clone());
    env.insert("PORT".to_owned(), service.port.to_string());
    insert_unless_extra(
        &mut env,
        &ctx.config.extra,
        "REQUEST_LOG_STDOUT",
        "false".to_owned(),
    );
    insert_unless_extra(
        &mut env,
        &ctx.config.extra,
        "FAKE_RAILS_WORKERS",
        "8".to_owned(),
    );
    env.insert("LOG_LEVEL".to_owned(), "info".to_owned());
    env.insert("FAKE_RAILS_ENABLED".to_owned(), "true".to_owned());
    env.insert(
        "FAKE_RAILS_STORE".to_owned(),
        fake.store_mode.as_str().to_owned(),
    );
    env.insert(
        "FAKE_RAILS_EXECUTION_PLANE".to_owned(),
        "SANDBOX".to_owned(),
    );
    env.insert("EXECUTION_PLANE".to_owned(), "SANDBOX".to_owned());
    env.insert(
        "FAKE_RAILS_REQUIRE_PROVIDER_AUTH".to_owned(),
        "true".to_owned(),
    );
    env.insert(
        "FAKE_RAILS_DB_POOL_SIZE".to_owned(),
        fake.database_pool_size.to_string(),
    );
    env.insert("FAKE_RAILS_DB_NAME".to_owned(), fake.database_name.clone());
    env.insert("FAKE_RAILS_DB_USER".to_owned(), fake.database_user.clone());
    if let Some(port) = fake.database_port {
        env.insert("FAKE_RAILS_DB_PORT".to_owned(), port.to_string());
    }
    if let Some(db_host) = fake
        .database_host
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        env.insert("FAKE_RAILS_DB_HOST".to_owned(), db_host.to_owned());
    }
    // PostgreSQL is the default store in every launcher. The explicit DSN is composed from the
    // dedicated database settings and the secret store; SQLite remains an explicit opt-out for
    // single-process local experiments only.
    if fake.store_mode == pg_deploy_config::FakeRailsStoreMode::Postgres {
        env.insert(
            "FAKE_RAILS_DATABASE_URL".to_owned(),
            local_fake_rails_database_url(ctx)?,
        );
    } else {
        env.insert(
            "FAKE_RAILS_DB_PATH".to_owned(),
            data_dir.join("fake-rails.sqlite").display().to_string(),
        );
    }
    // The seeded SDK scripts and hosted links are opened by a browser, so the daemon's public
    // base URL must be the externally reachable browser origin, not the loopback API listener.
    let public_base_url = if fake.public_base_url.trim().is_empty() {
        format!("http://{host}:{}", service.port)
    } else {
        fake.public_base_url.trim().trim_end_matches('/').to_owned()
    };
    env.insert("FAKE_RAILS_PUBLIC_BASE_URL".to_owned(), public_base_url);
    env.insert(
        "FAKE_RAILS_DATA_DIR".to_owned(),
        data_dir.display().to_string(),
    );
    env.insert(
        "CORE_INBOUND_BASE_URL".to_owned(),
        core_inbound_base_url(ctx),
    );
    env.insert(
        "FAKE_RAILS_ADMIN_USER".to_owned(),
        fake.admin_user
            .clone()
            .filter(|user| !user.trim().is_empty())
            .unwrap_or_else(|| "tester_admin".to_owned()),
    );
    env.insert(
        "FAKE_RAILS_ADMIN_PASSWORD".to_owned(),
        ctx.secrets.require(
            fake.admin_password.as_deref(),
            "services.fake_rails.admin_password",
        )?,
    );
    env.insert(
        "FAKE_RAILS_JWT_SECRET".to_owned(),
        ctx.secrets
            .require(fake.jwt_secret.as_deref(), "services.fake_rails.jwt_secret")?,
    );
    env.insert(
        "FAKE_RAILS_SEEDER_TOKEN".to_owned(),
        ctx.secrets.require(
            fake.seeder_token.as_deref(),
            "services.fake_rails.seeder_token",
        )?,
    );
    if let Some(token) = ctx.secrets.optional(
        fake.control_token.as_deref(),
        "services.fake_rails.control_token",
    )? {
        env.insert("FAKE_RAILS_CONTROL_TOKEN".to_owned(), token);
    }
    if let Some(key) = ctx.secrets.optional(
        fake.provider_api_key.as_deref(),
        "services.fake_rails.provider_api_key",
    )? {
        env.insert("FAKE_RAILS_PROVIDER_API_KEY".to_owned(), key);
    }
    if let Some(secret) = ctx.secrets.optional(
        fake.provider_api_secret.as_deref(),
        "services.fake_rails.provider_api_secret",
    )? {
        env.insert("FAKE_RAILS_PROVIDER_API_SECRET".to_owned(), secret);
    }
    env.insert(
        pg_deploy_config::FAKE_RAILS_WEBHOOK_RSA_KEY_PATH_ENV.to_owned(),
        fake_rails_webhook_rsa_key_path(ctx)?.display().to_string(),
    );
    let allowed_cidrs = if fake.allowed_cidrs.is_empty() {
        "127.0.0.1/32,::1/128".to_owned()
    } else {
        fake.allowed_cidrs.join(",")
    };
    env.insert("FAKE_RAILS_ALLOWED_CIDRS".to_owned(), allowed_cidrs);
    let allowed_hosts = if fake.allowed_hosts.is_empty() {
        vec!["127.0.0.1".to_owned(), "localhost".to_owned()]
    } else {
        fake.allowed_hosts.clone()
    };
    env.insert(
        "FAKE_RAILS_ALLOWED_HOSTS".to_owned(),
        allowed_hosts.join(","),
    );
    env.insert(
        "FAKE_RAILS_TIMEZONE".to_owned(),
        ctx.config.services.core.gateway_timezone.clone(),
    );
    Ok(env)
}

/// Compose the dedicated Fake Rails PostgreSQL DSN for the local launcher.
fn local_fake_rails_database_url(ctx: &LocalContext) -> Result<String, String> {
    let fake = &ctx.config.services.fake_rails;
    if let Some(reference) = fake
        .database_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return ctx
            .secrets
            .require(Some(reference), "services.fake_rails.database_url");
    }
    let password = ctx.secrets.require(
        fake.database_password.as_deref(),
        "services.fake_rails.database_password",
    )?;
    let endpoint = database_endpoint(ctx)?;
    let host = fake
        .database_host
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if endpoint.host.is_empty() {
                "127.0.0.1".to_owned()
            } else {
                endpoint.host.clone()
            }
        });
    let port = fake.database_port.unwrap_or(if endpoint.explicit {
        endpoint.runtime_port
    } else {
        ctx.config.database.port
    });
    Ok(build_database_url(
        &fake.database_user,
        &password,
        &host,
        port,
        &fake.database_name,
        ctx.config.database.tls_enabled() || ctx.config.database.is_managed(),
    ))
}

fn object_storage_env(ctx: &LocalContext, service: &PlannedService) -> Result<EnvMap, String> {
    let storage = &ctx.config.object_storage;
    let mut env = EnvMap::new();
    env.insert("NODE_ENV".to_owned(), "production".to_owned());
    env.insert(
        "OBJECT_STORAGE_DAEMON_BIND_HOST".to_owned(),
        bind_host(&service_address(&ctx.plan, service)),
    );
    env.insert(
        "OBJECT_STORAGE_DAEMON_PORT".to_owned(),
        service.port.to_string(),
    );
    env.insert(
        "OBJECT_STORAGE_ROOT_DIR".to_owned(),
        local_object_storage_root(ctx),
    );
    env.insert(
        "OBJECT_STORAGE_DAEMON_TLS_CA_PATH".to_owned(),
        ctx.cert("internal-ca.crt"),
    );
    env.insert(
        "OBJECT_STORAGE_DAEMON_TLS_CERT_PATH".to_owned(),
        ctx.cert("object-storage-daemon.crt"),
    );
    env.insert(
        "OBJECT_STORAGE_DAEMON_TLS_KEY_PATH".to_owned(),
        ctx.cert("object-storage-daemon.key"),
    );
    env.insert(
        "OBJECT_STORAGE_ALLOWED_CLIENT_CNS".to_owned(),
        storage.allowed_client_cns.join(","),
    );
    env.insert("OBJECT_STORAGE_REQUIRE_MTLS".to_owned(), "true".to_owned());
    env.insert(
        "OBJECT_STORAGE_PLANES".to_owned(),
        "LIVE,SANDBOX".to_owned(),
    );
    env.insert(
        "OBJECT_STORAGE_CLIENT_PLANES".to_owned(),
        pg_deploy_plan::object_storage::CLIENT_PLANES.to_owned(),
    );
    env.insert(
        "OBJECT_STORAGE_ACTIVE_KEK_VERSION".to_owned(),
        storage.active_kek_version.to_string(),
    );
    Ok(env)
}

fn backup_env(ctx: &LocalContext, service: &PlannedService) -> Result<EnvMap, String> {
    let backup = &ctx.config.backup;
    let database = &ctx.config.database;
    let endpoint = database_endpoint(ctx)?;
    let owner_password = ctx
        .secrets
        .optional(
            database.owner_password.as_deref(),
            "database.owner_password",
        )?
        .unwrap_or_default();
    let replication_password = ctx
        .secrets
        .optional(
            database.replication_password.as_deref(),
            "database.replication_password",
        )?
        .unwrap_or_default();
    let mut env = EnvMap::new();
    env.insert("NODE_ENV".to_owned(), "production".to_owned());
    env.insert(
        "BACKUP_ENGINE_MODE".to_owned(),
        backup.engine.as_str().to_owned(),
    );
    env.insert(
        "BACKUP_COMPRESSION".to_owned(),
        backup.compression.as_str().to_owned(),
    );
    env.insert(
        "BACKUP_ENCRYPTION_KEY_HEX".to_owned(),
        ctx.secrets
            .require(backup.encryption_key.as_deref(), "backup.encryption_key")?,
    );
    env.insert(
        "BACKUP_LOCAL_REPO_DIR".to_owned(),
        local_backup_path(
            ctx,
            &backup.local_repo,
            &Backup::default().local_repo,
            "repo",
        ),
    );
    env.insert(
        "BACKUP_CATALOG_PATH".to_owned(),
        local_backup_path(
            ctx,
            &backup.catalog_path,
            &Backup::default().catalog_path,
            "catalog.json",
        ),
    );
    env.insert(
        "BACKUP_SCRATCH_DIR".to_owned(),
        local_backup_path(
            ctx,
            &backup.scratch_dir,
            &Backup::default().scratch_dir,
            "scratch",
        ),
    );
    // The daemon's WAL spool and catalog staging directory have no pgctl.toml field yet. Their
    // production defaults (/var/lib/pg-backup/...) are root-owned service paths, so a local run
    // must keep them inside the private state directory as well.
    env.insert(
        "BACKUP_WAL_SPOOL_DIR".to_owned(),
        ctx.state
            .root
            .join("backup")
            .join("wal_spool")
            .display()
            .to_string(),
    );
    env.insert(
        "BACKUP_STAGING_DIR".to_owned(),
        ctx.state
            .root
            .join("backup")
            .join("staging")
            .display()
            .to_string(),
    );
    // The restore drill's scratch PostgreSQL executes `'<WAL_FETCH_BIN>' wal-fetch …`. The
    // production unit points at /opt/pg/current/bin/backup-daemon-rs; a local run must use the
    // compiled binary by absolute path because target/release is not on the daemon's PATH.
    env.insert(
        "WAL_FETCH_BIN".to_owned(),
        ctx.bin_dir.join("backup-daemon-rs").display().to_string(),
    );
    env.insert("BACKUP_DAEMON_PORT".to_owned(), service.port.to_string());
    env.insert(
        "BACKUP_DAEMON_BIND_HOST".to_owned(),
        bind_host(&service_address(&ctx.plan, service)),
    );
    env.insert(
        "BACKUP_DAEMON_CERT_PATH".to_owned(),
        ctx.cert("backup-daemon.crt"),
    );
    env.insert(
        "BACKUP_DAEMON_KEY_PATH".to_owned(),
        ctx.cert("backup-daemon.key"),
    );
    env.insert(
        "BACKUP_DAEMON_CA_CERT_PATH".to_owned(),
        ctx.cert("internal-ca.crt"),
    );
    env.insert(
        "BACKUP_ALLOWED_CLIENT_CNS".to_owned(),
        backup.allowed_client_cns.join(","),
    );
    env.insert(
        "BACKUP_WAL_CLIENT_CNS".to_owned(),
        backup.wal_client_cns.join(","),
    );
    env.insert("PG_PRIMARY_HOST".to_owned(), endpoint.host.clone());
    env.insert(
        "PG_PRIMARY_PORT".to_owned(),
        endpoint.direct_port.to_string(),
    );
    env.insert("PG_PRIMARY_USER".to_owned(), database.owner_role.clone());
    env.insert("PG_PRIMARY_PASSWORD".to_owned(), owner_password);
    env.insert("PG_PRIMARY_DB_NAME".to_owned(), database.name.clone());
    env.insert(
        "PG_REPLICATION_USER".to_owned(),
        database.replication_role.clone(),
    );
    env.insert("PG_REPLICATION_PASSWORD".to_owned(), replication_password);
    let sslmode = if database.effective_tls_mode() == DatabaseTlsMode::External {
        database.effective_sslmode()
    } else if endpoint.tls {
        // The local stack uses a self-signed cluster certificate, so the historical
        // encrypt-without-verification mode is kept for it.
        "require"
    } else {
        "prefer"
    };
    env.insert("PG_SSLMODE".to_owned(), sslmode.to_owned());
    if database.effective_tls_mode() == DatabaseTlsMode::External {
        for (key, value) in [
            ("PGSSLROOTCERT", database.ca_cert.as_deref()),
            ("PGSSLCERT", database.client_cert.as_deref()),
            ("PGSSLKEY", database.client_key.as_deref()),
        ] {
            if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
                env.insert(key.to_owned(), value.to_owned());
            }
        }
    }
    if let Some(dir) = database
        .pg_data_dir
        .as_deref()
        .filter(|dir| !dir.trim().is_empty())
    {
        env.insert("PG_DATA_DIR".to_owned(), dir.trim().to_owned());
    }
    env.insert("BACKUP_FULL_CRON".to_owned(), backup.schedule.full.clone());
    env.insert(
        "BACKUP_DELTA_CRON".to_owned(),
        backup.schedule.incremental.clone(),
    );
    env.insert(
        "BACKUP_DRILL_CRON".to_owned(),
        backup.schedule.drill.clone(),
    );
    env.insert(
        "BACKUP_RETENTION_FULL_COUNT".to_owned(),
        backup.retention.full_count.to_string(),
    );
    env.insert(
        "BACKUP_RETENTION_WAL_DAYS".to_owned(),
        backup.retention.wal_days.to_string(),
    );
    let scratch_port = if backup.scratch_port == pg_deploy_config::BACKUP_SCRATCH_PORT {
        LOCAL_BACKUP_SCRATCH_PORT
    } else {
        backup.scratch_port
    };
    let scratch_audit_port =
        if backup.scratch_audit_port == pg_deploy_config::BACKUP_SCRATCH_AUDIT_PORT {
            LOCAL_BACKUP_SCRATCH_AUDIT_PORT
        } else {
            backup.scratch_audit_port
        };
    env.insert("BACKUP_SCRATCH_PORT".to_owned(), scratch_port.to_string());
    env.insert(
        "BACKUP_SCRATCH_AUDIT_PORT".to_owned(),
        scratch_audit_port.to_string(),
    );
    env.insert(
        "BACKUP_ALLOW_INSECURE_HTTP".to_owned(),
        bool_text(backup.allow_insecure_http).to_owned(),
    );
    env.insert(
        "BACKUP_COMMAND_TIMEOUT_MS".to_owned(),
        backup.command_timeout_ms.to_string(),
    );
    env.insert(
        "SCHEDULER_ENABLED".to_owned(),
        bool_text(backup.scheduler_enabled).to_owned(),
    );
    env.insert(
        "SCHEDULER_TICK_MS".to_owned(),
        backup.scheduler_tick_ms.to_string(),
    );
    if !backup.secondary_ssh_target.trim().is_empty() {
        env.insert(
            "BACKUP_SECONDARY_SSH_TARGET".to_owned(),
            backup.secondary_ssh_target.clone(),
        );
        env.insert(
            "BACKUP_SECONDARY_MIRROR_DELETE".to_owned(),
            bool_text(backup.secondary_mirror_delete).to_owned(),
        );
    }
    if let Some(url) = redis_url(ctx)? {
        env.insert("REDIS_URL".to_owned(), url);
    }
    if let Some((host, port)) = object_storage_endpoint(ctx) {
        env.insert(
            "OBJECT_STORAGE_DAEMON_URL".to_owned(),
            daemon_url(&host, port, ctx.config.object_storage.allow_insecure_http),
        );
        env.insert(
            "OBJECT_STORAGE_TLS_CA_PATH".to_owned(),
            ctx.cert("internal-ca.crt"),
        );
        env.insert(
            "OBJECT_STORAGE_TLS_CLIENT_CERT_PATH".to_owned(),
            ctx.cert("object-storage-client.crt"),
        );
        env.insert(
            "OBJECT_STORAGE_TLS_CLIENT_KEY_PATH".to_owned(),
            ctx.cert("object-storage-client.key"),
        );
        env.insert(
            "OBJECT_STORAGE_ROOT_DIR".to_owned(),
            local_object_storage_root(ctx),
        );
        let live_kek = ctx.secrets.require(
            ctx.config.object_storage.live_kek_reference(),
            "object_storage.live_kek",
        )?;
        let sandbox_kek = ctx.secrets.require(
            ctx.config.object_storage.sandbox_kek_reference(),
            "object_storage.sandbox_kek",
        )?;
        env.insert("OBJECT_STORAGE_LIVE_KEK_KEYRING".to_owned(), live_kek);
        env.insert("OBJECT_STORAGE_SANDBOX_KEK_KEYRING".to_owned(), sandbox_kek);
        env.insert(
            "OBJECT_STORAGE_ACTIVE_KEK_VERSION".to_owned(),
            ctx.config.object_storage.active_kek_version.to_string(),
        );
        env.insert(
            "OBJECT_STORAGE_BACKUP_PLANES".to_owned(),
            "LIVE,SANDBOX".to_owned(),
        );
        env.insert(
            "BACKUP_SANDBOX_PG_DB_NAME".to_owned(),
            ctx.config.sandbox.db_name.clone(),
        );
    }
    if let Some(endpoint) = backup
        .endpoint
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        env.insert(
            "BACKUP_PRIMARY_S3_ENDPOINT".to_owned(),
            endpoint.trim().to_owned(),
        );
    }
    if let Some(bucket) = backup
        .bucket
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        env.insert(
            "BACKUP_PRIMARY_S3_BUCKET".to_owned(),
            bucket.trim().to_owned(),
        );
    }
    if let Some(key) = ctx
        .secrets
        .optional(backup.access_key.as_deref(), "backup.access_key")?
    {
        env.insert("BACKUP_PRIMARY_S3_ACCESS_KEY".to_owned(), key);
    }
    if let Some(secret) = ctx
        .secrets
        .optional(backup.secret_key.as_deref(), "backup.secret_key")?
    {
        env.insert("BACKUP_PRIMARY_S3_SECRET_KEY".to_owned(), secret);
    }
    Ok(env)
}

/// One `KEY=value` line, quoted for systemd `EnvironmentFile` when needed.
fn env_line(key: &str, value: &str) -> String {
    let needs_quotes = value.is_empty()
        || value.chars().any(|character| {
            character.is_whitespace() || matches!(character, '"' | '\'' | '\\' | '#' | '$' | '`')
        });
    if !needs_quotes {
        return format!("{key}={value}");
    }
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '$' => quoted.push_str("\\$"),
            '`' => quoted.push_str("\\`"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    format!("{key}={quoted}")
}

/// Render the complete `config.env` text.
fn render_env_text(service: &PlannedService, profile: LocalProfile, env: &EnvMap) -> String {
    let mut text = String::new();
    text.push_str("# generated by pgctl local up; mode 0600; contains secret values\n");
    text.push_str(&format!("# service: {}\n", service.name));
    text.push_str(&format!("# profile: {}\n", profile.as_str()));
    text.push_str(&format!("# port: {}\n", service.port));
    for (key, value) in env {
        text.push_str(&env_line(key, value));
        text.push('\n');
    }
    text
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Ports, pids and processes
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// True when a process exists and can be signalled.
fn process_alive(pid: u32) -> bool {
    let Ok(raw) = i32::try_from(pid) else {
        return false;
    };
    match nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(raw),
        None::<nix::sys::signal::Signal>,
    ) {
        Ok(()) => true,
        // A process owned by another user still exists.
        Err(nix::errno::Errno::EPERM) => true,
        Err(_) => false,
    }
}

/// Command line of a process (`/proc` on Linux, `ps` elsewhere).
fn process_command_line(pid: u32) -> Option<Vec<String>> {
    if let Ok(raw) = std::fs::read(format!("/proc/{pid}/cmdline")) {
        let args: Vec<String> = raw
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect();
        if !args.is_empty() {
            return Some(args);
        }
    }
    let pid_text = pid.to_string();
    let output = Command::new("ps")
        .args(["-p", pid_text.as_str(), "-o", "command="])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() {
        None
    } else {
        Some(text.split_whitespace().map(str::to_owned).collect())
    }
}

/// True when the process command line names exactly `expected`.
fn process_matches(pid: u32, expected: &Path) -> bool {
    let Some(argv) = process_command_line(pid) else {
        return false;
    };
    let Some(first) = argv.first() else {
        return false;
    };
    let first_path = Path::new(first);
    if first_path == expected {
        return true;
    }
    match (
        std::fs::canonicalize(first_path),
        std::fs::canonicalize(expected),
    ) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Listening socket inode of a port from `/proc/net/tcp*`.
fn linux_listen_inode(port: u16) -> Option<u64> {
    for path in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        for line in text.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 10 {
                continue;
            }
            let Some((_, port_hex)) = fields[1].rsplit_once(':') else {
                continue;
            };
            let Ok(listen_port) = u16::from_str_radix(port_hex, 16) else {
                continue;
            };
            if listen_port == port && fields[3] == "0A" {
                if let Ok(inode) = fields[9].parse::<u64>() {
                    return Some(inode);
                }
            }
        }
    }
    None
}

/// Process holding a socket inode (Linux `/proc`).
fn linux_pid_for_socket(inode: u64) -> Option<u32> {
    let entries = std::fs::read_dir("/proc").ok()?;
    let needle = format!("socket:[{inode}]");
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(file_descriptors) = std::fs::read_dir(entry.path().join("fd")) else {
            continue;
        };
        for descriptor in file_descriptors.flatten() {
            if let Ok(target) = std::fs::read_link(descriptor.path()) {
                if target.to_string_lossy().as_ref() == needle.as_str() {
                    return Some(pid);
                }
            }
        }
    }
    None
}

/// A human description of the process listening on `port`, when it can be determined.
fn listener_owner(port: u16) -> Option<String> {
    let inode = linux_listen_inode(port)?;
    let pid = linux_pid_for_socket(inode)?;
    let command = process_command_line(pid)
        .map(|argv| argv.join(" "))
        .unwrap_or_else(|| format!("pid {pid}"));
    Some(format!("pid {pid} ({command})"))
}

/// `Some(error)` when a pending service cannot bind its port.
fn port_conflict_message(host: &str, port: u16, service: &str) -> Option<String> {
    let host = normalize_host(host);
    match TcpListener::bind((host.as_str(), port)) {
        Ok(listener) => {
            drop(listener);
            None
        }
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
            Some(match listener_owner(port) {
                Some(owner) => format!(
                    "port {port} for {service} is already in use by {}; stop it and retry (pgctl local up never kills an unknown listener)",
                    redact_secrets(&owner, &[])
                ),
                None => format!(
                    "port {port} for {service} is already in use by another process; stop it and retry (pgctl local up never kills an unknown listener)"
                ),
            })
        }
        Err(error) => Some(format!("cannot bind {host}:{port} for {service}: {error}")),
    }
}

/// True when a dependency name is a provisioner-managed storage component.
fn is_storage_dependency(name: &str) -> bool {
    name.starts_with("pg-postgres")
        || name.starts_with("pg-pgbouncer")
        || name.starts_with("pg-redis")
        || name == "pg-audit-db"
        || name == "pg-log-db"
}

/// Send a signal to a process group (falling back to the process itself).
fn signal_process(pid: u32, signal: nix::sys::signal::Signal) {
    let Ok(raw) = i32::try_from(pid) else {
        return;
    };
    let target = nix::unistd::Pid::from_raw(raw);
    if nix::sys::signal::killpg(target, signal).is_err() {
        let _ = nix::sys::signal::kill(target, signal);
    }
}

/// Read the tail of a log file, redacting every known secret.
fn tail_log(path: &Path, secrets: &[String]) -> Vec<String> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let length = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
    let start = length.saturating_sub(LOG_TAIL_BYTES);
    if start > 0 {
        let _ = file.seek(SeekFrom::Start(start));
    }
    let mut buffer = Vec::new();
    let _ = file.read_to_end(&mut buffer);
    let text = String::from_utf8_lossy(&buffer);
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| redact_secrets(line, secrets))
        .collect();
    if start > 0 && !lines.is_empty() {
        // The first line may be a partial UTF-8/line fragment.
        lines.remove(0);
    }
    let keep = lines.len().saturating_sub(LOG_TAIL_LINES);
    lines.split_off(keep)
}

/// Redact `KEY=value` pairs, known secret values and URL passwords.
fn redact_secrets(text: &str, secrets: &[String]) -> String {
    let mut out = redact::redact_line(text);
    for secret in secrets {
        if secret.len() >= 4 {
            out = out.replace(secret.as_str(), redact::REDACTED);
        }
    }
    redact_url_passwords(&out)
}

/// Mask the password of every `scheme://user:password@host` occurrence.
fn redact_url_passwords(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find("://") {
        let (before, after) = rest.split_at(index + 3);
        out.push_str(before);
        let end = after
            .find(|character: char| {
                character == '/'
                    || character == '?'
                    || character == '#'
                    || character.is_whitespace()
            })
            .unwrap_or(after.len());
        let authority = &after[..end];
        match authority.rfind('@') {
            Some(at) => {
                let userinfo = &authority[..at];
                match userinfo.find(':') {
                    Some(colon) => {
                        out.push_str(&userinfo[..colon]);
                        out.push(':');
                        out.push_str(redact::REDACTED);
                        out.push_str(&authority[at..]);
                    }
                    None => out.push_str(authority),
                }
            }
            None => out.push_str(authority),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Planning and preflight
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// Reconcile the previous manifest with the selected services.
#[derive(Debug, Default)]
struct Reconcile {
    /// Selected services already running and verified.
    running: Vec<RunService>,
    /// Services from an earlier profile still running and verified.
    retained: Vec<RunService>,
    /// Selected records whose process is dead or is not ours.
    stale: Vec<RunService>,
    /// Other records whose process is dead or is not ours.
    removed: Vec<RunService>,
    /// Indices of `specs` that must be started.
    pending: Vec<usize>,
}

fn reconcile(previous: Option<&RunState>, specs: &[LaunchSpec]) -> Reconcile {
    let mut result = Reconcile::default();
    let records: &[RunService] = previous
        .map(|state| state.services.as_slice())
        .unwrap_or(&[]);
    let mut matched: BTreeSet<&str> = BTreeSet::new();
    for (index, spec) in specs.iter().enumerate() {
        let existing = records
            .iter()
            .find(|record| record.name == spec.service.name);
        if let Some(record) = existing {
            matched.insert(record.name.as_str());
            if process_alive(record.pid)
                && process_matches(record.pid, Path::new(&record.binary_path))
            {
                result.running.push(record.clone());
                continue;
            }
            result.stale.push(record.clone());
        }
        result.pending.push(index);
    }
    for record in records {
        if matched.contains(record.name.as_str()) {
            continue;
        }
        if process_alive(record.pid) && process_matches(record.pid, Path::new(&record.binary_path))
        {
            result.retained.push(record.clone());
        } else {
            result.removed.push(record.clone());
        }
    }
    result
}

/// Remove a pid file only when it still names the recorded pid.
fn clean_pid_file(state: &LocalState, record: &RunService) {
    let path = state.pid_file(&record.name);
    if let Ok(text) = std::fs::read_to_string(&path) {
        if text.trim().parse::<u32>().ok() == Some(record.pid) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Certificates a service needs at startup.
fn required_certs(ctx: &LocalContext, kind: ServiceKind) -> Vec<&'static str> {
    match kind {
        ServiceKind::LiveCore | ServiceKind::SandboxCore => {
            let mut files = vec!["internal-ca.crt", "core-back.crt", "core-back.key"];
            if ctx.config.object_storage_active() {
                if kind == ServiceKind::SandboxCore {
                    files.push("object-storage-sandbox-client.crt");
                    files.push("object-storage-sandbox-client.key");
                } else {
                    files.push("object-storage-live-client.crt");
                    files.push("object-storage-live-client.key");
                }
            }
            if ctx.config.backup_active() {
                files.push("backup-client.crt");
                files.push("backup-client.key");
            }
            files
        }
        ServiceKind::AdminEdge => vec![
            "internal-ca.crt",
            "admin-back-client.crt",
            "admin-back-client.key",
        ],
        ServiceKind::MerchantEdge => vec![
            "internal-ca.crt",
            "merchant-back-client.crt",
            "merchant-back-client.key",
        ],
        ServiceKind::CheckoutEdge => vec![
            "internal-ca.crt",
            "checkout-back-client.crt",
            "checkout-back-client.key",
        ],
        ServiceKind::FakeRails => Vec::new(),
        ServiceKind::ObjectStorage => vec![
            "internal-ca.crt",
            "object-storage-daemon.crt",
            "object-storage-daemon.key",
        ],
        ServiceKind::Backup => {
            let mut files = vec!["internal-ca.crt", "backup-daemon.crt", "backup-daemon.key"];
            if ctx.config.object_storage_active() {
                files.push("object-storage-client.crt");
                files.push("object-storage-client.key");
            }
            files
        }
    }
}

/// Preflight findings, deduplicated and sorted.
fn preflight(ctx: &LocalContext, specs: &[LaunchSpec], reconcile: &Reconcile) -> BTreeSet<String> {
    let mut problems = BTreeSet::new();
    let pending: BTreeSet<usize> = reconcile.pending.iter().copied().collect();
    let mut upcoming: BTreeSet<(String, u16)> = BTreeSet::new();
    for record in reconcile.running.iter().chain(reconcile.retained.iter()) {
        upcoming.insert((normalize_host(&record.host), record.port));
    }
    for index in &pending {
        let spec = &specs[*index];
        upcoming.insert((normalize_host(&spec.host), spec.service.port));
    }

    // Two pending services cannot share a listener. The bind probe below cannot see this because
    // neither is listening yet, so it is checked explicitly.
    let mut pending_ports: BTreeMap<(String, u16), String> = BTreeMap::new();
    for index in &pending {
        let spec = &specs[*index];
        let key = (normalize_host(&spec.host), spec.service.port);
        if let Some(other) = pending_ports.insert(key.clone(), spec.service.name.clone()) {
            problems.insert(format!(
                "{} and {} are both planned on {}:{}; two local services cannot share a port",
                other, spec.service.name, key.0, key.1
            ));
        }
    }

    for index in &pending {
        let spec = &specs[*index];
        for file in required_certs(ctx, spec.kind) {
            let path = ctx.cert_dir.join(file);
            if !path.is_file() {
                problems.insert(format!(
                    "{} is missing for {}; run `pgctl pki dev --dir {}`",
                    path.display(),
                    spec.service.name,
                    ctx.cert_dir.display()
                ));
            }
        }
        match std::fs::metadata(&spec.binary_path) {
            Ok(metadata) if metadata.is_file() => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if metadata.permissions().mode() & 0o111 == 0 {
                        problems.insert(format!(
                            "{} is not executable; rebuild it with `cargo build --release --bin {}`",
                            spec.binary_path.display(),
                            spec.binary
                        ));
                    }
                }
            }
            _ => {
                problems.insert(format!(
                    "{} is missing; build it with `cargo build --release --bin {}`",
                    spec.binary_path.display(),
                    spec.binary
                ));
            }
        }
        if let Some(problem) =
            port_conflict_message(&spec.host, spec.service.port, &spec.service.name)
        {
            problems.insert(problem);
        }
        if !is_loopback(&spec.host) {
            problems.insert(format!(
                "{} is planned on {} ({}), not on this machine; pgctl local up only starts loopback services",
                spec.service.name, spec.service.host, spec.host
            ));
        }
    }

    // Storage dependencies of every pending service (PostgreSQL/PgBouncer/Redis).
    for index in &pending {
        let spec = &specs[*index];
        for dependency in &spec.service.depends_on {
            if !is_storage_dependency(dependency) {
                continue;
            }
            let Some(service) = ctx.plan.service(dependency) else {
                continue;
            };
            let host = service_address(&ctx.plan, service);
            if upcoming.contains(&(normalize_host(&host), service.port)) {
                continue;
            }
            if probe_listener(&host, service.port, Duration::from_millis(500)).is_err() {
                problems.insert(format!(
                    "{} depends on {dependency}, but {host}:{} is not accepting connections; start it first",
                    spec.service.name, service.port
                ));
            }
        }
    }

    // The database and Redis are required by a core and the backup daemon.
    for index in &pending {
        let spec = &specs[*index];
        if !matches!(
            spec.kind,
            ServiceKind::LiveCore | ServiceKind::SandboxCore | ServiceKind::Backup
        ) {
            continue;
        }
        if let Ok(endpoint) = database_endpoint(ctx) {
            let database_port = if spec.kind == ServiceKind::Backup {
                endpoint.direct_port
            } else {
                endpoint.runtime_port
            };
            if !upcoming.contains(&(normalize_host(&endpoint.host), database_port))
                && probe_listener(&endpoint.host, database_port, Duration::from_millis(500))
                    .is_err()
            {
                problems.insert(format!(
                    "{} needs the database, but {}:{} is not accepting connections",
                    spec.service.name, endpoint.host, database_port
                ));
            }
        }
        if let Ok(Some(url)) = redis_url(ctx) {
            if let Some((host, port)) = url_endpoint(&url) {
                if !upcoming.contains(&(normalize_host(&host), port))
                    && probe_listener(&host, port, Duration::from_millis(500)).is_err()
                {
                    problems.insert(format!(
                        "{} needs Redis, but {host}:{port} is not accepting connections",
                        spec.service.name
                    ));
                }
            }
        }
    }

    // An edge needs at least one live upstream (the planner lists every core node, including a
    // TypeScript core that this run does not start).
    for index in &pending {
        let spec = &specs[*index];
        if !matches!(
            spec.kind,
            ServiceKind::AdminEdge | ServiceKind::MerchantEdge | ServiceKind::CheckoutEdge
        ) {
            continue;
        }
        for (label, urls) in [
            ("live", core_back_urls(ctx, &spec.service, false)),
            ("sandbox", core_back_urls(ctx, &spec.service, true)),
        ] {
            if urls.is_empty() {
                if label == "live" {
                    problems.insert(format!(
                        "{} has no planned live core upstream; enable services.core or set network.core_back_urls",
                        spec.service.name
                    ));
                }
                continue;
            }
            let mut reachable = false;
            for url in &urls {
                if let Some((host, port)) = url_endpoint(url) {
                    if upcoming.contains(&(normalize_host(&host), port))
                        || probe_listener(&host, port, Duration::from_millis(500)).is_ok()
                    {
                        reachable = true;
                        break;
                    }
                }
            }
            if !reachable && label == "live" {
                problems.insert(format!(
                    "{} has no reachable {label} core upstream ({}); start the core or set services.core.impl",
                    spec.service.name,
                    urls.join(", ")
                ));
            }
        }
    }
    problems
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// `local up`
// ─────────────────────────────────────────────────────────────────────────────────────────────

fn run_up(cli: &Cli, profile: Option<&str>) -> Report {
    let profile = match LocalProfile::parse(profile.unwrap_or(DEFAULT_PROFILE)) {
        Ok(profile) => profile,
        Err(message) => return Report::usage(message),
    };
    let path = match config_path(cli) {
        Ok(path) => path,
        Err(message) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![message],
            };
        }
    };
    if !path.is_file() {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![format!(
                "{} does not exist; pass --config <PATH> or create it with `pgctl config import --env-file deploy.env --out pgctl.toml`",
                path.display()
            )],
        };
    }
    let config = match load_toml_file(&path) {
        Ok(config) => config,
        Err(error) => return Report::failure(redact::redact_line(&error.to_string())),
    };
    let problems = validate(&config);
    let errors: Vec<&ConfigProblem> = problems
        .iter()
        .filter(|problem| problem.is_error())
        .collect();
    if !errors.is_empty() {
        return Report {
            exit: EXIT_FAILURE,
            stdout: problems
                .iter()
                .filter(|problem| !problem.is_error())
                .map(|problem| {
                    format!(
                        "{} {}: {}",
                        problem.severity.as_str(),
                        problem.path,
                        problem.message
                    )
                })
                .collect(),
            stderr: errors
                .iter()
                .map(|problem| {
                    format!(
                        "{} {}: {}",
                        problem.severity.as_str(),
                        problem.path,
                        problem.message
                    )
                })
                .collect(),
        };
    }
    let desired = plan(&config);
    if desired.has_errors() {
        return Report {
            exit: EXIT_FAILURE,
            stdout: Vec::new(),
            stderr: desired
                .warnings
                .iter()
                .filter(|warning| warning.severity.is_error())
                .map(plan_warning_line)
                .collect(),
        };
    }
    let planned = planned_profile_services(&desired, profile);
    let selected = select_services(&desired, profile);
    if selected.is_empty() {
        let planned_names = if planned.is_empty() {
            "the document plans no service for this profile".to_owned()
        } else {
            planned
                .iter()
                .map(|service| format!("{} (impl {})", service.name, service.impl_.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![
                format!(
                    "profile '{}' selects no Rust service: {planned_names}",
                    profile.as_str()
                ),
                "set services.<tier>.impl = \"rs\" in pgctl.toml (the TypeScript implementation is retired)"
                    .to_owned(),
            ],
        };
    }
    for warning in desired
        .warnings
        .iter()
        .filter(|warning| warning.severity != pg_deploy_config::Severity::Error)
    {
        emit(&format!("  warning: {}", plan_warning_line(warning)));
    }
    let skipped: Vec<&PlannedService> = planned
        .iter()
        .copied()
        .filter(|service| binary_for(service).is_none())
        .collect();
    let retired: Vec<&str> = skipped
        .iter()
        .filter(|service| !matches!(service.impl_, ImplKind::Rs))
        .map(|service| service.name.as_str())
        .collect();
    if !retired.is_empty() {
        emit(&format!(
            "  skipping {} service(s) still marked with the retired TypeScript implementation: {}",
            retired.len(),
            retired.join(", ")
        ));
    }
    let provisioned: Vec<&str> = skipped
        .iter()
        .filter(|service| matches!(service.impl_, ImplKind::Rs))
        .map(|service| service.name.as_str())
        .collect();
    if !provisioned.is_empty() {
        emit(&format!(
            "  provisioner-managed (not started by `pgctl local`): {}",
            provisioned.join(", ")
        ));
    }

    let repo_root = detect_repo_root(&current_dir_or_dot());
    let state = LocalState::new(default_state_root(&repo_root));
    let cert_dir = resolve_cert_dir(&config, &repo_root);
    let bin_dir = match resolve_bin_dir(&repo_root, &selected) {
        Ok(directory) => directory,
        Err(error) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![error],
            };
        }
    };
    let mut secrets = match SecretResolver::load(&config) {
        Ok(secrets) => secrets,
        Err(error) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![error],
            };
        }
    };
    let attestation_now = i64::try_from(util::now_unix()).unwrap_or(i64::MAX);
    if let Err(error) =
        crate::attestation::prepare(&config, &state.root, &mut secrets.values, attestation_now)
    {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![format!("testing-server attestation: {error}")],
        };
    }
    let release = config
        .deployment
        .release
        .clone()
        .or_else(|| std::env::var("PGCTL_LOCAL_RELEASE").ok())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| format!("local-{}", util::now_unix()));
    let commit = std::env::var("GIT_COMMIT")
        .or_else(|_| std::env::var("APP_COMMIT"))
        .unwrap_or_else(|_| "local".to_owned());
    let ctx = LocalContext {
        config,
        plan: desired.clone(),
        profile,
        repo_root,
        state,
        cert_dir,
        bin_dir,
        secrets,
        release,
        commit,
        config_path: path.clone(),
        started_at_unix: util::now_unix(),
    };

    let specs = match build_launch_specs(&ctx, &selected) {
        Ok(specs) => specs,
        Err(error) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![error],
            };
        }
    };
    if let Err(error) = ctx.state.ensure() {
        return Report::failure(error);
    }
    let previous = match RunState::load(&ctx.state.run_file()) {
        Ok(previous) => previous,
        Err(error) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![error],
            };
        }
    };
    let reconciled = reconcile(previous.as_ref(), &specs);
    for record in reconciled.stale.iter().chain(reconciled.removed.iter()) {
        clean_pid_file(&ctx.state, record);
    }
    let problems = preflight(&ctx, &specs, &reconciled);
    if !problems.is_empty() {
        let mut stderr = vec![format!(
            "pgctl local up --profile {} cannot start ({} problem(s)):",
            profile.as_str(),
            problems.len()
        )];
        stderr.extend(problems.into_iter().map(|problem| format!("  - {problem}")));
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr,
        };
    }

    for spec in &specs {
        let text = render_env_text(&spec.service, profile, &spec.env);
        if let Err(error) = write_private_file(&spec.env_path, &text) {
            return Report::failure(error);
        }
    }

    emit(&format!(
        "pgctl local up: profile {} ({} Rust service(s), {} already running)",
        profile.as_str(),
        specs.len(),
        reconciled.running.len()
    ));
    emit(&format!("  document {}", path.display()));
    emit(&format!("  state    {}", ctx.state.root.display()));
    emit(&format!("  binaries {}", ctx.bin_dir.display()));
    for record in &reconciled.running {
        if let Err(error) = write_private_file(
            &ctx.state.pid_file(&record.name),
            &format!("{}\n", record.pid),
        ) {
            return Report::failure(error);
        }
        emit(&format!(
            "  RUNNING  {} pid {} {}:{}",
            record.name, record.pid, record.host, record.port
        ));
    }
    if !reconciled.retained.is_empty() {
        emit(&format!(
            "  keeping  {} service(s) from an earlier profile running",
            reconciled.retained.len()
        ));
    }

    let signals = match spawn_signal_counter() {
        Ok(signals) => signals,
        Err(error) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![error],
            };
        }
    };
    let ready_timeout = env_duration_ms("PGCTL_LOCAL_READY_TIMEOUT_MS", DEFAULT_READY_TIMEOUT_MS);
    let mut started: Vec<Supervised> = Vec::new();
    for index in &reconciled.pending {
        let spec = &specs[*index];
        let mut supervised = match start_child(&ctx, spec) {
            Ok(supervised) => supervised,
            Err(error) => {
                let stop_lines = stop_started(&ctx, &mut started, &signals);
                emit_stop_lines(&stop_lines);
                return Report {
                    exit: EXIT_PRECONDITION,
                    stdout: Vec::new(),
                    stderr: vec![error],
                };
            }
        };
        if let Err(error) = wait_ready(&ctx, &mut supervised, ready_timeout) {
            started.push(supervised);
            let stop_lines = stop_started(&ctx, &mut started, &signals);
            emit_stop_lines(&stop_lines);
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![error],
            };
        }
        emit(&format!(
            "  STARTED  {} pid {} {}:{} (log {})",
            supervised.record.name,
            supervised.record.pid,
            supervised.record.host,
            supervised.record.port,
            supervised.record.log_path
        ));
        started.push(supervised);
        if let Err(error) = persist_state(&ctx, &reconciled, &started) {
            let stop_lines = stop_started(&ctx, &mut started, &signals);
            emit_stop_lines(&stop_lines);
            return Report::failure(error);
        }
    }

    if started.is_empty() {
        if let Err(error) = clean_manifest(&ctx, &reconciled) {
            return Report::failure(error);
        }
        emit("all selected services are already running; nothing to supervise");
        return Report::ok(Vec::new());
    }
    if let Err(error) = persist_state(&ctx, &reconciled, &started) {
        let stop_lines = stop_started(&ctx, &mut started, &signals);
        emit_stop_lines(&stop_lines);
        return Report::failure(error);
    }
    emit("supervising; press Ctrl-C to stop the services this run started");

    let outcome = supervise(&ctx, &mut started, &signals);
    let stop_lines = stop_started(&ctx, &mut started, &signals);
    emit_stop_lines(&stop_lines);
    match outcome {
        Ok(()) => Report::ok(Vec::new()),
        Err(error) => Report {
            exit: EXIT_FAILURE,
            stdout: Vec::new(),
            stderr: vec![error],
        },
    }
}

fn plan_warning_line(warning: &PlanWarning) -> String {
    format!(
        "{} {}: {}",
        warning.severity.as_str(),
        warning.path,
        warning.message
    )
}

fn config_path(cli: &Cli) -> Result<PathBuf, String> {
    if let Some(path) = &cli.config {
        return Ok(path.clone());
    }
    let default = PathBuf::from("pgctl.toml");
    if default.is_file() {
        Ok(default)
    } else {
        Err(
            "pgctl local up needs a document: pass --config <PATH> or create pgctl.toml (pgctl config import --env-file deploy.env --out pgctl.toml)"
                .to_owned(),
        )
    }
}

fn resolve_cert_dir(config: &PgctlConfig, repo_root: &Path) -> PathBuf {
    let configured = util::expand_tilde(Path::new(config.tls.pki_dir.trim()));
    let configured = if configured.is_absolute() {
        configured
    } else {
        repo_root.join(configured)
    };
    if configured.join("internal-ca.crt").is_file() {
        return configured;
    }
    // `pgctl pki dev` writes the development PKI under `<repo>/.local/certs`; use it when the
    // configured directory has no material yet. The retired `core-back/certs` location is never
    // consulted: a stale CA left there by the TypeScript backend must not be picked up.
    let local = repo_root.join(".local/certs");
    if local.join("internal-ca.crt").is_file() {
        return local;
    }
    configured
}

fn resolve_bin_dir(repo_root: &Path, selected: &[&PlannedService]) -> Result<PathBuf, String> {
    let binaries: Vec<&str> = selected
        .iter()
        .filter_map(|service| binary_for(service))
        .collect();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(value) = std::env::var_os("PGCTL_LOCAL_BIN_DIR") {
        if !value.is_empty() {
            let path = util::expand_tilde(Path::new(&value));
            let path = if path.is_absolute() {
                path
            } else {
                current_dir_or_dot().join(path)
            };
            candidates.push(path);
        }
    }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() {
            candidates.push(parent.to_path_buf());
        }
    }
    candidates.push(repo_root.join("backend-rs/target/release"));
    candidates.push(repo_root.join("backend-rs/target/debug"));
    candidates.push(repo_root.join("target/release"));
    candidates.push(repo_root.join("target/debug"));
    let mut seen = BTreeSet::new();
    candidates.retain(|candidate| seen.insert(candidate.clone()));
    for candidate in &candidates {
        if binaries
            .iter()
            .all(|binary| candidate.join(*binary).is_file())
        {
            return Ok(candidate.clone());
        }
    }
    for candidate in &candidates {
        if binaries
            .iter()
            .any(|binary| candidate.join(*binary).is_file())
        {
            return Ok(candidate.clone());
        }
    }
    Err(format!(
        "no compiled Rust service found; build them with `cargo build --release --workspace` (looked in {})",
        candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

fn build_launch_specs(
    ctx: &LocalContext,
    selected: &[&PlannedService],
) -> Result<Vec<LaunchSpec>, String> {
    let mut specs = Vec::with_capacity(selected.len());
    for service in selected {
        let Some(kind) = classify(service) else {
            continue;
        };
        let Some(binary) = binary_for(service) else {
            continue;
        };
        let host = service_address(&ctx.plan, service);
        let env = render_env(ctx, service, kind)?;
        validate_env(&env)?;
        specs.push(LaunchSpec {
            service: (**service).clone(),
            kind,
            host,
            binary,
            binary_path: ctx.bin_dir.join(binary),
            env,
            env_path: ctx.state.env_file(&service.name),
            log_path: ctx.state.log_file(&service.name),
            pid_path: ctx.state.pid_file(&service.name),
        });
    }
    Ok(specs)
}

/// Remove records that no longer describe a running process, keeping the supervisor pid.
fn clean_manifest(ctx: &LocalContext, reconciled: &Reconcile) -> Result<(), String> {
    let Ok(Some(mut state)) = RunState::load(&ctx.state.run_file()) else {
        return Ok(());
    };
    let stale: BTreeSet<&str> = reconciled
        .stale
        .iter()
        .chain(reconciled.removed.iter())
        .map(|record| record.name.as_str())
        .collect();
    let mut changed = false;
    if !stale.is_empty() {
        state
            .services
            .retain(|record| !stale.contains(record.name.as_str()));
        changed = true;
    }
    let current = std::process::id();
    if state.supervisor_pid != 0
        && state.supervisor_pid != current
        && !process_alive(state.supervisor_pid)
    {
        state.supervisor_pid = 0;
        changed = true;
    }
    if !changed {
        return Ok(());
    }
    if state.services.is_empty() {
        let _ = std::fs::remove_file(ctx.state.run_file());
        let _ = std::fs::remove_file(ctx.state.profile_file());
        Ok(())
    } else {
        state.save(&ctx.state.run_file())
    }
}

fn persist_state(
    ctx: &LocalContext,
    reconciled: &Reconcile,
    started: &[Supervised],
) -> Result<(), String> {
    let mut services: Vec<RunService> = Vec::new();
    services.extend(reconciled.running.iter().cloned());
    services.extend(reconciled.retained.iter().cloned());
    services.extend(started.iter().map(|supervised| supervised.record.clone()));
    services.sort_by(|left, right| left.name.cmp(&right.name));
    services.dedup_by(|left, right| left.name == right.name);
    let state = RunState {
        schema: RUN_STATE_SCHEMA,
        profile: ctx.profile.as_str().to_owned(),
        file: ctx.config_path.display().to_string(),
        supervisor_pid: std::process::id(),
        started_at_unix: ctx.started_at_unix,
        services,
    };
    state.save(&ctx.state.run_file())?;
    write_private_file(
        &ctx.state.profile_file(),
        &format!("{}\n", ctx.profile.as_str()),
    )
}

fn env_duration_ms(key: &str, default: u64) -> Duration {
    let value = std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(default)
        .clamp(1, MAX_TIMEOUT_MS);
    Duration::from_millis(value)
}

/// Environment inherited from the caller (never the service configuration).
fn base_env() -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for key in [
        "PATH",
        "HOME",
        "TMPDIR",
        "TMP",
        "TEMP",
        "LANG",
        "LC_ALL",
        "RUST_BACKTRACE",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ] {
        if let Ok(value) = std::env::var(key) {
            env.insert(key.to_owned(), value);
        }
    }
    if !env.contains_key("PATH") {
        env.insert("PATH".to_owned(), "/usr/local/bin:/usr/bin:/bin".to_owned());
    }
    env
}

fn start_child(ctx: &LocalContext, spec: &LaunchSpec) -> Result<Supervised, String> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let log = options
        .open(&spec.log_path)
        .map_err(|error| format!("{}: {error}", spec.log_path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(&spec.log_path) {
            let mut permissions = metadata.permissions();
            permissions.set_mode(0o600);
            let _ = std::fs::set_permissions(&spec.log_path, permissions);
        }
    }
    let stdout = log
        .try_clone()
        .map_err(|error| format!("{}: {error}", spec.log_path.display()))?;
    let mut command = Command::new(&spec.binary_path);
    command
        .arg("serve")
        .current_dir(&ctx.repo_root)
        .env_clear()
        .envs(base_env())
        .envs(&spec.env)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(log));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|error| {
        format!(
            "cannot start {} ({}): {error}",
            spec.service.name,
            spec.binary_path.display()
        )
    })?;
    let pid = child.id();
    let record = spec.record(pid, util::now_unix());
    if let Err(error) = write_private_file(&spec.pid_path, &format!("{pid}\n")) {
        signal_process(pid, nix::sys::signal::Signal::SIGKILL);
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok(Supervised { record, child })
}

fn wait_ready(
    ctx: &LocalContext,
    supervised: &mut Supervised,
    timeout: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        match supervised.child.try_wait() {
            Ok(Some(status)) => {
                return Err(format!(
                    "{} exited during startup ({status}){}",
                    supervised.record.name,
                    log_hint(ctx, &supervised.record)
                ));
            }
            Ok(None) => {}
            Err(error) => {
                return Err(format!(
                    "cannot wait for {}: {error}{}",
                    supervised.record.name,
                    log_hint(ctx, &supervised.record)
                ));
            }
        }
        if probe_listener(
            &supervised.record.host,
            supervised.record.port,
            Duration::from_millis(250),
        )
        .is_ok()
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "{} did not accept connections on {}:{} within {} ms{}",
                supervised.record.name,
                supervised.record.host,
                supervised.record.port,
                timeout.as_millis(),
                log_hint(ctx, &supervised.record)
            ));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn log_hint(ctx: &LocalContext, record: &RunService) -> String {
    let tail = tail_log(Path::new(&record.log_path), &ctx.secret_values());
    if tail.is_empty() {
        format!("\n  log: {}", record.log_path)
    } else {
        format!("\n  log: {}\n    {}", record.log_path, tail.join("\n    "))
    }
}

fn spawn_signal_counter() -> Result<Arc<AtomicUsize>, String> {
    let counter = Arc::new(AtomicUsize::new(0));
    let flag = Arc::clone(&counter);
    std::thread::Builder::new()
        .name("pgctl-signals".to_owned())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async move {
                #[cfg(unix)]
                {
                    let Ok(mut terminate) =
                        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    else {
                        return;
                    };
                    let Ok(mut hangup) =
                        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())
                    else {
                        return;
                    };
                    loop {
                        tokio::select! {
                            result = tokio::signal::ctrl_c() => {
                                if result.is_err() {
                                    return;
                                }
                            }
                            _ = terminate.recv() => {}
                            _ = hangup.recv() => {}
                        }
                        flag.fetch_add(1, Ordering::SeqCst);
                    }
                }
                #[cfg(not(unix))]
                {
                    loop {
                        if tokio::signal::ctrl_c().await.is_err() {
                            return;
                        }
                        flag.fetch_add(1, Ordering::SeqCst);
                    }
                }
            });
        })
        .map_err(|error| format!("cannot install the signal handler: {error}"))?;
    Ok(counter)
}

fn supervise(
    ctx: &LocalContext,
    started: &mut [Supervised],
    signals: &AtomicUsize,
) -> Result<(), String> {
    loop {
        if signals.load(Ordering::SeqCst) > 0 {
            return Ok(());
        }
        for supervised in started.iter_mut() {
            match supervised.child.try_wait() {
                Ok(Some(status)) => {
                    return Err(format!(
                        "{} exited unexpectedly ({status}){}",
                        supervised.record.name,
                        log_hint(ctx, &supervised.record)
                    ));
                }
                Ok(None) => {}
                Err(error) => {
                    return Err(format!(
                        "cannot wait for {}: {error}",
                        supervised.record.name
                    ));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn stop_started(
    ctx: &LocalContext,
    started: &mut Vec<Supervised>,
    signals: &AtomicUsize,
) -> Vec<String> {
    let timeout = env_duration_ms("PGCTL_LOCAL_STOP_TIMEOUT_MS", DEFAULT_STOP_TIMEOUT_MS);
    let mut lines = Vec::new();
    let mut stopped: BTreeSet<String> = BTreeSet::new();
    while let Some(mut supervised) = started.pop() {
        let name = supervised.record.name.clone();
        let pid = supervised.record.pid;
        if !process_alive(pid) {
            let _ = std::fs::remove_file(ctx.state.pid_file(&name));
            stopped.insert(name.clone());
            lines.push(format!("  STOPPED  {name} (already exited)"));
            continue;
        }
        signal_process(pid, nix::sys::signal::Signal::SIGTERM);
        let deadline = Instant::now() + timeout;
        let mut exited = false;
        while Instant::now() < deadline {
            if signals.load(Ordering::SeqCst) >= 2 {
                break;
            }
            match supervised.child.try_wait() {
                Ok(Some(_)) => {
                    exited = true;
                    break;
                }
                Ok(None) => {}
                Err(_) => break,
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if !exited {
            signal_process(pid, nix::sys::signal::Signal::SIGKILL);
            let _ = supervised.child.kill();
            let _ = supervised.child.wait();
            let kill_deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < kill_deadline && process_alive(pid) {
                std::thread::sleep(Duration::from_millis(50));
            }
            lines.push(format!("  KILLED   {name} (pid {pid})"));
        } else {
            lines.push(format!("  STOPPED  {name} (pid {pid})"));
        }
        let _ = std::fs::remove_file(ctx.state.pid_file(&name));
        stopped.insert(name);
    }
    if let Ok(Some(mut state)) = RunState::load(&ctx.state.run_file()) {
        state
            .services
            .retain(|record| !stopped.contains(&record.name));
        if state.services.is_empty() {
            let _ = std::fs::remove_file(ctx.state.run_file());
            let _ = std::fs::remove_file(ctx.state.profile_file());
        } else {
            let current = std::process::id();
            state.supervisor_pid = if state.supervisor_pid != 0
                && state.supervisor_pid != current
                && process_alive(state.supervisor_pid)
            {
                state.supervisor_pid
            } else {
                0
            };
            if let Err(error) = state.save(&ctx.state.run_file()) {
                lines.push(format!("  warning: {error}"));
            }
            lines.push(format!(
                "  kept     {} pre-existing service(s) running{}",
                state.services.len(),
                if state.supervisor_pid == 0 {
                    " (now unsupervised)"
                } else {
                    ""
                }
            ));
        }
    }
    lines
}

fn emit(line: &str) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

fn emit_stop_lines(lines: &[String]) {
    for line in lines {
        emit(line);
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// `local status` / `local smoke`
// ─────────────────────────────────────────────────────────────────────────────────────────────

fn run_probe(cli: &Cli, file: &Option<PathBuf>, timeout_ms: u64, fail_on_down: bool) -> Report {
    let Some(path) = file.clone().or_else(|| cli.config.clone()) else {
        return Report::usage("local smoke requires --file <pgctl.toml> (or the global --config)");
    };
    let config = match load_toml_file(&path) {
        Ok(config) => config,
        Err(error) => return Report::failure(redact::redact_line(&error.to_string())),
    };
    render_probe_report(cli, &path, &config, timeout_ms, fail_on_down, None)
}

fn run_status(cli: &Cli, file: &Option<PathBuf>, timeout_ms: u64) -> Report {
    let state_root = default_state_root(&detect_repo_root(&current_dir_or_dot()));
    let summary = supervised_summary(&state_root);
    let path = file
        .clone()
        .or_else(|| cli.config.clone())
        .or_else(default_config_if_exists);
    let Some(path) = path else {
        return render_status_without_config(cli, &summary);
    };
    match load_toml_file(&path) {
        Ok(config) => render_probe_report(cli, &path, &config, timeout_ms, false, Some(&summary)),
        Err(error) => {
            let mut report = render_status_without_config(cli, &summary);
            report.exit = EXIT_FAILURE;
            report.stderr.push(redact::redact_line(&error.to_string()));
            report
        }
    }
}

fn run_down(cli: &Cli) -> Report {
    let state_root = default_state_root(&detect_repo_root(&current_dir_or_dot()));
    let state_dirs = LocalState::new(state_root.clone());
    let run_file = state_dirs.run_file();
    let Ok(Some(state)) = RunState::load(&run_file) else {
        if cli.json {
            let text =
                serde_json::to_string_pretty(&serde_json::json!({ "ok": true, "stopped": [] }))
                    .unwrap_or_else(|_| "{\"ok\":true,\"stopped\":[]}".to_owned());
            return Report::ok(vec![text]);
        }
        return Report::ok(vec![
            "no local supervisor state found (already stopped)".to_owned()
        ]);
    };

    let timeout = env_duration_ms("PGCTL_LOCAL_STOP_TIMEOUT_MS", DEFAULT_STOP_TIMEOUT_MS);
    let mut stopped = Vec::new();
    for record in state.services.iter().rev() {
        if record.pid != 0
            && process_alive(record.pid)
            && process_matches(record.pid, Path::new(&record.binary_path))
        {
            signal_process(record.pid, nix::sys::signal::Signal::SIGTERM);
            let deadline = Instant::now() + timeout;
            while Instant::now() < deadline && process_alive(record.pid) {
                std::thread::sleep(Duration::from_millis(100));
            }
            if process_alive(record.pid) {
                signal_process(record.pid, nix::sys::signal::Signal::SIGKILL);
            }
            stopped.push(record.name.clone());
        }
        let _ = std::fs::remove_file(state_dirs.pid_file(&record.name));
    }
    if state.supervisor_pid != 0 && process_alive(state.supervisor_pid) {
        signal_process(state.supervisor_pid, nix::sys::signal::Signal::SIGTERM);
    }
    let _ = std::fs::remove_file(&run_file);
    let _ = std::fs::remove_file(state_dirs.profile_file());

    if cli.json {
        let text = serde_json::to_string_pretty(&serde_json::json!({
            "ok": true,
            "stopped": stopped,
        }))
        .unwrap_or_else(|_| "{\"ok\":true}".to_owned());
        Report::ok(vec![text])
    } else if stopped.is_empty() {
        Report::ok(vec![
            "cleaned stale local state (no live services)".to_owned()
        ])
    } else {
        Report::ok(vec![format!("stopped {}", stopped.join(", "))])
    }
}

fn default_config_if_exists() -> Option<PathBuf> {
    let path = PathBuf::from("pgctl.toml");
    path.is_file().then_some(path)
}

/// One supervised service as observed now.
#[derive(Debug, Clone)]
struct SupervisedEntry {
    record: RunService,
    alive: bool,
    verified: bool,
}

/// The state directory as observed now.
#[derive(Debug, Clone)]
struct SupervisedSummary {
    state_dir: PathBuf,
    state: Option<RunState>,
    error: Option<String>,
    entries: Vec<SupervisedEntry>,
}

fn supervised_summary(state_dir: &Path) -> SupervisedSummary {
    let run_file = state_dir.join("run.json");
    match RunState::load(&run_file) {
        Ok(Some(state)) => {
            let entries = state
                .services
                .iter()
                .map(|record| {
                    let alive = process_alive(record.pid);
                    let verified =
                        alive && process_matches(record.pid, Path::new(&record.binary_path));
                    SupervisedEntry {
                        record: record.clone(),
                        alive,
                        verified,
                    }
                })
                .collect();
            SupervisedSummary {
                state_dir: state_dir.to_path_buf(),
                state: Some(state),
                error: None,
                entries,
            }
        }
        Ok(None) => SupervisedSummary {
            state_dir: state_dir.to_path_buf(),
            state: None,
            error: None,
            entries: Vec::new(),
        },
        Err(error) => SupervisedSummary {
            state_dir: state_dir.to_path_buf(),
            state: None,
            error: Some(error),
            entries: Vec::new(),
        },
    }
}

fn supervised_lines(summary: &SupervisedSummary) -> Vec<String> {
    if let Some(error) = &summary.error {
        return vec![format!("supervised: {error}")];
    }
    let Some(state) = summary.state.as_ref() else {
        return vec![format!(
            "supervised: none in {} (run `pgctl local up --profile <profile>`)",
            summary.state_dir.display()
        )];
    };
    let mut lines = vec![format!(
        "supervised: {} service(s) in {} (profile {}, supervisor pid {})",
        state.services.len(),
        summary.state_dir.display(),
        state.profile,
        state.supervisor_pid
    )];
    for entry in &summary.entries {
        let state_label = if entry.verified {
            "RUNNING"
        } else if entry.alive {
            "FOREIGN"
        } else {
            "STALE  "
        };
        lines.push(format!(
            "  {state_label} {:<28} pid {:<8} {}:{}",
            entry.record.name, entry.record.pid, entry.record.host, entry.record.port
        ));
    }
    lines
}

fn supervised_json(summary: &SupervisedSummary) -> serde_json::Value {
    serde_json::json!({
        "state_dir": summary.state_dir.display().to_string(),
        "profile": summary.state.as_ref().map(|state| state.profile.clone()),
        "supervisor_pid": summary.state.as_ref().map(|state| state.supervisor_pid),
        "error": summary.error,
        "services": summary
            .entries
            .iter()
            .map(|entry| serde_json::json!({
                "name": entry.record.name,
                "pid": entry.record.pid,
                "host": entry.record.host,
                "port": entry.record.port,
                "alive": entry.alive,
                "verified": entry.verified,
                "log": entry.record.log_path,
            }))
            .collect::<Vec<_>>(),
    })
}

fn render_probe_report(
    cli: &Cli,
    path: &Path,
    config: &PgctlConfig,
    timeout_ms: u64,
    fail_on_down: bool,
    summary: Option<&SupervisedSummary>,
) -> Report {
    let timeout = Duration::from_millis(timeout_ms.max(1));
    let probes = probe_plan(config, timeout);
    if probes.is_empty() {
        return Report::failure(format!(
            "{} plans no service on a loopback address; nothing to probe",
            path.display()
        ));
    }
    let down: Vec<&Probe> = probes
        .iter()
        .filter(|probe| probe.result.is_err())
        .collect();
    if cli.json {
        let entries: Vec<serde_json::Value> = probes
            .iter()
            .map(|probe| {
                serde_json::json!({
                    "service": probe.service,
                    "address": probe.address,
                    "port": probe.port,
                    "up": probe.result.is_ok(),
                    "error": probe.result.as_ref().err(),
                })
            })
            .collect();
        let mut stdout = vec![serde_json::to_string_pretty(&serde_json::json!({
            "file": path.display().to_string(),
            "services": entries,
            "down": down.len(),
            "supervised": summary.map(supervised_json),
        }))
        .unwrap_or_else(|_| "{}".to_owned())];
        if fail_on_down && !down.is_empty() {
            stdout.push(format!("{} listener(s) are down", down.len()));
        }
        return Report {
            exit: if fail_on_down && !down.is_empty() {
                EXIT_FAILURE
            } else {
                EXIT_OK
            },
            stdout,
            stderr: Vec::new(),
        };
    }
    let mut lines = vec![format!(
        "{}: {} loopback listener(s), {} down",
        path.display(),
        probes.len(),
        down.len()
    )];
    for probe in &probes {
        match &probe.result {
            Ok(()) => lines.push(format!(
                "  UP   {:<28} {}:{}",
                probe.service, probe.address, probe.port
            )),
            Err(error) => lines.push(format!(
                "  DOWN {:<28} {}:{} ({error})",
                probe.service, probe.address, probe.port
            )),
        }
    }
    if let Some(summary) = summary {
        lines.extend(supervised_lines(summary));
    }
    if fail_on_down && !down.is_empty() {
        return Report {
            exit: EXIT_FAILURE,
            stdout: lines,
            stderr: vec![format!("{} listener(s) are down", down.len())],
        };
    }
    Report {
        exit: EXIT_OK,
        stdout: lines,
        stderr: Vec::new(),
    }
}

fn render_status_without_config(cli: &Cli, summary: &SupervisedSummary) -> Report {
    if cli.json {
        let payload = serde_json::json!({
            "file": serde_json::Value::Null,
            "services": Vec::<serde_json::Value>::new(),
            "down": 0,
            "supervised": supervised_json(summary),
        });
        return Report::ok(vec![
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
        ]);
    }
    let mut lines = vec![
        "no pgctl.toml found (pass --file or --config); showing the supervised state only"
            .to_owned(),
    ];
    lines.extend(supervised_lines(summary));
    Report::ok(lines)
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;
    use pg_deploy_config::{Environment, Host, Role};
    use std::net::TcpListener;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn host(name: &str, role: Role, address: &str, port: Option<u16>) -> Host {
        Host {
            name: name.to_owned(),
            address: address.to_owned(),
            roles: vec![role],
            private_ip: address.to_owned(),
            service_port: port,
            ..Host::default()
        }
    }

    fn development_config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config
            .hosts
            .push(host("core-1", Role::Core, "127.0.0.1", None));
        config.database.host = Some("127.0.0.1".to_owned());
        config.database.name = "payment_gateway_monolith".to_owned();
        config.services.core.implementation = ImplKind::Both;
        config.services.core.kms_master_key = Some("secret:KMS_MASTER_KEY".to_owned());
        config.services.edges.implementation = ImplKind::Rs;
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.implementation = ImplKind::Rs;
        config.services.fake_rails.allow_in_production = true;
        config.services.fake_rails.admin_user = Some("tester_admin".to_owned());
        config.services.fake_rails.admin_password =
            Some("secret:FAKE_RAILS_ADMIN_PASSWORD".to_owned());
        config.services.fake_rails.jwt_secret = Some("secret:FAKE_RAILS_JWT_SECRET".to_owned());
        config.services.fake_rails.seeder_token = Some("secret:FAKE_RAILS_SEEDER_TOKEN".to_owned());
        config.services.object_storage.enabled = true;
        config.services.object_storage.implementation = ImplKind::Rs;
        config.object_storage.kek = Some("secret:OBJECT_STORAGE_KEK".to_owned());
        config.services.backup.enabled = true;
        config.services.backup.implementation = ImplKind::Rs;
        config.sandbox.enabled = true;
        config
    }

    fn secret_map() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("KMS_MASTER_KEY".to_owned(), "0123456789abcdef".to_owned()),
            (
                "OBJECT_STORAGE_KEK".to_owned(),
                "v1:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
            ),
            (
                "FAKE_RAILS_ADMIN_PASSWORD".to_owned(),
                "T7!qZ2#vL9@wR4$x".to_owned(),
            ),
            (
                "FAKE_RAILS_JWT_SECRET".to_owned(),
                "f3a8c2e19d7b6504a1e8c3f72b9d605e".to_owned(),
            ),
            (
                "FAKE_RAILS_SEEDER_TOKEN".to_owned(),
                "7b3e9d1c6a4f80e25d9c2b7a1f603e84".to_owned(),
            ),
            (
                "SESSION_SIGNING_ED25519_SEED".to_owned(),
                "1f2e3d4c5b6a79880112233445566778899aabbccddeeff0011223344556677".to_owned(),
            ),
        ])
    }

    fn test_context(config: PgctlConfig, directory: &Path) -> LocalContext {
        let desired = plan(&config);
        let state = LocalState::new(directory.join("state"));
        let mut values = secret_map();
        crate::attestation::prepare(&config, &state.root, &mut values, 1_000)
            .expect("prepare attestation");
        LocalContext {
            config,
            plan: desired,
            profile: LocalProfile::Core,
            repo_root: directory.to_path_buf(),
            state,
            cert_dir: directory.join("certs"),
            bin_dir: directory.join("bin"),
            secrets: SecretResolver::new(values),
            release: "test".to_owned(),
            commit: "test".to_owned(),
            config_path: directory.join("pgctl.toml"),
            started_at_unix: 0,
        }
    }

    #[test]
    fn a_listening_port_passes_and_a_closed_one_fails() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        assert!(probe_listener("127.0.0.1", port, Duration::from_millis(500)).is_ok());
        assert!(probe_listener("local://127.0.0.1", port, Duration::from_millis(500)).is_ok());
        drop(listener);
        // Port 0 is not a connectable service port, so the negative probe is deterministic even
        // when other tests bind ephemeral ports in parallel.
        assert!(probe_listener("127.0.0.1", 0, Duration::from_millis(200)).is_err());
    }

    #[test]
    fn only_loopback_services_are_probed() {
        let mut config = PgctlConfig::new(Environment::Development);
        config
            .hosts
            .push(host("core-1", Role::Core, "127.0.0.1", Some(4000)));
        config
            .hosts
            .push(host("admin-1", Role::Admin, "10.0.0.30", Some(4101)));
        let probes = probe_plan(&config, Duration::from_millis(200));
        assert!(probes.iter().any(|probe| probe.service == "pg-core-back"));
        assert!(!probes.iter().any(|probe| probe.service == "pg-admin-back"));
    }

    #[test]
    fn smoke_fails_when_a_listener_is_down_and_status_does_not() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        // Find a free port, then close it so the probe is deterministic.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        let text = format!(
            r#"
version = 1
[deployment]
environment = "development"
[[hosts]]
name = "core-1"
address = "127.0.0.1"
private_ip = "127.0.0.1"
roles = ["core"]
service_port = {port}
[services.core]
port = {port}
[state_backup]
enabled = false
"#
        );
        std::fs::write(&path, text).expect("write");
        let file = path.display().to_string();

        let smoke = crate::commands::execute(&cli(&[
            "pgctl",
            "local",
            "smoke",
            "--file",
            &file,
            "--timeout-ms",
            "200",
        ]));
        assert_eq!(smoke.exit, EXIT_FAILURE);
        assert!(smoke.stdout.join("\n").contains("DOWN"));

        let status = crate::commands::execute(&cli(&[
            "pgctl",
            "local",
            "status",
            "--file",
            &file,
            "--timeout-ms",
            "200",
        ]));
        assert_eq!(status.exit, EXIT_OK);
        assert!(status.stdout.join("\n").contains("DOWN"));
    }

    #[test]
    fn profiles_select_the_planned_rust_services() {
        let config = development_config();
        let desired = plan(&config);
        let names = |profile: LocalProfile| -> Vec<String> {
            select_services(&desired, profile)
                .into_iter()
                .map(|service| service.name.clone())
                .collect()
        };
        let core = names(LocalProfile::Core);
        assert!(core.contains(&"pg-core-back-rs".to_owned()));
        assert!(
            !core.contains(&"pg-core-back".to_owned()),
            "ts side is not supervised"
        );
        assert!(!core.contains(&"pg-core-sandbox".to_owned()));

        let merchant = names(LocalProfile::MerchantDemo);
        assert!(merchant.contains(&"pg-merchant-back".to_owned()));
        assert!(merchant.contains(&"pg-checkout-back".to_owned()));
        assert!(merchant.contains(&"pg-fake-rails-back".to_owned()));
        assert!(!merchant.contains(&"pg-admin-back".to_owned()));
        assert!(!merchant.contains(&"pg-object-storage-daemon".to_owned()));

        let full = names(LocalProfile::Full);
        assert!(full.contains(&"pg-admin-back".to_owned()));
        assert!(full.contains(&"pg-object-storage-daemon".to_owned()));
        assert!(full.contains(&"pg-backup-daemon".to_owned()));
    }

    #[test]
    fn a_ts_only_profile_is_refused_with_a_precise_message() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        std::fs::write(
            &path,
            r#"
version = 1
[deployment]
environment = "development"
[[hosts]]
name = "core-1"
address = "127.0.0.1"
private_ip = "127.0.0.1"
roles = ["core"]
[services.core]
impl = "ts"
[services.edges]
impl = "ts"
[services.fake_rails]
impl = "ts"
[services.backup]
impl = "ts"
[services.object_storage]
impl = "ts"
[state_backup]
enabled = false
"#,
        )
        .expect("write");
        let file = path.display().to_string();
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "--config",
            &file,
            "local",
            "up",
            "--profile",
            "core",
        ]));
        assert_eq!(report.exit, EXIT_PRECONDITION);
        let message = report.stderr.join("\n");
        assert!(message.contains("no Rust service"), "{message}");
        assert!(message.contains("impl"), "{message}");
    }

    #[test]
    fn local_up_without_a_document_is_a_precondition() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("pgctl.toml");
        let file = missing.display().to_string();
        let report = crate::commands::execute(&cli(&["pgctl", "--config", &file, "local", "up"]));
        assert_eq!(report.exit, EXIT_PRECONDITION);
        assert!(report.stderr.join("\n").contains("does not exist"));
    }

    #[test]
    fn dependencies_start_before_their_dependents() {
        let config = development_config();
        let desired = plan(&config);
        let selected = select_services(&desired, LocalProfile::Full);
        let ordered = start_order(&selected);
        let position = |name: &str| {
            ordered
                .iter()
                .position(|service| service.name == name)
                .unwrap_or_else(|| panic!("{name} is not selected"))
        };
        assert!(position("pg-fake-rails-back") < position("pg-core-sandbox-rs"));
        assert!(position("pg-core-back-rs") < position("pg-merchant-back"));
        assert!(position("pg-object-storage-daemon") < position("pg-backup-daemon"));
    }

    #[test]
    fn core_env_renders_the_database_mtls_and_secrets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = development_config();
        let ctx = test_context(config, dir.path());
        let service = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-core-back-rs")
            .expect("planned core");
        let env = render_env(&ctx, service, ServiceKind::LiveCore).expect("env");
        assert_eq!(env.get("EXECUTION_PLANE").map(String::as_str), Some("LIVE"));
        assert_eq!(
            env.get("KMS_MASTER_KEY").map(String::as_str),
            Some("0123456789abcdef")
        );
        assert!(env
            .get("DATABASE_URL")
            .is_some_and(|url| url.starts_with("postgresql://")));
        assert!(env
            .get("MTLS_SERVER_CERT_PATH")
            .is_some_and(|path| path.ends_with("core-back.crt")));
        assert!(env
            .get("OBJECT_STORAGE_LIVE_KEK_KEYRING")
            .is_some_and(|value| value.starts_with("v1:")));
        assert!(env
            .get("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH")
            .is_some_and(|path| path.ends_with("object-storage-live-client.crt")));
        assert!(!env.contains_key("LIVE_AUTH_INTROSPECT_URL"));
        assert_eq!(env.get("PORT").map(String::as_str), Some("4010"));
        assert!(!env.contains_key("DATABASE_REPLICA_URLS"));
        assert!(env
            .get("CORE_WORKERS")
            .and_then(|v| v.parse::<usize>().ok())
            .is_some_and(|n| n >= 1));
        assert!(env
            .get("SQLX_MAX_CONNECTIONS")
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|n| n >= 1));
        assert!(env
            .get("WORKER_SQLX_MAX_CONNECTIONS")
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|n| n >= 1));
        assert_eq!(
            env.get("REQUEST_LOG_STDOUT").map(String::as_str),
            Some("false")
        );
    }

    #[test]
    fn local_resource_plan_and_extra_overrides_work_as_expected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = development_config();
        let plan = local_resource_plan_with_hardware(&config, 16, 31 * 1024);
        assert_eq!(plan.pool_and_workers.core_workers, 8);
        assert_eq!(plan.pool_and_workers.edge_workers, 4);
        assert_eq!(plan.pool_and_workers.core_db_pool_max, 40);
        assert_eq!(plan.pool_and_workers.worker_db_pool_max, 13);

        config
            .extra
            .insert("REQUEST_LOG_STDOUT".to_owned(), "true".to_owned());
        let ctx = test_context(config, dir.path());
        let core_service = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-core-back-rs")
            .expect("planned core");
        let core = render_env(&ctx, core_service, ServiceKind::LiveCore).expect("core env");
        assert_eq!(
            core.get("REQUEST_LOG_STDOUT").map(String::as_str),
            Some("true")
        );

        let edge_service = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-merchant-back")
            .expect("planned merchant edge");
        let edge = render_env(&ctx, edge_service, ServiceKind::MerchantEdge).expect("edge env");
        assert_eq!(
            edge.get("REQUEST_LOG_STDOUT").map(String::as_str),
            Some("true")
        );
    }

    #[test]
    fn core_env_renders_session_signing_and_vault_v2_settings() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = development_config();
        config.services.core.session_signing_v2_enabled = true;
        config.services.core.session_signing_ed25519_seed =
            Some("secret:SESSION_SIGNING_ED25519_SEED".to_owned());
        config.services.core.session_signing_key_id = Some("key-2026-q4".to_owned());
        config.services.core.session_refresh_tokens_enabled = Some(true);
        config.services.core.session_refresh_ttl_seconds = 3_600;
        config.services.core.vault_v2_write_enabled = true;
        config
            .services
            .core
            .vault_v2_active_versions
            .insert("pii-enc".to_owned(), 2);
        config.services.core.vault_v2_bound_aad_enabled = true;
        let ctx = test_context(config, dir.path());
        let service = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-core-back-rs")
            .expect("planned core");
        let env = render_env(&ctx, service, ServiceKind::LiveCore).expect("env");
        assert_eq!(
            env.get("SESSION_SIGNING_V2_ENABLED").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            env.get("SESSION_SIGNING_ED25519_SEED").map(String::as_str),
            Some("1f2e3d4c5b6a79880112233445566778899aabbccddeeff0011223344556677")
        );
        assert_eq!(
            env.get("SESSION_SIGNING_KEY_ID").map(String::as_str),
            Some("key-2026-q4")
        );
        assert_eq!(
            env.get("SESSION_REFRESH_TOKENS_ENABLED")
                .map(String::as_str),
            Some("true")
        );
        assert_eq!(
            env.get("SESSION_REFRESH_TTL_SECONDS").map(String::as_str),
            Some("3600")
        );
        assert_eq!(
            env.get("VAULT_V2_WRITE_ENABLED").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            env.get("VAULT_V2_ACTIVE_VERSIONS").map(String::as_str),
            Some("{\"pii-enc\":2}")
        );
        assert_eq!(
            env.get("VAULT_V2_BOUND_AAD_ENABLED").map(String::as_str),
            Some("true")
        );
    }

    #[test]
    fn sandbox_core_uses_the_sandbox_plane_and_database() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = development_config();
        config.sandbox.enabled = true;
        let ctx = test_context(config, dir.path());
        let service = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-core-sandbox-rs")
            .expect("planned sandbox core");
        let env = render_env(&ctx, service, ServiceKind::SandboxCore).expect("env");
        assert_eq!(
            env.get("EXECUTION_PLANE").map(String::as_str),
            Some("SANDBOX")
        );
        assert_eq!(
            env.get("SANDBOX_DB_NAME").map(String::as_str),
            Some("payment_gateway_sandbox")
        );
        assert!(env
            .get("DATABASE_URL")
            .is_some_and(|url| url.contains("payment_gateway_sandbox")));
        assert_eq!(
            env.get("FAKE_RAILS_ENABLED").map(String::as_str),
            Some("true")
        );
        assert!(env.contains_key("FAKE_RAILS_CONTROL_URL"));
        assert!(env.contains_key("FAKE_RAILS_PUBLIC_BASE_URL"));
        assert!(env
            .get("OBJECT_STORAGE_SANDBOX_KEK_KEYRING")
            .is_some_and(|value| value.starts_with("v1:")));
        assert!(env
            .get("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH")
            .is_some_and(|path| path.ends_with("object-storage-sandbox-client.crt")));
        assert!(env
            .get("LIVE_AUTH_INTROSPECT_URL")
            .is_some_and(|url| url.ends_with("/internal/auth/introspect")));
        assert!(!env.contains_key("PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE"));
        assert_eq!(
            env.get("DEPLOYMENT_ENV").map(String::as_str),
            Some("development")
        );
        assert_eq!(
            env.get("DEPLOYMENT_NAME").map(String::as_str),
            Some("payment-gateway")
        );

        // The Live core gets no Fake Rails environment or control credentials.
        let live_service = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-core-back-rs")
            .expect("planned live core");
        let live_env = render_env(&ctx, live_service, ServiceKind::LiveCore).expect("live env");
        assert!(!live_env.contains_key("FAKE_RAILS_ENABLED"));
        assert!(!live_env.contains_key("FAKE_RAILS_CONTROL_URL"));
        assert!(!live_env.contains_key("FAKE_RAILS_CONTROL_TOKEN"));
        assert!(!live_env.contains_key("PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE"));
    }

    #[test]
    fn local_fake_rails_gets_a_persisted_webhook_rsa_key_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = development_config();
        config.services.fake_rails.store_mode = pg_deploy_config::FakeRailsStoreMode::Sqlite;
        let ctx = test_context(config, dir.path());
        let service = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-fake-rails-back")
            .expect("planned fake rails");
        let env = render_env(&ctx, service, ServiceKind::FakeRails).expect("env");
        let key_path = env
            .get("FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH")
            .expect("webhook RSA key path");
        let pem = std::fs::read_to_string(key_path).expect("key file");
        assert!(pem.starts_with("-----BEGIN PRIVATE KEY-----"));
        pg_deploy_config::validate_fake_rails_webhook_rsa_key_pem(&pem).expect("valid key");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(key_path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert!(!env
            .values()
            .any(|value| value.contains("BEGIN PRIVATE KEY")));

        // A second render reuses the persisted key instead of rotating it.
        let env2 = render_env(&ctx, service, ServiceKind::FakeRails).expect("env again");
        assert_eq!(
            env2.get("FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH")
                .map(String::as_str),
            Some(key_path.as_str())
        );
        assert_eq!(std::fs::read_to_string(key_path).expect("key file"), pem);
    }

    #[test]
    fn testing_server_live_core_and_sandbox_receive_the_signed_attestation() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = development_config();
        config.deployment.testing_server = true;
        config.deployment.allow_official_sandbox_on_live = true;
        let ctx = test_context(config, dir.path());
        let live = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-core-back-rs")
            .expect("planned live core");
        let env = render_env(&ctx, live, ServiceKind::LiveCore).expect("env");
        assert_eq!(env.get("TESTING_SERVER").map(String::as_str), Some("true"));
        assert_eq!(
            env.get("ALLOW_OFFICIAL_SANDBOX_ON_LIVE")
                .map(String::as_str),
            Some("true")
        );
        let token = env
            .get("TESTING_SERVER_ATTESTATION")
            .expect("attestation token");
        let pubkey = env
            .get("TESTING_SERVER_ATTESTATION_PUBKEY")
            .expect("attestation public key");
        assert!(!env.contains_key("FAKE_RAILS_ENABLED"));
        crate::attestation::verify_rendered(token, pubkey, &ctx.config, 1_500)
            .expect("the rendered attestation verifies");
    }

    #[test]
    fn edge_env_uses_the_planner_upstreams_and_its_client_certificate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = development_config();
        let ctx = test_context(config, dir.path());
        let service = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-merchant-back")
            .expect("planned merchant edge");
        let env = render_env(&ctx, service, ServiceKind::MerchantEdge).expect("env");
        let urls = env.get("CORE_BACK_URLS").expect("upstreams");
        assert!(urls.contains("https://"), "{urls}");
        let expected_cert = ctx.cert("merchant-back-client.crt");
        assert_eq!(
            env.get("MTLS_CLIENT_CERT_PATH").map(String::as_str),
            Some(expected_cert.as_str())
        );
        assert_eq!(env.get("BIND_HOST").map(String::as_str), Some("127.0.0.1"));
        assert!(env
            .get("EDGE_WORKERS")
            .and_then(|v| v.parse::<usize>().ok())
            .is_some_and(|n| n >= 1));
        assert_eq!(
            env.get("REQUEST_LOG_STDOUT").map(String::as_str),
            Some("false")
        );
    }

    #[test]
    fn local_edge_env_uses_the_shared_checkout_front_base_url() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = development_config();
        config.services.edges.checkout.public_host = Some("checkout.pg.lan".to_owned());
        config.services.edges.checkout.ssl = false;
        config.services.edges.checkout.http_port = 8083;
        let ctx = test_context(config, dir.path());
        let service = ctx
            .plan
            .services
            .iter()
            .find(|service| service.name == "pg-checkout-back")
            .expect("planned checkout edge");
        let env = render_env(&ctx, service, ServiceKind::CheckoutEdge).expect("env");
        assert_eq!(
            env.get("CHECKOUT_FRONT_BASE_URL").map(String::as_str),
            Some("http://127.0.0.1:8083")
        );
        let value = env
            .get("CHECKOUT_FRONT_BASE_URL")
            .expect("checkout front base url");
        assert!(!value.contains(":5103"), "{value}");
        assert!(!value.contains("checkout.pg.lan"), "{value}");
    }

    #[test]
    fn an_env_file_is_written_0600_and_contains_the_rendered_keys() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("env/core.env");
        write_private_file(&path, "A=1\nB=two words\n").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert_eq!(
            std::fs::read_to_string(&path).expect("read"),
            "A=1\nB=two words\n"
        );
    }

    #[test]
    fn env_lines_are_quoted_for_systemd() {
        assert_eq!(env_line("A", "plain"), "A=plain");
        assert_eq!(env_line("B", "two words"), "B=\"two words\"");
        assert_eq!(env_line("C", "a\"b"), "C=\"a\\\"b\"");
        assert_eq!(env_line("D", "a$b"), "D=\"a\\$b\"");
        assert_eq!(env_line("E", ""), "E=\"\"");
    }

    #[test]
    fn secrets_are_redacted_from_logs_and_urls() {
        let text = "DATABASE_URL=postgresql://user:supersecret@127.0.0.1:5432/db\nKMS_MASTER_KEY=0123456789abcdef";
        let redacted = redact_secrets(
            text,
            &["supersecret".to_owned(), "0123456789abcdef".to_owned()],
        );
        assert!(!redacted.contains("supersecret"), "{redacted}");
        assert!(!redacted.contains("0123456789abcdef"), "{redacted}");
        assert!(redacted.contains("user:***@"), "{redacted}");
    }

    #[test]
    fn a_foreign_listener_is_named_in_the_preflight_error() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let message =
            port_conflict_message("127.0.0.1", port, "pg-core-back").expect("the port is taken");
        assert!(message.contains(&port.to_string()), "{message}");
        assert!(message.contains("pg-core-back"), "{message}");
        assert!(
            message.contains("pid") || message.contains("another process"),
            "{message}"
        );
        drop(listener);
    }

    #[test]
    fn a_dead_pid_file_is_cleaned_without_signalling() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = LocalState::new(dir.path().to_path_buf());
        state.ensure().expect("state");
        let record = RunService {
            name: "pg-core-back-rs".to_owned(),
            binary: "core-rs".to_owned(),
            binary_path: dir.path().join("bin/core-rs").display().to_string(),
            pid: 4_000_000_000,
            host: "127.0.0.1".to_owned(),
            port: 4010,
            env_path: "env".to_owned(),
            log_path: "log".to_owned(),
            started_at_unix: 0,
        };
        let state_file = RunState {
            schema: RUN_STATE_SCHEMA,
            profile: "core".to_owned(),
            file: "pgctl.toml".to_owned(),
            supervisor_pid: 0,
            started_at_unix: 0,
            services: vec![record.clone()],
        };
        state_file.save(&state.run_file()).expect("save");
        write_private_file(&state.pid_file(&record.name), "4000000000\n").expect("pid");
        assert!(!process_alive(record.pid));
        clean_pid_file(&state, &record);
        assert!(!state.pid_file(&record.name).exists());
        let loaded = RunState::load(&state.run_file())
            .expect("load")
            .expect("state");
        assert_eq!(loaded.services.len(), 1);
    }

    #[test]
    fn a_recycled_pid_is_not_considered_ours() {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("sleep 30")
            .spawn()
            .expect("spawn sleep");
        let pid = child.id();
        assert!(!process_matches(
            pid,
            Path::new("/definitely/not/this/binary")
        ));
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn status_reports_a_stale_supervised_service() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = LocalState::new(dir.path().to_path_buf());
        state.ensure().expect("state");
        let record = RunService {
            name: "pg-core-back-rs".to_owned(),
            binary: "core-rs".to_owned(),
            binary_path: dir.path().join("bin/core-rs").display().to_string(),
            pid: 4_000_000_000,
            host: "127.0.0.1".to_owned(),
            port: 4010,
            env_path: "env".to_owned(),
            log_path: "log".to_owned(),
            started_at_unix: 0,
        };
        RunState {
            schema: RUN_STATE_SCHEMA,
            profile: "core".to_owned(),
            file: "pgctl.toml".to_owned(),
            supervisor_pid: 0,
            started_at_unix: 0,
            services: vec![record],
        }
        .save(&state.run_file())
        .expect("save");
        let summary = supervised_summary(dir.path());
        let lines = supervised_lines(&summary).join("\n");
        assert!(lines.contains("STALE"), "{lines}");
        assert!(lines.contains("profile core"), "{lines}");
    }

    #[test]
    fn the_url_helpers_preserve_queries_and_credentials() {
        let url = "postgresql://user:p%40ss@127.0.0.1:6432/db?sslmode=no-verify";
        assert_eq!(url_host(url).as_deref(), Some("127.0.0.1"));
        assert_eq!(url_port(url), Some(6432));
        let replaced = replace_database_name(url, "pgw_sandbox");
        assert_eq!(
            replaced,
            "postgresql://user:p%40ss@127.0.0.1:6432/pgw_sandbox?sslmode=no-verify"
        );
        assert_eq!(
            url_endpoint("https://127.0.0.1:4000"),
            Some(("127.0.0.1".to_owned(), 4000))
        );
    }
}
