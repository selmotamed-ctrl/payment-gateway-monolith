//! Release, deploy, rollback and watch commands (D1-T01, D3-T03).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pg_deploy_config::{load_toml_file, PgctlConfig};
use pg_deploy_plan::diff::plan_diff_with_artifacts;
use pg_deploy_plan::systemd::supports_handoff;
use pg_deploy_plan::{plan, WorkerTarget};

use crate::cli::{
    Cli, DeployArgs, ReleaseBuildArgs, ReleaseSignArgs, ReleaseVerifyArgs, RollbackArgs, WatchArgs,
};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::release::handoff::{
    changed_services, DeployPlan, ExecuteBatchOutcome, ExecuteOptions, ExecuteRefusal, HandoffPlan,
    HttpProber, SystemRunner,
};
use crate::release::{build, load_manifest, sign_file, verify_file, BuildOptions};
use crate::state::{ReleaseRecord, ReleaseState};
use crate::util;
use crate::watch::{evaluate, WatchDecision, WatchPolicy, WatchSample};

/// Global `--config` fallback.
fn config_path(cli: &Cli, file: &Option<PathBuf>) -> Result<Option<PathBuf>, Report> {
    let path = file.clone().or_else(|| cli.config.clone());
    if let Some(path) = &path {
        if !path.is_file() {
            return Err(Report::failure(format!("{}: no such file", path.display())));
        }
    }
    Ok(path)
}

fn load_config(cli: &Cli, file: &Option<PathBuf>) -> Result<Option<PgctlConfig>, Report> {
    let Some(path) = config_path(cli, file)? else {
        return Ok(None);
    };
    load_toml_file(&path)
        .map(Some)
        .map_err(|error| Report::failure(error.to_string()))
}

/// `$HOME`
fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn git_commit() -> String {
    if let Ok(commit) = std::env::var("GIT_COMMIT") {
        if !commit.trim().is_empty() {
            return commit.trim().to_owned();
        }
    }
    let output = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output();
    match output {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }
        _ => "unknown".to_owned(),
    }
}

fn source_date_epoch() -> Option<u64> {
    std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
}

/// `pgctl release build`.
#[must_use]
pub fn run_release_build(cli: &Cli, args: &ReleaseBuildArgs) -> Report {
    let config = match load_config(cli, &args.file) {
        Ok(config) => config,
        Err(report) => return report,
    };
    let version = args
        .version
        .clone()
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
    let commit = args.commit.clone().unwrap_or_else(git_commit);
    let target = args.target.clone().unwrap_or_else(|| {
        std::env::var("TARGET")
            .unwrap_or_else(|_| format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS))
    });
    let built_at_unix = args
        .epoch
        .or_else(source_date_epoch)
        .unwrap_or_else(util::now_unix);
    // The Rust runtime is the only released implementation. `--workers ts` is still accepted so a
    // historical archive can be replayed, but it is never selected implicitly (a document that
    // still says `impl = "ts"` must not silently produce a TypeScript workers.json).
    let workers_target = match args.workers.as_deref() {
        Some(value) => match WorkerTarget::parse(value) {
            Some(target) => target,
            None => return Report::usage("--workers must be ts or rs"),
        },
        None => WorkerTarget::Rs,
    };
    let options = BuildOptions {
        out_dir: args.out.clone(),
        bin_dir: args
            .bin_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("target/release")),
        version,
        commit,
        target,
        built_at_unix,
        config,
        workers_target,
    };
    match build(&options) {
        Ok(output) => {
            if cli.json {
                match serde_json::to_string_pretty(&output.manifest) {
                    Ok(text) => Report::ok(vec![text]),
                    Err(error) => Report::failure(error.to_string()),
                }
            } else {
                let mut lines = vec![
                    format!("release {}", output.manifest.release_id()),
                    format!("archive  {}", output.archive.display()),
                    format!("manifest {}", output.manifest_path.display()),
                    format!("checksum {}", output.checksum_path.display()),
                    format!("sha256   {}", output.checksum),
                    format!(
                        "{} binaries, {} files, sbom {}",
                        output.manifest.binaries.len(),
                        output.manifest.files.len(),
                        output.manifest.sbom
                    ),
                ];
                if let Some(path) = &output.deploy_plan_path {
                    lines.push(format!("deploy   {}", path.display()));
                }
                Report::ok(lines)
            }
        }
        Err(error) => Report::failure(error.to_string()),
    }
}

/// `pgctl release sign`.
#[must_use]
pub fn run_release_sign(cli: &Cli, args: &ReleaseSignArgs) -> Report {
    let key = args
        .key
        .clone()
        .unwrap_or_else(|| home().join(".minisign/minisign.key"));
    let password = std::env::var("MINISIGN_PASSWORD")
        .ok()
        .filter(|password| !password.is_empty());
    let comment = args.trusted_comment.clone().unwrap_or_else(|| {
        let name = args
            .file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "release".to_owned());
        format!("pgctl release {name}")
    });
    match sign_file(&args.file, &key, password, &comment) {
        Ok(signature) => {
            if cli.json {
                let payload = serde_json::json!({
                    "file": args.file.display().to_string(),
                    "signature": signature.display().to_string(),
                    "trusted_comment": comment,
                });
                Report::ok(vec![
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
                ])
            } else {
                Report::ok(vec![format!(
                    "signed {} -> {}",
                    args.file.display(),
                    signature.display()
                )])
            }
        }
        Err(error) => Report::failure(error.to_string()),
    }
}

/// `pgctl release verify`.
#[must_use]
pub fn run_release_verify(cli: &Cli, args: &ReleaseVerifyArgs) -> Report {
    let public_key = args
        .public_key
        .clone()
        .unwrap_or_else(|| home().join(".minisign/minisign.pub"));
    match verify_file(&args.file, &public_key) {
        Ok(info) => {
            if cli.json {
                let payload = serde_json::json!({
                    "file": args.file.display().to_string(),
                    "signature": info.signature_path.display().to_string(),
                    "trusted_comment": info.trusted_comment,
                    "sha256": info.sha256,
                });
                Report::ok(vec![
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
                ])
            } else {
                Report::ok(vec![
                    format!("verified {} (minisign)", args.file.display()),
                    format!("sha256 {}", info.sha256),
                    format!("comment {}", info.trusted_comment),
                ])
            }
        }
        Err(error) => Report::failure(error.to_string()),
    }
}

fn state_path(explicit: &Option<PathBuf>) -> PathBuf {
    explicit.clone().unwrap_or_else(ReleaseState::default_path)
}

fn switch_steps(record: &ReleaseRecord) -> Vec<String> {
    vec![
        format!(
            "1. verify release {} exists on every host: {}",
            record.release_id(),
            record.archive
        ),
        format!(
            "2. switch /opt/pg/current -> /opt/pg/releases/{}",
            record.release_id()
        ),
        "3. for every single-instance Rust service: pgctl deploy --config pgctl.toml --archive <archive> --execute (start @next, verify the release id, switch current, drain the old unit, stop @next)".to_owned(),
        "4. systemctl daemon-reload && restart the remaining changed services (stateful daemons and rolling tiers)".to_owned(),
        "5. run the verification suite and the post-deploy watch window".to_owned(),
        "6. migrations are never rolled back automatically (N-1 rule)".to_owned(),
    ]
}

/// True when the operator asked for the local systemd execution.
///
/// `--execute` is a real clap flag on [`DeployArgs`]; `PGCTL_DEPLOY_EXECUTE=1` is the
/// environment equivalent for automation.
fn execute_requested(flag: bool, env_value: Option<&str>) -> bool {
    flag || env_value == Some("1")
}

fn precondition(message: String) -> Report {
    Report {
        exit: EXIT_PRECONDITION,
        stdout: Vec::new(),
        stderr: vec![message],
    }
}

fn desired_deploy_plan(
    cli: &Cli,
    args: &DeployArgs,
    manifest_path: &Path,
) -> Result<Option<DeployPlan>, String> {
    if let Some(plan) = DeployPlan::load_next_to_manifest(manifest_path)? {
        return Ok(Some(plan));
    }
    let Some(path) = args.file.as_ref().or(cli.config.as_ref()) else {
        return Ok(None);
    };
    let config = load_toml_file(path).map_err(|error| error.to_string())?;
    let desired = plan(&config);
    Ok(Some(DeployPlan::from_plan(&desired, None)))
}

/// `pgctl deploy` (state recording; the local systemd handoff only with `--execute`).
#[must_use]
pub fn run_deploy(cli: &Cli, args: &DeployArgs) -> Report {
    let execute = execute_requested(
        args.execute,
        std::env::var("PGCTL_DEPLOY_EXECUTE").ok().as_deref(),
    );
    run_deploy_with(cli, args, execute)
}

fn run_deploy_with(cli: &Cli, args: &DeployArgs, execute: bool) -> Report {
    let manifest_path = args.manifest.clone().unwrap_or_else(|| {
        args.archive
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("manifest.json")
    });
    let manifest = match load_manifest(&manifest_path) {
        Ok(manifest) => manifest,
        Err(error) => return Report::failure(error),
    };
    if !args.archive.is_file() {
        return Report::failure(format!("{}: no such archive", args.archive.display()));
    }
    // The checksum sidecar, when present, must match the archive.
    let checksum_path = PathBuf::from(format!("{}.sha256", args.archive.display()));
    if checksum_path.is_file() {
        let expected = std::fs::read_to_string(&checksum_path)
            .ok()
            .and_then(|text| text.split_whitespace().next().map(str::to_owned));
        let actual = util::sha256_file(&args.archive).ok();
        if let (Some(expected), Some(actual)) = (expected, actual) {
            if expected != actual {
                return Report::failure(format!(
                    "{}: archive sha256 does not match {}",
                    args.archive.display(),
                    checksum_path.display()
                ));
            }
        }
    }
    let record = ReleaseRecord {
        version: manifest.version.clone(),
        commit: manifest.commit.clone(),
        archive: args.archive.display().to_string(),
        manifest: manifest_path.display().to_string(),
        installed_at_unix: util::now_unix(),
        schema_min: manifest.schema_min,
        schema_max: manifest.schema_max,
    };
    let path = state_path(&args.state);
    let mut state = match ReleaseState::load(&path) {
        Ok(state) => state,
        Err(error) => return Report::failure(error),
    };
    let previous_record = state.current.clone();

    let desired = match desired_deploy_plan(cli, args, &manifest_path) {
        Ok(plan) => plan,
        Err(error) => return Report::failure(error),
    };
    let expected_release = manifest.release_id();
    if let Some(release) = desired.as_ref().and_then(|plan| plan.release.as_deref()) {
        if release != expected_release.as_str() {
            return Report::failure(format!(
                "deploy-plan.json belongs to release {release}, not {expected_release}"
            ));
        }
    }
    let previous_manifest = previous_record
        .as_ref()
        .and_then(|previous| load_manifest(Path::new(&previous.manifest)).ok());

    let mut notes = Vec::new();
    let mut handoff = Vec::new();
    let mut other_changes = Vec::new();
    match (&desired, &previous_record) {
        (None, _) => notes.push(
            "no deploy-plan.json next to the manifest and no --file/--config; handoff planning skipped"
                .to_owned(),
        ),
        (Some(_), None) => {
            notes.push("first release: there is no previous instance to hand off".to_owned());
        }
        (Some(desired), Some(previous)) => {
            if previous.release_id() == manifest.release_id() {
                notes.push(format!(
                    "release {} is already recorded; nothing to hand off",
                    manifest.release_id()
                ));
            } else {
                let previous_release_id = previous.release_id();
                let previous_plan =
                    match DeployPlan::load_next_to_manifest(Path::new(&previous.manifest)) {
                        Ok(Some(plan))
                            if plan
                                .release
                                .as_deref()
                                .is_some_and(|release| release != previous_release_id.as_str()) =>
                        {
                            notes.push(format!(
                                "previous deploy-plan.json does not belong to {previous_release_id}; using the binary hashes only"
                            ));
                            None
                        }
                        Ok(plan) => plan,
                        Err(error) => return Report::failure(error),
                    };
                let changed: BTreeSet<String> = if previous_manifest.is_some() {
                    changed_services(previous_manifest.as_ref(), &manifest, desired)
                } else {
                    notes.push(
                        "previous manifest is missing; every handoff-eligible service is treated as changed"
                            .to_owned(),
                    );
                    desired
                        .services
                        .iter()
                        .filter(|service| supports_handoff(service.name.as_str()))
                        .map(|service| service.name.clone())
                        .collect()
                };
                if previous_plan.is_none() {
                    notes.push(
                        "previous release has no deploy-plan.json; only the binary hashes select changed services"
                            .to_owned(),
                    );
                }
                let desired_plan = desired.to_plan();
                let baseline = previous_plan
                    .as_ref()
                    .map_or_else(|| desired_plan.clone(), DeployPlan::to_plan);
                let diff = plan_diff_with_artifacts(&baseline, &desired_plan, &changed);
                let release_id = manifest.release_id();
                let previous_release = previous.release_id();
                handoff = match HandoffPlan::from_diff(
                    &diff,
                    &release_id,
                    Some(previous_release.as_str()),
                ) {
                    Ok(plans) => plans,
                    Err(error) => return Report::failure(error),
                };
                for change in diff.changes.iter().filter(|change| {
                    change.restart != pg_deploy_plan::diff::RestartPlan::Nothing
                        && change.restart != pg_deploy_plan::diff::RestartPlan::Handoff
                }) {
                    other_changes.push(format!(
                        "{} ({}: {})",
                        change.name,
                        change.restart.as_str(),
                        change.restart_reason
                    ));
                }
            }
        }
    }

    let mut execution_lines = Vec::new();
    if execute {
        if args.dry_run {
            return precondition(ExecuteRefusal::DryRunConflict.to_string());
        }
        if handoff.is_empty() {
            return precondition(
                "no handoff-eligible service changed; use the rolling or restart path".to_owned(),
            );
        }
        let runner = SystemRunner;
        let prober = HttpProber;
        match crate::release::handoff::execute_all(
            &handoff,
            &ExecuteOptions::default(),
            &runner,
            &prober,
        ) {
            ExecuteBatchOutcome::Completed(outcomes) => {
                for outcome in outcomes {
                    execution_lines.push(format!(
                        "executed {} -> {} ({} steps, serving {})",
                        outcome.service,
                        outcome.release,
                        outcome.steps_run,
                        outcome.serving.as_str()
                    ));
                }
            }
            ExecuteBatchOutcome::Refused { service, refusal } => {
                return precondition(format!("handoff for {service} refused: {refusal}"));
            }
            ExecuteBatchOutcome::Failed { completed, failure } => {
                let done = completed
                    .iter()
                    .map(|outcome| outcome.service.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                return precondition(format!("{failure}; completed before the failure: [{done}]"));
            }
        }
    }

    if !args.dry_run {
        state.record(record.clone());
        if let Err(error) = state.save(&path) {
            return Report::failure(error);
        }
    }
    let mut lines = vec![format!(
        "release {} ({})",
        record.release_id(),
        if args.dry_run { "dry run" } else { "recorded" }
    )];
    lines.extend(switch_steps(&record));
    if handoff.is_empty() {
        lines.push("handoff: none".to_owned());
    } else {
        lines.push(format!(
            "handoff: {} single-instance Rust service(s)",
            handoff.len()
        ));
        for plan in &handoff {
            lines.extend(
                plan.render_lines()
                    .into_iter()
                    .map(|line| format!("  {line}")),
            );
        }
    }
    if !other_changes.is_empty() {
        lines.push(format!(
            "not handoff-eligible (not executed by this handoff): {}",
            other_changes.join(", ")
        ));
    }
    for note in &notes {
        lines.push(format!("note: {note}"));
    }
    if execute {
        lines.extend(execution_lines.iter().cloned());
    } else {
        lines.push(
            "execute: not requested (pass --execute on the target host, or set PGCTL_DEPLOY_EXECUTE=1); this output is a read-only plan"
                .to_owned(),
        );
    }
    if cli.json {
        let payload = serde_json::json!({
            "record": record,
            "dry_run": args.dry_run,
            "state": path.display().to_string(),
            "handoff": handoff,
            "other_changes": other_changes,
            "notes": notes,
            "executed": execute,
            "execution": execution_lines,
        });
        return Report::ok(vec![
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
        ]);
    }
    Report::ok(lines)
}

/// `pgctl rollback`.
#[must_use]
pub fn run_rollback(cli: &Cli, args: &RollbackArgs) -> Report {
    let path = state_path(&args.state);
    let mut state = match ReleaseState::load(&path) {
        Ok(state) => state,
        Err(error) => return Report::failure(error),
    };
    let target = match args.to.as_deref() {
        Some(wanted) => match state.find(wanted) {
            Some(record) => record.clone(),
            None => {
                return Report::failure(format!("release '{wanted}' is not in {}", path.display()))
            }
        },
        None => match state.previous() {
            Some(record) => record.clone(),
            None => return Report::failure("there is no previous release to roll back to"),
        },
    };
    if let Some(current_schema) = args.current_schema {
        if let Some(schema_max) = target.schema_max {
            if schema_max < current_schema {
                return Report::failure(format!(
                    "release {} supports schema up to {schema_max} but the database is at {current_schema}; migrations are not rolled back",
                    target.release_id()
                ));
            }
        }
    }
    if !args.dry_run {
        if let Err(error) = state.rollback_to(args.to.as_deref()) {
            return Report::failure(error);
        }
        if let Err(error) = state.save(&path) {
            return Report::failure(error);
        }
    }
    if cli.json {
        let payload = serde_json::json!({
            "target": target,
            "dry_run": args.dry_run,
            "state": path.display().to_string(),
        });
        return Report::ok(vec![
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
        ]);
    }
    let mut lines = vec![format!(
        "rollback to {} ({})",
        target.release_id(),
        if args.dry_run {
            "dry run"
        } else {
            "state updated"
        }
    )];
    lines.extend(switch_steps(&target));
    Report::ok(lines)
}

/// `pgctl watch`.
#[must_use]
pub fn run_watch(cli: &Cli, args: &WatchArgs) -> Report {
    let Some(config) = (match load_config(cli, &args.file) {
        Ok(config) => config,
        Err(report) => return report,
    }) else {
        return Report::usage("watch requires --file <pgctl.toml> (or the global --config)");
    };
    let text = match std::fs::read_to_string(&args.samples) {
        Ok(text) => text,
        Err(error) => return Report::failure(format!("{}: {error}", args.samples.display())),
    };
    let samples: Vec<WatchSample> = match serde_json::from_str(&text) {
        Ok(samples) => samples,
        Err(error) => return Report::failure(format!("{}: {error}", args.samples.display())),
    };
    let now = args
        .now
        .or_else(|| samples.iter().map(|sample| sample.at_unix).max())
        .unwrap_or_else(util::now_unix);
    let policy = WatchPolicy::from_settings(&config.deployment.watch);
    let report = evaluate(&policy, now, &samples);
    if cli.json {
        return Report::ok(vec![
            serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned())
        ]);
    }
    let mut lines = vec![
        format!("decision   {}", decision_label(report.decision)),
        format!("samples    {}", report.samples),
        format!(
            "errors     {} / {} ({} bps, limit {} bps)",
            report.errors, report.requests, report.error_bps, policy.max_error_bps
        ),
        format!(
            "p95        {} ms (limit {} ms)",
            report.max_p95_ms, policy.max_p95_ms
        ),
        format!(
            "workers    {} errors (limit {})",
            report.worker_errors, policy.max_worker_errors
        ),
    ];
    for reason in &report.reasons {
        lines.push(format!("reason     {reason}"));
    }
    let exit = match report.decision {
        WatchDecision::Rollback => EXIT_PRECONDITION,
        // A breach without auto-rollback is a failed check: alert with the failure code.
        WatchDecision::Continue if report.breached => EXIT_FAILURE,
        _ => EXIT_OK,
    };
    let mut result = Report {
        exit,
        stdout: lines,
        stderr: Vec::new(),
    };
    if report.decision == WatchDecision::Rollback {
        result.stderr.push(format!(
            "rollback recommended for release {}: {}",
            config.deployment.release.as_deref().unwrap_or("current"),
            report.reasons.join("; ")
        ));
    }
    result
}

fn decision_label(decision: WatchDecision) -> &'static str {
    match decision {
        WatchDecision::Continue => "continue",
        WatchDecision::Healthy => "healthy",
        WatchDecision::Rollback => "rollback",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn fake_bin(dir: &Path) {
        std::fs::create_dir_all(dir).expect("bin");
        for name in crate::release::build::RELEASE_BINARIES {
            std::fs::write(dir.join(name), format!("# {name}\n")).expect("binary");
        }
    }

    fn build_release(dir: &Path, version: &str, commit: &str) -> PathBuf {
        build_release_with_config(dir, version, commit, None)
    }

    fn build_release_with_config(
        dir: &Path,
        version: &str,
        commit: &str,
        config: Option<&Path>,
    ) -> PathBuf {
        let out = dir.join(format!("out-{version}-{commit}"));
        let mut arguments = vec![
            "pgctl".to_owned(),
            "release".to_owned(),
            "build".to_owned(),
            "--out".to_owned(),
            out.to_str().unwrap_or_default().to_owned(),
            "--bin-dir".to_owned(),
            dir.join("bin").to_str().unwrap_or_default().to_owned(),
            "--epoch".to_owned(),
            "0".to_owned(),
            "--version".to_owned(),
            version.to_owned(),
            "--commit".to_owned(),
            commit.to_owned(),
        ];
        if let Some(config) = config {
            arguments.push("--file".to_owned());
            arguments.push(config.to_str().unwrap_or_default().to_owned());
        }
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let report = crate::commands::execute(&cli(&arguments));
        assert_eq!(report.exit, 0, "{report:?}");
        out
    }

    #[test]
    fn build_deploy_and_rollback_flow() {
        let dir = tempfile::tempdir().expect("tempdir");
        fake_bin(&dir.path().join("bin"));
        let first = build_release(dir.path(), "1", "aaa");
        let second = build_release(dir.path(), "2", "bbb");
        let state = dir.path().join("state.json");

        for (out, version, commit) in [(&first, "1", "aaa"), (&second, "2", "bbb")] {
            let archive = out.join(format!("pg-release-{version}-{commit}.tar.zst"));
            let report = crate::commands::execute(&cli(&[
                "pgctl",
                "deploy",
                "--archive",
                archive.to_str().unwrap_or_default(),
                "--manifest",
                out.join("manifest.json").to_str().unwrap_or_default(),
                "--state",
                state.to_str().unwrap_or_default(),
            ]));
            assert_eq!(report.exit, 0, "{report:?}");
        }
        assert_eq!(
            ReleaseState::load(&state)
                .expect("state")
                .current
                .map(|r| r.version),
            Some("2".to_owned())
        );

        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "rollback",
            "--state",
            state.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, 0, "{report:?}");
        assert_eq!(
            ReleaseState::load(&state)
                .expect("state")
                .current
                .map(|r| r.version),
            Some("1".to_owned())
        );

        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "rollback",
            "--to",
            "2-bbb",
            "--state",
            state.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, 0);
        assert_eq!(
            ReleaseState::load(&state)
                .expect("state")
                .current
                .map(|r| r.version),
            Some("2".to_owned())
        );

        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "rollback",
            "--to",
            "nope",
            "--state",
            state.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, 1);
    }

    #[test]
    fn watch_uses_the_configured_policy() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = dir.path().join("pgctl.toml");
        std::fs::write(
            &config,
            "version = 1\n[deployment]\nenvironment = \"development\"\n[deployment.watch]\nwindow_minutes = 10\nmax_error_bps = 500\nmax_p95_ms = 1500\nmax_worker_errors = 10\nauto_rollback = true\n",
        )
        .expect("config");
        let samples = dir.path().join("samples.json");
        std::fs::write(
            &samples,
            r#"[{"at_unix":400,"requests":100,"errors":0,"p95_ms":100,"worker_errors":0},{"at_unix":990,"requests":100,"errors":1,"p95_ms":110,"worker_errors":0}]"#,
        )
        .expect("samples");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "watch",
            "--file",
            config.to_str().unwrap_or_default(),
            "--samples",
            samples.to_str().unwrap_or_default(),
            "--now",
            "1000",
        ]));
        assert_eq!(report.exit, 0, "{report:?}");
        assert!(report.stdout.iter().any(|line| line.contains("healthy")));

        std::fs::write(
            &samples,
            r#"[{"at_unix":400,"requests":100,"errors":0,"p95_ms":100,"worker_errors":0},{"at_unix":990,"requests":100,"errors":20,"p95_ms":110,"worker_errors":0}]"#,
        )
        .expect("samples");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "watch",
            "--file",
            config.to_str().unwrap_or_default(),
            "--samples",
            samples.to_str().unwrap_or_default(),
            "--now",
            "1000",
        ]));
        assert_eq!(report.exit, crate::commands::EXIT_PRECONDITION);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("rollback recommended")));
    }

    #[test]
    fn switch_steps_mention_the_release_and_the_n_1_rule() {
        let record = ReleaseRecord {
            version: "2".to_owned(),
            commit: "abc".to_owned(),
            archive: "/a".to_owned(),
            manifest: "/m".to_owned(),
            installed_at_unix: 0,
            schema_min: None,
            schema_max: None,
        };
        let steps = switch_steps(&record).join("\n");
        assert!(steps.contains("/opt/pg/releases/2-abc"));
        assert!(steps.contains("pgctl deploy --config"));
        assert!(steps.contains("--execute"));
        assert!(steps.contains("migrations are never rolled back"));
    }

    #[test]
    fn execute_is_requested_by_the_flag_or_the_environment() {
        assert!(execute_requested(true, None));
        assert!(execute_requested(false, Some("1")));
        assert!(!execute_requested(false, Some("0")));
        assert!(!execute_requested(false, None));
    }

    #[test]
    fn deploy_accepts_execute_file_and_config_flags() {
        let parsed = cli(&[
            "pgctl",
            "deploy",
            "--archive",
            "/tmp/a.tar.zst",
            "--execute",
            "--file",
            "/etc/pgctl/pgctl.toml",
        ]);
        let crate::cli::Command::Deploy(args) = &parsed.command else {
            panic!("deploy command");
        };
        assert!(args.execute);
        assert_eq!(
            args.file.as_deref(),
            Some(Path::new("/etc/pgctl/pgctl.toml"))
        );
        // The global `--config` is accepted after the subcommand too.
        let parsed = cli(&[
            "pgctl",
            "deploy",
            "--config",
            "/etc/pgctl/pgctl.toml",
            "--archive",
            "/tmp/a.tar.zst",
        ]);
        assert_eq!(
            parsed.config.as_deref(),
            Some(Path::new("/etc/pgctl/pgctl.toml"))
        );
    }

    const HANDOFF_CONFIG: &str = r#"
version = 1
[deployment]
environment = "development"
[[hosts]]
name = "core-1"
address = "10.0.0.11"
ssh_user = "deploy"
roles = ["core"]
private_ip = "10.0.0.11"
[services.core]
impl = "rs"
"#;

    fn deploy_release(out: &Path, version: &str, commit: &str, state: &Path, json: bool) -> Report {
        let archive = out.join(format!("pg-release-{version}-{commit}.tar.zst"));
        let mut arguments = vec![
            "pgctl".to_owned(),
            "deploy".to_owned(),
            "--archive".to_owned(),
            archive.to_str().unwrap_or_default().to_owned(),
            "--manifest".to_owned(),
            out.join("manifest.json")
                .to_str()
                .unwrap_or_default()
                .to_owned(),
            "--state".to_owned(),
            state.to_str().unwrap_or_default().to_owned(),
        ];
        if json {
            arguments.push("--json".to_owned());
        }
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        crate::commands::execute(&cli(&arguments))
    }

    #[test]
    fn a_release_update_emits_the_dual_instance_handoff_plan() {
        let dir = tempfile::tempdir().expect("tempdir");
        fake_bin(&dir.path().join("bin"));
        let config = dir.path().join("pgctl.toml");
        std::fs::write(&config, HANDOFF_CONFIG).expect("config");
        let first = build_release_with_config(dir.path(), "1", "aaa", Some(&config));

        let text_state = dir.path().join("text-state.json");
        let report = deploy_release(&first, "1", "aaa", &text_state, false);
        assert_eq!(report.exit, 0, "{report:?}");
        assert!(report
            .stdout
            .iter()
            .any(|line| line.contains("handoff: none")));

        // A new binary makes the service a release change even though the plan is identical.
        std::fs::write(
            dir.path().join("bin/core-rs"),
            "#!/bin/true\n# core-rs v2\n",
        )
        .expect("new binary");
        let second = build_release_with_config(dir.path(), "2", "bbb", Some(&config));
        let report = deploy_release(&second, "2", "bbb", &text_state, false);
        assert_eq!(report.exit, 0, "{report:?}");
        let printed = report.stdout.join("\n");
        assert!(
            printed.contains("handoff: 1 single-instance Rust service(s)"),
            "{printed}"
        );
        assert!(printed.contains("pg-core-back@next.service"), "{printed}");
        assert!(printed.contains("start-next"), "{printed}");
        assert!(printed.contains("wait-next-ready"), "{printed}");
        assert!(printed.contains("mark-current"), "{printed}");
        assert!(printed.contains("drain-old"), "{printed}");
        assert!(printed.contains("stop-next"), "{printed}");
        assert!(
            printed.contains("execute: not requested"),
            "the plan must be read-only unless --execute is used: {printed}"
        );

        let json_state = dir.path().join("json-state.json");
        let report = deploy_release(&first, "1", "aaa", &json_state, false);
        assert_eq!(report.exit, 0, "{report:?}");
        let report = deploy_release(&second, "2", "bbb", &json_state, true);
        assert_eq!(report.exit, 0, "{report:?}");
        let payload: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("deploy JSON");
        assert_eq!(payload["handoff"][0]["service"], "pg-core-back");
        assert_eq!(
            payload["handoff"][0]["next_unit"],
            "pg-core-back@next.service"
        );
        assert_eq!(payload["handoff"][0]["unit"], "pg-core-back.service");
        assert_eq!(payload["executed"], false);
    }

    #[test]
    fn execute_without_a_handoff_candidate_is_refused_before_systemd() {
        let dir = tempfile::tempdir().expect("tempdir");
        fake_bin(&dir.path().join("bin"));
        let config = dir.path().join("pgctl.toml");
        std::fs::write(&config, HANDOFF_CONFIG).expect("config");
        let first = build_release_with_config(dir.path(), "1", "aaa", Some(&config));
        let state = dir.path().join("state.json");
        let archive = first.join("pg-release-1-aaa.tar.zst");
        let cli = cli(&[
            "pgctl",
            "deploy",
            "--archive",
            archive.to_str().unwrap_or_default(),
            "--manifest",
            first.join("manifest.json").to_str().unwrap_or_default(),
            "--state",
            state.to_str().unwrap_or_default(),
        ]);
        let crate::cli::Command::Deploy(args) = &cli.command else {
            panic!("deploy command");
        };
        let report = run_deploy_with(&cli, args, true);
        assert_eq!(report.exit, EXIT_PRECONDITION, "{report:?}");
        assert!(report.stderr[0].contains("no handoff-eligible service changed"));
        assert!(
            !state.exists(),
            "a refused execute must not record the release"
        );
    }
}
