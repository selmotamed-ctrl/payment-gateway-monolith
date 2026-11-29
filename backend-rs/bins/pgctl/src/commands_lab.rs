//! `pgctl lab validate|plan|bootstrap|run|teardown`.
//!
//! `LabCommand` has no per-command flags, so the operator supplies the lab document through the
//! global `--config <lab.json|lab.toml>` (or `PGCTL_LAB_FILE`) and the remaining knobs through
//! documented `PGCTL_LAB_*` environment variables. Every value that reaches stdout/stderr is
//! redacted; the run report is written under `backend-rs/tools/lab/reports/<run-id>/`.
//!
//! Exit codes follow the rest of `pgctl`: 0 success, 1 failure (validation errors, failed gates,
//! refused teardown), 2 usage, 3 a missing precondition.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pg_deploy_plan::storage::ProvisionMode;

use crate::cli::{Cli, LabCommand};
use crate::commands::{Report, EXIT_FAILURE, EXIT_USAGE};
use crate::lab::bootstrap::{bootstrap, teardown, write_env_files, BootstrapOptions, TeardownOptions};
use crate::lab::model::{
    load_lab_document, validate_document, IntensityPreset, LabDocument, LabError, LabProblem,
    ScenarioKind,
};
use crate::lab::plan::{build_plan, describe_topology};
use crate::lab::remote::{
    default_known_hosts, default_state_dir, LabRunnerOptions, SshLabRunner, DEFAULT_TIMEOUT,
};
use crate::lab::report::{default_configs_dir, default_reports_dir};
use crate::lab::run::{run_lab, RunOptions};
use crate::lab::secrets::{load_or_create_lab_secrets, LabSecrets};
use crate::redact;

/// `pgctl lab …`.
#[must_use]
pub fn run(cli: &Cli, command: &LabCommand) -> Report {
    let environment = environment();
    let selection = match resolve_selection(cli, &environment, command) {
        Ok(selection) => selection,
        Err(report) => return report,
    };
    match command {
        LabCommand::Validate => run_validate(cli, &selection, &environment),
        LabCommand::Plan => run_plan(cli, &selection),
        LabCommand::Bootstrap => run_bootstrap(cli, &selection, &environment),
        LabCommand::Run => run_run(cli, &selection, &environment),
        LabCommand::Teardown => run_teardown(cli, &selection, &environment),
    }
}

fn environment() -> BTreeMap<String, String> {
    std::env::vars().collect()
}

fn flag(environment: &BTreeMap<String, String>, name: &str) -> bool {
    environment.get(name).is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn value<'a>(environment: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    environment
        .get(name)
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty())
}

fn list(environment: &BTreeMap<String, String>, name: &str) -> Vec<String> {
    value(environment, name)
        .map(|text| {
            text.split(',')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The resolved document, its path and the topology selection.
struct Selection {
    file: PathBuf,
    doc: LabDocument,
    topologies: Vec<String>,
    problems: Vec<LabProblem>,
}

fn lab_file(cli: &Cli, environment: &BTreeMap<String, String>) -> PathBuf {
    if let Some(path) = value(environment, "PGCTL_LAB_FILE") {
        return PathBuf::from(path);
    }
    if let Some(path) = &cli.config {
        return path.clone();
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/lab/lab.json")
}

fn resolve_selection(
    cli: &Cli,
    environment: &BTreeMap<String, String>,
    _command: &LabCommand,
) -> Result<Selection, Report> {
    let file = lab_file(cli, environment);
    let mut doc = load_lab_document(&file).map_err(|error| {
        let hint = if file.is_file() {
            String::new()
        } else {
            format!(
                " (the default lab document is {}; create it or pass --config <lab.json>)",
                file.display()
            )
        };
        Report::failure(format!(
            "{}: {}{hint}",
            file.display(),
            error
        ))
    })?;
    if let Some(preset) = value(environment, "PGCTL_LAB_INTENSITY") {
        doc.intensity.preset = preset
            .parse::<IntensityPreset>()
            .map_err(usage_report)?;
    }
    let scenarios = list(environment, "PGCTL_LAB_SCENARIOS");
    if !scenarios.is_empty() {
        let mut parsed = Vec::new();
        for scenario in scenarios {
            parsed.push(
                scenario
                    .parse::<ScenarioKind>()
                    .map_err(usage_report)?,
            );
        }
        doc.scenarios = parsed;
    }
    let topologies = list(environment, "PGCTL_LAB_TOPOLOGIES");
    let problems = validate_document(&doc);
    if problems.iter().any(LabProblem::is_error) {
        let stderr: Vec<String> = problems
            .iter()
            .filter(|problem| problem.is_error())
            .map(|problem| redact::redact_line(&problem.render()))
            .collect();
        return Err(Report {
            exit: EXIT_FAILURE,
            stdout: Vec::new(),
            stderr,
        });
    }
    Ok(Selection {
        file,
        doc,
        topologies,
        problems,
    })
}

fn failure(error: LabError) -> Report {
    Report::failure(redact::redact_line(&error.to_string()))
}

fn usage_report(error: String) -> Report {
    Report::usage(error)
}

fn secrets_dir(environment: &BTreeMap<String, String>) -> PathBuf {
    value(environment, "PGCTL_LAB_SECRETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| default_configs_dir().join("secrets"))
}

fn provision_mode(environment: &BTreeMap<String, String>) -> Result<ProvisionMode, Report> {
    match value(environment, "PGCTL_LAB_PROVISION_MODE") {
        None => Ok(ProvisionMode::Update),
        Some(value) => ProvisionMode::parse(value).ok_or_else(|| {
            Report::usage(format!(
                "PGCTL_LAB_PROVISION_MODE={value} is invalid; expected fresh or update"
            ))
        }),
    }
}

fn expected_schema(environment: &BTreeMap<String, String>) -> Result<Option<u32>, Report> {
    value(environment, "PGCTL_LAB_EXPECTED_SCHEMA")
        .map(|value| {
            value.parse::<u32>().map_err(|_| {
                Report::usage(format!(
                    "PGCTL_LAB_EXPECTED_SCHEMA={value} is not a schema version"
                ))
            })
        })
        .transpose()
}

fn open_runner(
    doc: &LabDocument,
    secrets: Option<&LabSecrets>,
    environment: &BTreeMap<String, String>,
    dry_run: bool,
) -> Result<SshLabRunner, LabError> {
    let known_hosts = value(environment, "PGCTL_LAB_KNOWN_HOSTS")
        .map(PathBuf::from)
        .unwrap_or_else(default_known_hosts);
    let state_dir = value(environment, "PGCTL_LAB_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(default_state_dir);
    let mut redaction: Vec<String> = secrets.map(LabSecrets::secret_values).unwrap_or_default();
    redaction.extend(crate::lab::model::secret_values(doc, environment));
    SshLabRunner::open(
        doc,
        LabRunnerOptions {
            known_hosts,
            state_dir,
            dry_run,
            allow_unpinned: flag(environment, "PGCTL_LAB_ALLOW_UNPINNED"),
            secrets: redaction,
            environment: environment.clone(),
            timeout: DEFAULT_TIMEOUT,
        },
    )
}

fn write_secrets_env(
    doc: &LabDocument,
    secrets: &LabSecrets,
    _environment: &BTreeMap<String, String>,
) -> Result<Option<PathBuf>, LabError> {
    if doc.release.is_none() {
        return Ok(None);
    }
    let directory = default_configs_dir();
    std::fs::create_dir_all(&directory).map_err(|error| LabError::Io {
        path: directory.display().to_string(),
        message: error.to_string(),
    })?;
    let path = directory.join(format!("lab-secrets.{}.env", doc.lab.name));
    secrets.write_env_file(&path)?;
    Ok(Some(path))
}

// ---------------------------------------------------------------------------
// validate
// ---------------------------------------------------------------------------

fn run_validate(
    cli: &Cli,
    selection: &Selection,
    environment: &BTreeMap<String, String>,
) -> Report {
    let plan = match build_plan(&selection.doc, &selection.topologies) {
        Ok(plan) => plan,
        Err(error) => return failure(error),
    };
    let offline = flag(environment, "PGCTL_LAB_OFFLINE");
    let mut connectivity: Vec<(String, bool, String)> = Vec::new();
    if offline {
        connectivity.push((
            "(connectivity)".to_owned(),
            true,
            "skipped: PGCTL_LAB_OFFLINE=1".to_owned(),
        ));
    } else if flag(environment, "PGCTL_LAB_DRY_RUN") {
        connectivity.push((
            "(connectivity)".to_owned(),
            true,
            "skipped: PGCTL_LAB_DRY_RUN=1".to_owned(),
        ));
    } else {
        match open_runner(&selection.doc, None, environment, false) {
            Ok(mut runner) => {
                let checks = crate::lab::bootstrap::verify_machines(&selection.doc, &mut runner);
                let redactor = runner.redactor().clone();
                runner.close();
                for check in checks {
                    connectivity.push((
                        check.machine,
                        check.ok,
                        redactor.redact(&check.detail),
                    ));
                }
            }
            Err(error) => connectivity.push((
                "(connectivity)".to_owned(),
                false,
                redact::redact_line(&error.to_string()),
            )),
        }
    }
    let failed = connectivity.iter().any(|(_, ok, _)| !ok);
    if cli.json {
        let payload = serde_json::json!({
            "file": selection.file.display().to_string(),
            "lab": selection.doc.lab.name,
            "machines": selection.doc.machines.len(),
            "topologies": plan.topologies.iter().map(|topology| topology.id.clone()).collect::<Vec<_>>(),
            "skippedFamilies": plan.skipped,
            "problems": selection.problems,
            "connectivity": connectivity.iter().map(|(machine, ok, detail)| serde_json::json!({
                "machine": machine,
                "ok": ok,
                "detail": detail,
            })).collect::<Vec<_>>(),
            "valid": !failed,
        });
        let mut text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned());
        text.push('\n');
        return Report {
            exit: if failed { EXIT_FAILURE } else { 0 },
            stdout: vec![text],
            stderr: Vec::new(),
        };
    }
    let mut stdout = vec![format!(
        "lab {}: {} machine(s), {} topology(ies) derived, document ok",
        selection.doc.lab.name,
        selection.doc.machines.len(),
        plan.topologies.len()
    )];
    for skipped in &plan.skipped {
        stdout.push(format!(
            "  (family {} skipped: {})",
            skipped.family.as_str(),
            skipped.reason
        ));
    }
    for problem in &selection.problems {
        stdout.push(format!("  {}", problem.render()));
    }
    for (machine, ok, detail) in &connectivity {
        stdout.push(format!(
            "  {} {}: {detail}",
            if *ok { "OK  " } else { "FAIL" },
            machine
        ));
    }
    let mut stderr = Vec::new();
    if failed {
        stderr.push(
            "connectivity failed; pin the host keys (PGCTL_LAB_PIN=1) or run with PGCTL_LAB_OFFLINE=1 to validate the document only"
                .to_owned(),
        );
    }
    Report {
        exit: if failed { EXIT_FAILURE } else { 0 },
        stdout,
        stderr,
    }
}

// ---------------------------------------------------------------------------
// plan
// ---------------------------------------------------------------------------

fn run_plan(cli: &Cli, selection: &Selection) -> Report {
    let plan = match build_plan(&selection.doc, &selection.topologies) {
        Ok(plan) => plan,
        Err(error) => return failure(error),
    };
    let configs = default_configs_dir().join(&selection.doc.lab.name);
    let paths = match write_env_files(&selection.doc, &plan, &configs) {
        Ok(paths) => paths,
        Err(error) => return failure(error),
    };
    if cli.json {
        let mut text = plan.to_json_pretty();
        if !text.ends_with('\n') {
            text.push('\n');
        }
        return Report::ok(vec![text]);
    }
    let mut lines = vec![format!(
        "lab {}: {} machine(s), document sha256 {}",
        plan.lab,
        plan.machines.len(),
        plan.document_hash
    )];
    lines.push(format!(
        "intensity {}: {} TPS x {}s, concurrency {}, gates {}",
        plan.intensity.preset,
        plan.intensity.target_tps,
        plan.intensity.duration_sec,
        plan.intensity.concurrency,
        crate::lab::gates::all_gate_ids()
            .iter()
            .map(|gate| gate.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    ));
    for skipped in &plan.skipped {
        lines.push(format!(
            "  (family {} skipped: {})",
            skipped.family.as_str(),
            skipped.reason
        ));
    }
    lines.push(format!("{} topology(ies) selected:", plan.topologies.len()));
    for topology in &plan.topologies {
        lines.push(describe_topology(&selection.doc, topology));
    }
    lines.push(format!(
        "{} step(s); deploy.env projections (0600, secrets redacted) in {}",
        plan.steps.len(),
        configs.display()
    ));
    for path in &paths {
        lines.push(format!("  {}", path.display()));
    }
    for step in &plan.steps {
        lines.push(format!(
            "  {:>3} {:<12} {:<20} {}",
            step.order,
            step.id,
            step.machine.as_deref().unwrap_or("-"),
            step.description
        ));
    }
    Report::ok(lines)
}

// ---------------------------------------------------------------------------
// bootstrap
// ---------------------------------------------------------------------------

fn run_bootstrap(
    cli: &Cli,
    selection: &Selection,
    environment: &BTreeMap<String, String>,
) -> Report {
    let plan = match build_plan(&selection.doc, &selection.topologies) {
        Ok(plan) => plan,
        Err(error) => return failure(error),
    };
    let dry_run = flag(environment, "PGCTL_LAB_DRY_RUN");
    let secrets = match load_or_create_lab_secrets(
        &selection.doc,
        &secrets_dir(environment),
        environment,
    ) {
        Ok(secrets) => secrets,
        Err(error) => return failure(error),
    };
    let secrets_env = match write_secrets_env(&selection.doc, &secrets, environment) {
        Ok(path) => path,
        Err(error) => return failure(error),
    };
    let mut runner = match open_runner(&selection.doc, Some(&secrets), environment, dry_run) {
        Ok(runner) => runner,
        Err(error) => return failure(error),
    };
    let mode = match provision_mode(environment) {
        Ok(mode) => mode,
        Err(report) => return report,
    };
    let options = BootstrapOptions {
        dry_run,
        pin: flag(environment, "PGCTL_LAB_PIN"),
        storage_only: flag(environment, "PGCTL_LAB_STORAGE_ONLY"),
        mode,
        secrets_env,
        timeout: DEFAULT_TIMEOUT,
    };
    let report = match bootstrap(&selection.doc, &plan, &mut runner, &secrets, &options) {
        Ok(report) => report,
        Err(error) => {
            runner.close();
            return failure(error);
        }
    };
    let redactor = runner.redactor().clone();
    runner.close();
    if cli.json {
        let payload = serde_json::json!({
            "lab": selection.doc.lab.name,
            "bootstrap": report,
        });
        let mut text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned());
        text.push('\n');
        return Report::ok(vec![text]);
    }
    let mut lines = vec![format!(
        "lab {} bootstrap: {} machine(s), {} pinned, {} provisioner host(s)",
        selection.doc.lab.name,
        report.machines.len(),
        report.pinned.len(),
        report.provisioned.len()
    )];
    for check in &report.machines {
        lines.push(format!(
            "  {} {}: {}",
            if check.ok { "OK  " } else { "FAIL" },
            check.machine,
            check.detail
        ));
    }
    for host in &report.provisioned {
        lines.push(format!(
            "  {} {}: {} changed, {} skipped",
            host.target,
            host.machine,
            host.changed.len(),
            host.skipped.len()
        ));
    }
    if let Some(release) = &report.release {
        lines.push(format!(
            "  release {}: {} host(s), {} service(s)",
            release.release_id,
            release.hosts.len(),
            release.installed.len()
        ));
        for note in &release.notes {
            lines.push(format!("  note: {note}"));
        }
    }
    for note in &report.notes {
        lines.push(format!("  note: {note}"));
    }
    let stdout = lines
        .into_iter()
        .map(|line| redactor.redact(&line))
        .collect();
    Report::ok(stdout)
}

// ---------------------------------------------------------------------------
// run
// ---------------------------------------------------------------------------

fn run_run(
    cli: &Cli,
    selection: &Selection,
    environment: &BTreeMap<String, String>,
) -> Report {
    let plan = match build_plan(&selection.doc, &selection.topologies) {
        Ok(plan) => plan,
        Err(error) => return failure(error),
    };
    if plan.topologies.is_empty() {
        return Report::failure(
            "no topology selected; run `pgctl lab plan` to see the derived ids".to_owned(),
        );
    }
    let dry_run = flag(environment, "PGCTL_LAB_DRY_RUN");
    let secrets = match load_or_create_lab_secrets(
        &selection.doc,
        &secrets_dir(environment),
        environment,
    ) {
        Ok(secrets) => secrets,
        Err(error) => return failure(error),
    };
    let mut runner = match open_runner(&selection.doc, Some(&secrets), environment, dry_run) {
        Ok(runner) => runner,
        Err(error) => return failure(error),
    };
    let mode = match provision_mode(environment) {
        Ok(mode) => mode,
        Err(report) => return report,
    };
    let expected = match expected_schema(environment) {
        Ok(value) => value,
        Err(report) => return report,
    };
    let allow_destructive = flag(environment, "PGCTL_LAB_ALLOW_DESTRUCTIVE")
        || selection
            .doc
            .intensity
            .overrides
            .chaos
            .as_ref()
            .and_then(|chaos| chaos.allow_destructive)
            .unwrap_or(false);
    let options = RunOptions {
        selected_topologies: selection.topologies.clone(),
        scenarios: Vec::new(),
        skip_bootstrap: flag(environment, "PGCTL_LAB_SKIP_BOOTSTRAP"),
        skip_teardown: !flag(environment, "PGCTL_LAB_TEARDOWN_BEFORE"),
        teardown_before_each: flag(environment, "PGCTL_LAB_TEARDOWN_BEFORE"),
        keep_data: flag(environment, "PGCTL_LAB_KEEP_DATA"),
        dry_run,
        allow_destructive,
        expected_schema: expected,
        reports_dir: default_reports_dir(),
        configs_dir: default_configs_dir(),
        provision_mode: mode,
    };
    let outcome = match run_lab(
        &selection.doc,
        &plan,
        &mut runner,
        &secrets,
        &options,
    ) {
        Ok(outcome) => outcome,
        Err(error) => {
            runner.close();
            return failure(error);
        }
    };
    let redactor = runner.redactor().clone();
    runner.close();
    if cli.json {
        let payload = serde_json::json!({
            "runId": outcome.run.run_id,
            "lab": outcome.run.lab,
            "verdict": outcome.run.verdict(),
            "passed": outcome.run.passed(),
            "report": {
                "markdown": outcome.paths.markdown.display().to_string(),
                "json": outcome.paths.json.display().to_string(),
            },
            "topologies": outcome.run.topologies.iter().map(|topology| serde_json::json!({
                "id": topology.topology.id,
                "passed": topology.passed,
                "gates": topology.gates.iter().map(|gate| serde_json::json!({
                    "gate": gate.gate.as_str(),
                    "status": gate.status.as_str(),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        });
        let mut text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned());
        text.push('\n');
        return Report {
            exit: if outcome.run.passed() { 0 } else { EXIT_FAILURE },
            stdout: vec![text],
            stderr: Vec::new(),
        };
    }
    let mut lines = vec![
        format!(
            "lab {} run {}: {}",
            outcome.run.lab,
            outcome.run.run_id,
            outcome.run.verdict()
        ),
        format!(
            "  report: {}\n  json:   {}",
            outcome.paths.markdown.display(),
            outcome.paths.json.display()
        ),
    ];
    for topology in &outcome.run.topologies {
        let (passed, failed, skipped, not_run) = topology.gate_counts();
        lines.push(format!(
            "  {} ({}): {} — gates {passed} passed / {failed} failed / {skipped} skipped / {not_run} not run",
            topology.topology.id,
            topology.topology.family.as_str(),
            if topology.passed {
                "CERTIFIED"
            } else {
                "NOT CERTIFIED"
            }
        ));
        if let Some(error) = &topology.error {
            lines.push(format!("    error: {error}"));
        }
        for scenario in &topology.scenarios {
            lines.push(format!(
                "    scenario {}: {}",
                scenario.id.as_str(),
                scenario.status.as_str()
            ));
        }
        for gate in &topology.gates {
            lines.push(format!(
                "    gate {}: {}",
                gate.gate.as_str(),
                gate.status.as_str()
            ));
        }
    }
    let stdout = lines
        .into_iter()
        .map(|line| redactor.redact(&line))
        .collect();
    Report {
        exit: if outcome.run.passed() {
            0
        } else {
            EXIT_FAILURE
        },
        stdout,
        stderr: Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// teardown
// ---------------------------------------------------------------------------

fn run_teardown(
    cli: &Cli,
    selection: &Selection,
    environment: &BTreeMap<String, String>,
) -> Report {
    let machines = list(environment, "PGCTL_LAB_MACHINES");
    let dry_run = flag(environment, "PGCTL_LAB_DRY_RUN");
    let targets: Vec<String> = selection
        .doc
        .machines
        .iter()
        .filter(|machine| machines.is_empty() || machines.contains(&machine.id))
        .map(|machine| machine.id.clone())
        .collect();
    if dry_run {
        return Report::ok(vec![format!(
            "teardown (dry run): would clean {}",
            targets.join(", ")
        )]);
    }
    let mut runner = match open_runner(&selection.doc, None, environment, false) {
        Ok(runner) => runner,
        Err(error) => return failure(error),
    };
    let options = TeardownOptions {
        remove_data: !flag(environment, "PGCTL_LAB_KEEP_DATA"),
        stop_services: !flag(environment, "PGCTL_LAB_KEEP_SERVICES"),
        machines: if machines.is_empty() {
            None
        } else {
            Some(machines)
        },
    };
    let report = match teardown(&selection.doc, &mut runner, &options) {
        Ok(report) => report,
        Err(error) => {
            runner.close();
            return failure(error);
        }
    };
    let redactor = runner.redactor().clone();
    runner.close();
    if cli.json {
        let mut text = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned());
        text.push('\n');
        return Report {
            exit: if report.refused.is_empty() {
                0
            } else {
                EXIT_FAILURE
            },
            stdout: vec![text],
            stderr: Vec::new(),
        };
    }
    let mut stderr = Vec::new();
    if !report.refused.is_empty() {
        stderr.push(format!(
            "teardown refused on unmarked machine(s) {}: run `pgctl lab bootstrap` first (the marker file is the safety gate)",
            report.refused.join(", ")
        ));
    }
    Report {
        exit: if report.refused.is_empty() {
            0
        } else {
            EXIT_FAILURE
        },
        stdout: vec![redactor.redact(&format!(
            "teardown: cleaned {}; refused {}",
            if report.cleaned.is_empty() {
                "-".to_owned()
            } else {
                report.cleaned.join(", ")
            },
            if report.refused.is_empty() {
                "-".to_owned()
            } else {
                report.refused.join(", ")
            }
        ))],
        stderr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::model::parse_lab_document;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    const DOC: &str = r#"
    {
      "version": 1,
      "lab": { "name": "cli-lab" },
      "ssh": { "user": "lab", "keyPath": "~/.ssh/lab" },
      "machines": [
        { "id": "a", "address": "10.0.0.81",
          "roles": ["controller", "core", "edge", "storage", "cache", "logs", "backup", "object", "fake-rails"] }
      ],
      "services": { "objectStore": { "machine": "a" } }
    }
    "#;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pgctl-lab-cli-{name}-{}-{}-{unique}",
            std::process::id(),
            crate::util::now_unix()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn a_bad_preset_or_scenario_is_a_usage_error() {
        assert!("smoke".parse::<IntensityPreset>().is_ok());
        assert!("SMOKE".parse::<IntensityPreset>().is_ok());
        assert!("nope".parse::<IntensityPreset>().is_err());
        assert_eq!(
            "no-op-redeploy".parse::<ScenarioKind>().expect("scenario"),
            ScenarioKind::NoOpRedeploy
        );
        assert_eq!(
            "storage_only".parse::<ScenarioKind>().expect("alias"),
            ScenarioKind::StorageOnly
        );
        assert!("nonsense".parse::<ScenarioKind>().is_err());
    }

    #[test]
    fn the_plan_writes_redacted_env_files() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let dir = temp_dir("plan");
        let paths = write_env_files(&doc, &plan, &dir).expect("write");
        assert!(!paths.is_empty());
        for path in &paths {
            let text = std::fs::read_to_string(path).expect("read");
            assert!(text.contains("PG_DB_PASSWORD=***"));
            assert!(text.contains("DEPLOY_ENV=test"));
        }
        let configs = default_configs_dir();
        assert!(configs.ends_with("tools/lab/configs"));
        let reports = default_reports_dir();
        assert!(reports.ends_with("tools/lab/reports"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_selection_honours_explicit_paths_and_offline_validation() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let problems = validate_document(&doc);
        assert!(!problems.iter().any(LabProblem::is_error));
        let selection = Selection {
            file: PathBuf::from("lab.json"),
            doc,
            topologies: Vec::new(),
            problems,
        };
        let mut environment = BTreeMap::new();
        environment.insert("PGCTL_LAB_OFFLINE".to_owned(), "1".to_owned());
        let cli = Cli {
            json: true,
            verbose: false,
            config: None,
            command: crate::cli::Command::Lab {
                command: LabCommand::Validate,
            },
        };
        let report = run_validate(&cli, &selection, &environment);
        assert_eq!(report.exit, 0);
        let payload: serde_json::Value =
            serde_json::from_str(report.stdout.first().expect("stdout")).expect("json");
        assert_eq!(payload["valid"], serde_json::json!(true));
        assert!(payload["connectivity"][0]["detail"]
            .as_str()
            .is_some_and(|detail| detail.contains("OFFLINE")));
    }

    #[test]
    fn run_options_map_the_environment() {
        let mut environment = BTreeMap::new();
        environment.insert("PGCTL_LAB_SKIP_BOOTSTRAP".to_owned(), "1".to_owned());
        environment.insert("PGCTL_LAB_ALLOW_DESTRUCTIVE".to_owned(), "true".to_owned());
        environment.insert("PGCTL_LAB_EXPECTED_SCHEMA".to_owned(), "46".to_owned());
        environment.insert("PGCTL_LAB_PROVISION_MODE".to_owned(), "fresh".to_owned());
        let expected = expected_schema(&environment).expect("schema");
        assert_eq!(expected, Some(46));
        assert_eq!(
            provision_mode(&environment).expect("mode"),
            ProvisionMode::Fresh
        );
        assert!(flag(&environment, "PGCTL_LAB_ALLOW_DESTRUCTIVE"));
        assert!(!flag(&environment, "PGCTL_LAB_KEEP_DATA"));
        assert_eq!(
            list(&environment, "PGCTL_LAB_TOPOLOGIES"),
            Vec::<String>::new()
        );
        environment.insert(
            "PGCTL_LAB_TOPOLOGIES".to_owned(),
            "T1, mesh".to_owned(),
        );
        assert_eq!(
            list(&environment, "PGCTL_LAB_TOPOLOGIES"),
            vec!["T1".to_owned(), "mesh".to_owned()]
        );
        assert_eq!(secrets_dir(&environment), default_configs_dir().join("secrets"));
    }
}
