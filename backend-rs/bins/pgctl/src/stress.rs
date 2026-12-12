//! Deploy stress harness (port of `deploy/stress`, D6-T02).
//!
//! The TypeScript harness drives the **real** deploy engine against the real services of one
//! machine under database load, portal traffic, injected faults and configuration tampering, and
//! asserts on what the services actually did (process identity, `pg_settings.pending_restart`,
//! journal lines, outage windows). This module is the same harness behind a [`Scenario`] trait:
//!
//! - [`registry`] lists the scenarios with their descriptions and whether they are destructive;
//! - [`load_run`] reads the operator's `deploy.env`, refuses a production document, applies the
//!   destructive guards and selects the scenario **before** any host is contacted;
//! - [`execute`] runs one scenario through a [`transport::StressTransport`] (real SSH + HTTP, or
//!   the scripted fake used by the tests), records checks/measurements/notes and always restores
//!   the base configuration;
//! - [`report`] writes a redacted `report.json` and `report.md` under
//!   `backend-rs/tools/lab/stress-reports/<run-id>/`.
//!
//! Safety contract (stricter than the TypeScript harness):
//!
//! - a document whose `DEPLOY_ENV` is absent or `production` is refused (the TS fail-safe default
//!   is production, and stress tooling must never touch a production deployment);
//! - destructive scenarios additionally need `--destructive`, `PGCTL_STRESS_CONFIRM=<scenario>`
//!   and `PGCTL_STRESS_ALLOW_DB=<PG_DB_NAME>` so the operator names the exact database;
//! - every string that reaches a report or a log passes through the secret redactor; derived
//!   `deploy.env` files are uploaded 0600 to a private temporary directory and removed when the
//!   scenario ends.

#![forbid(unsafe_code)]
#![allow(unused_imports)]
// The harness surface is intentionally broader than the command wiring: tests exercise helpers
// (snapshot diffing, load summaries, report rendering) directly.
#![allow(dead_code)]

pub mod context;
pub mod env;
pub mod guard;
pub mod report;
pub mod scenarios;
pub mod time;
pub mod transport;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::util;

pub use context::{DeployOptions, DeployRun, ServiceSnapshot, StressContext, Target, BOUNCE_KEYS};
pub use guard::{GuardOutcome, GuardRequest};
pub use report::{Check, Measure, ReportPaths, RunMeta, ScenarioResult, Status, StressRedactor};
pub use time::{format_iso8601, run_id_for};
pub use transport::{
    DbLoadSpec, HttpProbeSummary, LoadHandle, LoadSnapshot, LoadSummary, PaymentLoadHandle,
    PaymentLoadSpec, PaymentLoadSummary, PaymentSnapshot, StressTransport,
};

/// Default reports root, relative to the repository root.
pub const DEFAULT_REPORTS_SUBDIR: &str = "backend-rs/tools/lab/stress-reports";

/// Default `deploy.env`, relative to the repository root.
pub const DEFAULT_ENV_SUBDIR: &str = "stress.env";

/// A scenario the harness can run.
///
/// Implementations are zero-sized and stateless: all mutable state lives in
/// [`StressContext`], so the registry can hand out shared references.
pub trait Scenario: Send + Sync {
    /// Stable id (`noop-redeploy`).
    fn id(&self) -> &'static str;
    /// One-line title.
    fn title(&self) -> &'static str;
    /// What breaks in production if this scenario fails.
    fn why(&self) -> &'static str;
    /// True when the scenario drops databases / flushes cache and needs the destructive guards.
    fn destructive(&self) -> bool {
        false
    }
    /// Run the scenario. Checks are recorded through the context; an `Err` marks the scenario
    /// failed (or skipped for [`ScenarioError::Skipped`]).
    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError>;
}

/// Why a scenario stopped early.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScenarioError {
    /// The environment cannot run this scenario (missing key, wrong machine). Not a failure.
    Skipped(String),
    /// The scenario could not continue; checks recorded so far are kept.
    Failed(String),
}

impl fmt::Display for ScenarioError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Skipped(reason) => write!(formatter, "skipped: {reason}"),
            Self::Failed(reason) => write!(formatter, "failed: {reason}"),
        }
    }
}

impl std::error::Error for ScenarioError {}

impl ScenarioError {
    /// Mark anything that prevents progress as a failed scenario.
    pub fn from_message(message: impl Into<String>) -> Self {
        Self::Failed(message.into())
    }
}

/// A harness error outside a scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StressError {
    /// Wrong command line (unknown scenario, bad number).
    Usage(String),
    /// A precondition is missing: env file, guard refusal, missing key.
    Precondition(String),
    /// The run started and could not finish (report write failure).
    Failed(String),
}

impl fmt::Display for StressError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => write!(formatter, "usage: {message}"),
            Self::Precondition(message) => formatter.write_str(message),
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for StressError {}

/// Options for one `pgctl stress run`.
#[derive(Debug, Clone, PartialEq)]
pub struct RunOptions {
    /// `deploy.env` the harness reads. Never modified.
    pub env_path: PathBuf,
    /// Scenario id.
    pub scenario: String,
    /// Explicit opt-in for destructive scenarios.
    pub destructive: bool,
    /// Multiplies DB-load workers and iteration counts (never below 1).
    pub intensity: f64,
    /// Multiplies every time budget.
    pub budget_factor: f64,
    /// Soak/ordering seed; `None` uses the wall clock.
    pub seed: Option<u64>,
    /// Reports root (`--out`).
    pub reports_dir: PathBuf,
    /// Repository root the `pgctl` stress command runs from.
    pub repo_root: PathBuf,
    /// Print nothing except the final report (JSON mode).
    pub quiet: bool,
    /// Fixed run id, for tests and reproducible file names.
    pub run_id: Option<String>,
}

impl RunOptions {
    /// Defaults derived from the repository root.
    #[must_use]
    pub fn new(repo_root: PathBuf, scenario: impl Into<String>) -> Self {
        Self {
            env_path: repo_root.join(DEFAULT_ENV_SUBDIR),
            scenario: scenario.into(),
            destructive: false,
            intensity: 1.0,
            budget_factor: 1.0,
            seed: None,
            reports_dir: repo_root.join(DEFAULT_REPORTS_SUBDIR),
            repo_root,
            quiet: false,
            run_id: None,
        }
    }

    /// Validate the numeric knobs (positive and finite).
    pub fn validate(&self) -> Result<(), StressError> {
        if !self.intensity.is_finite() || self.intensity <= 0.0 {
            return Err(StressError::Usage(format!(
                "--intensity must be a positive number (got {})",
                self.intensity
            )));
        }
        if !self.budget_factor.is_finite() || self.budget_factor <= 0.0 {
            return Err(StressError::Usage(format!(
                "--budget-factor must be a positive number (got {})",
                self.budget_factor
            )));
        }
        if self.scenario.trim().is_empty() {
            return Err(StressError::Usage(
                "--scenario must not be empty".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Everything validated before the first SSH connection.
#[derive(Clone)]
pub struct PreparedRun {
    /// Resolved options.
    pub options: RunOptions,
    /// Selected scenario.
    pub scenario: &'static dyn Scenario,
    /// Raw `deploy.env` text (contains secrets; never written to a report).
    pub env_text: String,
    /// Parsed `deploy.env`.
    pub env: BTreeMap<String, String>,
    /// Redactor built from every secret value.
    pub redactor: StressRedactor,
    /// Run id used for reports and work files.
    pub run_id: String,
    /// Unix start.
    pub started_at_unix: u64,
    /// Resolved seed.
    pub seed: u64,
    /// Guard outcome (environment).
    pub guard: GuardOutcome,
}

impl fmt::Debug for PreparedRun {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparedRun")
            .field("options", &self.options)
            .field("scenario", &self.scenario.id())
            .field("run_id", &self.run_id)
            .field("seed", &self.seed)
            .field("guard", &self.guard)
            .finish_non_exhaustive()
    }
}

/// Result of one run.
#[derive(Debug, Clone)]
pub struct RunOutcome {
    /// Machine-readable report.
    pub meta: RunMeta,
    /// One scenario result.
    pub result: ScenarioResult,
    /// Where the report was written.
    pub paths: ReportPaths,
}

impl RunOutcome {
    /// The report as a JSON value (already redacted).
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "meta": &self.meta,
            "results": [&self.result],
        })
    }

    /// True when the scenario failed.
    #[must_use]
    pub fn failed(&self) -> bool {
        self.result.status == Status::Fail
    }
}

/// The scenario registry, in documentation order.
#[must_use]
pub fn registry() -> &'static [&'static dyn Scenario] {
    scenarios::registry()
}

/// Find a scenario by id.
#[must_use]
pub fn find_scenario(id: &str) -> Option<&'static dyn Scenario> {
    registry()
        .iter()
        .copied()
        .find(|scenario| scenario.id() == id)
}

/// Ids of every scenario, for error messages.
#[must_use]
pub fn scenario_ids() -> Vec<&'static str> {
    registry().iter().map(|scenario| scenario.id()).collect()
}

/// Read and validate the document, apply the guards and select the scenario.
///
/// This is a pure local step: no host is contacted, so a production document or a missing
/// destructive confirmation fails before anything can be touched.
pub fn load_run(options: &RunOptions) -> Result<PreparedRun, StressError> {
    options.validate()?;
    let scenario = find_scenario(options.scenario.as_str()).ok_or_else(|| {
        StressError::Usage(format!(
            "unknown scenario '{}' (known: {})",
            options.scenario,
            scenario_ids().join(", ")
        ))
    })?;
    let env_text = std::fs::read_to_string(&options.env_path).map_err(|error| {
        StressError::Precondition(format!(
            "{}: {error}; pass --env <deploy.env> (never a production document)",
            options.env_path.display()
        ))
    })?;
    let env = pg_deploy_config::parse_env_source(&env_text);
    if env.is_empty() {
        return Err(StressError::Precondition(format!(
            "{} parsed to an empty environment",
            options.env_path.display()
        )));
    }
    let operator_env: BTreeMap<String, String> = std::env::vars().collect();
    let guard = guard::check(&GuardRequest {
        scenario: scenario.id(),
        destructive_scenario: scenario.destructive(),
        destructive_flag: options.destructive,
        deploy_env: &env,
        operator_env: &operator_env,
    })
    .map_err(StressError::Precondition)?;
    let redactor = StressRedactor::from_environment(&env, &operator_env);
    let started_at_unix = util::now_unix();
    let seed = options.seed.unwrap_or_else(|| {
        u64::from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.subsec_nanos())
                .unwrap_or(0),
        ) | 1
    });
    let run_id = options
        .run_id
        .clone()
        .unwrap_or_else(|| run_id_for(started_at_unix));
    Ok(PreparedRun {
        options: options.clone(),
        scenario,
        env_text,
        env,
        redactor,
        run_id,
        started_at_unix,
        seed,
        guard,
    })
}

/// Run one prepared scenario through a transport and write its report.
///
/// The report is written even when the scenario fails or is skipped; cleanup (restoring the base
/// configuration, deleting derived env files) always runs first.
pub fn execute(
    prepared: &PreparedRun,
    transport: &mut dyn StressTransport,
) -> Result<RunOutcome, StressError> {
    let target = Target::from_env(&prepared.env).map_err(StressError::Precondition)?;
    let remote_dir = format!(
        "/tmp/pgctl-stress-{}",
        util::sanitize_component(&prepared.run_id)
    );
    let log_dir = prepared
        .options
        .reports_dir
        .join(".work")
        .join(&prepared.run_id);
    if !prepared.options.quiet {
        if let Err(error) = std::fs::create_dir_all(&log_dir) {
            return Err(StressError::Failed(format!(
                "{}: {error}",
                log_dir.display()
            )));
        }
    }
    let context_options = context::ContextOptions {
        repo_root: prepared.options.repo_root.clone(),
        env_path: prepared.options.env_path.clone(),
        env_text: prepared.env_text.clone(),
        env: prepared.env.clone(),
        target,
        work_dir: log_dir,
        remote_dir,
        budget_factor: prepared.options.budget_factor,
        intensity: prepared.options.intensity,
        seed: prepared.seed,
        quiet: prepared.options.quiet,
        redactor: prepared.redactor.clone(),
    };
    let mut ctx = StressContext::new(context_options, transport);
    if !prepared.options.quiet {
        println!(
            "deploy stress {}: scenario {}, intensity x{}, budget x{}, seed {}",
            prepared.run_id,
            prepared.scenario.id(),
            prepared.options.intensity,
            prepared.options.budget_factor,
            prepared.seed
        );
    }
    let started = std::time::Instant::now();
    let mut status = Status::Pass;
    let mut error = None;
    let mut skip_reason = None;
    match prepared.scenario.run(&mut ctx) {
        Ok(()) => {
            if ctx.checks.iter().any(|check| !check.ok) {
                status = Status::Fail;
            }
        }
        Err(ScenarioError::Skipped(reason)) => {
            status = Status::Skipped;
            skip_reason = Some(reason);
        }
        Err(ScenarioError::Failed(reason)) => {
            status = Status::Fail;
            error = Some(reason);
        }
    }
    ctx.run_cleanups();
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let result = ScenarioResult {
        id: prepared.scenario.id().to_owned(),
        title: prepared.scenario.title().to_owned(),
        status,
        ms: elapsed_ms,
        checks: ctx.checks.clone(),
        measures: ctx.measures.clone(),
        notes: ctx.notes.clone(),
        error,
        skip_reason,
    };
    let finished = util::now_unix();
    let meta = RunMeta {
        run_id: prepared.run_id.clone(),
        started_at: format_iso8601(prepared.started_at_unix),
        finished_at: format_iso8601(finished),
        started_at_unix: prepared.started_at_unix,
        finished_at_unix: finished,
        commit: git_commit(&prepared.options.repo_root),
        host: hostname(),
        intensity: prepared.options.intensity,
        budget_factor: prepared.options.budget_factor,
        seed: prepared.seed,
        destructive: prepared.options.destructive,
        environment: prepared.guard.environment.clone(),
        scenario: prepared.scenario.id().to_owned(),
    };
    let paths = report::write_report(
        &prepared.options.reports_dir,
        &prepared.run_id,
        &meta,
        std::slice::from_ref(&result),
        &prepared.redactor,
    )
    .map_err(StressError::Failed)?;
    Ok(RunOutcome {
        meta,
        result,
        paths,
    })
}

/// `head` or `head+dirty` (the same marker the TypeScript CLI records).
#[must_use]
pub fn git_commit(repo_root: &Path) -> String {
    if let Ok(commit) = std::env::var("GIT_COMMIT") {
        if !commit.trim().is_empty() {
            return commit.trim().to_owned();
        }
    }
    let head = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(repo_root)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    let dirty = std::process::Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(repo_root)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| !output.stdout.is_empty())
        .unwrap_or(false);
    if dirty {
        format!("{head}+dirty")
    } else {
        head
    }
}

/// The host name recorded in the report.
#[must_use]
pub fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|value| value.trim().to_owned())
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "unknown".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stress::transport::FakeTransport;

    const ENV: &str = r#"
DEPLOY_ENV="development"
PG_DB_NAME="payment_gateway_prod"
PG_DB_USER="gw_core_user"
PG_DB_PASSWORD="S3cretDbPass!"
PG_PRIMARY_NODE="db-1@127.0.0.1:22:127.0.0.1:5432"
PGBOUNCER_PORT="6432"
REDIS_NODES="redis-1@127.0.0.1:22:127.0.0.1:6379"
REDIS_PASSWORD="S3cretRedisPass!"
PG_SSH_USER="root"
"#;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = format!(
            "pgctl-stress-test-{}-{}-{name}",
            std::process::id(),
            util::now_unix()
        );
        let path = std::env::temp_dir().join(unique);
        let _ = std::fs::create_dir_all(&path);
        path
    }

    fn options(dir: &Path, scenario: &str) -> RunOptions {
        let env_path = dir.join("deploy.env");
        std::fs::write(&env_path, ENV).expect("env");
        RunOptions {
            env_path,
            scenario: scenario.to_owned(),
            reports_dir: dir.join("reports"),
            repo_root: dir.to_path_buf(),
            run_id: Some("test-run".to_owned()),
            seed: Some(7),
            quiet: true,
            ..RunOptions::new(dir.to_path_buf(), scenario)
        }
    }

    #[test]
    fn the_registry_is_unique_and_covers_every_documented_scenario() {
        let ids = scenario_ids();
        let unique: std::collections::BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(ids.len(), unique.len(), "duplicate scenario id");
        for expected in [
            "noop-redeploy",
            "pgbouncer-reload",
            "pgbouncer-restart-under-load",
            "postgres-pending-restart",
            "redis-config-change",
            "chaos-recovery",
            "deploy-under-traffic",
            "ssh-transport",
            "multi-node-rolling",
            "soak",
            "fresh-database-stress-seed",
            "object-storage-restart",
            "backup-restore-under-load",
            "deploy-under-payments",
            "resource-pressure",
        ] {
            assert!(ids.contains(&expected), "missing {expected}");
        }
        assert!(find_scenario("noop-redeploy").is_some());
        assert!(find_scenario("nope").is_none());
        for scenario in registry() {
            assert!(!scenario.title().is_empty(), "{}", scenario.id());
            assert!(!scenario.why().is_empty(), "{}", scenario.id());
        }
    }

    #[test]
    fn only_the_fresh_database_scenario_is_destructive() {
        let destructive: Vec<&str> = registry()
            .iter()
            .filter(|scenario| scenario.destructive())
            .map(|scenario| scenario.id())
            .collect();
        assert_eq!(destructive, vec!["fresh-database-stress-seed"]);
    }

    #[test]
    fn a_production_document_is_refused_before_any_transport() {
        let dir = temp_dir("production");
        let env_path = dir.join("deploy.env");
        std::fs::write(
            &env_path,
            ENV.replace("DEPLOY_ENV=\"development\"", "DEPLOY_ENV=\"production\""),
        )
        .expect("env");
        let options = RunOptions {
            env_path,
            scenario: "noop-redeploy".to_owned(),
            reports_dir: dir.join("reports"),
            repo_root: dir.clone(),
            ..RunOptions::new(dir, "noop-redeploy")
        };
        let error = load_run(&options).expect_err("production refused");
        assert!(matches!(error, StressError::Precondition(_)), "{error}");
        assert!(error.to_string().contains("production"), "{error}");
    }

    #[test]
    fn an_unset_environment_defaults_to_production_and_is_refused() {
        let dir = temp_dir("unset-env");
        let env_path = dir.join("deploy.env");
        std::fs::write(&env_path, ENV.replace("DEPLOY_ENV=\"development\"\n", "")).expect("env");
        let options = RunOptions {
            env_path,
            scenario: "noop-redeploy".to_owned(),
            reports_dir: dir.join("reports"),
            repo_root: dir.clone(),
            ..RunOptions::new(dir, "noop-redeploy")
        };
        let error = load_run(&options).expect_err("fail-safe");
        assert!(
            error.to_string().contains("fail-safe") || error.to_string().contains("production")
        );
    }

    #[test]
    fn the_unknown_scenario_and_bad_numbers_are_usage_errors() {
        let dir = temp_dir("usage");
        let opts = options(&dir, "nope");
        let error = load_run(&opts).expect_err("unknown");
        assert!(matches!(error, StressError::Usage(_)));
        assert!(error.to_string().contains("noop-redeploy"), "{error}");

        let mut bad = options(&dir, "noop-redeploy");
        bad.intensity = 0.0;
        assert!(matches!(
            load_run(&bad).expect_err("intensity"),
            StressError::Usage(_)
        ));
        let mut bad = options(&dir, "noop-redeploy");
        bad.budget_factor = f64::NAN;
        assert!(matches!(
            load_run(&bad).expect_err("budget"),
            StressError::Usage(_)
        ));
    }

    #[test]
    fn load_run_never_writes_anything_or_contacts_a_host() {
        let dir = temp_dir("prepare");
        let options = options(&dir, "noop-redeploy");
        let prepared = load_run(&options).expect("prepared");
        assert_eq!(prepared.scenario.id(), "noop-redeploy");
        assert_eq!(prepared.guard.environment, "development");
        assert!(prepared.redactor.scrub("S3cretDbPass!").contains("***"));
        assert!(!dir.join("reports").exists());
    }

    #[test]
    fn the_fake_transport_maps_a_clean_noop_run_to_pass() {
        let dir = temp_dir("noop-pass");
        let prepared = load_run(&options(&dir, "noop-redeploy")).expect("prepared");
        let mut transport = FakeTransport::clean_noop();
        let outcome = execute(&prepared, &mut transport).expect("run");
        assert_eq!(outcome.result.status, Status::Pass, "{:?}", outcome.result);
        assert!(outcome.paths.json.is_file());
        assert!(outcome.paths.markdown.is_file());
        let json = std::fs::read_to_string(&outcome.paths.json).expect("json");
        assert!(json.contains("\"pass\""), "{json}");
    }

    #[test]
    fn a_failed_deploy_maps_to_a_failed_scenario_and_non_zero() {
        let dir = temp_dir("noop-fail");
        let prepared = load_run(&options(&dir, "noop-redeploy")).expect("prepared");
        let mut transport = FakeTransport::clean_noop();
        transport.fail_deploy("noop-1");
        let outcome = execute(&prepared, &mut transport).expect("run");
        assert_eq!(outcome.result.status, Status::Fail);
        assert!(outcome.failed());
        assert!(outcome
            .result
            .checks
            .iter()
            .any(|check| !check.ok && check.name.contains("deploy succeeds")));
    }
}
