//! Cutover preflight: read-only facts and an explicit blocker list.
//!
//! Nothing here connects to a host directly. [`collect`] reads the operator's filesystem,
//! `/proc/meminfo`, `df`, the parity ledger and (only when a non-zero probe timeout is given) the
//! configured endpoints over TCP. [`evaluate`] is pure, so the decision table is exercised with
//! synthetic facts in tests and in CI without a fleet.
//!
//! Contract (D6):
//! - Rust binaries must exist (a staged `bin/` directory or a verified release archive);
//! - the database schema must be inside the release range when a current version is known;
//! - PostgreSQL, PgBouncer, Redis, backup and object storage must be reachable when configured;
//! - the TLS material the units load must be present (and private keys not world-readable);
//! - the parity ledger must have zero `todo` (and zero `scaffold`) routes;
//! - disk and memory must leave headroom for the staged release and the new processes.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use pg_deploy_config::{ImplKind, PgctlConfig, Role};
use pg_deploy_plan::{credentials_for_config, is_provisioner_managed, plan};
use serde::{Deserialize, Serialize};

pub use crate::cutover::{BackupProof, ParitySummary, ReleaseIdentity, SchemaRange};

/// Disk space below this is a hard blocker (2 GiB).
pub const MIN_DISK_FREE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Disk space below this is a warning (5 GiB).
pub const WARN_DISK_FREE_BYTES: u64 = 5 * 1024 * 1024 * 1024;
/// Available memory below this is a hard blocker (256 MiB).
pub const MIN_MEMORY_MIB: u64 = 256;
/// Available memory below this is a warning (1 GiB).
pub const WARN_MEMORY_MIB: u64 = 1024;
/// A backup older than this is refused by the backup step (26 h).
pub const MAX_BACKUP_AGE_SECONDS: u64 = 26 * 60 * 60;

/// One check outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckStatus {
    /// The check passed.
    Pass,
    /// The check found something the operator must know but may proceed with.
    Warn,
    /// The check blocks the cutover.
    Fail,
    /// The check does not apply (component not configured).
    Skip,
}

impl CheckStatus {
    /// True for [`CheckStatus::Fail`].
    #[must_use]
    pub fn is_failure(self) -> bool {
        matches!(self, Self::Fail)
    }
}

/// One named check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightCheck {
    /// Stable id (`release.archive`, `parity`, `tls`, ...).
    pub id: String,
    /// Outcome.
    pub status: CheckStatus,
    /// Whether a failure blocks the cutover.
    pub required: bool,
    /// Explanation, paths and counts (never a secret value).
    pub detail: String,
}

/// What the preflight learned about the release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseFacts {
    /// Release identity.
    pub identity: ReleaseIdentity,
    /// Archive path, when one was supplied or discovered.
    pub archive: Option<PathBuf>,
    /// Manifest path, when one was supplied or discovered.
    pub manifest: Option<PathBuf>,
    /// Archive exists on disk.
    pub archive_exists: bool,
    /// Archive matches its `.sha256` sidecar (or the recorded digest).
    pub archive_sha256_ok: bool,
    /// Manifest exists, parses, validates and matches the identity.
    pub manifest_ok: bool,
    /// Build directory checked for binaries, when supplied.
    pub bin_dir: Option<PathBuf>,
    /// Binaries missing from `bin_dir`.
    pub missing_binaries: Vec<String>,
}

/// What the preflight learned about the database schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaFacts {
    /// Current schema version, when known.
    pub current: Option<u32>,
    /// Release range.
    pub range: SchemaRange,
}

/// One configured endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointFact {
    /// Component name (`postgres`, `redis`, `core-rs`, ...).
    pub name: String,
    /// Address that was probed (`""` when no host is configured).
    pub address: String,
    /// TCP port.
    pub port: u16,
    /// Whether a failure blocks the cutover.
    pub required: bool,
    /// `Some(true)` reachable, `Some(false)` refused, `None` not probed.
    pub reachable: Option<bool>,
    /// Detail (host resolution, error, "not configured").
    pub detail: String,
}

/// One TLS file the planned units load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TlsFile {
    /// Service that loads it.
    pub service: String,
    /// File name inside the PKI directory.
    pub file: String,
    /// Absolute path that was checked.
    pub path: PathBuf,
}

/// TLS material facts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TlsFacts {
    /// PKI directory.
    pub pki_dir: PathBuf,
    /// Files the planned Rust units need.
    pub required: Vec<TlsFile>,
    /// Missing or empty files.
    pub missing: Vec<String>,
    /// Private keys readable by group/others.
    pub insecure: Vec<String>,
    /// `crl.pem` is present (revocation can be enforced).
    pub crl_present: bool,
}

/// Disk facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskFacts {
    /// Path the filesystem was read from.
    pub path: PathBuf,
    /// Free bytes available to the current user.
    pub free_bytes: u64,
    /// Filesystem size in bytes.
    pub total_bytes: u64,
}

/// Memory facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryFacts {
    /// Available memory in MiB.
    pub available_mib: u64,
    /// Total memory in MiB.
    pub total_mib: u64,
}

/// One operator tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolFact {
    /// Program name.
    pub name: String,
    /// Found in `PATH` and executable.
    pub present: bool,
    /// Whether a missing tool blocks the cutover.
    pub required: bool,
}

/// Coexistence facts (DEV-033).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoexistenceFacts {
    /// `ts`, `rs` or `both`.
    pub core_impl: String,
    /// `ts`, `rs` or `both`.
    pub edge_impl: String,
    /// Rust core services.
    pub rust_core_services: Vec<String>,
    /// TypeScript core services.
    pub ts_core_services: Vec<String>,
    /// Rust edge services (the route-table consumers).
    pub rust_edge_services: Vec<String>,
    /// Workers configured in both implementations without an advisory lock (must stay empty).
    pub workers_conflict: Vec<String>,
}

/// Everything the preflight knows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightFacts {
    /// Release facts, when a release could be resolved.
    pub release: Option<ReleaseFacts>,
    /// Schema facts, when a range or a current version is known.
    pub schema: Option<SchemaFacts>,
    /// Configured endpoints.
    pub endpoints: Vec<EndpointFact>,
    /// TLS material.
    pub tls: TlsFacts,
    /// Parity ledger.
    pub parity: Option<ParitySummary>,
    /// Disk.
    pub disk: Option<DiskFacts>,
    /// Memory.
    pub memory: Option<MemoryFacts>,
    /// Backup proof supplied by the operator.
    pub backup: Option<BackupProof>,
    /// Operator tools.
    pub tools: Vec<ToolFact>,
    /// Coexistence.
    pub coexistence: CoexistenceFacts,
    /// Evaluation instant.
    pub now_unix: u64,
}

/// The preflight report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightReport {
    /// Report schema.
    pub schema: u32,
    /// True when no check failed.
    pub ok: bool,
    /// Evaluation instant.
    pub generated_at_unix: u64,
    /// Installation name.
    pub deployment: String,
    /// Environment.
    pub environment: String,
    /// Release under test.
    pub release: Option<ReleaseIdentity>,
    /// Ordered checks.
    pub checks: Vec<PreflightCheck>,
    /// Parity counts.
    pub parity: Option<ParitySummary>,
    /// Blocking messages.
    pub blockers: Vec<String>,
    /// Non-blocking messages.
    pub warnings: Vec<String>,
    /// The facts behind the report (machine-readable).
    pub facts: PreflightFacts,
}

impl PreflightReport {
    /// True when no check is a failure.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.ok
    }
}

/// Options for [`collect`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectOptions {
    /// Release identity.
    pub release: Option<ReleaseIdentity>,
    /// Archive path.
    pub archive: Option<PathBuf>,
    /// Manifest path.
    pub manifest: Option<PathBuf>,
    /// Build directory to check for binaries.
    pub bin_dir: Option<PathBuf>,
    /// PKI directory.
    pub pki_dir: PathBuf,
    /// Parity ledger path (`status.json` or `PARITY.md`).
    pub parity_ledger: Option<PathBuf>,
    /// Current schema override (no remote query).
    pub schema_current: Option<u32>,
    /// Schema range override (minimum).
    pub schema_min: Option<u32>,
    /// Schema range override (maximum).
    pub schema_max: Option<u32>,
    /// Backup proof.
    pub backup_proof: Option<BackupProof>,
    /// Path used for the disk probe.
    pub disk_path: Option<PathBuf>,
    /// TCP probe timeout; zero disables network probes.
    pub probe_timeout: Duration,
    /// Evaluation instant.
    pub now_unix: u64,
}

impl Default for CollectOptions {
    fn default() -> Self {
        Self {
            release: None,
            archive: None,
            manifest: None,
            bin_dir: None,
            pki_dir: PathBuf::from("/etc/pg/pki"),
            parity_ledger: None,
            schema_current: None,
            schema_min: None,
            schema_max: None,
            backup_proof: None,
            disk_path: None,
            probe_timeout: Duration::from_millis(1_500),
            now_unix: crate::util::now_unix(),
        }
    }
}

/// Collect facts. Never panics and never opens a remote shell.
#[must_use]
pub fn collect(config: &PgctlConfig, options: &CollectOptions) -> PreflightFacts {
    let desired = plan(config);
    let release = options.release.as_ref().map(|identity| {
        release_facts(
            identity,
            options.archive.as_deref(),
            options.manifest.as_deref(),
            options.bin_dir.as_deref(),
        )
    });
    let schema = options.release.as_ref().map(|identity| SchemaFacts {
        current: options.schema_current,
        range: identity.schema_range(options.schema_min, options.schema_max),
    });
    let endpoints = endpoint_facts(config, &desired, options.probe_timeout);
    let tls = tls_facts(config, &desired, &options.pki_dir);
    let parity = options.parity_ledger.as_deref().and_then(|path| {
        load_parity(path)
            .map_err(|error| eprintln!("cutover preflight: {error}"))
            .ok()
    });
    let disk_path = options
        .disk_path
        .clone()
        .or_else(|| {
            std::env::var_os(crate::cutover::STATE_DIR_ENV)
                .map(PathBuf::from)
                .map(|path| path.parent().map(Path::to_path_buf).unwrap_or(path))
        })
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let disk = disk_facts(&disk_path);
    let memory = memory_facts();
    let tools = tool_facts();
    let coexistence = coexistence_facts(config, &desired);
    PreflightFacts {
        release,
        schema,
        endpoints,
        tls,
        parity,
        disk,
        memory,
        backup: options.backup_proof.clone(),
        tools,
        coexistence,
        now_unix: options.now_unix,
    }
}

/// Evaluate facts into a report. Pure.
#[must_use]
pub fn evaluate(
    config: &PgctlConfig,
    facts: PreflightFacts,
    release: Option<&ReleaseIdentity>,
) -> PreflightReport {
    let mut checks = Vec::new();
    if let Some(release) = &facts.release {
        checks.push(check(
            "release.archive",
            if release.archive.is_some() {
                if release.archive_exists && release.archive_sha256_ok {
                    CheckStatus::Pass
                } else {
                    CheckStatus::Fail
                }
            } else {
                CheckStatus::Skip
            },
            true,
            match (
                &release.archive,
                release.archive_exists,
                release.archive_sha256_ok,
            ) {
                (Some(path), true, true) => {
                    format!("{} exists and its SHA-256 matches", path.display())
                }
                (Some(path), true, false) => format!(
                    "{} exists but its SHA-256 does not match the sidecar",
                    path.display()
                ),
                (Some(path), false, _) => format!("{} is missing", path.display()),
                (None, _, _) => {
                    "no archive supplied; the staged release directory must already exist"
                        .to_owned()
                }
            },
        ));
        checks.push(check(
            "release.manifest",
            if release.manifest.is_some() && release.manifest_ok {
                CheckStatus::Pass
            } else if release.manifest.is_some() {
                CheckStatus::Fail
            } else {
                CheckStatus::Warn
            },
            release.manifest.is_some(),
            match &release.manifest {
                Some(path) if release.manifest_ok => {
                    format!(
                        "{} parses, validates and matches the release",
                        path.display()
                    )
                }
                Some(path) => format!(
                    "{} does not validate or does not match the release",
                    path.display()
                ),
                None => {
                    "no manifest supplied; the release identity cannot be re-verified".to_owned()
                }
            },
        ));
        checks.push(check(
            "release.binaries",
            if release.bin_dir.is_none() {
                CheckStatus::Skip
            } else if release.missing_binaries.is_empty() {
                CheckStatus::Pass
            } else {
                CheckStatus::Fail
            },
            true,
            match &release.bin_dir {
                Some(dir) if release.missing_binaries.is_empty() => {
                    format!("every release binary exists in {}", dir.display())
                }
                Some(dir) => format!(
                    "{} is missing: {}",
                    dir.display(),
                    release.missing_binaries.join(", ")
                ),
                None => "no --bin-dir; binaries are checked inside the archive instead".to_owned(),
            },
        ));
    } else {
        checks.push(check(
            "release",
            CheckStatus::Fail,
            true,
            "no release identity: pass --release <archive|manifest|dir> or deploy one first",
        ));
    }

    match &facts.schema {
        Some(schema) => {
            let detail = match (schema.current, schema.range.bounds()) {
                (Some(current), Some((min, max))) if current >= min && current <= max => {
                    format!("schema {current} is inside the release range {min}..={max}")
                }
                (Some(current), Some((min, max))) => {
                    format!("schema {current} is outside the release range {min}..={max}")
                }
                (Some(current), None) => format!(
                    "schema {current} read, but the release declares no range (--schema-min/--schema-max)"
                ),
                (None, Some((min, max))) => format!(
                    "current schema not supplied; the release supports {min}..={max}"
                ),
                (None, None) => "current schema and release range are both unknown".to_owned(),
            };
            let status = match (
                schema.current,
                schema.range.accepts(schema.current.unwrap_or(0)),
            ) {
                (Some(_), Some(true)) => CheckStatus::Pass,
                (Some(_), Some(false)) => CheckStatus::Fail,
                _ => CheckStatus::Warn,
            };
            checks.push(check("schema", status, true, detail));
        }
        None => checks.push(check(
            "schema",
            CheckStatus::Warn,
            true,
            "no release identity, so the schema range cannot be evaluated",
        )),
    }

    for endpoint in &facts.endpoints {
        let status = match endpoint.reachable {
            _ if endpoint.required && endpoint.address.is_empty() => CheckStatus::Fail,
            Some(true) => CheckStatus::Pass,
            Some(false) if endpoint.required => CheckStatus::Fail,
            Some(false) => CheckStatus::Warn,
            None if endpoint.required => CheckStatus::Warn,
            None => CheckStatus::Skip,
        };
        checks.push(check(
            &format!("endpoint.{}", endpoint.name),
            status,
            endpoint.required,
            format!(
                "{}:{} — {}",
                endpoint.address, endpoint.port, endpoint.detail
            ),
        ));
    }

    let tls_status = if !facts.tls.missing.is_empty() {
        CheckStatus::Fail
    } else if facts.tls.required.is_empty() {
        CheckStatus::Skip
    } else {
        CheckStatus::Pass
    };
    checks.push(check(
        "tls",
        tls_status,
        true,
        if facts.tls.required.is_empty() {
            "no Rust service needs a certificate in this topology".to_owned()
        } else if facts.tls.missing.is_empty() {
            format!(
                "{} TLS file(s) present under {}",
                facts.tls.required.len(),
                facts.tls.pki_dir.display()
            )
        } else {
            format!("missing or empty: {}", facts.tls.missing.join(", "))
        },
    ));
    checks.push(check(
        "tls.keys",
        if facts.tls.insecure.is_empty() {
            CheckStatus::Pass
        } else {
            CheckStatus::Warn
        },
        false,
        if facts.tls.insecure.is_empty() {
            "private keys are not group/world readable".to_owned()
        } else {
            format!(
                "keys readable by group/others: {}",
                facts.tls.insecure.join(", ")
            )
        },
    ));
    checks.push(check(
        "tls.crl",
        if facts.tls.crl_present {
            CheckStatus::Pass
        } else {
            CheckStatus::Warn
        },
        false,
        if facts.tls.crl_present {
            "crl.pem is present (revocation can be enforced)".to_owned()
        } else {
            "crl.pem is absent; revocation cannot be enforced until `pgctl pki revoke` writes it"
                .to_owned()
        },
    ));

    match &facts.parity {
        Some(parity) => {
            let blockers = parity.blockers();
            let counts = format!(
                "{} route(s): {} live-rs, {} ported, {} deferred, {} scaffold, {} todo",
                parity.total,
                parity.live_rs,
                parity.ported,
                parity.deferred,
                parity.scaffold,
                parity.todo
            );
            checks.push(check(
                "parity",
                if blockers.is_empty() {
                    CheckStatus::Pass
                } else {
                    CheckStatus::Fail
                },
                true,
                if blockers.is_empty() {
                    counts
                } else {
                    format!(
                        "{counts}: {}",
                        blockers
                            .iter()
                            .map(|blocker| blocker.message.clone())
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                },
            ));
            if parity.deferred > 0 {
                checks.push(check(
                    "parity.deferred",
                    CheckStatus::Warn,
                    false,
                    format!(
                        "{} route(s) deliberately answer a documented 501; review the notes before switching",
                        parity.deferred
                    ),
                ));
            }
        }
        // The TS→Rust parity ledger was archived with the TypeScript backend (tag
        // `ts-backend-final`); after the retirement there is nothing left to compare against, so a
        // missing ledger is informational. A ledger that is passed is still enforced above.
        None => checks.push(check(
            "parity",
            CheckStatus::Warn,
            false,
            "no parity ledger: the TypeScript backend is retired (tag ts-backend-final); pass --parity-ledger <status.json> to check an archived ledger",
        )),
    }

    if let Some(disk) = &facts.disk {
        let status = if disk.free_bytes < MIN_DISK_FREE_BYTES {
            CheckStatus::Fail
        } else if disk.free_bytes < WARN_DISK_FREE_BYTES {
            CheckStatus::Warn
        } else {
            CheckStatus::Pass
        };
        checks.push(check(
            "disk",
            status,
            true,
            format!(
                "{}: {} MiB free of {} MiB",
                disk.path.display(),
                disk.free_bytes / (1024 * 1024),
                disk.total_bytes / (1024 * 1024)
            ),
        ));
    } else {
        checks.push(check(
            "disk",
            CheckStatus::Warn,
            true,
            "df could not read the filesystem; check free space manually",
        ));
    }
    if let Some(memory) = &facts.memory {
        let status = if memory.available_mib < MIN_MEMORY_MIB {
            CheckStatus::Fail
        } else if memory.available_mib < WARN_MEMORY_MIB {
            CheckStatus::Warn
        } else {
            CheckStatus::Pass
        };
        checks.push(check(
            "memory",
            status,
            true,
            format!(
                "{} MiB available of {} MiB",
                memory.available_mib, memory.total_mib
            ),
        ));
    } else {
        checks.push(check(
            "memory",
            CheckStatus::Warn,
            true,
            "/proc/meminfo is unavailable; check memory manually",
        ));
    }

    match &facts.backup {
        Some(proof) => {
            let age = proof.age_seconds(facts.now_unix);
            let status = if !proof.ok || age > MAX_BACKUP_AGE_SECONDS {
                CheckStatus::Fail
            } else {
                CheckStatus::Pass
            };
            checks.push(check(
                "backup",
                status,
                true,
                format!(
                    "run {} ({}) finished {} s ago; {}",
                    proof.run_id,
                    if proof.kind.is_empty() { "kind unknown" } else { &proof.kind },
                    age,
                    if proof.ok { "PASSED" } else { "FAILED" }
                ),
            ));
        }
        None => checks.push(check(
            "backup",
            CheckStatus::Warn,
            false,
            "no --backup-proof supplied; `cutover apply` refuses to start the backup step without one",
        )),
    }

    for tool in &facts.tools {
        checks.push(check(
            &format!("tool.{}", tool.name),
            if tool.present {
                CheckStatus::Pass
            } else if tool.required {
                CheckStatus::Fail
            } else {
                CheckStatus::Warn
            },
            tool.required,
            if tool.present {
                format!("{} is on PATH", tool.name)
            } else {
                format!("{} is not on PATH", tool.name)
            },
        ));
    }

    let coexistence = &facts.coexistence;
    checks.push(check(
        "coexistence.core",
        if coexistence.core_impl == "rs" || coexistence.core_impl == "both" {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        true,
        format!(
            "services.core.impl = {} ({} Rust, {} TypeScript core services)",
            coexistence.core_impl,
            coexistence.rust_core_services.len(),
            coexistence.ts_core_services.len()
        ),
    ));
    checks.push(check(
        "coexistence.edges",
        if coexistence.edge_impl == "rs" {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        true,
        format!(
            "services.edges.impl = {} ({} Rust edge service(s)); DEV-033 requires Rust edges to consume the route table",
            coexistence.edge_impl,
            coexistence.rust_edge_services.len()
        ),
    ));
    checks.push(check(
        "coexistence.workers",
        if coexistence.workers_conflict.is_empty() {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        true,
        if coexistence.workers_conflict.is_empty() {
            "no worker is configured in both implementations without an advisory lock".to_owned()
        } else {
            format!(
                "workers owned twice without a lock: {}",
                coexistence.workers_conflict.join(", ")
            )
        },
    ));

    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    for check in &checks {
        match check.status {
            CheckStatus::Fail => blockers.push(format!("{}: {}", check.id, check.detail)),
            CheckStatus::Warn => warnings.push(format!("{}: {}", check.id, check.detail)),
            CheckStatus::Pass | CheckStatus::Skip => {}
        }
    }
    PreflightReport {
        schema: crate::cutover::CUTOVER_SCHEMA,
        ok: blockers.is_empty(),
        generated_at_unix: facts.now_unix,
        deployment: config.deployment.name.clone(),
        environment: config.deployment.environment.as_str().to_owned(),
        release: release
            .cloned()
            .or_else(|| facts.release.as_ref().map(|facts| facts.identity.clone())),
        checks,
        parity: facts.parity.clone(),
        blockers,
        warnings,
        facts,
    }
}

fn check(
    id: &str,
    status: CheckStatus,
    required: bool,
    detail: impl Into<String>,
) -> PreflightCheck {
    PreflightCheck {
        id: id.to_owned(),
        status,
        required,
        detail: detail.into(),
    }
}

fn impl_label(kind: ImplKind) -> String {
    match kind {
        ImplKind::Ts => "ts".to_owned(),
        ImplKind::Rs => "rs".to_owned(),
        ImplKind::Both => "both".to_owned(),
    }
}

fn release_facts(
    identity: &ReleaseIdentity,
    archive: Option<&Path>,
    manifest: Option<&Path>,
    bin_dir: Option<&Path>,
) -> ReleaseFacts {
    let archive_exists = archive.is_some_and(Path::is_file);
    let mut archive_sha256_ok = true;
    if let Some(path) = archive {
        if archive_exists {
            let expected = std::fs::read_to_string(format!("{}.sha256", path.display()))
                .ok()
                .and_then(|text| text.split_whitespace().next().map(str::to_owned));
            let actual = identity
                .archive_sha256
                .clone()
                .or_else(|| crate::util::sha256_file(path).ok());
            if let (Some(expected), Some(actual)) = (expected, actual) {
                archive_sha256_ok = expected == actual;
            }
        } else {
            archive_sha256_ok = false;
        }
    }
    let mut manifest_ok = false;
    if let Some(path) = manifest {
        if let Ok(loaded) = crate::release::load_manifest(path) {
            manifest_ok = crate::release::manifest::validate_manifest(&loaded).is_ok()
                && loaded.version == identity.version
                && loaded.commit == identity.commit;
        }
    }
    let missing_binaries = bin_dir
        .map(|dir| {
            crate::release::build::RELEASE_BINARIES
                .iter()
                .filter(|name| !is_executable(&dir.join(*name)))
                .map(|name| (*name).to_owned())
                .collect()
        })
        .unwrap_or_default();
    ReleaseFacts {
        identity: identity.clone(),
        archive: archive.map(Path::to_path_buf),
        manifest: manifest.map(Path::to_path_buf),
        archive_exists,
        archive_sha256_ok,
        manifest_ok,
        bin_dir: bin_dir.map(Path::to_path_buf),
        missing_binaries,
    }
}

fn is_executable(path: &Path) -> bool {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(_) => return false,
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    true
}

fn endpoint_facts(
    config: &PgctlConfig,
    desired: &pg_deploy_plan::Plan,
    timeout: Duration,
) -> Vec<EndpointFact> {
    let mut endpoints = Vec::new();
    let postgres_host = config
        .database
        .host
        .clone()
        .or_else(|| first_role_address(config, Role::PgPrimary))
        .or_else(|| first_role_address(config, Role::Db));
    endpoints.push(endpoint(
        "postgres",
        postgres_host,
        config.database.port,
        config.database.is_managed() || config.database.url.is_none(),
        timeout,
    ));
    if config.database.pgbouncer {
        endpoints.push(endpoint(
            "pgbouncer",
            config
                .database
                .host
                .clone()
                .or_else(|| first_role_address(config, Role::Pgbouncer)),
            config.database.pgbouncer_port,
            true,
            timeout,
        ));
    }
    if config.redis.enabled {
        endpoints.push(endpoint(
            "redis",
            config
                .redis
                .host
                .clone()
                .or_else(|| first_role_address(config, Role::Redis)),
            config.redis.port,
            true,
            timeout,
        ));
    }
    if config.backup_active() {
        endpoints.push(endpoint(
            "backup",
            first_role_address(config, Role::Backup)
                .or_else(|| first_role_address(config, Role::Core)),
            config.services.backup.port,
            true,
            timeout,
        ));
    }
    if config.object_storage_active() {
        endpoints.push(endpoint(
            "object-storage",
            first_role_address(config, Role::ObjectStorage)
                .or_else(|| first_role_address(config, Role::Core)),
            config.services.object_storage.port,
            true,
            timeout,
        ));
    }
    if let Some(core) = desired
        .services
        .iter()
        .find(|service| service.impl_ == ImplKind::Rs && service.name.starts_with("pg-core-back"))
    {
        let address = desired
            .host(&core.host)
            .map(|host| host.peer_address().to_owned())
            .unwrap_or_else(|| core.host.clone());
        endpoints.push(endpoint("core-rs", Some(address), core.port, true, timeout));
    }
    endpoints
}

fn endpoint(
    name: &str,
    address: Option<String>,
    port: u16,
    required: bool,
    timeout: Duration,
) -> EndpointFact {
    let Some(address) = address.filter(|value| !value.trim().is_empty()) else {
        return EndpointFact {
            name: name.to_owned(),
            address: String::new(),
            port,
            required,
            reachable: None,
            detail: "no host configured".to_owned(),
        };
    };
    let (reachable, detail) = if timeout.is_zero() {
        (None, "not probed (timeout 0)".to_owned())
    } else {
        match crate::commands_local::probe_listener(&address, port, timeout) {
            Ok(()) => (Some(true), "reachable".to_owned()),
            Err(error) => (Some(false), error),
        }
    };
    EndpointFact {
        name: name.to_owned(),
        address,
        port,
        required,
        reachable,
        detail,
    }
}

fn first_role_address(config: &PgctlConfig, role: Role) -> Option<String> {
    config
        .hosts
        .iter()
        .find(|host| host.has_role(role))
        .map(|host| host.peer_address().to_owned())
}

fn tls_facts(config: &PgctlConfig, desired: &pg_deploy_plan::Plan, pki_dir: &Path) -> TlsFacts {
    let mut required = Vec::new();
    let mut seen = BTreeSet::new();
    for service in &desired.services {
        if service.impl_ != ImplKind::Rs || is_provisioner_managed(&service.name) {
            continue;
        }
        for credential in credentials_for_config(config, &service.name) {
            let file = credential
                .path
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned();
            // Only PKI material lives in `tls.pki_dir`; a secret-file credential (KMS key,
            // backup key, S3 key) is a store value, not a certificate.
            if !(file.ends_with(".crt") || file.ends_with(".key") || file.ends_with(".pem")) {
                continue;
            }
            if file.is_empty() || !seen.insert(file.clone()) {
                continue;
            }
            required.push(TlsFile {
                service: service.name.clone(),
                path: pki_dir.join(&file),
                file,
            });
        }
    }
    let mut missing = Vec::new();
    let mut insecure = Vec::new();
    for file in &required {
        match std::fs::metadata(&file.path) {
            Ok(metadata) if metadata.is_file() && metadata.len() > 0 => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if file.file.ends_with(".key") && metadata.permissions().mode() & 0o077 != 0 {
                        insecure.push(file.file.clone());
                    }
                }
            }
            _ => missing.push(file.file.clone()),
        }
    }
    TlsFacts {
        pki_dir: pki_dir.to_path_buf(),
        required,
        missing,
        insecure,
        crl_present: pki_dir.join("crl.pem").is_file(),
    }
}

fn coexistence_facts(config: &PgctlConfig, desired: &pg_deploy_plan::Plan) -> CoexistenceFacts {
    let mut rust_core_services = Vec::new();
    let mut ts_core_services = Vec::new();
    let mut rust_edge_services = Vec::new();
    for service in &desired.services {
        let core =
            service.name.starts_with("pg-core-back") || service.name.starts_with("pg-core-sandbox");
        let edge = service.name.starts_with("pg-admin-back")
            || service.name.starts_with("pg-merchant-back")
            || service.name.starts_with("pg-checkout-back");
        match service.impl_ {
            ImplKind::Rs if core => rust_core_services.push(service.name.clone()),
            ImplKind::Ts if core => ts_core_services.push(service.name.clone()),
            ImplKind::Rs if edge => rust_edge_services.push(service.name.clone()),
            _ => {}
        }
    }
    CoexistenceFacts {
        core_impl: impl_label(config.services.core.implementation),
        edge_impl: impl_label(config.services.edges.implementation),
        rust_core_services,
        ts_core_services,
        rust_edge_services,
        workers_conflict: Vec::new(),
    }
}

fn tool_facts() -> Vec<ToolFact> {
    [
        ("curl", true),
        ("tar", true),
        ("zstd", false),
        ("psql", false),
        ("systemctl", false),
    ]
    .iter()
    .map(|(name, required)| ToolFact {
        name: (*name).to_owned(),
        present: command_available(name),
        required: *required,
    })
    .collect()
}

fn command_available(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    for directory in std::env::split_paths(&path) {
        if is_executable(&directory.join(name)) {
            return true;
        }
    }
    false
}

fn disk_facts(path: &Path) -> Option<DiskFacts> {
    let output = Command::new("df").arg("-Pk").arg(path).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().nth(1)?;
    let cells: Vec<&str> = line.split_whitespace().collect();
    if cells.len() < 4 {
        return None;
    }
    let total_kb = cells[1].parse::<u64>().ok()?;
    let free_kb = cells[3].parse::<u64>().ok()?;
    Some(DiskFacts {
        path: path.to_path_buf(),
        free_bytes: free_kb.saturating_mul(1024),
        total_bytes: total_kb.saturating_mul(1024),
    })
}

fn memory_facts() -> Option<MemoryFacts> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb = None;
    let mut available_kb = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<u64>().ok());
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            available_kb = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<u64>().ok());
        }
    }
    Some(MemoryFacts {
        available_mib: available_kb?.saturating_div(1024),
        total_mib: total_kb?.saturating_div(1024),
    })
}

/// Load the parity ledger: `status.json` (preferred) or the generated `PARITY.md` summary.
pub fn load_parity(path: &Path) -> Result<ParitySummary, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if text.trim_start().starts_with('{') {
        parse_parity_json(&text, path)
    } else {
        parse_parity_markdown(&text, path)
    }
}

fn parse_parity_json(text: &str, path: &Path) -> Result<ParitySummary, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("{}: {error}", path.display()))?;
    let statuses = value
        .get("statuses")
        .and_then(serde_json::Value::as_object)
        .or_else(|| {
            value.as_object().filter(|object| {
                !object.is_empty()
                    && object
                        .values()
                        .all(|value| value.as_str().is_some_and(is_known_status))
            })
        })
        .ok_or_else(|| {
            format!(
                "{}: expected {{\"statuses\": {{...}}}} from backend-rs/tools/parity/status.json",
                path.display()
            )
        })?;
    let mut summary = ParitySummary {
        source: path.display().to_string(),
        total: 0,
        live_rs: 0,
        ported: 0,
        scaffold: 0,
        deferred: 0,
        todo: 0,
    };
    for status in statuses.values() {
        let Some(status) = status.as_str() else {
            return Err(format!("{}: a status is not a string", path.display()));
        };
        if !is_known_status(status) {
            return Err(format!("{}: unknown status '{status}'", path.display()));
        }
        summary.total += 1;
        match status {
            "live-rs" => summary.live_rs += 1,
            "ported" => summary.ported += 1,
            "scaffold" => summary.scaffold += 1,
            "deferred" => summary.deferred += 1,
            "todo" => summary.todo += 1,
            _ => {}
        }
    }
    Ok(summary)
}

fn parse_parity_markdown(text: &str, path: &Path) -> Result<ParitySummary, String> {
    let mut summary = ParitySummary {
        source: path.display().to_string(),
        total: 0,
        live_rs: 0,
        ported: 0,
        scaffold: 0,
        deferred: 0,
        todo: 0,
    };
    let mut found = false;
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if cells.len() < 4 {
            continue;
        }
        let key = cells[1].trim_matches('`').trim_matches('*').trim();
        let value = cells[2].trim_matches('`').trim_matches('*').trim();
        if key == "total" {
            if let Ok(total) = value.parse::<u32>() {
                summary.total = total;
                found = true;
            }
            continue;
        }
        let status = key.trim_matches('`');
        if is_known_status(status) {
            if let Ok(count) = value.parse::<u32>() {
                found = true;
                match status {
                    "live-rs" => summary.live_rs = count,
                    "ported" => summary.ported = count,
                    "scaffold" => summary.scaffold = count,
                    "deferred" => summary.deferred = count,
                    "todo" => summary.todo = count,
                    _ => {}
                }
            }
        }
    }
    if !found {
        return Err(format!(
            "{}: no parity summary rows found (expected the generated PARITY.md table)",
            path.display()
        ));
    }
    if summary.total == 0 {
        summary.total =
            summary.live_rs + summary.ported + summary.scaffold + summary.deferred + summary.todo;
    }
    Ok(summary)
}

fn is_known_status(status: &str) -> bool {
    matches!(
        status,
        "live-rs" | "ported" | "scaffold" | "deferred" | "todo"
    )
}

/// Find `backend-rs/tools/parity/status.json` from `start` (and its ancestors).
#[must_use]
pub fn discover_parity_ledger(start: &Path) -> Option<PathBuf> {
    let mut current = Some(start);
    for _ in 0..6 {
        let Some(directory) = current else {
            break;
        };
        for candidate in [
            "backend-rs/tools/parity/status.json",
            "tools/parity/status.json",
        ] {
            let path = directory.join(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
        current = directory.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Environment, Host};

    fn host(name: &str, role: Role, ip: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: ip.to_owned(),
            roles: vec![role],
            private_ip: ip.to_owned(),
            ..Host::default()
        }
    }

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("core-1", Role::Core, "10.0.0.11"),
            host("admin-1", Role::Admin, "10.0.0.30"),
            host("merchant-1", Role::Merchant, "10.0.0.40"),
            host("checkout-1", Role::Checkout, "10.0.0.50"),
        ];
        config.services.core.implementation = ImplKind::Both;
        config.services.edges.implementation = ImplKind::Rs;
        config
    }

    fn release() -> ReleaseIdentity {
        ReleaseIdentity::new("2026.11.29", "abc1234", Some(46), Some(47))
    }

    fn passing_facts() -> PreflightFacts {
        let required = vec![TlsFile {
            service: "pg-core-back".to_owned(),
            file: "core-back.crt".to_owned(),
            path: PathBuf::from("/pki/core-back.crt"),
        }];
        PreflightFacts {
            release: Some(ReleaseFacts {
                identity: release(),
                archive: Some(PathBuf::from("/releases/pg-release.tar.zst")),
                manifest: Some(PathBuf::from("/releases/manifest.json")),
                archive_exists: true,
                archive_sha256_ok: true,
                manifest_ok: true,
                bin_dir: None,
                missing_binaries: Vec::new(),
            }),
            schema: Some(SchemaFacts {
                current: Some(46),
                range: release().schema_range(None, None),
            }),
            endpoints: vec![EndpointFact {
                name: "postgres".to_owned(),
                address: "10.0.0.21".to_owned(),
                port: 5432,
                required: true,
                reachable: Some(true),
                detail: "reachable".to_owned(),
            }],
            tls: TlsFacts {
                pki_dir: PathBuf::from("/pki"),
                required,
                missing: Vec::new(),
                insecure: Vec::new(),
                crl_present: true,
            },
            parity: Some(ParitySummary {
                source: "status.json".to_owned(),
                total: 1152,
                live_rs: 0,
                ported: 1150,
                scaffold: 0,
                deferred: 2,
                todo: 0,
            }),
            disk: Some(DiskFacts {
                path: PathBuf::from("/"),
                free_bytes: 10 * 1024 * 1024 * 1024,
                total_bytes: 100 * 1024 * 1024 * 1024,
            }),
            memory: Some(MemoryFacts {
                available_mib: 4096,
                total_mib: 16384,
            }),
            backup: Some(BackupProof {
                run_id: "run-1".to_owned(),
                kind: "full".to_owned(),
                completed_at_unix: 1_000,
                ok: true,
                schema_version: Some(46),
            }),
            tools: vec![ToolFact {
                name: "curl".to_owned(),
                present: true,
                required: true,
            }],
            coexistence: CoexistenceFacts {
                core_impl: "both".to_owned(),
                edge_impl: "rs".to_owned(),
                rust_core_services: vec!["pg-core-back-rs".to_owned()],
                ts_core_services: vec!["pg-core-back".to_owned()],
                rust_edge_services: vec!["pg-admin-back".to_owned()],
                workers_conflict: Vec::new(),
            },
            now_unix: 2_000,
        }
    }

    #[test]
    fn a_complete_preflight_passes() {
        let report = evaluate(&config(), passing_facts(), Some(&release()));
        assert!(report.ok, "{:?}", report.blockers);
        assert!(report
            .checks
            .iter()
            .any(|check| check.id == "parity" && check.status == CheckStatus::Pass));
    }

    #[test]
    fn a_schema_outside_the_range_blocks() {
        let mut facts = passing_facts();
        facts.schema = Some(SchemaFacts {
            current: Some(50),
            range: release().schema_range(None, None),
        });
        let report = evaluate(&config(), facts, Some(&release()));
        assert!(!report.ok);
        assert!(report
            .blockers
            .iter()
            .any(|blocker| blocker.contains("outside the release range")));
    }

    #[test]
    fn a_todo_ledger_blocks_and_a_deferred_route_only_warns() {
        let mut facts = passing_facts();
        if let Some(parity) = &mut facts.parity {
            parity.todo = 3;
        }
        let report = evaluate(&config(), facts, Some(&release()));
        assert!(!report.ok);
        assert!(report
            .blockers
            .iter()
            .any(|blocker| blocker.contains("PARITY_TODO") || blocker.contains("still `todo`")));

        let mut facts = passing_facts();
        if let Some(parity) = &mut facts.parity {
            parity.deferred = 4;
        }
        let report = evaluate(&config(), facts, Some(&release()));
        assert!(report.ok);
        assert!(report
            .warnings
            .iter()
            .any(|warning| warning.contains("deferred") || warning.contains("501")));
    }

    #[test]
    fn missing_tls_and_unreachable_endpoints_block() {
        let mut facts = passing_facts();
        facts.tls.missing = vec!["core-back.crt".to_owned()];
        facts.endpoints[0].reachable = Some(false);
        let report = evaluate(&config(), facts, Some(&release()));
        assert!(!report.ok);
        assert!(report.blockers.iter().any(|line| line.contains("tls")));
        assert!(report
            .blockers
            .iter()
            .any(|line| line.contains("endpoint.postgres")));
    }

    #[test]
    fn a_stale_backup_and_missing_binary_block() {
        let mut facts = passing_facts();
        facts.now_unix = 200_000;
        if let Some(backup) = &mut facts.backup {
            backup.completed_at_unix = 0;
        }
        if let Some(release) = &mut facts.release {
            release.bin_dir = Some(PathBuf::from("/build"));
            release.missing_binaries = vec!["core-rs".to_owned()];
        }
        let report = evaluate(&config(), facts, Some(&release()));
        assert!(!report.ok);
        assert!(report.blockers.iter().any(|line| line.contains("backup")));
        assert!(report
            .blockers
            .iter()
            .any(|line| line.contains("release.binaries")));
    }

    #[test]
    fn a_missing_parity_ledger_only_warns_after_the_ts_retirement() {
        let mut facts = passing_facts();
        facts.parity = None;
        let report = evaluate(&config(), facts, Some(&release()));
        assert!(!report.blockers.iter().any(|line| line.contains("parity")));
        assert!(report
            .checks
            .iter()
            .any(|check| check.id == "parity" && check.status == CheckStatus::Warn));
    }

    #[test]
    fn json_and_markdown_ledgers_parse() {
        let dir = tempfile::tempdir().expect("tempdir");
        let json = dir.path().join("status.json");
        std::fs::write(
            &json,
            r#"{"version":1,"statuses":{"core GET /a":"ported","core GET /b":"deferred","admin POST /c":"todo"}}"#,
        )
        .expect("write");
        let summary = load_parity(&json).expect("json");
        assert_eq!(summary.total, 3);
        assert_eq!(summary.ported, 1);
        assert_eq!(summary.deferred, 1);
        assert_eq!(summary.todo, 1);

        let markdown = dir.path().join("PARITY.md");
        std::fs::write(
            &markdown,
            "| Status | Routes |\n| :--- | ---: |\n| `live-rs` | 5 |\n| `todo` | 0 |\n| **total** | **5** |\n",
        )
        .expect("write");
        let summary = load_parity(&markdown).expect("markdown");
        assert_eq!(summary.live_rs, 5);
        assert_eq!(summary.todo, 0);
        assert_eq!(summary.total, 5);
    }

    #[test]
    fn collect_reads_the_filesystem_without_network() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        for name in crate::release::build::RELEASE_BINARIES {
            let path = bin.join(name);
            std::fs::write(&path, "fixture").expect("binary");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("mode");
            }
        }
        let parity = dir.path().join("status.json");
        std::fs::write(&parity, r#"{"statuses":{"core GET /":"ported"}}"#).expect("parity");
        let pki = dir.path().join("pki");
        std::fs::create_dir_all(&pki).expect("pki");
        let options = CollectOptions {
            release: Some(release()),
            archive: None,
            manifest: None,
            bin_dir: Some(bin),
            pki_dir: pki.clone(),
            parity_ledger: Some(parity),
            schema_current: Some(46),
            schema_min: None,
            schema_max: None,
            backup_proof: None,
            disk_path: Some(dir.path().to_path_buf()),
            probe_timeout: Duration::ZERO,
            now_unix: 2_000,
        };
        let facts = collect(&config(), &options);
        let report = evaluate(&config(), facts, Some(&release()));
        // TLS is missing in this fixture, so the report fails for that reason only; every other
        // local read (binaries, parity, schema, disk) worked.
        assert!(report
            .blockers
            .iter()
            .any(|line| line.contains("missing or empty")));
        assert!(!report
            .blockers
            .iter()
            .any(|line| line.contains("release.binaries")));
        assert!(report
            .checks
            .iter()
            .any(|check| check.id == "parity" && check.status == CheckStatus::Pass));
    }
}
