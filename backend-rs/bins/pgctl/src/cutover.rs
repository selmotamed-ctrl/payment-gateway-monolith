//! D6 cutover: move traffic from the TypeScript core/edges to the Rust release — **historical**.
//!
//! The cutover has been completed and the TypeScript stack retired; this module is kept so
//! recorded cutover state stays readable and a historical cutover can be replayed behind
//! `PGCTL_ALLOW_RETIRED_CUTOVER=1` (see `commands_cutover::retired_gate`). The TS-only parts
//! (PM2 worker disable/restore, the TS route-table rollback) are not used by any Rust-to-Rust
//! release path; those go through `pgctl deploy`/`pgctl rollback`.
//!
//! This module is the executable half of chapter 8 §6 ("Coexistence and cutover") and chapter 7
//! §10/§12. It is deliberately split into four pure-ish layers so an operator can inspect every
//! decision before a host is touched:
//!
//! - [`preflight`] gathers facts (release identity and archives, binaries, database schema, TLS
//!   material, the parity ledger, endpoints, disk/memory) and turns them into a report with
//!   explicit blockers;
//! - [`plan`] renders the ordered, idempotent step list from `pgctl.toml` plus the release and the
//!   parity gate. The plan carries its own fingerprint so a resumed run can prove it is applying
//!   the plan the operator approved;
//! - [`state`] persists the resumable cutover record under `/var/lib/pgctl/cutover/` (or
//!   `$PGCTL_CUTOVER_DIR`, or the XDG state directory);
//! - [`exec`] applies the plan through the D1 SSH runner and rolls back on failure.
//!
//! Coexistence follows **DEV-033**: the TypeScript core keeps 4000/4005, the Rust core listens on
//! 4010/4015, and the edges keep one listener whose upstream pool is selected by the route table.
//! A cutover therefore needs Rust edges already deployed (`services.edges.impl = "rs"`); the plan
//! refuses to pretend that a TypeScript edge can honour a Rust route table.
//!
//! Worker safety: singleton workers are cluster-wide advisory locks in both implementations
//! (`hashtextextended('worker:' || name, 0)`), so an overlap cannot double-process them; queue
//! workers use `SKIP LOCKED`. The plan still disables the TypeScript worker set before the switch
//! (`WORKER_DISABLED`, P0-T03) and verifies the Rust `/health.workers` view before marking live.

#![forbid(unsafe_code)]
#![allow(unused_imports)]
// `pgctl` is a binary crate and this module is wired by the coordinator; until then every item is
// unreferenced. Keep the same allowance the SSH module uses rather than deleting the public API.
#![allow(dead_code)]

pub mod exec;
pub mod plan;
pub mod preflight;
pub mod state;

use serde::{Deserialize, Serialize};

pub use exec::{
    apply, rollback, ApplyContext, ApplyOptions, ApplyReport, CommandResult, CutoverTransport,
    HealthResponse, ProbeTarget, RollbackReport, SshTransport,
};
pub use plan::{
    build_plan, CutoverPlan, CutoverService, CutoverStep, PlanOptions, SwitchTarget, TrafficSwitch,
};
pub use preflight::{
    collect, evaluate, load_parity, CheckStatus, CollectOptions, PreflightCheck, PreflightFacts,
    PreflightReport,
};
pub use state::{
    CutoverEvent, CutoverPhase, CutoverState, CutoverStepState, RollbackRecord, StepStatus,
};

/// Schema of the cutover plan document.
pub const CUTOVER_SCHEMA: u32 = 1;

/// Default state directory (task contract: `/var/lib/pgctl/cutover/`).
pub const DEFAULT_STATE_DIR: &str = "/var/lib/pgctl/cutover";

/// Overrides [`DEFAULT_STATE_DIR`] without a flag.
pub const STATE_DIR_ENV: &str = "PGCTL_CUTOVER_DIR";

/// File name inside the state directory.
pub const STATE_FILE: &str = "cutover.json";

/// Immutable release root on every host (chapter 7 §10).
pub const RELEASE_ROOT: &str = "/opt/pg/releases";

/// Symlink the units point at (never an absolute release path).
pub const CURRENT_LINK: &str = "/opt/pg/current";

/// The Rust core coexistence listeners are fixed by the deploy plan and DEV-033.
pub const RS_LIVE_PORT: u16 = pg_deploy_config::CORE_RS_COEXIST_PORT;
/// The Rust sandbox coexistence listener.
pub const RS_SANDBOX_PORT: u16 = pg_deploy_config::CORE_RS_COEXIST_SANDBOX_PORT;

/// A canary edge validates the Rust binary on a side port; it never joins nginx.
pub const CANARY_EDGE_PORT_OFFSET: u16 = 10;

/// The coexistence rule this module implements, quoted in plans and reports.
pub const COEXISTENCE_RULE: &str =
    "DEV-033: TS core 4000/4005 beside Rust core 4010/4015; edges keep one listener and switch \
     through the route-table pools (no duplicate edge processes).";

/// The side port of a canary edge (`production + 10`, never the production listener).
#[must_use]
pub fn canary_edge_port(production: u16) -> u16 {
    production
        .checked_add(CANARY_EDGE_PORT_OFFSET)
        .unwrap_or(production)
}

/// The release identity of a cutover, independent of where it was discovered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseIdentity {
    /// Release version (`CARGO_PKG_VERSION` or `--version` at build time).
    pub version: String,
    /// Git commit (short).
    pub commit: String,
    /// `version-commit`, matching the release directory and archive name.
    pub release_id: String,
    /// Minimum database schema the release can run against, when it declares one.
    #[serde(default)]
    pub schema_min: Option<u32>,
    /// Maximum database schema the release can run against, when it declares one.
    #[serde(default)]
    pub schema_max: Option<u32>,
    /// SHA-256 of the release archive, when the archive is available locally.
    #[serde(default)]
    pub archive_sha256: Option<String>,
}

impl ReleaseIdentity {
    /// Build from a manifest-shaped version/commit and optional schema bounds.
    #[must_use]
    pub fn new(
        version: impl Into<String>,
        commit: impl Into<String>,
        schema_min: Option<u32>,
        schema_max: Option<u32>,
    ) -> Self {
        let version = version.into();
        let commit = commit.into();
        let release_id = format!(
            "{}-{}",
            crate::util::sanitize_component(&version),
            crate::util::sanitize_component(&commit)
        );
        Self {
            version,
            commit,
            release_id,
            schema_min,
            schema_max,
            archive_sha256: None,
        }
    }

    /// Schema range, with CLI overrides taking precedence over the manifest.
    #[must_use]
    pub fn schema_range(&self, min: Option<u32>, max: Option<u32>) -> SchemaRange {
        let min = min.or(self.schema_min);
        let max = max.or(self.schema_max);
        SchemaRange {
            min,
            max,
            known: min.is_some() && max.is_some(),
        }
    }
}

/// Database schema compatibility window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaRange {
    /// Lowest supported schema (inclusive).
    pub min: Option<u32>,
    /// Highest supported schema (inclusive).
    pub max: Option<u32>,
    /// True when both bounds are known.
    pub known: bool,
}

impl SchemaRange {
    /// The range `[min, max]`, when both bounds exist.
    #[must_use]
    pub fn bounds(&self) -> Option<(u32, u32)> {
        match (self.min, self.max) {
            (Some(min), Some(max)) => Some((min, max)),
            _ => None,
        }
    }

    /// Check a schema version.
    #[must_use]
    pub fn accepts(&self, current: u32) -> Option<bool> {
        self.bounds()
            .map(|(min, max)| current >= min && current <= max)
    }
}

/// Per-status counts of the generated route parity ledger (`tools/parity/status.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParitySummary {
    /// Ledger file the counts came from.
    pub source: String,
    /// Total routes in the ledger.
    pub total: u32,
    /// Routes served by Rust in a deployed release.
    pub live_rs: u32,
    /// Routes mounted and tested, not yet proven live.
    pub ported: u32,
    /// Health/config stubs only.
    pub scaffold: u32,
    /// Mounted but deliberately answering a documented 501.
    pub deferred: u32,
    /// Not ported at all.
    pub todo: u32,
}

impl ParitySummary {
    /// The gate: no `todo` and no `scaffold`; `deferred` is a warning.
    #[must_use]
    pub fn blockers(&self) -> Vec<PlanBlocker> {
        let mut blockers = Vec::new();
        if self.todo > 0 {
            blockers.push(PlanBlocker {
                code: "PARITY_TODO".to_owned(),
                message: format!(
                    "{} route(s) in {} are still `todo`; a cutover would answer 501",
                    self.todo, self.source
                ),
            });
        }
        if self.scaffold > 0 {
            blockers.push(PlanBlocker {
                code: "PARITY_SCAFFOLD".to_owned(),
                message: format!(
                    "{} route(s) in {} are only `scaffold`; port them before traffic moves",
                    self.scaffold, self.source
                ),
            });
        }
        blockers
    }

    /// True when the ledger allows a cutover.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.blockers().is_empty()
    }
}

/// A blocker the plan or the preflight refuses to hide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanBlocker {
    /// Stable code (`PARITY_TODO`, `RS_CORE_NOT_PLANNED`, ...).
    pub code: String,
    /// Operator-facing explanation.
    pub message: String,
}

/// Proof that a backup completed before the cutover.
///
/// The daemon's run report (or `pgctl backup trigger` output) can be saved as JSON with these
/// fields. The cutover never starts without a recent, successful proof.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupProof {
    /// Daemon run id.
    pub run_id: String,
    /// `full`, `incremental` or `pre-migration`.
    #[serde(default)]
    pub kind: String,
    /// When the backup finished (Unix seconds).
    pub completed_at_unix: u64,
    /// The run's outcome (`true` only for PASSED/OK).
    pub ok: bool,
    /// Schema version the backup was taken at, when the report carries it.
    #[serde(default)]
    pub schema_version: Option<u32>,
}

impl BackupProof {
    /// Load a proof file (`pgctl cutover ... --backup-proof <PATH>`).
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// Age in seconds at `now`, saturating when the clock is behind.
    #[must_use]
    pub fn age_seconds(&self, now: u64) -> u64 {
        now.saturating_sub(self.completed_at_unix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_ids_are_sanitized_and_stable() {
        let release = ReleaseIdentity::new("2026.11.29", "abc1234", Some(46), Some(47));
        assert_eq!(release.release_id, "2026.11.29-abc1234");
        let range = release.schema_range(None, None);
        assert!(range.known);
        assert_eq!(range.bounds(), Some((46, 47)));
        assert_eq!(range.accepts(46), Some(true));
        assert_eq!(range.accepts(48), Some(false));
        let overridden = release.schema_range(Some(1), Some(99));
        assert_eq!(overridden.bounds(), Some((1, 99)));
    }

    #[test]
    fn the_parity_gate_rejects_todo_and_scaffold() {
        let mut parity = ParitySummary {
            source: "ledger".to_owned(),
            total: 10,
            live_rs: 8,
            ported: 2,
            scaffold: 0,
            deferred: 0,
            todo: 0,
        };
        assert!(parity.passed());
        parity.todo = 1;
        assert!(!parity.passed());
        assert_eq!(parity.blockers()[0].code, "PARITY_TODO");
        parity.todo = 0;
        parity.scaffold = 1;
        assert_eq!(parity.blockers()[0].code, "PARITY_SCAFFOLD");
    }

    #[test]
    fn canary_ports_never_overflow() {
        assert_eq!(canary_edge_port(4101), 4111);
        assert_eq!(canary_edge_port(u16::MAX), u16::MAX);
    }

    #[test]
    fn backup_age_saturates() {
        let proof = BackupProof {
            run_id: "run".to_owned(),
            kind: "full".to_owned(),
            completed_at_unix: 100,
            ok: true,
            schema_version: None,
        };
        assert_eq!(proof.age_seconds(160), 60);
        assert_eq!(proof.age_seconds(50), 0);
    }
}
