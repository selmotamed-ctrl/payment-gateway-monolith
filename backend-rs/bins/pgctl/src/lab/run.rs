//! Scenario execution for `pgctl lab run`.
//!
//! The scenarios are the port of `deploy/test-matrix` plus the deploy-stress list the task asks
//! for:
//!
//! - `pin` — pin the SSH host keys (opt-in; refused implicitly by every other connect until done);
//! - `deploy` — bootstrap (machines, object store, vault, D5 provisioners, optional release) and
//!   run the gates;
//! - `storage-only` — converge only PostgreSQL, PgBouncer, Redis and the audit/log databases;
//! - `no-op-redeploy` — bootstrap again and assert every provisioner host reports no change;
//! - `backup-restore` — trigger a full backup and a restore drill, then assert zero drift;
//! - `object-storage-parity` — compare the control plane with the vault;
//! - `rolling-restart` — restart every unit one at a time and wait for it to become active;
//! - `chaos` — inject the configured fault, verify the target went down and recovered;
//! - `host-loss` — stop the PostgreSQL primary (explicit opt-in), prove the migrations gate fails,
//!   restart and prove it recovers.
//!
//! Every topology runs the selected scenarios and then the eight gates. A scenario passes only when
//! it measured at least one check and none failed; a SKIP never counts as a pass.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use pg_deploy_plan::storage::ProvisionMode;

use crate::lab::bootstrap::{
    bootstrap, chaos_fault, pin_machines, teardown, BootstrapOptions, BootstrapReport,
    TeardownOptions,
};
use crate::lab::gates::{
    run_gates, topology_passed, CheckStatus, GateCheck, GateContext, GateOptions, GateStatus,
};
use crate::lab::model::{ChaosFaultKind, LabDocument, LabError, ScenarioKind};
use crate::lab::plan::{DerivedTopology, LabPlan};
use crate::lab::remote::LabRunner;
use crate::lab::report::{
    git_commit, now_utc, run_id, write_report, LabRun, ReportPaths, ScenarioResult, TopologyRun,
};
use crate::lab::secrets::LabSecrets;
use crate::ssh::transport::shell_quote;

/// Options for `pgctl lab run`.
#[derive(Debug, Clone)]
pub struct RunOptions {
    /// Topology selection (empty = the document selection).
    pub selected_topologies: Vec<String>,
    /// Scenarios (empty = the document list).
    pub scenarios: Vec<ScenarioKind>,
    /// Do not bootstrap (the caller did it, or the stack is already running).
    pub skip_bootstrap: bool,
    /// Do not tear down between topologies.
    pub skip_teardown: bool,
    /// Tear down before every topology (requires the marker).
    pub teardown_before_each: bool,
    /// Keep database data on teardown.
    pub keep_data: bool,
    /// Report only; no remote changes.
    pub dry_run: bool,
    /// Permit the destructive `host-loss` scenario.
    pub allow_destructive: bool,
    /// Expected schema version.
    pub expected_schema: Option<u32>,
    /// Report root.
    pub reports_dir: PathBuf,
    /// Generated-config root.
    pub configs_dir: PathBuf,
    /// Provisioner mode.
    pub provision_mode: ProvisionMode,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            selected_topologies: Vec::new(),
            scenarios: Vec::new(),
            skip_bootstrap: false,
            skip_teardown: true,
            teardown_before_each: false,
            keep_data: false,
            dry_run: false,
            allow_destructive: false,
            expected_schema: None,
            reports_dir: crate::lab::report::default_reports_dir(),
            configs_dir: crate::lab::report::default_configs_dir(),
            provision_mode: ProvisionMode::Update,
        }
    }
}

/// The report plus where it was written.
#[derive(Debug, Clone)]
pub struct RunOutcome {
    /// The run.
    pub run: LabRun,
    /// Report paths.
    pub paths: ReportPaths,
}

fn checks_status(checks: &[GateCheck]) -> GateStatus {
    if checks.iter().any(|check| check.status == CheckStatus::Fail) {
        return GateStatus::Failed;
    }
    if checks.is_empty() || checks.iter().all(|check| check.status == CheckStatus::Skip) {
        return GateStatus::Skipped;
    }
    GateStatus::Passed
}

fn scenario(
    kind: ScenarioKind,
    started: Instant,
    checks: Vec<GateCheck>,
    notes: Vec<String>,
) -> ScenarioResult {
    ScenarioResult {
        id: kind,
        title: kind.as_str().replace('-', " "),
        status: checks_status(&checks),
        checks,
        duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        notes,
        error: None,
    }
}

fn scenario_error(kind: ScenarioKind, started: Instant, error: &LabError) -> ScenarioResult {
    ScenarioResult {
        id: kind,
        title: kind.as_str().replace('-', " "),
        status: GateStatus::Failed,
        checks: vec![GateCheck::fail(kind.as_str(), error.to_string())],
        duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        notes: Vec::new(),
        error: Some(error.to_string()),
    }
}

fn unit_of(
    doc: &LabDocument,
    kind: ChaosFaultKind,
    topology: &DerivedTopology,
) -> (String, String) {
    match kind {
        ChaosFaultKind::CoreRestart | ChaosFaultKind::CoreKill => {
            let machine = topology
                .nodes
                .core
                .last()
                .map(|node| node.machine_id.clone())
                .unwrap_or_default();
            (machine, doc.units.core.clone())
        }
        ChaosFaultKind::RedisStop => {
            let machine = topology
                .redis
                .first()
                .map(|node| node.machine_id.clone())
                .unwrap_or_default();
            (machine, doc.units.redis.clone())
        }
        ChaosFaultKind::PgStop => (
            topology.pg_primary.machine_id.clone(),
            doc.units.postgres.clone(),
        ),
    }
}

fn wait_active(runner: &mut dyn LabRunner, machine: &str, unit: &str, budget: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < budget {
        let script = format!("systemctl is-active {}", shell_quote(unit));
        let output = runner.try_capture(machine, &script, true);
        if output.ok() && output.stdout.trim() == "active" {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

fn restart_units(
    doc: &LabDocument,
    topology: &DerivedTopology,
    runner: &mut dyn LabRunner,
    budget: Duration,
) -> Vec<GateCheck> {
    let mut targets: Vec<(String, String)> = Vec::new();
    for node in &topology.nodes.core {
        targets.push((node.machine_id.clone(), doc.units.core.clone()));
    }
    targets.push((
        topology.pg_primary.machine_id.clone(),
        doc.units.postgres.clone(),
    ));
    targets.push((
        topology.pg_primary.machine_id.clone(),
        doc.units.pgbouncer.clone(),
    ));
    if let Some(redis) = topology.redis.first() {
        targets.push((redis.machine_id.clone(), doc.units.redis.clone()));
    }
    targets.push((topology.backup.machine_id.clone(), doc.units.backup.clone()));
    targets.push((
        topology.object_storage.machine_id.clone(),
        doc.units.object_storage.clone(),
    ));
    let mut seen: std::collections::BTreeSet<(String, String)> = std::collections::BTreeSet::new();
    targets.retain(|target| seen.insert(target.clone()));
    let mut checks = Vec::new();
    for (machine, unit) in targets {
        let probe = runner.try_capture(
            &machine,
            &format!("systemctl is-active {}", shell_quote(&unit)),
            true,
        );
        if !probe.ok() || probe.stdout.trim() != "active" {
            checks.push(GateCheck::skip(
                format!("{unit} on {machine}"),
                "unit is not active or not installed; nothing to restart",
            ));
            continue;
        }
        let restart = runner.try_capture(
            &machine,
            &format!("systemctl restart {}", shell_quote(&unit)),
            true,
        );
        if !restart.ok() {
            checks.push(GateCheck::fail(
                format!("{unit} on {machine} restarts"),
                restart.stderr.trim().to_owned(),
            ));
            continue;
        }
        let active = wait_active(runner, &machine, &unit, budget);
        checks.push(if active {
            GateCheck::pass(
                format!("{unit} on {machine} restarts"),
                format!("active within {}s", budget.as_secs()),
            )
        } else {
            GateCheck::fail(
                format!("{unit} on {machine} restarts"),
                format!("not active within {}s", budget.as_secs()),
            )
        });
    }
    checks
}

fn chaos_scenario(
    doc: &LabDocument,
    topology: &DerivedTopology,
    runner: &mut dyn LabRunner,
    intensity: &crate::lab::plan::ResolvedIntensity,
) -> Vec<GateCheck> {
    let fault = chaos_fault(doc);
    let (machine, unit) = unit_of(doc, fault, topology);
    if machine.is_empty() || unit.is_empty() {
        return vec![GateCheck::skip(
            format!("chaos {fault:?}"),
            "the topology has no target for this fault",
        )];
    }
    let mut checks = Vec::new();
    let inject = match fault {
        ChaosFaultKind::CoreKill => format!(
            "systemctl stop {} && pkill -9 -f {} || true",
            shell_quote(&unit),
            shell_quote(&unit)
        ),
        _ => format!("systemctl stop {}", shell_quote(&unit)),
    };
    match runner.try_capture(&machine, &inject, true) {
        output if output.ok() => checks.push(GateCheck::pass(
            format!("fault {} injected", fault.as_str()),
            format!("{unit} on {machine}"),
        )),
        output => checks.push(GateCheck::fail(
            format!("fault {} injected", fault.as_str()),
            output.stderr.trim().to_owned(),
        )),
    }
    let down = runner.try_capture(
        &machine,
        &format!("systemctl is-active {}", shell_quote(&unit)),
        true,
    );
    checks.push(if down.ok() && down.stdout.trim() != "active" {
        GateCheck::pass(
            format!("fault {} target is down", fault.as_str()),
            down.stdout.trim().to_owned(),
        )
    } else {
        GateCheck::fail(
            format!("fault {} target is down", fault.as_str()),
            down.stdout.trim().to_owned(),
        )
    });
    let down_secs = intensity.chaos_down_sec.clamp(1, 60);
    std::thread::sleep(Duration::from_secs(down_secs));
    let restore = runner.try_capture(
        &machine,
        &format!("systemctl start {}", shell_quote(&unit)),
        true,
    );
    if !restore.ok() {
        checks.push(GateCheck::fail(
            format!("fault {} target restored", fault.as_str()),
            restore.stderr.trim().to_owned(),
        ));
        return checks;
    }
    let recovered = wait_active(
        runner,
        &machine,
        &unit,
        Duration::from_secs(intensity.recovery_sec.max(5)),
    );
    checks.push(if recovered {
        GateCheck::pass(
            format!("fault {} target restored", fault.as_str()),
            format!("active within {}s", intensity.recovery_sec.max(5)),
        )
    } else {
        GateCheck::fail(
            format!("fault {} target restored", fault.as_str()),
            "did not become active before the recovery budget",
        )
    });
    checks
}

fn host_loss_scenario(
    doc: &LabDocument,
    topology: &DerivedTopology,
    runner: &mut dyn LabRunner,
    secrets: &LabSecrets,
    intensity: &crate::lab::plan::ResolvedIntensity,
    expected_schema: Option<u32>,
) -> Vec<GateCheck> {
    let machine = topology.pg_primary.machine_id.clone();
    let unit = doc.units.postgres.clone();
    let mut checks = Vec::new();
    match runner.try_capture(
        &machine,
        &format!("systemctl stop {}", shell_quote(&unit)),
        true,
    ) {
        output if output.ok() => checks.push(GateCheck::pass(
            "primary PostgreSQL stopped",
            format!("{unit} on {machine}"),
        )),
        output => checks.push(GateCheck::fail(
            "primary PostgreSQL stopped",
            output.stderr.trim().to_owned(),
        )),
    }
    let mut ctx =
        GateContext::new(doc, topology, intensity, secrets).with_expected_schema(expected_schema);
    let during = crate::lab::gates::migrations_gate(&mut ctx, runner);
    checks.push(if checks_status(&during) == GateStatus::Failed {
        GateCheck::pass(
            "the migrations gate detects the outage",
            "schema_versions query failed while the primary was down",
        )
    } else {
        GateCheck::fail(
            "the migrations gate detects the outage",
            "the migrations gate still passed with the primary down",
        )
    });
    match runner.try_capture(
        &machine,
        &format!("systemctl start {}", shell_quote(&unit)),
        true,
    ) {
        output if output.ok() => checks.push(GateCheck::pass(
            "primary PostgreSQL restarted",
            format!("{unit} on {machine}"),
        )),
        output => checks.push(GateCheck::fail(
            "primary PostgreSQL restarted",
            output.stderr.trim().to_owned(),
        )),
    }
    let recovered = wait_active(
        runner,
        &machine,
        &unit,
        Duration::from_secs(intensity.recovery_sec.max(5)),
    );
    checks.push(if recovered {
        GateCheck::pass(
            "primary PostgreSQL recovers",
            format!("active within {}s", intensity.recovery_sec.max(5)),
        )
    } else {
        GateCheck::fail(
            "primary PostgreSQL recovers",
            "did not become active before the recovery budget",
        )
    });
    let after = crate::lab::gates::migrations_gate(&mut ctx, runner);
    checks.push(if checks_status(&after) == GateStatus::Passed {
        GateCheck::pass(
            "the migrations gate recovers",
            "schema_versions is readable",
        )
    } else {
        GateCheck::fail(
            "the migrations gate recovers",
            "schema_versions is still unreadable",
        )
    });
    checks
}

#[allow(clippy::too_many_arguments)]
fn run_scenario(
    doc: &LabDocument,
    plan: &LabPlan,
    topology: &DerivedTopology,
    kind: ScenarioKind,
    runner: &mut dyn LabRunner,
    secrets: &LabSecrets,
    options: &RunOptions,
    bootstrap_report: &mut Option<BootstrapReport>,
) -> ScenarioResult {
    let started = Instant::now();
    match kind {
        ScenarioKind::Deploy => {
            if options.skip_bootstrap {
                return ScenarioResult::skipped(
                    kind,
                    "deploy",
                    "bootstrap was skipped (--skip-bootstrap / PGCTL_LAB_SKIP_BOOTSTRAP)",
                );
            }
            match bootstrap_report {
                Some(report) => scenario(
                    kind,
                    started,
                    vec![GateCheck::pass(
                        "bootstrap converged",
                        format!(
                            "{} machine(s), {} provisioner host(s), release {}",
                            report.machines.len(),
                            report.provisioned.len(),
                            report
                                .release
                                .as_ref()
                                .map(|release| release.release_id.as_str())
                                .unwrap_or("not configured")
                        ),
                    )],
                    report.notes.clone(),
                ),
                None => scenario_error(
                    kind,
                    started,
                    &LabError::precondition("bootstrap did not run"),
                ),
            }
        }
        ScenarioKind::Pin => match pin_machines(doc, runner) {
            Ok(pinned) => scenario(
                kind,
                started,
                vec![GateCheck::pass(
                    "SSH host keys pinned",
                    format!(
                        "{} machine(s): {}",
                        pinned.len(),
                        pinned
                            .iter()
                            .map(|host| format!("{}={}", host.machine, host.fingerprint))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                )],
                Vec::new(),
            ),
            Err(error) => scenario_error(kind, started, &error),
        },
        ScenarioKind::NoOpRedeploy => {
            let bootstrap_options = BootstrapOptions {
                dry_run: options.dry_run,
                pin: false,
                storage_only: false,
                mode: ProvisionMode::Update,
                secrets_env: secrets_path(options, doc),
                timeout: std::time::Duration::from_secs(15 * 60),
            };
            match bootstrap(doc, plan, runner, secrets, &bootstrap_options) {
                Ok(report) => {
                    let changed: Vec<String> = report
                        .provisioned
                        .iter()
                        .filter(|host| !host.changed.is_empty())
                        .map(|host| format!("{}:{}", host.target, host.machine))
                        .collect();
                    let checks = vec![if changed.is_empty() {
                        GateCheck::pass(
                            "no-op redeploy changes nothing",
                            format!("{} provisioner host(s) converged", report.provisioned.len()),
                        )
                    } else {
                        GateCheck::fail(
                            "no-op redeploy changes nothing",
                            format!("changed: {}", changed.join(", ")),
                        )
                    }];
                    *bootstrap_report = Some(report);
                    scenario(kind, started, checks, Vec::new())
                }
                Err(error) => scenario_error(kind, started, &error),
            }
        }
        ScenarioKind::StorageOnly => {
            let bootstrap_options = BootstrapOptions {
                dry_run: options.dry_run,
                pin: false,
                storage_only: true,
                mode: options.provision_mode,
                secrets_env: secrets_path(options, doc),
                timeout: std::time::Duration::from_secs(15 * 60),
            };
            match bootstrap(doc, plan, runner, secrets, &bootstrap_options) {
                Ok(report) => {
                    let checks = vec![if report.provisioned.is_empty() {
                        GateCheck::fail(
                            "storage provisioners converged",
                            "the plan had no storage host",
                        )
                    } else {
                        GateCheck::pass(
                            "storage provisioners converged",
                            format!("{} host(s)", report.provisioned.len()),
                        )
                    }];
                    scenario(kind, started, checks, report.notes.clone())
                }
                Err(error) => scenario_error(kind, started, &error),
            }
        }
        ScenarioKind::BackupRestore => {
            let mut ctx = GateContext::new(doc, topology, &plan.intensity, secrets)
                .with_expected_schema(options.expected_schema);
            let mut checks = crate::lab::gates::backup_gate(&mut ctx, runner, true);
            checks.extend(crate::lab::gates::ledger_gate(&mut ctx, runner));
            scenario(kind, started, checks, Vec::new())
        }
        ScenarioKind::ObjectStorageParity => {
            let mut ctx = GateContext::new(doc, topology, &plan.intensity, secrets)
                .with_expected_schema(options.expected_schema);
            let checks = crate::lab::gates::object_storage_gate(&mut ctx, runner);
            scenario(kind, started, checks, Vec::new())
        }
        ScenarioKind::RollingRestart => {
            let checks = restart_units(
                doc,
                topology,
                runner,
                Duration::from_secs(plan.intensity.recovery_sec.max(10)),
            );
            scenario(kind, started, checks, Vec::new())
        }
        ScenarioKind::Chaos => {
            let checks = chaos_scenario(doc, topology, runner, &plan.intensity);
            scenario(kind, started, checks, Vec::new())
        }
        ScenarioKind::HostLoss => {
            if !options.allow_destructive {
                return ScenarioResult::skipped(
                    kind,
                    "host loss",
                    "destructive: set PGCTL_LAB_ALLOW_DESTRUCTIVE=1 (or chaos.allowDestructive=true) to run it",
                );
            }
            let checks = host_loss_scenario(
                doc,
                topology,
                runner,
                secrets,
                &plan.intensity,
                options.expected_schema,
            );
            scenario(kind, started, checks, Vec::new())
        }
    }
}

fn secrets_path(options: &RunOptions, doc: &LabDocument) -> Option<PathBuf> {
    if doc.release.is_none() || options.dry_run {
        return None;
    }
    Some(
        options
            .configs_dir
            .join(format!("lab-secrets.{}.env", doc.lab.name)),
    )
}

/// Execute the selected scenarios and gates for every selected topology.
pub fn run_lab(
    doc: &LabDocument,
    plan: &LabPlan,
    runner: &mut dyn LabRunner,
    secrets: &LabSecrets,
    options: &RunOptions,
) -> Result<RunOutcome, LabError> {
    let started_at = now_utc();
    let id = run_id(&plan.document_hash);
    let scenarios: Vec<ScenarioKind> = if options.scenarios.is_empty() {
        plan.scenarios.clone()
    } else {
        options.scenarios.clone()
    };
    if plan.topologies.is_empty() {
        return Err(LabError::precondition(
            "no topology selected; run `pgctl lab plan` to see the derived ids",
        ));
    }
    if let Some(path) = secrets_path(options, doc) {
        if !options.dry_run {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| LabError::Io {
                    path: parent.display().to_string(),
                    message: error.to_string(),
                })?;
            }
            secrets.write_env_file(&path)?;
        }
    }
    let mut topology_runs: Vec<TopologyRun> = Vec::new();
    for topology in &plan.topologies {
        let topology_started = now_utc();
        let mut bootstrap_report: Option<BootstrapReport> = None;
        let mut error: Option<String> = None;
        if options.teardown_before_each && !options.skip_teardown && !options.dry_run {
            let report = teardown(
                doc,
                runner,
                &TeardownOptions {
                    remove_data: !options.keep_data,
                    stop_services: true,
                    machines: Some(topology.machines_used.clone()),
                },
            )?;
            if !report.refused.is_empty() {
                return Err(LabError::precondition(format!(
                    "teardown refused on unmarked machine(s) {}; run `pgctl lab bootstrap` first",
                    report.refused.join(", ")
                )));
            }
        }
        if !options.skip_bootstrap {
            let pin = scenarios.contains(&ScenarioKind::Pin);
            let bootstrap_options = BootstrapOptions {
                dry_run: options.dry_run,
                pin,
                storage_only: scenarios.iter().all(|scenario| {
                    matches!(scenario, ScenarioKind::StorageOnly | ScenarioKind::Pin)
                }),
                mode: options.provision_mode,
                secrets_env: secrets_path(options, doc),
                timeout: std::time::Duration::from_secs(15 * 60),
            };
            match bootstrap(doc, plan, runner, secrets, &bootstrap_options) {
                Ok(report) => bootstrap_report = Some(report),
                Err(bootstrap_error) => {
                    error = Some(bootstrap_error.to_string());
                }
            }
        }
        let mut scenario_results: Vec<ScenarioResult> = Vec::new();
        for kind in &scenarios {
            if error.is_some() {
                scenario_results.push(ScenarioResult::skipped(
                    *kind,
                    kind.as_str(),
                    "not run: bootstrap failed",
                ));
                continue;
            }
            scenario_results.push(run_scenario(
                doc,
                plan,
                topology,
                *kind,
                runner,
                secrets,
                options,
                &mut bootstrap_report,
            ));
        }
        let gates = if error.is_some() {
            Vec::new()
        } else {
            let mut ctx = GateContext::new(doc, topology, &plan.intensity, secrets)
                .with_expected_schema(options.expected_schema);
            run_gates(&mut ctx, runner, &[], GateOptions::default())
        };
        let scenarios_ok = scenario_results.iter().all(ScenarioResult::is_acceptable);
        let gates_ok = error.is_some() || topology_passed(&gates);
        let passed = error.is_none() && scenarios_ok && gates_ok;
        topology_runs.push(TopologyRun {
            topology: topology.clone(),
            bootstrap: bootstrap_report,
            scenarios: scenario_results,
            gates,
            passed,
            started_at: topology_started,
            finished_at: now_utc(),
            error,
        });
    }
    let run = LabRun {
        run_id: id,
        lab: doc.lab.name.clone(),
        document_hash: plan.document_hash.clone(),
        intensity: plan.intensity.clone(),
        intensity_hash: plan.intensity_hash.clone(),
        scenarios,
        machines: plan.machines.clone(),
        topologies: topology_runs,
        skipped_families: plan.skipped.clone(),
        started_at,
        finished_at: now_utc(),
        problems: plan.problems.clone(),
        git_commit: git_commit(),
    };
    let mut known: Vec<String> = secrets.secret_values();
    let environment: std::collections::BTreeMap<String, String> = std::env::vars().collect();
    known.extend(crate::lab::model::secret_values(doc, &environment));
    let paths = write_report(&run, &options.reports_dir, &known)?;
    Ok(RunOutcome { run, paths })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::model::parse_lab_document;
    use crate::lab::plan::{build_plan, resolve_intensity};
    use crate::lab::remote::fake::FakeLabRunner;
    use crate::lab::secrets::LabSecrets;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    const DOC: &str = r#"
    {
      "version": 1,
      "lab": { "name": "run-lab" },
      "ssh": { "user": "lab", "keyPath": "~/.ssh/lab" },
      "machines": [
        { "id": "a", "address": "10.0.0.71",
          "roles": ["controller", "core", "edge", "storage", "cache", "logs", "backup", "fake-rails"] },
        { "id": "b", "address": "10.0.0.72",
          "roles": ["storage", "cache", "logs", "backup", "object", "vault"] }
      ],
      "services": { "objectStore": { "machine": "b" } },
      "scenarios": ["pin", "no-op-redeploy"],
      "intensity": { "preset": "smoke" }
    }
    "#;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pgctl-lab-run-{name}-{}-{}-{unique}",
            std::process::id(),
            crate::util::now_unix()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    fn secrets() -> LabSecrets {
        LabSecrets::from_map(BTreeMap::from([
            (
                crate::lab::secrets::PG_DB_PASSWORD.to_owned(),
                "pg-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::REDIS_PASSWORD.to_owned(),
                "redis-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::PG_REPLICATION_PASSWORD.to_owned(),
                "repl-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::AUDIT_DB_PASSWORD.to_owned(),
                "audit-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::LOG_DB_PASSWORD.to_owned(),
                "log-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::FAKE_RAILS_ADMIN_PASSWORD.to_owned(),
                "fake-pass-123456".to_owned(),
            ),
            ("pg_app_password".to_owned(), "app-pass-123456".to_owned()),
            (
                "pgw_owner_password".to_owned(),
                "owner-pass-123456".to_owned(),
            ),
            (
                "object_storage_kek_keyring".to_owned(),
                "kek-version-1:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
            ),
        ]))
    }

    fn healthy_runner() -> FakeLabRunner {
        FakeLabRunner::new()
            .respond("hostname", "vm\n")
            .respond("SUDO_OK", "SUDO_OK\n")
            .respond("SELECT 1", "1")
            .respond("SHOW ssl", "on")
            .respond("FROM schema_versions ORDER BY id", "47")
            .respond("count(*)::text FROM schema_versions", "53")
            .respond("COALESCE(SUM(CASE WHEN", "0")
            .respond("FULL OUTER JOIN", "0")
            .respond("gl_shard_checkpoints", "0")
            .respond("FROM storage_objects", "2")
            .respond("PING", "PONG")
            .respond("DBSIZE", "3")
            .respond("find ", "2\n")
            .respond(
                "/v1/overview",
                r#"{"healthy":true,"latestDrill":null,"backups":[]}"#,
            )
            .respond("/health", "200")
            .respond("openssl s_client", "CONNECTION ESTABLISHED")
            .respond("systemctl is-active", "active")
            .respond("systemctl restart", "")
            .respond("systemctl stop", "")
            .respond("systemctl start", "")
            .mark("a")
            .mark("b")
    }

    #[test]
    fn a_dry_run_produces_a_report_and_certifies_a_healthy_stack() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secrets = secrets();
        let mut runner = healthy_runner();
        let dir = temp_dir("dry");
        let options = RunOptions {
            dry_run: true,
            skip_bootstrap: false,
            scenarios: vec![ScenarioKind::Pin],
            reports_dir: dir.clone(),
            configs_dir: dir.join("configs"),
            expected_schema: Some(47),
            ..RunOptions::default()
        };
        let outcome = run_lab(&doc, &plan, &mut runner, &secrets, &options).expect("run");
        assert!(outcome.paths.markdown.is_file());
        assert!(outcome.run.run_id.len() > 8);
        assert!(outcome
            .run
            .topologies
            .iter()
            .all(|topology| topology.passed));
        let markdown = std::fs::read_to_string(&outcome.paths.markdown).expect("markdown");
        assert!(markdown.contains("CERTIFIED"));
        assert!(!markdown.contains("pg-pass-123456"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_loss_is_skipped_without_the_destructive_opt_in() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secrets = secrets();
        let mut runner = healthy_runner();
        let dir = temp_dir("hostloss");
        let options = RunOptions {
            dry_run: true,
            skip_bootstrap: true,
            skip_teardown: true,
            scenarios: vec![ScenarioKind::HostLoss],
            reports_dir: dir.clone(),
            configs_dir: dir.join("configs"),
            ..RunOptions::default()
        };
        let outcome = run_lab(&doc, &plan, &mut runner, &secrets, &options).expect("run");
        let scenario = &outcome.run.topologies[0].scenarios[0];
        assert_eq!(scenario.status, GateStatus::Skipped);
        assert!(scenario
            .checks
            .iter()
            .any(|check| check.detail.contains("PGCTL_LAB_ALLOW_DESTRUCTIVE")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_scenario_prevents_certification() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secrets = secrets();
        let mut runner = healthy_runner().fail("hostname", 255, "unreachable");
        let dir = temp_dir("fail");
        let options = RunOptions {
            dry_run: false,
            skip_bootstrap: false,
            scenarios: vec![ScenarioKind::Deploy],
            reports_dir: dir.clone(),
            configs_dir: dir.join("configs"),
            ..RunOptions::default()
        };
        let outcome = run_lab(&doc, &plan, &mut runner, &secrets, &options).expect("run");
        assert!(!outcome.run.passed());
        assert_eq!(outcome.run.verdict(), "NOT CERTIFIED");
        assert!(outcome
            .run
            .topologies
            .iter()
            .any(|topology| topology.error.is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scenarios_are_reported_in_the_safe_order() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        assert_eq!(
            plan.scenarios,
            vec![ScenarioKind::Pin, ScenarioKind::NoOpRedeploy]
        );
        let intensity = resolve_intensity(
            crate::lab::model::IntensityPreset::Smoke,
            &Default::default(),
        )
        .expect("intensity");
        assert_eq!(intensity.target_tps, 20);
    }
}
