//! Resumable cutover state under `/var/lib/pgctl/cutover/` (D6).
//!
//! One JSON document records the plan the operator approved, every step outcome, the preflight
//! report, the live timestamp and the rollback result. Writes are atomic and 0600; the state never
//! contains a secret (unit files carry paths, route tables carry URLs).
//!
//! Resolution order for the directory:
//! 1. `--state-dir <PATH>`;
//! 2. `$PGCTL_CUTOVER_DIR`;
//! 3. `/var/lib/pgctl/cutover` when `/var/lib/pgctl` exists;
//! 4. `$XDG_STATE_HOME/pgctl/cutover` or `~/.local/state/pgctl/cutover`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cutover::plan::CutoverPlan;
use crate::cutover::preflight::PreflightReport;
use crate::cutover::{ReleaseIdentity, STATE_DIR_ENV, STATE_FILE};
use crate::util;

/// State document schema.
pub const CUTOVER_STATE_SCHEMA: u32 = 1;

/// Lifecycle of a cutover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CutoverPhase {
    /// Plan recorded, nothing applied.
    Planned,
    /// Steps are running (resumable).
    Applying,
    /// Traffic is on Rust and verification passed.
    Live,
    /// A step failed.
    Failed,
    /// A rollback is running.
    RollingBack,
    /// Rolled back to TypeScript.
    RolledBack,
}

impl CutoverPhase {
    /// Stable spelling for JSON and human output.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Applying => "applying",
            Self::Live => "live",
            Self::Failed => "failed",
            Self::RollingBack => "rolling-back",
            Self::RolledBack => "rolled-back",
        }
    }

    /// True for the terminal states.
    #[must_use]
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Live | Self::RolledBack | Self::Failed)
    }
}

/// Outcome of one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StepStatus {
    /// Not attempted.
    Pending,
    /// Started but not finished (a crash leaves this status; the next apply retries).
    Running,
    /// Applied and verified.
    Done,
    /// Failed; the run stops and may roll back.
    Failed,
    /// Deliberately not run (manual step, or already satisfied).
    Skipped,
}

impl StepStatus {
    /// True for `done` and `skipped` (a resumed apply does not repeat them).
    #[must_use]
    pub fn is_complete(self) -> bool {
        matches!(self, Self::Done | Self::Skipped)
    }
}

/// Persisted outcome of one step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutoverStepState {
    /// Step id from the plan.
    pub id: String,
    /// Outcome.
    pub status: StepStatus,
    /// Attempts (a retried step increments this).
    pub attempts: u32,
    /// First start (Unix seconds).
    #[serde(default)]
    pub started_at_unix: Option<u64>,
    /// Finish (Unix seconds).
    #[serde(default)]
    pub finished_at_unix: Option<u64>,
    /// Detail for the operator (never a secret).
    #[serde(default)]
    pub note: String,
}

/// One appended event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutoverEvent {
    /// Unix seconds.
    pub at_unix: u64,
    /// Event kind (`apply`, `step`, `rollback`, ...).
    pub kind: String,
    /// Message.
    pub message: String,
}

/// Result of a rollback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollbackRecord {
    /// Unix seconds.
    pub at_unix: u64,
    /// True when every rollback action succeeded.
    pub ok: bool,
    /// What was undone (and any failure), in order.
    pub notes: Vec<String>,
}

/// The persisted cutover record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutoverState {
    /// State schema.
    pub schema: u32,
    /// Installation name.
    pub deployment: String,
    /// Environment.
    pub environment: String,
    /// Lifecycle.
    pub phase: CutoverPhase,
    /// Release under test.
    #[serde(default)]
    pub release: Option<ReleaseIdentity>,
    /// Fingerprint of the approved plan.
    #[serde(default)]
    pub plan_fingerprint: String,
    /// Policy the plan was built with.
    pub canary: bool,
    /// Batch size the plan was built with.
    pub batch: u16,
    /// True when the recorded attempt was a dry run (`apply` never persists a dry run).
    #[serde(default)]
    pub dry_run: bool,
    /// First record (Unix seconds).
    pub created_at_unix: u64,
    /// Last change (Unix seconds).
    pub updated_at_unix: u64,
    /// When traffic became Rust (Unix seconds).
    #[serde(default)]
    pub live_since_unix: Option<u64>,
    /// Step outcomes.
    #[serde(default)]
    pub steps: Vec<CutoverStepState>,
    /// Appended events (bounded to 500).
    #[serde(default)]
    pub events: Vec<CutoverEvent>,
    /// Last preflight report.
    #[serde(default)]
    pub preflight: Option<PreflightReport>,
    /// The approved plan, kept for rollback without re-rendering it.
    #[serde(default)]
    pub plan: Option<CutoverPlan>,
    /// Rollback result.
    #[serde(default)]
    pub rollback: Option<RollbackRecord>,
}

impl Default for CutoverState {
    fn default() -> Self {
        Self {
            schema: CUTOVER_STATE_SCHEMA,
            deployment: String::new(),
            environment: String::new(),
            phase: CutoverPhase::Planned,
            release: None,
            plan_fingerprint: String::new(),
            canary: false,
            batch: 1,
            dry_run: false,
            created_at_unix: 0,
            updated_at_unix: 0,
            live_since_unix: None,
            steps: Vec::new(),
            events: Vec::new(),
            preflight: None,
            plan: None,
            rollback: None,
        }
    }
}

impl CutoverState {
    /// Default directory (see the module docs).
    #[must_use]
    pub fn default_dir() -> PathBuf {
        if let Some(dir) = std::env::var_os(STATE_DIR_ENV) {
            let path = PathBuf::from(dir);
            if !path.as_os_str().is_empty() {
                return path;
            }
        }
        let var_lib = Path::new("/var/lib/pgctl");
        if var_lib.is_dir() {
            return var_lib.join("cutover");
        }
        let state_home = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(".local/state")
            });
        state_home.join("pgctl/cutover")
    }

    /// State file inside a directory.
    #[must_use]
    pub fn path(dir: &Path) -> PathBuf {
        dir.join(STATE_FILE)
    }

    /// Load a state; a missing file is an empty state.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = Self::path(dir);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let state: Self = serde_json::from_str(&text)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                if state.schema != CUTOVER_STATE_SCHEMA {
                    return Err(format!(
                        "{}: state schema {} is not supported (expected {CUTOVER_STATE_SCHEMA})",
                        path.display(),
                        state.schema
                    ));
                }
                Ok(state)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }

    /// Save atomically with mode 0600.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let path = Self::path(dir);
        let text = util::json_pretty(self).map_err(|error| error.to_string())?;
        util::write_atomic(&path, text.as_bytes(), 0o600)
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    /// True when a state was ever written.
    #[must_use]
    pub fn exists(dir: &Path) -> bool {
        Self::path(dir).is_file()
    }

    /// Adopt a plan. A different fingerprint resets the step outcomes (only with `force`; the
    /// caller enforces that) and records a new attempt.
    pub fn adopt_plan(&mut self, plan: &CutoverPlan, now: u64, force: bool) -> Result<(), String> {
        if !self.plan_fingerprint.is_empty() && self.plan_fingerprint != plan.fingerprint && !force
        {
            return Err(format!(
                "the recorded plan ({}…) differs from the current plan ({}…); re-run `pgctl cutover plan`, then `apply --force` to accept the new plan",
                short(&self.plan_fingerprint),
                short(&plan.fingerprint)
            ));
        }
        if self.created_at_unix == 0 {
            self.created_at_unix = now;
        }
        let same_plan = self.plan_fingerprint == plan.fingerprint;
        if !same_plan {
            self.steps.clear();
            self.rollback = None;
            self.event(
                "plan",
                format!("plan {} adopted", short(&plan.fingerprint)),
                now,
            );
        }
        self.deployment = plan.deployment.clone();
        self.environment = plan.environment.clone();
        self.release = Some(plan.release.clone());
        self.plan_fingerprint = plan.fingerprint.clone();
        self.canary = plan.canary;
        self.batch = plan.batch;
        self.plan = Some(plan.clone());
        self.phase = if same_plan && self.phase == CutoverPhase::Live {
            CutoverPhase::Live
        } else {
            CutoverPhase::Planned
        };
        self.updated_at_unix = now;
        Ok(())
    }

    /// Step outcome, `Pending` when never attempted.
    #[must_use]
    pub fn step_status(&self, id: &str) -> StepStatus {
        self.steps
            .iter()
            .find(|step| step.id == id)
            .map(|step| step.status)
            .unwrap_or(StepStatus::Pending)
    }

    /// True when a step is `done` or `skipped`.
    #[must_use]
    pub fn step_complete(&self, id: &str) -> bool {
        self.step_status(id).is_complete()
    }

    /// Begin a step (retries increment the attempt count).
    pub fn begin_step(&mut self, id: &str, now: u64) {
        let step = self.step_mut(id);
        step.status = StepStatus::Running;
        step.attempts = step.attempts.saturating_add(1);
        step.started_at_unix = Some(now);
        step.finished_at_unix = None;
        step.note.clear();
        self.updated_at_unix = now;
    }

    /// Mark a step done.
    pub fn complete_step(&mut self, id: &str, now: u64, note: impl Into<String>) {
        let step = self.step_mut(id);
        step.status = StepStatus::Done;
        step.finished_at_unix = Some(now);
        step.note = note.into();
        self.updated_at_unix = now;
    }

    /// Mark a step skipped (manual or already satisfied).
    pub fn skip_step(&mut self, id: &str, now: u64, note: impl Into<String>) {
        let step = self.step_mut(id);
        step.status = StepStatus::Skipped;
        step.finished_at_unix = Some(now);
        step.note = note.into();
        self.updated_at_unix = now;
    }

    /// Mark a step failed.
    pub fn fail_step(&mut self, id: &str, now: u64, note: impl Into<String>) {
        let step = self.step_mut(id);
        step.status = StepStatus::Failed;
        step.finished_at_unix = Some(now);
        step.note = note.into();
        self.updated_at_unix = now;
    }

    fn step_mut(&mut self, id: &str) -> &mut CutoverStepState {
        if let Some(index) = self.steps.iter().position(|step| step.id == id) {
            return &mut self.steps[index];
        }
        self.steps.push(CutoverStepState {
            id: id.to_owned(),
            status: StepStatus::Pending,
            attempts: 0,
            started_at_unix: None,
            finished_at_unix: None,
            note: String::new(),
        });
        let index = self.steps.len().saturating_sub(1);
        &mut self.steps[index]
    }

    /// Append an event, keeping the newest 500.
    pub fn event(&mut self, kind: &str, message: impl Into<String>, now: u64) {
        self.events.push(CutoverEvent {
            at_unix: now,
            kind: kind.to_owned(),
            message: message.into(),
        });
        if self.events.len() > 500 {
            let excess = self.events.len() - 500;
            self.events.drain(0..excess);
        }
        self.updated_at_unix = now;
    }

    /// Mark the cutover live.
    pub fn mark_live(&mut self, now: u64) {
        self.phase = CutoverPhase::Live;
        self.live_since_unix = Some(now);
        self.updated_at_unix = now;
        self.event("live", "traffic is served by the Rust release", now);
    }

    /// Mark a failure.
    pub fn mark_failed(&mut self, now: u64, message: impl Into<String>) {
        self.phase = CutoverPhase::Failed;
        self.updated_at_unix = now;
        self.event("failed", message, now);
    }

    /// Mark a rollback.
    pub fn mark_rolled_back(&mut self, record: RollbackRecord) {
        self.phase = CutoverPhase::RolledBack;
        self.live_since_unix = None;
        self.updated_at_unix = record.at_unix;
        self.events.push(CutoverEvent {
            at_unix: record.at_unix,
            kind: "rollback".to_owned(),
            message: if record.ok {
                "rollback completed".to_owned()
            } else {
                format!(
                    "rollback completed with {} problem(s)",
                    record.notes.len().saturating_sub(1)
                )
            },
        });
        self.rollback = Some(record);
    }
}

fn short(fingerprint: &str) -> &str {
    fingerprint.get(..12).unwrap_or(fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutover::plan::build_plan;
    use crate::cutover::preflight::ParitySummary;
    use pg_deploy_config::{Environment, Host, ImplKind, PgctlConfig, Role};

    fn host(name: &str, role: Role, ip: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: ip.to_owned(),
            roles: vec![role],
            private_ip: ip.to_owned(),
            ..Host::default()
        }
    }

    fn plan_fixture() -> CutoverPlan {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("core-1", Role::Core, "10.0.0.11"),
            host("admin-1", Role::Admin, "10.0.0.30"),
        ];
        config.services.core.implementation = ImplKind::Both;
        config.services.edges.implementation = ImplKind::Rs;
        config.services.core.workers = vec!["OutboxRelayWorker".to_owned()];
        let parity = ParitySummary {
            source: "status.json".to_owned(),
            total: 10,
            live_rs: 0,
            ported: 10,
            scaffold: 0,
            deferred: 0,
            todo: 0,
        };
        build_plan(
            &config,
            &ReleaseIdentity::new("1", "abc", None, None),
            Some(parity),
            &Default::default(),
        )
    }

    #[test]
    fn state_round_trips_with_mode_and_resumes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let plan = plan_fixture();
        let mut state = CutoverState::default();
        state.adopt_plan(&plan, 100, false).expect("adopt");
        state.begin_step("preflight", 101);
        state.complete_step("preflight", 102, "ok");
        state.begin_step("stage-release", 103);
        state.event("apply", "started", 103);
        state.save(dir.path()).expect("save");

        let loaded = CutoverState::load(dir.path()).expect("load");
        assert_eq!(loaded.phase, CutoverPhase::Planned);
        assert_eq!(loaded.step_status("preflight"), StepStatus::Done);
        assert_eq!(loaded.step_status("stage-release"), StepStatus::Running);
        assert_eq!(loaded.plan_fingerprint, plan.fingerprint);
        assert!(loaded.preflight.is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = CutoverState::path(dir.path());
            assert_eq!(
                std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn a_changed_plan_requires_force_and_then_resets_steps() {
        let plan = plan_fixture();
        let mut state = CutoverState::default();
        state.adopt_plan(&plan, 1, false).expect("adopt");
        state.complete_step("preflight", 2, "ok");
        let mut other = plan.clone();
        other.fingerprint = "f".repeat(64);
        assert!(state.adopt_plan(&other, 3, false).is_err());
        state.adopt_plan(&other, 3, true).expect("forced");
        assert_eq!(state.step_status("preflight"), StepStatus::Pending);
        assert_eq!(state.plan_fingerprint, "f".repeat(64));
    }

    #[test]
    fn events_are_bounded_and_live_is_terminal() {
        let mut state = CutoverState::default();
        for index in 0..520 {
            state.event(
                "apply",
                format!("event {index}"),
                u64::try_from(index).unwrap_or_default(),
            );
        }
        assert_eq!(state.events.len(), 500);
        assert_eq!(state.events[0].message, "event 20");
        state.mark_live(1_000);
        assert_eq!(state.phase, CutoverPhase::Live);
        assert_eq!(state.live_since_unix, Some(1_000));
        assert!(state.phase.is_terminal());
    }

    #[test]
    fn a_missing_state_is_empty_and_a_bad_schema_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            CutoverState::load(dir.path()).expect("missing"),
            CutoverState::default()
        );
        std::fs::write(
            CutoverState::path(dir.path()),
            r#"{"schema":99,"deployment":"x","environment":"test","phase":"planned","canary":false,"batch":1,"created_at_unix":0,"updated_at_unix":0}"#,
        )
        .expect("write");
        assert!(CutoverState::load(dir.path()).is_err());
    }

    #[test]
    fn the_approved_plan_is_kept_for_rollback() {
        let plan = plan_fixture();
        let mut state = CutoverState::default();
        state.adopt_plan(&plan, 5, false).expect("adopt");
        assert_eq!(
            state.plan.as_ref().map(|plan| plan.fingerprint.clone()),
            Some(plan.fingerprint.clone())
        );
        assert_eq!(
            state.release.map(|release| release.release_id),
            Some("1-abc".to_owned())
        );
    }
}
