//! Release, deploy, rollback and watch commands (D1-T01, D3-T03).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pg_deploy_config::{KnownHostsPolicy, PgctlConfig};
use pg_deploy_plan::diff::{plan_diff_with_artifacts, ServiceView};
use pg_deploy_plan::systemd::supports_handoff;
use pg_deploy_plan::{plan, WorkerTarget};

use crate::cli::{
    Cli, DeployArgs, DeployStrategy, ReleaseBuildArgs, ReleaseSignArgs, ReleaseVerifyArgs,
    RollbackArgs, WatchArgs,
};
use crate::commands::{
    Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION, EXIT_ROLLBACK_FAILED, EXIT_ROLLBACK_OK,
};
use crate::commands_ops::default_known_hosts;
use crate::release::handoff::{
    changed_services, execute_remote_handoff, DeployPlan, ExecuteBatchOutcome, ExecuteOptions,
    ExecuteRefusal, HandoffPlan, HttpProber, SystemRunner,
};
use crate::release::{build, load_manifest, sign_file, verify_file, BuildOptions};
use crate::ssh::transport::shell_quote;
use crate::ssh::{is_local_host, KnownHosts, RemoteRunner, SshTarget};
use crate::state::{ReleaseRecord, ReleaseState};
use crate::util;
use crate::watch::{
    evaluate, parse_prometheus_metrics, sample_from_snapshots, MetricsCounterSnapshot,
    WatchDecision, WatchPolicy, WatchSample,
};

fn load_config(cli: &Cli, file: &Option<PathBuf>) -> Result<Option<PgctlConfig>, Report> {
    if cli.env.is_none() && file.is_none() && cli.config.is_none() {
        return Ok(None);
    }
    crate::config_load::load_deployment_source(cli, file.as_deref(), None)
        .map(|loaded| Some(loaded.config))
        .map_err(|error| error.into_report())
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
    if cli.env.is_none() && args.file.is_none() && cli.config.is_none() {
        return Ok(None);
    }
    let loaded = crate::config_load::load_deployment_source(cli, args.file.as_deref(), None)
        .map_err(|e| e.to_string())?;
    let desired = plan(&loaded.config);
    Ok(Some(DeployPlan::from_plan(&desired, None)))
}

/// `pgctl deploy`.
///
/// `--archive` keeps the historical staged-release handoff. Without it, the default
/// `local-build` strategy builds on this machine and copies the result to the remote host; pass
/// `--strategy remote-build` to compile on the deployment host instead.
#[must_use]
pub fn run_deploy(cli: &Cli, args: &DeployArgs) -> Report {
    let execute = execute_requested(
        args.execute,
        std::env::var("PGCTL_DEPLOY_EXECUTE").ok().as_deref(),
    );
    if args.strategy == DeployStrategy::Archive || args.archive.is_some() {
        let Some(archive) = args.archive.clone() else {
            return Report::usage("--strategy archive requires --archive <PATH>");
        };
        return run_deploy_with(cli, args, archive, execute);
    }
    crate::deploy_remote::run(cli, args, execute)
}

fn run_deploy_with(cli: &Cli, args: &DeployArgs, archive: PathBuf, execute: bool) -> Report {
    let manifest_path = args.manifest.clone().unwrap_or_else(|| {
        archive
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("manifest.json")
    });
    let manifest = match load_manifest(&manifest_path) {
        Ok(manifest) => manifest,
        Err(error) => return Report::failure(error),
    };
    if !archive.is_file() {
        return Report::failure(format!("{}: no such archive", archive.display()));
    }
    // The checksum sidecar, when present, must match the archive.
    let checksum_path = PathBuf::from(format!("{}.sha256", archive.display()));
    if checksum_path.is_file() {
        let expected = std::fs::read_to_string(&checksum_path)
            .ok()
            .and_then(|text| text.split_whitespace().next().map(str::to_owned));
        let actual = util::sha256_file(&archive).ok();
        if let (Some(expected), Some(actual)) = (expected, actual) {
            if expected != actual {
                return Report::failure(format!(
                    "{}: archive sha256 does not match {}",
                    archive.display(),
                    checksum_path.display()
                ));
            }
        }
    }
    let record = ReleaseRecord {
        version: manifest.version.clone(),
        commit: manifest.commit.clone(),
        archive: archive.display().to_string(),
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

    let config_opt = if args.execute {
        match load_config(cli, &args.file) {
            Ok(Some(cfg)) => Some(cfg),
            Ok(None) => {
                return Report::usage(
                    "rollback --execute requires --env <PATH> or --file <pgctl.toml> (or global --env/--config)",
                )
            }
            Err(report) => return report,
        }
    } else {
        match load_config(cli, &args.file) {
            Ok(cfg) => cfg,
            Err(report) => return report,
        }
    };

    let known_hosts_path = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known_hosts = match KnownHosts::load(&known_hosts_path) {
        Ok(kh) => kh,
        Err(err) => return Report::failure(err.to_string()),
    };

    let current_schema = if let Some(explicit) = args.current_schema {
        Some(explicit)
    } else if args.execute {
        if let Some(cfg) = config_opt.as_ref() {
            crate::commands_verify::query_live_schema_version(
                cfg,
                &mut known_hosts,
                &args.sudo_password_env,
            )
            .unwrap_or_default()
        } else {
            None
        }
    } else {
        None
    };

    if let Some(current_schema) = current_schema {
        if let Some(schema_max) = target.schema_max {
            if schema_max < current_schema {
                return Report::failure(format!(
                    "release {} supports schema up to {schema_max} but the database is at {current_schema}; migrations are not rolled back",
                    target.release_id()
                ));
            }
        }
        if let Some(schema_min) = target.schema_min {
            if current_schema < schema_min {
                return Report::failure(format!(
                    "release {} requires schema >= {schema_min} but the database is at {current_schema}",
                    target.release_id()
                ));
            }
        }
    }

    let mut remote_lines = Vec::new();
    if args.execute && !args.dry_run {
        let Some(cfg) = config_opt.as_ref() else {
            return Report::failure("missing configuration for remote rollback");
        };
        match execute_remote_rollback(
            cfg,
            &target,
            args.host.as_deref(),
            &mut known_hosts,
            &args.sudo_password_env,
        ) {
            Ok(lines) => remote_lines = lines,
            Err(err) => return Report::failure(err),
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
            "executed": args.execute && !args.dry_run,
            "remote_lines": remote_lines,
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
        } else if args.execute {
            "remote handoff + state updated"
        } else {
            "state updated"
        }
    )];
    lines.extend(remote_lines);
    lines.extend(switch_steps(&target));
    Report::ok(lines)
}

/// Execute a remote `SO_REUSEPORT` reverse handoff across hosts to restore `target` release and
/// run post-rollback verification.
pub fn execute_remote_rollback(
    config: &PgctlConfig,
    target: &ReleaseRecord,
    host_filter: Option<&str>,
    known_hosts: &mut KnownHosts,
    sudo_password_env: &str,
) -> Result<Vec<String>, String> {
    execute_remote_rollback_with_secrets(
        config,
        target,
        host_filter,
        known_hosts,
        None,
        sudo_password_env,
    )
}

/// Execute a remote `SO_REUSEPORT` reverse handoff across hosts, resolving secret-backed
/// `host.sudo_password` entries when `secrets` is provided.
pub fn execute_remote_rollback_with_secrets(
    config: &PgctlConfig,
    target: &ReleaseRecord,
    host_filter: Option<&str>,
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
) -> Result<Vec<String>, String> {
    let plan_data = plan(config);
    let release_id = target.release_id();
    let policy = config.deployment.known_hosts_policy;

    let mut summary = Vec::new();
    for host in &config.hosts {
        if host_filter.is_some_and(|h| h != host.name) {
            continue;
        }
        let host_handoff_services: Vec<_> = plan_data
            .services
            .iter()
            .filter(|s| {
                s.host == host.name
                    && s.impl_ == pg_deploy_config::ImplKind::Rs
                    && supports_handoff(&s.name)
            })
            .collect();
        if host_handoff_services.is_empty() {
            continue;
        }

        let mut target_host = SshTarget::from_host(host);
        if is_local_host(&target_host.address) && target_host.key_path.is_none() {
            target_host.address = format!("local://{}", target_host.address);
        }
        let sudo_password =
            crate::config_load::resolve_sudo_password(host, secrets, sudo_password_env);
        let mut runner = RemoteRunner::connect_with_policy(
            &target_host,
            known_hosts,
            policy,
            sudo_password,
            |_, _| policy == KnownHostsPolicy::Tofu,
        )
        .map_err(|err| format!("connect host {}: {err}", host.name))?;

        let mut count = 0usize;
        for svc in host_handoff_services {
            let view = ServiceView {
                name: svc.name.clone(),
                host: svc.host.clone(),
                port: svc.port,
                implementation: svc.impl_,
                replicas: svc.replicas,
                systemd_unit: svc.systemd_unit.clone(),
            };
            let hp = HandoffPlan::new(&view, &release_id, None, "rollback")
                .map_err(|err| format!("handoff plan for {}: {err}", svc.name))?;
            execute_remote_handoff(&mut runner, &hp, "/opt/pg/releases", "/opt/pg/services")
                .map_err(|err| format!("host {} reverse handoff {}: {err}", host.name, svc.name))?;
            count += 1;
        }
        let _ = runner.close();
        summary.push(format!(
            "host {}: rolled back {} service(s) to {}",
            host.name, count, release_id
        ));
    }

    let checks: Vec<_> = pg_deploy_plan::verification_checks(&plan_data)
        .into_iter()
        .filter(|c| host_filter.is_none_or(|h| h == c.host))
        .collect();
    let verify_report = crate::commands_verify::verify_fleet_with_secrets(
        config,
        &plan_data,
        &checks,
        known_hosts,
        secrets,
        sudo_password_env,
        false,
    )?;
    summary.push(format!(
        "post-rollback verify: {}/{} checks passed",
        verify_report.passed, verify_report.total
    ));
    if verify_report.failed > 0 {
        return Err(format!(
            "post-rollback verification had {} failure(s)",
            verify_report.failed
        ));
    }
    Ok(summary)
}

/// `pgctl watch`.
#[must_use]
pub fn run_watch(cli: &Cli, args: &WatchArgs) -> Report {
    let Some(config) = (match load_config(cli, &args.file) {
        Ok(config) => config,
        Err(report) => return report,
    }) else {
        return Report::usage("watch requires --file <pgctl.toml> (or global --env/--config)");
    };
    let policy = WatchPolicy::from_settings(&config.deployment.watch);

    if args.live || args.samples.is_none() {
        return run_live_watch(cli, args, &config, &policy);
    }

    let samples_path = args.samples.as_ref().expect("checked is_some");
    let text = match std::fs::read_to_string(samples_path) {
        Ok(text) => text,
        Err(error) => return Report::failure(format!("{}: {error}", samples_path.display())),
    };
    let samples: Vec<WatchSample> = match serde_json::from_str(&text) {
        Ok(samples) => samples,
        Err(error) => return Report::failure(format!("{}: {error}", samples_path.display())),
    };
    let now = args
        .now
        .or_else(|| samples.iter().map(|sample| sample.at_unix).max())
        .unwrap_or_else(util::now_unix);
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

/// Live post-deploy metrics watcher over SSH (`pgctl watch --live` and final `pgctl up` gate).
pub fn run_live_watch(
    cli: &Cli,
    args: &WatchArgs,
    config: &PgctlConfig,
    policy: &WatchPolicy,
) -> Report {
    let plan_data = plan(config);
    let known_hosts_path = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known_hosts = match KnownHosts::load(&known_hosts_path) {
        Ok(kh) => kh,
        Err(err) => return Report::failure(err.to_string()),
    };

    if policy.window_seconds == 0 {
        return Report::ok(vec!["watch skipped (window_minutes = 0)".to_owned()]);
    }

    let loaded_secrets = args
        .secrets
        .as_deref()
        .and_then(|p| crate::secrets::load_secret_map_at(p).ok())
        .or_else(|| {
            crate::config_load::load_deployment_source(
                cli,
                args.file.as_deref(),
                args.secrets.as_deref(),
            )
            .ok()
            .map(|d| d.secrets)
        });
    let interval = args.interval_secs.max(1);
    let max_iterations = policy.window_seconds.div_ceil(interval).max(2);
    let mut samples = Vec::new();
    let mut prev_snap: Option<MetricsCounterSnapshot> = None;

    for tick in 0..max_iterations {
        let now = util::now_unix();
        match collect_fleet_metrics_snapshot(
            config,
            &plan_data,
            &mut known_hosts,
            loaded_secrets.as_ref(),
            &args.sudo_password_env,
        ) {
            Ok(curr) => {
                let sample = sample_from_snapshots(now, prev_snap.as_ref(), &curr);
                prev_snap = Some(curr);
                if tick > 0 {
                    samples.push(sample);
                    let eval = evaluate(policy, now, &samples);
                    if eval.decision == WatchDecision::Rollback {
                        let mut lines = vec![
                            format!("watch BREACH: {}", eval.reasons.join("; ")),
                            "triggering automatic rollback...".to_owned(),
                        ];
                        let state_file = state_path(&args.state);
                        let mut rollback_exit = EXIT_PRECONDITION;
                        if let Ok(mut state) = ReleaseState::load(&state_file) {
                            if let Some(prev) = state.previous().cloned() {
                                match execute_remote_rollback_with_secrets(
                                    config,
                                    &prev,
                                    None,
                                    &mut known_hosts,
                                    loaded_secrets.as_ref(),
                                    &args.sudo_password_env,
                                ) {
                                    Ok(rb_lines) => {
                                        let _ = state.rollback_to(None);
                                        let _ = state.save(&state_file);
                                        lines.extend(rb_lines);
                                        rollback_exit = EXIT_ROLLBACK_OK;
                                    }
                                    Err(err) => {
                                        return Report {
                                            exit: EXIT_ROLLBACK_FAILED,
                                            stdout: lines,
                                            stderr: vec![format!(
                                                "watch breached ({}) and auto-rollback failed: {err}",
                                                eval.reasons.join("; ")
                                            )],
                                        };
                                    }
                                }
                            } else {
                                lines.push(
                                    "no previous release in state; auto-rollback cannot run and the \
                                     breach needs operator review"
                                        .to_owned(),
                                );
                                rollback_exit = EXIT_ROLLBACK_FAILED;
                            }
                        }
                        return Report {
                            exit: rollback_exit,
                            stdout: lines,
                            stderr: vec![format!(
                                "auto-rollback triggered: {}",
                                eval.reasons.join("; ")
                            )],
                        };
                    } else if eval.decision == WatchDecision::Healthy {
                        if cli.json {
                            let payload = serde_json::to_string_pretty(&eval)
                                .unwrap_or_else(|_| "{}".to_owned());
                            return Report::ok(vec![payload]);
                        }
                        return Report::ok(vec![format!(
                            "watch healthy across {} samples ({} requests, {} errors, max p95 {} ms)",
                            eval.samples, eval.requests, eval.errors, eval.max_p95_ms
                        )]);
                    }
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "live watch metrics scrape failed");
            }
        }
        if tick + 1 < max_iterations {
            std::thread::sleep(std::time::Duration::from_secs(interval));
        }
    }

    let now = util::now_unix();
    let eval = evaluate(policy, now, &samples);
    if cli.json {
        let payload = serde_json::to_string_pretty(&eval).unwrap_or_else(|_| "{}".to_owned());
        return Report::ok(vec![payload]);
    }
    Report {
        exit: if eval.breached { EXIT_FAILURE } else { EXIT_OK },
        stdout: vec![format!(
            "watch complete: {} ({} samples, {} requests, {} errors, max p95 {} ms)",
            decision_label(eval.decision),
            eval.samples,
            eval.requests,
            eval.errors,
            eval.max_p95_ms
        )],
        stderr: if eval.breached {
            eval.reasons.clone()
        } else {
            Vec::new()
        },
    }
}

fn collect_fleet_metrics_snapshot(
    config: &PgctlConfig,
    plan_data: &pg_deploy_plan::Plan,
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
) -> Result<MetricsCounterSnapshot, String> {
    let policy = config.deployment.known_hosts_policy;

    let mut total = MetricsCounterSnapshot::default();
    for host in &config.hosts {
        let binds: Vec<String> = plan_data
            .services
            .iter()
            .filter(|s| s.host == host.name && s.impl_ == pg_deploy_config::ImplKind::Rs)
            .filter_map(|s| pg_deploy_plan::metrics_bind_for(config, &s.name))
            .collect();
        if binds.is_empty() {
            continue;
        }
        let mut target = SshTarget::from_host(host);
        if is_local_host(&target.address) && target.key_path.is_none() {
            target.address = format!("local://{}", target.address);
        }
        let sudo_password =
            crate::config_load::resolve_sudo_password(host, secrets, sudo_password_env);
        let mut runner = RemoteRunner::connect_with_policy(
            &target,
            known_hosts,
            policy,
            sudo_password,
            |_, _| policy == KnownHostsPolicy::Tofu,
        )
        .map_err(|err| format!("connect {}: {err}", host.name))?;
        for bind in binds {
            let cmd_str = format!(
                "curl -fsS --max-time 3 {} || true",
                shell_quote(&format!("http://{bind}/metrics"))
            );
            if let Ok(out) = runner.run_script(&cmd_str, std::time::Duration::from_secs(5)) {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let snap = parse_prometheus_metrics(&stdout);
                total.requests = total.requests.saturating_add(snap.requests);
                total.errors = total.errors.saturating_add(snap.errors);
                total.worker_errors = total.worker_errors.saturating_add(snap.worker_errors);
                total.p95_ms = total.p95_ms.max(snap.p95_ms);
            }
        }
        let _ = runner.close();
    }
    Ok(total)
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

    #[test]
    fn deploy_defaults_to_local_build_and_accepts_remote_build() {
        let parsed = cli(&["pgctl", "deploy", "--file", "/etc/pgctl/pgctl.toml"]);
        let crate::cli::Command::Deploy(args) = &parsed.command else {
            panic!("deploy command");
        };
        assert_eq!(args.strategy, crate::cli::DeployStrategy::LocalBuild);
        assert!(args.archive.is_none());
        assert!(!args.no_strip);

        let parsed = cli(&[
            "pgctl",
            "deploy",
            "--strategy",
            "remote-build",
            "--file",
            "/etc/pgctl/pgctl.toml",
        ]);
        let crate::cli::Command::Deploy(args) = &parsed.command else {
            panic!("deploy command");
        };
        assert_eq!(args.strategy, crate::cli::DeployStrategy::RemoteBuild);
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
        // Sandbox is mandatory and shares the core-rs binary, so both core planes are handed off.
        assert!(
            printed.contains("handoff: 2 single-instance Rust service(s)"),
            "{printed}"
        );
        assert!(printed.contains("pg-core-back@next.service"), "{printed}");
        assert!(
            printed.contains("pg-core-sandbox@next.service"),
            "{printed}"
        );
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
        assert_eq!(payload["handoff"].as_array().map(Vec::len), Some(2));
        assert_eq!(payload["handoff"][0]["service"], "pg-core-back");
        assert_eq!(
            payload["handoff"][0]["next_unit"],
            "pg-core-back@next.service"
        );
        assert_eq!(payload["handoff"][0]["unit"], "pg-core-back.service");
        assert_eq!(payload["handoff"][1]["service"], "pg-core-sandbox");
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
        let report = run_deploy_with(&cli, args, archive.clone(), true);
        assert_eq!(report.exit, EXIT_PRECONDITION, "{report:?}");
        assert!(report.stderr[0].contains("no handoff-eligible service changed"));
        assert!(
            !state.exists(),
            "a refused execute must not record the release"
        );
    }
}
