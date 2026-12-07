//! `pgctl provision plan|apply` — the D5 storage and service provisioner surface.
//!
//! The planner is pure (`pg_deploy_plan::{storage,minio,nginx,backup_daemon,observability}`): it
//! renders files, SQL, packages and service actions from the document. `--execute` (and `provision
//! apply`) converge the hosts through the D5 executor (`crate::provision_exec`): host-key-pinned
//! SSH, hash-verified uploads, secrets resolved from a 0600 store, convergence markers, and a
//! fail-closed stop on the first error.
//!
//! `--target object-storage|minio|backup-daemon|nginx|observability` dispatch to their service
//! modules; `--target all` prints every plan in one document (plan-only).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::storage::{
    load_storage_file, plan_storage, ProvisionHost, ProvisionMode, ProvisionPlan, ProvisionTarget,
    StepKind,
};

use crate::cli::{Cli, ProvisionApplyArgs, ProvisionCommand, ProvisionExecArgs, ProvisionPlanArgs};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::credential_upload::{
    apply_host_with_credentials, CredentialBinding, ResolvedCredential,
};
use crate::provision_exec::{
    apply_host, ensure_secrets, plan_secret_refs, ApplyOptions, HostReport, RemoteActuator, Secrets,
};
use crate::redact;
use crate::ssh::{is_local_host, HostLock, KnownHosts, RemoteRunner, SshTarget};
use crate::util;

/// Schema of the combined document printed by `--target all`.
const PROVISION_ALL_SCHEMA: &str = "pgctl.provision-all/v1";

/// `pgctl provision …`.
#[must_use]
pub fn run(cli: &Cli, command: &ProvisionCommand) -> Report {
    match command {
        ProvisionCommand::Plan(args) => run_plan(cli, args, false),
        ProvisionCommand::Apply(args) => run_apply(cli, args),
    }
}

fn run_plan(cli: &Cli, args: &ProvisionPlanArgs, apply: bool) -> Report {
    execute(
        cli,
        args.file.clone(),
        &args.target,
        &args.mode,
        args.execute || apply,
        false,
        args.out.as_deref(),
        &args.exec,
        &[],
    )
}

fn run_apply(cli: &Cli, args: &ProvisionApplyArgs) -> Report {
    execute(
        cli,
        args.file.clone(),
        &args.target,
        &args.mode,
        true,
        true,
        args.out.as_deref(),
        &args.exec,
        &args.nodes,
    )
}

#[allow(clippy::too_many_arguments)]
fn execute(
    cli: &Cli,
    file: Option<PathBuf>,
    target: &str,
    mode: &str,
    execute: bool,
    allow_all_execute: bool,
    out: Option<&Path>,
    exec: &ProvisionExecArgs,
    nodes: &[String],
) -> Report {
    let loaded = match crate::config_load::load_deployment_source(cli, file.as_deref(), None) {
        Ok(loaded) => loaded,
        Err(error) => return error.into_report(),
    };
    let effective_path = if loaded.is_env_source {
        if let Err(err) = loaded.persist_generated_secrets() {
            return Report::failure(redact::redact_line(&err));
        }
        if let Err(err) = loaded.materialize_state() {
            return Report::failure(redact::redact_line(&err));
        }
        loaded.state_root.join("compiled.pgctl.toml")
    } else {
        loaded.source_path.clone()
    };
    let mut effective_exec = exec.clone();
    if loaded.is_env_source && effective_exec.secrets.is_none() && !loaded.secrets.is_empty() {
        effective_exec.secrets = Some(loaded.state_root.join("secrets.env"));
    }

    // `storage-tiers`: the data tiers only (PostgreSQL, PgBouncer, audit/log, Redis, ClamAV,
    // MinIO). `pgctl up` provisions these before the release binaries exist; the object-storage
    // and backup daemons (which run release binaries) and Nginx follow in later stages.
    if target.eq_ignore_ascii_case("storage-tiers") && allow_all_execute && execute {
        return apply_all_filtered_for_nodes(
            cli,
            &loaded.config,
            &effective_path,
            mode,
            &effective_exec,
            true,
            nodes,
        );
    }
    if target.eq_ignore_ascii_case("all") {
        if allow_all_execute && execute {
            return apply_all_filtered_for_nodes(
                cli,
                &loaded.config,
                &effective_path,
                mode,
                &effective_exec,
                false,
                nodes,
            );
        }
        return execute_all(cli, &effective_path, mode, execute, out);
    }
    if let Some(target) = ProvisionTarget::parse(target) {
        match target {
            ProvisionTarget::Minio => {
                return crate::service_minio::run(
                    cli,
                    Some(effective_path),
                    mode,
                    execute,
                    out,
                    &effective_exec,
                )
            }
            ProvisionTarget::BackupDaemon => {
                return crate::service_backup_daemon::run(
                    cli,
                    Some(effective_path),
                    mode,
                    execute,
                    out,
                    &effective_exec,
                )
            }
            ProvisionTarget::Nginx => {
                return crate::service_nginx::run(
                    cli,
                    Some(effective_path),
                    mode,
                    execute,
                    out,
                    &effective_exec,
                )
            }
            ProvisionTarget::Observability => {
                return crate::service_observability::run(
                    cli,
                    Some(effective_path),
                    mode,
                    execute,
                    out,
                    &effective_exec,
                )
            }
            ProvisionTarget::ObjectStorage => {
                return crate::service_object_storage::run(
                    cli,
                    Some(effective_path),
                    mode,
                    execute,
                    out,
                    &effective_exec,
                )
            }
            _ => {}
        }
    }
    let Some(target) = ProvisionTarget::parse(target) else {
        return Report::usage(format!(
            "unknown --target; expected one of {} or all",
            ProvisionTarget::ALL
                .iter()
                .map(|target| target.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    };
    let Some(mode) = ProvisionMode::parse(mode) else {
        return Report::usage("--mode must be fresh or update");
    };
    let plan = plan_storage(&loaded.config, &loaded.overrides, target, mode);
    let json = plan.to_json_pretty();
    let mut stderr: Vec<String> = plan
        .findings
        .iter()
        .map(|finding| redact::redact_line(&finding.to_string()))
        .collect();
    if let Some(out) = out {
        let payload = format!("{json}\n");
        if let Err(error) = util::write_atomic(out, payload.as_bytes(), 0o600) {
            return Report::failure(format!("{}: {error}", out.display()));
        }
        // Keep stdout valid JSON: the file notice belongs on stderr.
        stderr.push(format!("wrote {}", out.display()));
    }
    if execute {
        // Precondition order: the secret store is checked before certificate material, matching
        // `execute_plan_with_bindings` (which repeats both checks). A missing `--secrets` is
        // therefore reported first and a missing leaf second.
        let refs = plan_secret_refs(&plan);
        let secrets = match load_secrets(&effective_exec, &refs) {
            Ok(secrets) => secrets,
            Err(message) => {
                return Report {
                    exit: EXIT_PRECONDITION,
                    stdout: vec![json],
                    stderr: vec![redact::redact_line(&message)],
                }
            }
        };
        if let Err(error) = ensure_secrets(&refs, &secrets) {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: vec![json],
                stderr: vec![error.to_string(), "nothing was changed".to_owned()],
            };
        }
        let bindings = match build_storage_tls_bindings(&loaded.config, Some(&plan), target) {
            Ok(bindings) => bindings,
            Err(message) => {
                return Report {
                    exit: EXIT_PRECONDITION,
                    stdout: vec![json],
                    stderr: vec![
                        redact::redact_line(&message),
                        "nothing was changed".to_owned(),
                    ],
                }
            }
        };
        return execute_plan_with_bindings_for_nodes(
            &plan,
            &loaded.config,
            &effective_exec,
            cli,
            json,
            stderr,
            target.as_str(),
            &bindings,
            nodes,
        );
    }
    Report {
        exit: exit_for(&plan),
        stdout: vec![json],
        stderr,
    }
}

/// Resolve a planned host to a `[[hosts]]` node.
///
/// The node name is the primary key. Sentinel instances are planned as `sentinel-N` while running
/// on a node that carries another name (or no role at all), so the SSH, private and public
/// addresses are the fallback: the plan created that address and the executor must not reject a
/// topology the planner accepted.
fn find_configured_host<'a>(
    config: &'a PgctlConfig,
    planned: &ProvisionHost,
) -> Option<&'a pg_deploy_config::Host> {
    config.hosts.iter().find(|candidate| {
        candidate.name == planned.id
            || (!planned.address.is_empty()
                && (candidate.address == planned.address
                    || candidate.private_ip == planned.address
                    || candidate.public_ip == planned.address))
    })
}

/// Converge every host of the plan, uploading bound credentials before their steps.
///
/// `bindings` maps a host id to the [`CredentialBinding`] list of that host. The service targets
/// (MinIO TLS material, backup-daemon `LoadCredential` files) resolve the bytes on the control
/// host and pass them here; storage targets pass an empty map and use the plain executor.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_plan_with_bindings(
    plan: &ProvisionPlan,
    config: &PgctlConfig,
    args: &ProvisionExecArgs,
    cli: &Cli,
    plan_json: String,
    stderr: Vec<String>,
    target_label: &str,
    bindings: &BTreeMap<String, Vec<CredentialBinding>>,
) -> Report {
    execute_plan_with_bindings_for_nodes(
        plan,
        config,
        args,
        cli,
        plan_json,
        stderr,
        target_label,
        bindings,
        &[],
    )
}

#[allow(clippy::too_many_arguments)]
fn execute_plan_with_bindings_for_nodes(
    plan: &ProvisionPlan,
    config: &PgctlConfig,
    args: &ProvisionExecArgs,
    cli: &Cli,
    plan_json: String,
    mut stderr: Vec<String>,
    target_label: &str,
    bindings: &BTreeMap<String, Vec<CredentialBinding>>,
    nodes: &[String],
) -> Report {
    if !plan.is_applicable() {
        for finding in plan.findings.iter().filter(|finding| finding.is_error()) {
            stderr.push(redact::redact_line(&finding.to_string()));
        }
        stderr.push("the plan has blocking findings; nothing was changed".to_owned());
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![plan_json],
            stderr,
        };
    }

    let refs = plan_secret_refs(plan);
    let secrets = match load_secrets(args, &refs) {
        Ok(secrets) => secrets,
        Err(message) => {
            stderr.push(message);
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: vec![plan_json],
                stderr,
            };
        }
    };
    if let Err(error) = ensure_secrets(&refs, &secrets) {
        stderr.push(error.to_string());
        stderr.push("nothing was changed".to_owned());
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: vec![plan_json],
            stderr,
        };
    }

    let known_path = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known = match KnownHosts::load(&known_path) {
        Ok(known) => known,
        Err(error) => {
            return Report::failure(format!("{}: {error}", known_path.display()));
        }
    };
    let state = args.state_dir.clone().unwrap_or_else(default_state_dir);
    let sudo_fallback = std::env::var(&args.sudo_password_env)
        .ok()
        .filter(|password| !password.is_empty());
    let options = ApplyOptions {
        dry_run: false,
        timeout: Duration::from_secs(args.timeout_seconds.max(1)),
    };

    let mut reports: Vec<HostReport> = Vec::new();
    for host_plan in &plan.hosts {
        if !crate::orchestrate::host_selected(nodes, &host_plan.id) {
            continue;
        }
        let Some(host) = find_configured_host(config, host_plan) else {
            stderr.push(format!(
                "host '{}' ({}) in the provision plan is not in pgctl.toml hosts[]",
                host_plan.id, host_plan.address
            ));
            return Report {
                exit: EXIT_FAILURE,
                stdout: vec![plan_json],
                stderr,
            };
        };
        let sudo = host
            .sudo_password
            .as_deref()
            .and_then(|reference| reference.strip_prefix("secret:"))
            .and_then(|name| secrets.get(name).map(str::to_owned))
            .or_else(|| sudo_fallback.clone());
        let lock = match HostLock::acquire(&state, &host_plan.id) {
            Ok(lock) => lock,
            Err(error) => {
                stderr.push(format!("{}: {error}", host_plan.id));
                return Report {
                    exit: EXIT_FAILURE,
                    stdout: vec![plan_json],
                    stderr,
                };
            }
        };
        let mut ssh = SshTarget::from_host(host);
        if is_local_host(&host.address) && ssh.key_path.is_none() {
            ssh.address = format!("local://{}", host.address);
        }
        let policy = config.deployment.known_hosts_policy;
        let mut runner =
            match RemoteRunner::connect_with_policy(&ssh, &mut known, policy, sudo, |_, _| {
                policy == pg_deploy_config::KnownHostsPolicy::Tofu
            }) {
                Ok(runner) => runner,
                Err(error) => {
                    stderr.push(format!("{}: {error}", host_plan.id));
                    return Report {
                        exit: EXIT_FAILURE,
                        stdout: vec![plan_json],
                        stderr,
                    };
                }
            };
        let outcome = {
            let mut actuator = RemoteActuator::new(&mut runner);
            match bindings.get(&host_plan.id) {
                Some(host_bindings) if !host_bindings.is_empty() => apply_host_with_credentials(
                    plan.target,
                    host_plan,
                    host_bindings,
                    &secrets,
                    &mut actuator,
                    &options,
                ),
                _ => apply_host(plan, host_plan, &mut actuator, &secrets, &options),
            }
        };
        let _ = runner.close();
        drop(lock);
        match outcome {
            Ok(report) => reports.push(report),
            Err(failure) => {
                stderr.push(redact::redact_line(&failure.to_string()));
                stderr.push(format!(
                    "{} stopped at {}; nothing after this step was applied",
                    failure.host, failure.step
                ));
                return Report {
                    exit: EXIT_FAILURE,
                    stdout: vec![plan_json, reports_json(&reports)],
                    stderr,
                };
            }
        }
        stderr.extend(
            reports
                .last()
                .filter(|report| !report.restarts.is_empty())
                .map(|report| {
                    report
                        .restarts
                        .iter()
                        .map(|entry| format!("restart policy {}: {entry}", report.host))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        );
    }

    let mut stdout = vec![plan_json];
    if cli.json {
        stdout.push(reports_json(&reports));
    } else {
        for report in &reports {
            stdout.push(format!(
                "{}: {} changed, {} skipped{}",
                report.host,
                report.changed.len(),
                report.skipped.len(),
                if report.facts.is_empty() {
                    String::new()
                } else {
                    format!(", {} fact(s)", report.facts.len())
                }
            ));
            for (step, value) in &report.facts {
                stdout.push(format!("  fact {step} = {value}"));
            }
        }
        let credential_count: usize = bindings
            .values()
            .flat_map(|host_bindings| host_bindings.iter())
            .map(|binding| binding.credentials.len())
            .sum();
        let secrets_note = if secrets.is_empty() && credential_count == 0 {
            "no secrets".to_owned()
        } else {
            format!(
                "{} secret placeholder(s), {credential_count} credential file(s)",
                secrets.len()
            )
        };
        stdout.push(format!(
            "{} {} converged ({secrets_note} from {})",
            plan.environment,
            target_label,
            args.secrets
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "the environment".to_owned())
        ));
    }
    Report {
        exit: EXIT_OK,
        stdout,
        stderr,
    }
}

/// Re-apply the plan redaction rules to an already-serialized plan.
///
/// The plan models never carry a secret value and each `to_json_pretty()` already redacts, but the
/// service modules print plans built by other modules. This is defence in depth: parse, redact
/// every string (including credential-shaped keys), and re-serialize so stdout stays valid JSON.
pub(crate) fn redact_plan_json(json: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(json) {
        Ok(value) => {
            let redacted = pg_deploy_plan::storage::redact::redact_value(&value);
            serde_json::to_string_pretty(&redacted).unwrap_or_else(|_| json.to_owned())
        }
        Err(_) => redact::redact_line(json),
    }
}

/// Human summary lines for a service plan.
pub(crate) fn plan_summary_lines(plan: &ProvisionPlan, target_label: &str) -> Vec<String> {
    let mut lines = vec![format!(
        "{} {} plan ({}): {} host(s), {} step(s), {} error(s), {} warning(s)",
        plan.environment,
        target_label,
        plan.mode,
        plan.hosts.len(),
        plan.step_count(),
        plan.error_count(),
        plan.warning_count()
    )];
    for host in &plan.hosts {
        lines.push(format!(
            "  {} ({}) {} on :{} ({} step(s))",
            host.id,
            host.address,
            host.role,
            host.port,
            host.steps.len()
        ));
    }
    for finding in &plan.findings {
        lines.push(format!("  {finding}"));
    }
    for note in &plan.notes {
        lines.push(format!("  note: {note}"));
    }
    lines.push(format!("  fingerprint {}", plan.fingerprint));
    lines
}

/// One plan of the `--target all` document.
struct AllTargetPlan {
    label: &'static str,
    json: serde_json::Value,
}

/// Build every target plan, in deploy order.
///
/// Pure: no SSH, no secret, no filesystem beyond the document already read by the caller. The
/// service tiers render through [`plan_storage`] (which delegates to their own module), so the
/// nested `target` field is always the real [`ProvisionTarget`]. Observability keeps its own
/// multi-service document.
fn all_target_plans(
    config: &PgctlConfig,
    overrides: &pg_deploy_plan::storage::StorageOverrides,
    mode: ProvisionMode,
) -> Vec<AllTargetPlan> {
    let mut plans = Vec::with_capacity(ProvisionTarget::ALL.len());
    let desired = pg_deploy_plan::plan(config);
    for target in ProvisionTarget::ALL {
        if target == ProvisionTarget::Observability {
            let observability =
                pg_deploy_plan::observability::plan_observability(config, &desired.services);
            let mut json: serde_json::Value = serde_json::from_str(&observability.to_json_pretty())
                .unwrap_or(serde_json::Value::Null);
            if let Some(object) = json.as_object_mut() {
                object.insert(
                    "target".to_owned(),
                    serde_json::Value::String(target.as_str().to_owned()),
                );
            }
            plans.push(AllTargetPlan {
                label: target.as_str(),
                json,
            });
            continue;
        }
        push_all_plan(
            &mut plans,
            target.as_str(),
            plan_storage(config, overrides, target, mode),
        );
    }
    plans
}

fn push_all_plan(plans: &mut Vec<AllTargetPlan>, label: &'static str, plan: ProvisionPlan) {
    let mut json: serde_json::Value =
        serde_json::from_str(&plan.to_json_pretty()).unwrap_or(serde_json::Value::Null);
    if let Some(object) = json.as_object_mut() {
        // The wrapper always names the target, even for a plan document that omits a `target`
        // field (observability).
        object.insert(
            "target".to_owned(),
            serde_json::Value::String(label.to_owned()),
        );
    }
    plans.push(AllTargetPlan { label, json });
}

fn findings_of(plan: &serde_json::Value) -> &[serde_json::Value] {
    plan.get("findings")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn is_error_finding(finding: &serde_json::Value) -> bool {
    finding
        .get("severity")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|severity| severity.eq_ignore_ascii_case("error"))
}

fn steps_of(plan: &serde_json::Value) -> usize {
    if let Some(host) = plan.get("host") {
        return host
            .get("steps")
            .and_then(serde_json::Value::as_array)
            .map_or(0, Vec::len);
    }
    plan.get("hosts")
        .and_then(serde_json::Value::as_array)
        .map(|hosts| {
            hosts
                .iter()
                .map(|host| {
                    host.get("steps")
                        .and_then(serde_json::Value::as_array)
                        .map_or(0, Vec::len)
                })
                .sum()
        })
        .unwrap_or(0)
}

/// `pgctl provision plan --target all`: every target in one deterministic document.
///
/// Plan-only by design: each target has its own apply path (secret resolution, health probes,
/// credential uploads), so converging them from one command would hide which target failed after
/// a partial run. `--execute` is refused and the operator applies one target at a time.
fn execute_all(cli: &Cli, path: &Path, mode: &str, execute: bool, out: Option<&Path>) -> Report {
    let Some(mode) = ProvisionMode::parse(mode) else {
        return Report::usage("--mode must be fresh or update");
    };
    if execute {
        return Report::usage(
            "--target all is plan-only; apply one target at a time (for example --target postgres)",
        );
    }
    let loaded = match load_storage_file(path) {
        Ok(loaded) => loaded,
        Err(error) => return Report::failure(redact::redact_line(&error.to_string())),
    };
    let plans = all_target_plans(&loaded.config, &loaded.overrides, mode);

    let mut stderr = Vec::new();
    let mut error_count = 0usize;
    let mut targets = Vec::with_capacity(plans.len());
    let mut summary = Vec::with_capacity(plans.len() + 1);
    summary.push(format!(
        "{} all-target plan ({}): {} target(s)",
        loaded.config.deployment.environment.as_str(),
        mode.as_str(),
        plans.len()
    ));
    for plan in &plans {
        let findings = findings_of(&plan.json);
        let errors = findings
            .iter()
            .filter(|finding| is_error_finding(finding))
            .count();
        let warnings = findings.len().saturating_sub(errors);
        error_count += errors;
        for finding in findings {
            stderr.push(redact::redact_line(&format!(
                "{}: {}",
                plan.label,
                finding
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("finding")
            )));
        }
        summary.push(format!(
            "  {:<14} {} step(s), {errors} error(s), {warnings} warning(s)",
            plan.label,
            steps_of(&plan.json)
        ));
        targets.push(serde_json::json!({
            "target": plan.label,
            "errors": errors,
            "warnings": warnings,
            "steps": steps_of(&plan.json),
            "plan": &plan.json,
        }));
    }

    let document = serde_json::json!({
        "schema": PROVISION_ALL_SCHEMA,
        "environment": loaded.config.deployment.environment.as_str(),
        "mode": mode.as_str(),
        "targets": targets,
        "errorCount": error_count,
    });
    let json = match serde_json::to_string_pretty(&document) {
        Ok(json) => redact_plan_json(&json),
        Err(error) => return Report::failure(error.to_string()),
    };
    if let Some(out) = out {
        let payload = format!("{json}\n");
        if let Err(error) = util::write_atomic(out, payload.as_bytes(), 0o600) {
            return Report::failure(format!("{}: {error}", out.display()));
        }
        stderr.push(format!("wrote {}", out.display()));
    }
    let stdout = if cli.json {
        vec![json]
    } else {
        vec![json, summary.join("\n")]
    };
    Report {
        exit: if error_count == 0 {
            EXIT_OK
        } else {
            EXIT_FAILURE
        },
        stdout,
        stderr,
    }
}

/// Apply all enabled targets sequentially in dependency order (`pgctl provision apply --target all`).
#[allow(dead_code)]
pub(crate) fn apply_all(
    cli: &Cli,
    config: &PgctlConfig,
    compiled_toml: &Path,
    mode: &str,
    exec: &ProvisionExecArgs,
) -> Report {
    apply_all_filtered_for_nodes(cli, config, compiled_toml, mode, exec, false, &[])
}

#[allow(dead_code)]
pub(crate) fn apply_all_filtered(
    cli: &Cli,
    config: &PgctlConfig,
    compiled_toml: &Path,
    mode: &str,
    exec: &ProvisionExecArgs,
    storage_only: bool,
) -> Report {
    apply_all_filtered_for_nodes(cli, config, compiled_toml, mode, exec, storage_only, &[])
}

fn apply_all_filtered_for_nodes(
    cli: &Cli,
    config: &PgctlConfig,
    compiled_toml: &Path,
    mode: &str,
    exec: &ProvisionExecArgs,
    storage_only: bool,
    nodes: &[String],
) -> Report {
    let mut order = Vec::new();
    if config.database.is_managed() {
        order.push("postgres");
        if config.database.pgbouncer {
            order.push("pgbouncer");
        }
        order.push("audit-log");
    }
    if config.redis.enabled {
        order.push("redis");
    }
    if matches!(
        config.storage.clamav.mode,
        Some(pg_deploy_config::ClamavMode::Managed)
    ) || config.services.core.kyb_scanner_mode == pg_deploy_config::KybScannerMode::Clamd
    {
        order.push("clamav");
    }
    if config.backup_active() && config.backup.s3_mode == pg_deploy_config::S3Mode::ManagedMinio {
        order.push("minio");
    }
    if !storage_only {
        if config.services.object_storage.enabled {
            order.push("object-storage");
        }
        if config.backup_active() {
            order.push("backup-daemon");
        }
        if config.services.edges.enabled {
            order.push("nginx");
        }
        if config.observability.enabled {
            order.push("observability");
        }
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    for t in order {
        let rep = execute(
            cli,
            Some(compiled_toml.to_path_buf()),
            t,
            mode,
            true,
            false,
            None,
            exec,
            nodes,
        );
        stderr.extend(rep.stderr);
        if rep.exit != EXIT_OK {
            return Report {
                exit: rep.exit,
                stdout,
                stderr,
            };
        }
        stdout.push(format!("provision {t}: ok"));
    }
    Report {
        exit: EXIT_OK,
        stdout,
        stderr,
    }
}

/// Bind PKI certificates (`ca.crt`, `server.crt`, `server.key`, `crl.pem`, and the
/// `redis-client` leaf) from the control host's local PKI directory into `Postgres`, `Pgbouncer`,
/// `Redis` and `AuditLog` apply runs so target `verify-tls-material` succeeds on fresh machines
/// without shipping CA private keys.
///
/// Redis resolves to the data host plus every Sentinel host (see
/// [`pg_deploy_plan::storage::redis::sentinel_targets`]). `tls-auth-clients yes` rejects a
/// certificate-less client, so each of those hosts receives `client.crt`/`client.key` beside the
/// CA and the listener leaf; a missing local file stops the run before the first SSH connection.
pub(crate) fn build_storage_tls_bindings(
    config: &PgctlConfig,
    plan: Option<&ProvisionPlan>,
    target: ProvisionTarget,
) -> Result<BTreeMap<String, Vec<CredentialBinding>>, String> {
    let mut out: BTreeMap<String, Vec<CredentialBinding>> = BTreeMap::new();
    let tls_plan = crate::pki::storage::plan_for_config(config, None);
    let patroni = pg_deploy_plan::StorageSettings::from_config(config)
        .postgres
        .ha
        == pg_deploy_plan::storage::HaMode::Patroni;
    let mut endpoints: Vec<&crate::pki::storage::StorageEndpoint> = match target {
        // Patroni owns the PostgreSQL data/TLS directories; the plain PostgreSQL plan is skipped
        // in this mode, so only the per-node Patroni/etcd leaves are installed.
        ProvisionTarget::Postgres if patroni => tls_plan
            .patroni
            .iter()
            .chain(tls_plan.etcd.iter())
            .collect(),
        ProvisionTarget::Postgres => tls_plan.postgres.iter().collect(),
        ProvisionTarget::AuditLog => tls_plan.postgres.iter().collect(),
        ProvisionTarget::Pgbouncer => tls_plan.pgbouncer.iter().collect(),
        ProvisionTarget::Redis => tls_plan
            .redis
            .iter()
            .chain(tls_plan.sentinels.iter())
            .collect(),
        ProvisionTarget::Clamav
        | ProvisionTarget::ObjectStorage
        | ProvisionTarget::Minio
        | ProvisionTarget::BackupDaemon
        | ProvisionTarget::Nginx
        | ProvisionTarget::Observability => return Ok(out),
    };
    endpoints.retain(|endpoint| endpoint.managed);
    // Only a host whose plan actually installs TLS material needs it. This keeps a plaintext
    // Redis dev deployment (no `verify-tls-material` step) applicable, while every TLS host and
    // every Sentinel instance (its plan always verifies the material) is covered.
    if let Some(plan) = plan {
        let tls_hosts: BTreeSet<&str> = plan
            .hosts
            .iter()
            .filter(|host| {
                host.steps
                    .iter()
                    .any(|step| step.kind == StepKind::TlsMaterial)
            })
            .map(|host| host.id.as_str())
            .collect();
        endpoints.retain(|endpoint| tls_hosts.contains(endpoint.host.as_str()));
    }

    for ep in endpoints {
        let pairs = [
            // Client leaves are signed by the intermediate and do not send it, so the server's
            // `ssl_ca_file`/`client_tls_ca_file` must hold the full chain (root + intermediate).
            ("tls-ca", &ep.ca_chain_file, "ca_file", 0o644u32),
            ("tls-server-cert", &ep.server_cert, "server_cert", 0o644u32),
            ("tls-server-key", &ep.server_key, "server_key", 0o600u32),
            ("tls-crl", &ep.crl_file, "crl_file", 0o644u32),
        ];
        // When `plan` specifies concrete PostgreSQL cluster directories (e.g. `main`, `audit`,
        // `log`, `replica_*`), upload TLS material to every planned cluster directory on that host.
        // Patroni/etcd leaves have their own per-host install directories (`/etc/patroni/tls`,
        // `/etc/etcd/tls`); do not rewrite them into the PostgreSQL cluster directory.
        let is_patroni =
            ep.certificate.starts_with("patroni-") || ep.certificate.starts_with("etcd-");
        let mut target_dirs: Vec<Option<String>> = if !is_patroni
            && matches!(
                target,
                ProvisionTarget::Postgres | ProvisionTarget::AuditLog
            ) {
            plan.map(|p| {
                p.hosts
                    .iter()
                    .filter(|h| h.id == ep.host)
                    .filter_map(|h| {
                        h.cluster
                            .as_deref()
                            .map(|c| format!("/etc/postgresql/18/{c}/tls"))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
            .into_iter()
            .map(Some)
            .collect()
        } else {
            Vec::new()
        };
        if target_dirs.is_empty() {
            target_dirs.push(None);
        }
        let mut creds = Vec::new();
        for dir_override in &target_dirs {
            for (id, local_path, install_key, mode) in pairs {
                let Some(default_remote) = ep.install.get(install_key) else {
                    continue;
                };
                let remote_path = match dir_override {
                    Some(dir) => {
                        let base = Path::new(default_remote)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(install_key);
                        format!("{dir}/{base}")
                    }
                    None => default_remote.clone(),
                };
                creds.push(ResolvedCredential {
                    id: id.to_owned(),
                    path: remote_path,
                    mode,
                    data: read_pki_file(local_path, id)?,
                });
            }
        }
        if !creds.is_empty() {
            out.entry(ep.host.clone())
                .or_default()
                .push(CredentialBinding::new(&["verify-tls-material"], creds));
        }
        // `tls-auth-clients yes` also applies to the provisioner's own redis-cli PING, ACL and
        // Sentinel monitor checks. Upload the redis-client leaf beside the server material on the
        // data host AND every Sentinel host so those checks can present a certificate instead of
        // being rejected with "peer did not return a certificate".
        if target == ProvisionTarget::Redis {
            let mut client_creds = Vec::new();
            for (id, local_path, install_key, mode) in [
                (
                    "redis-client-cert",
                    &ep.client_cert,
                    "client_cert",
                    0o644u32,
                ),
                ("redis-client-key", &ep.client_key, "client_key", 0o600u32),
            ] {
                let Some(remote_path) = ep.install.get(install_key) else {
                    return Err(format!(
                        "{}: the storage TLS plan has no {install_key} install path for the redis-client leaf",
                        ep.host
                    ));
                };
                client_creds.push(ResolvedCredential {
                    id: id.to_owned(),
                    path: remote_path.clone(),
                    mode,
                    data: read_pki_file(local_path, id)?,
                });
            }
            out.entry(ep.host.clone())
                .or_default()
                .push(CredentialBinding::new(
                    &["verify-tls-material"],
                    client_creds,
                ));
        }
        // The pooler login checks authenticate as the owner/app roles; `client_tls_sslmode =
        // verify-full` and the owner's `clientcert=verify-full` need the role leaf (CN = role).
        if target == ProvisionTarget::Pgbouncer {
            let role_creds = db_role_client_credentials(config, &tls_plan.dir);
            if !role_creds.is_empty() {
                out.entry(ep.host.clone())
                    .or_default()
                    .push(CredentialBinding::new(
                        &[
                            "verify-owner-login",
                            "verify-session-alias",
                            "verify-app-login",
                        ],
                        role_creds,
                    ));
            }
        }
    }
    Ok(out)
}

/// Read one local PKI file for upload. Fail closed: a missing leaf is reported by path and the
/// documented issue command, and no later step or host runs.
fn read_pki_file(local_path: &str, credential: &str) -> Result<Vec<u8>, String> {
    std::fs::read(crate::util::expand_tilde(Path::new(local_path))).map_err(|error| {
        format!("credential {credential} needs {local_path}: {error} (run `pgctl pki issue` first)")
    })
}

/// Remote directory of the per-role PostgreSQL client leaves used by provisioning checks.
pub(crate) const DB_ROLE_CLIENT_DIR: &str = crate::db_urls::DB_ROLE_CLIENT_DIR;

/// `<role>.crt` / `<role>.key` (root-only) for every database client role, read from the PKI dir.
pub(crate) fn db_role_client_credentials(
    config: &PgctlConfig,
    pki_dir: &str,
) -> Vec<ResolvedCredential> {
    let paths = crate::pki::issue::PkiPaths::new(crate::util::expand_tilde(Path::new(pki_dir)));
    let mut creds = Vec::new();
    // The CA chain lets migrations/seeding (owner role, run as root) verify the server.
    if let Ok(data) = std::fs::read(paths.chain()) {
        creds.push(ResolvedCredential {
            id: "ca-chain.crt".to_owned(),
            path: format!("{DB_ROLE_CLIENT_DIR}/ca-chain.crt"),
            mode: 0o644,
            data,
        });
    }
    for role in crate::pki::catalog::db_client_roles(config) {
        let leaf = crate::pki::catalog::db_role_leaf_name(&role);
        for (ext, source, mode) in [
            ("crt", paths.cert_path(&leaf), 0o644u32),
            ("key", paths.key_path(&leaf), 0o600u32),
        ] {
            if let Ok(data) = std::fs::read(&source) {
                creds.push(ResolvedCredential {
                    id: format!("{role}.{ext}"),
                    path: format!("{DB_ROLE_CLIENT_DIR}/{role}.{ext}"),
                    mode,
                    data,
                });
            }
        }
    }
    creds
}

fn reports_json(reports: &[HostReport]) -> String {
    let hosts: Vec<serde_json::Value> = reports
        .iter()
        .map(|report| {
            serde_json::json!({
                "host": &report.host,
                "changed": &report.changed,
                "skipped": &report.skipped,
                "facts": &report.facts,
                "restarts": &report.restarts,
                "converged": report.is_converged(),
            })
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({ "hosts": hosts }))
        .unwrap_or_else(|_| "{}".to_owned())
}

pub(crate) fn load_secrets(args: &ProvisionExecArgs, refs: &[String]) -> Result<Secrets, String> {
    let path = args
        .secrets
        .clone()
        .or_else(|| std::env::var_os("PGCTL_SECRETS_FILE").map(PathBuf::from));
    match path {
        Some(path) => {
            let map = crate::secrets::load_secret_map_at(&path)?;
            Ok(Secrets::from_map(&map))
        }
        None if refs.is_empty() => Ok(Secrets::default()),
        None => Err(format!(
            "this plan needs {} secret(s) ({}); pass --secrets <PATH> with a 0600 NAME=value file or an age-encrypted store",
            refs.len(),
            refs.join(", ")
        )),
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn default_known_hosts() -> PathBuf {
    std::env::var_os("PGCTL_KNOWN_HOSTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config/pgctl/known_hosts"))
}

fn default_state_dir() -> PathBuf {
    std::env::var_os("PGCTL_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state/pgctl"))
}

fn exit_for(plan: &ProvisionPlan) -> u8 {
    if plan.error_count() > 0 {
        EXIT_FAILURE
    } else {
        EXIT_OK
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn document() -> &'static str {
        r#"
version = 1
[deployment]
environment = "test"
[[hosts]]
name = "db-1"
address = "10.0.0.21"
private_ip = "10.0.0.21"
roles = ["pg-primary", "pgbouncer", "audit-db", "log-db"]
[[hosts]]
name = "core-1"
address = "10.0.0.11"
private_ip = "10.0.0.11"
roles = ["core"]
[[hosts]]
name = "backup-1"
address = "10.0.0.60"
private_ip = "10.0.0.60"
roles = ["backup"]
[services.backup]
enabled = true
[backup]
s3_mode = "managed-minio"
endpoint = "https://10.0.0.60:9000"
bucket = "s3://pg-backups"
access_key = "secret:backup_s3_access_key"
secret_key = "secret:backup_s3_secret_key"
encryption_key = "secret:backup_encryption_key"
[database]
mode = "managed"
host = "10.0.0.21"
owner_password = "secret:pg_db_password"
app_password = "secret:pg_app_password"
replication_password = "secret:pg_replication_password"
pgbouncer = true
tls = true
[storage.postgres]
ram_gb = 16
[storage.audit]
owner_password = "secret:pgw_owner_password"
writer_password = "secret:audit_writer_password"
[storage.log]
owner_password = "secret:pgw_owner_password"
writer_password = "secret:log_writer_password"
[storage.clamav]
mode = "managed"
"#
    }

    fn temp_document() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("pgctl.toml"), document()).expect("document");
        dir
    }

    #[test]
    fn patroni_bindings_use_the_patroni_and_etcd_tls_directories() {
        use pg_deploy_config::{DatabaseMode, Environment, HaMode, Host, Role};

        let dir = tempfile::tempdir().expect("tempdir");
        let pki = dir.path().join("pki");
        std::fs::create_dir_all(&pki).expect("pki");
        for name in [
            "internal-ca.crt",
            "ca-chain.crt",
            "crl.pem",
            "postgres-db-1.crt",
            "postgres-db-1.key",
            "patroni-db-1.crt",
            "patroni-db-1.key",
            "etcd-db-1.crt",
            "etcd-db-1.key",
        ] {
            std::fs::write(pki.join(name), name.as_bytes()).expect("pki file");
        }
        let mut config = PgctlConfig::new(Environment::Development);
        config.tls.pki_dir = pki.display().to_string();
        config.database.mode = DatabaseMode::Managed;
        config.database.host = Some("10.0.0.21".to_owned());
        config.database.tls = true;
        config.database.pgbouncer = false;
        config.redis.enabled = false;
        config.storage.postgres.ha = Some(HaMode::Patroni);
        config.hosts = vec![Host {
            name: "db-1".to_owned(),
            address: "10.0.0.21".to_owned(),
            private_ip: "10.0.0.21".to_owned(),
            roles: vec![Role::PgPrimary],
            ..Host::default()
        }];

        let plan = plan_storage(
            &config,
            &config.storage,
            ProvisionTarget::Postgres,
            ProvisionMode::Update,
        );
        let bindings = build_storage_tls_bindings(&config, Some(&plan), ProvisionTarget::Postgres)
            .expect("bindings");
        let db = bindings.get("db-1").expect("db-1 binding");
        let paths: Vec<&str> = db
            .iter()
            .flat_map(|binding| binding.credentials.iter())
            .map(|credential| credential.path.as_str())
            .collect();
        assert!(paths.contains(&"/etc/patroni/tls/server.crt"), "{paths:?}");
        assert!(paths.contains(&"/etc/patroni/tls/server.key"), "{paths:?}");
        assert!(paths.contains(&"/etc/patroni/tls/ca.crt"), "{paths:?}");
        assert!(paths.contains(&"/etc/etcd/tls/server.crt"), "{paths:?}");
        assert!(paths.contains(&"/etc/etcd/tls/ca.crt"), "{paths:?}");
        assert!(
            !paths.iter().any(|path| path.starts_with("/etc/postgresql/")),
            "a Patroni leaf must not be rewritten into the plain PostgreSQL cluster directory: {paths:?}"
        );
    }

    #[test]
    fn provision_plan_prints_json_for_every_target() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        for target in ProvisionTarget::STORAGE {
            let report = crate::commands::execute(&cli(&[
                "pgctl",
                "provision",
                "plan",
                "--file",
                path.to_str().unwrap_or_default(),
                "--target",
                target.as_str(),
            ]));
            assert_eq!(report.exit, EXIT_OK, "{target}: {report:?}");
            let json: serde_json::Value =
                serde_json::from_str(&report.stdout[0]).expect("plan is JSON");
            assert_eq!(json["schema"], "pgctl.provision-plan/v1");
            assert_eq!(json["target"], target.as_str());
            assert_eq!(json["mode"], "update");
            if target == ProvisionTarget::Postgres {
                assert!(json["hosts"]
                    .as_array()
                    .is_some_and(|hosts| !hosts.is_empty()));
            }
        }
        // The service tiers keep their own document schemas, and every one is reachable from the
        // CLI spelling.
        for (target, schema) in [
            (
                ProvisionTarget::ObjectStorage,
                "pgctl.object-storage-plan/v1",
            ),
            (ProvisionTarget::Minio, "pgctl.minio-plan/v1"),
            (ProvisionTarget::BackupDaemon, "pgctl.backup-daemon-plan/v1"),
            (ProvisionTarget::Nginx, "pgctl.nginx-plan/v1"),
            (
                ProvisionTarget::Observability,
                "pgctl.observability-plan/v1",
            ),
        ] {
            let report = crate::commands::execute(&cli(&[
                "pgctl",
                "provision",
                "plan",
                "--file",
                path.to_str().unwrap_or_default(),
                "--target",
                target.as_str(),
            ]));
            // The fixture is intentionally minimal; a service plan may carry blocking findings.
            // The dispatch contract is that the target's own document is printed.
            let json: serde_json::Value =
                serde_json::from_str(report.stdout.first().expect("a plan document"))
                    .expect("plan is JSON");
            assert_eq!(json["schema"], schema, "{target}: {report:?}");
        }
    }

    #[test]
    fn fresh_mode_changes_the_plan_and_execute_without_secrets_fails_closed() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        let update = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "postgres",
        ]));
        let fresh = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "postgres",
            "--mode",
            "fresh",
        ]));
        assert_eq!(update.exit, EXIT_OK);
        assert_eq!(fresh.exit, EXIT_OK);
        assert_ne!(update.stdout[0], fresh.stdout[0]);
        assert!(fresh.stdout[0].contains("pgdg-repository"));

        // `--execute` now converges the plan, so it refuses before opening SSH when a
        // `secret:<name>` cannot be resolved. Nothing is changed.
        let refused = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "postgres",
            "--execute",
        ]));
        assert_eq!(refused.exit, EXIT_PRECONDITION);
        assert!(refused.stdout[0].contains("pgctl.provision-plan/v1"));
        assert!(refused
            .stderr
            .iter()
            .any(|line| line.contains("secret") && line.contains("--secrets")));
    }

    #[test]
    fn provision_apply_is_refused_without_a_secrets_store() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "apply",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "postgres",
        ]));
        assert_eq!(report.exit, EXIT_PRECONDITION);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("secret") || line.contains("--secrets")));
    }

    #[test]
    fn a_secrets_store_must_be_private_and_complete() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        let secrets = dir.path().join("secrets.env");
        std::fs::write(&secrets, "pg_db_password=abc\n").expect("secrets");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&secrets, std::fs::Permissions::from_mode(0o644))
                .expect("mode");
        }
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "apply",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "postgres",
            "--secrets",
            secrets.to_str().unwrap_or_default(),
        ]));
        // World-readable store: refused before any connection.
        assert_eq!(report.exit, EXIT_PRECONDITION);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("0600") || line.contains("not in the store")));
    }

    #[test]
    fn invalid_target_mode_and_file_are_usage_errors() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "mysql",
        ]));
        assert_eq!(report.exit, crate::commands::EXIT_USAGE);
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "postgres",
            "--mode",
            "sideways",
        ]));
        assert_eq!(report.exit, crate::commands::EXIT_USAGE);
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            dir.path().join("missing.toml").to_str().unwrap_or_default(),
            "--target",
            "postgres",
        ]));
        assert_eq!(report.exit, crate::commands::EXIT_FAILURE);
    }

    #[test]
    fn an_invalid_document_still_prints_the_plan_and_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        std::fs::write(
            &path,
            r#"
version = 1
[deployment]
environment = "test"
[[hosts]]
name = "db-1"
address = "10.0.0.21"
private_ip = "10.0.0.21"
roles = ["pg-primary"]
[database]
mode = "managed"
host = "10.0.0.21"
owner_password = "secret:pg_db_password"
[storage.postgres]
ram_gb = 0
roles = { owner = "pg_bad", app = "pgw_app_login", app_group = "pgw_app", replication = "gw_replicator" }
"#,
        )
        .expect("document");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "postgres",
        ]));
        assert_eq!(report.exit, EXIT_FAILURE);
        assert!(report.stdout[0].contains("PROVISION_POSTGRES_ROLE"));
        assert!(report.stdout[0].contains("PROVISION_POSTGRES_RAM"));
    }

    #[test]
    fn service_summaries_name_the_real_target() {
        let dir = temp_document();
        let loaded = load_storage_file(&dir.path().join("pgctl.toml")).expect("document");
        let plan = pg_deploy_plan::minio::plan_minio(&loaded.config, ProvisionMode::Update)
            .to_provision_plan();
        let lines = plan_summary_lines(&plan, "minio");
        assert!(lines[0].contains(" minio plan "), "{}", lines[0]);
        assert!(!lines[0].contains("object-storage"), "{}", lines[0]);
    }

    #[test]
    fn service_plans_carry_their_real_target_and_a_unique_marker_directory() {
        let dir = temp_document();
        let loaded = load_storage_file(&dir.path().join("pgctl.toml")).expect("document");
        for target in [
            ProvisionTarget::ObjectStorage,
            ProvisionTarget::Minio,
            ProvisionTarget::BackupDaemon,
            ProvisionTarget::Nginx,
        ] {
            let plan = plan_storage(
                &loaded.config,
                &loaded.overrides,
                target,
                ProvisionMode::Update,
            );
            assert_eq!(plan.target, target, "{target}");
            let marker = crate::provision_exec::marker_path(target, "backup-1", "env-file");
            assert!(
                marker.starts_with(&format!(
                    "/var/lib/pgctl/state/provision/{}/",
                    target.as_str()
                )),
                "{marker}"
            );
        }
        // Every target label is distinct, so no two plans can share a marker directory.
        let mut labels: Vec<&str> = ProvisionTarget::ALL
            .iter()
            .map(|target| target.as_str())
            .collect();
        let total = labels.len();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), total);
    }

    #[test]
    fn service_target_aliases_dispatch_before_storage_parse() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        for (alias, schema) in [
            ("minio", "pgctl.minio-plan/v1"),
            ("backup-daemon", "pgctl.backup-daemon-plan/v1"),
            ("backup_daemon", "pgctl.backup-daemon-plan/v1"),
            ("nginx", "pgctl.nginx-plan/v1"),
            ("observability", "pgctl.observability-plan/v1"),
        ] {
            let report = crate::commands::execute(&cli(&[
                "pgctl",
                "provision",
                "plan",
                "--file",
                path.to_str().unwrap_or_default(),
                "--target",
                alias,
            ]));
            let json: serde_json::Value =
                serde_json::from_str(report.stdout.first().expect("a plan document"))
                    .expect("plan is JSON");
            assert_eq!(json["schema"], schema, "{alias}: {report:?}");
        }
        // `--target all` builds one document for every target.
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "all",
        ]));
        let json: serde_json::Value = serde_json::from_str(&report.stdout[0]).expect("all is JSON");
        assert_eq!(json["schema"], PROVISION_ALL_SCHEMA);
        let targets = json["targets"].as_array().expect("targets");
        assert_eq!(targets.len(), 10);
        for expected in [
            "postgres",
            "pgbouncer",
            "redis",
            "audit-log",
            "clamav",
            "object-storage",
            "minio",
            "backup-daemon",
            "nginx",
            "observability",
        ] {
            assert!(
                targets.iter().any(|target| target["target"] == expected),
                "missing {expected}"
            );
        }
        // The nested generic plan names the real target too, never the placeholder.
        assert!(targets
            .iter()
            .any(|target| target["target"] == "backup-daemon"
                && target["plan"]["target"] == "backup-daemon"));
        assert!(targets
            .iter()
            .any(|target| target["target"] == "minio" && target["plan"]["target"] == "minio"));
        assert!(targets
            .iter()
            .any(|target| target["target"] == "object-storage"
                && target["plan"]["target"] == "object-storage"));
        assert!(targets
            .iter()
            .any(|target| target["target"] == "nginx" && target["plan"]["target"] == "nginx"));
        assert!(targets
            .iter()
            .any(|target| target["target"] == "observability"));
    }

    #[test]
    fn all_is_plan_only_and_lists_the_new_targets_in_usage_errors() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        let refused = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "all",
            "--execute",
        ]));
        assert_eq!(refused.exit, crate::commands::EXIT_USAGE);
        assert!(refused
            .stderr
            .iter()
            .any(|line| line.contains("apply one target at a time")));

        let unknown = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "mysql",
        ]));
        assert_eq!(unknown.exit, crate::commands::EXIT_USAGE);
        let message = unknown.stderr.join("\n");
        for target in ["minio", "backup-daemon", "nginx", "observability", "all"] {
            assert!(message.contains(target), "{message}");
        }
    }

    #[test]
    fn service_plan_json_keeps_its_own_keys_and_never_carries_a_secret() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        let minio = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "minio",
        ]));
        let json: serde_json::Value = serde_json::from_str(&minio.stdout[0]).expect("minio JSON");
        assert!(json.get("host").is_some());
        assert!(json.get("credentials").is_some());
        assert!(json.get("tls_files").is_some());
        assert!(!minio.stdout[0].contains("backup_s3_access_key="));
        assert!(!minio.stdout[0].contains("backup_s3_secret_key="));

        let backup = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "backup-daemon",
        ]));
        let json: serde_json::Value = serde_json::from_str(&backup.stdout[0]).expect("backup JSON");
        assert!(json.get("host").is_some());
        assert_eq!(json["mode"], "update");
        assert!(!backup.stdout[0].contains("{{secret:"));
    }

    #[test]
    fn the_out_flag_writes_the_same_plan() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        let out = dir.path().join("plan.json");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "provision",
            "plan",
            "--file",
            path.to_str().unwrap_or_default(),
            "--target",
            "audit-log",
            "--out",
            out.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        let written = std::fs::read_to_string(&out).expect("plan file");
        assert!(written.contains("pgctl.provision-plan/v1"));
        assert!(!written.contains("\\\"secret:"));
    }
}
