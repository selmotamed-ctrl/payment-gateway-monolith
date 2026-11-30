//! `pgctl provision plan|apply` — the D5 storage provisioner surface.
//!
//! The planner is pure (`pg_deploy_plan::storage`): it renders files, SQL, packages and service
//! actions from the document. `--execute` (and `provision apply`) converge the hosts through the
//! D5 executor (`crate::provision_exec`): host-key-pinned SSH, hash-verified uploads, secrets
//! resolved from a 0600 store, convergence markers, and a fail-closed stop on the first error.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::storage::{
    load_storage_file, plan_storage, ProvisionMode, ProvisionPlan, ProvisionTarget,
};

use crate::cli::{Cli, ProvisionApplyArgs, ProvisionCommand, ProvisionExecArgs, ProvisionPlanArgs};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::provision_exec::{
    apply_host, ensure_secrets, plan_secret_refs, ApplyOptions, HostReport, RemoteActuator, Secrets,
};
use crate::redact;
use crate::ssh::{HostLock, KnownHosts, RemoteRunner, SshTarget};
use crate::util;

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
        args.out.as_deref(),
        &args.exec,
    )
}

fn run_apply(cli: &Cli, args: &ProvisionApplyArgs) -> Report {
    execute(
        cli,
        args.file.clone(),
        &args.target,
        &args.mode,
        true,
        args.out.as_deref(),
        &args.exec,
    )
}

fn execute(
    cli: &Cli,
    file: Option<PathBuf>,
    target: &str,
    mode: &str,
    execute: bool,
    out: Option<&Path>,
    exec: &ProvisionExecArgs,
) -> Report {
    let Some(path) = file.clone().or_else(|| cli.config.clone()) else {
        return Report::usage(
            "provision plan requires --file <pgctl.toml> (or the global --config)",
        );
    };
    if target.eq_ignore_ascii_case("object-storage")
        || target.eq_ignore_ascii_case("object_storage")
    {
        return crate::service_object_storage::run(cli, Some(path), mode, execute, out, exec);
    }
    let Some(target) = ProvisionTarget::parse(target) else {
        return Report::usage(format!(
            "unknown --target; expected one of {}",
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
    let loaded = match load_storage_file(&path) {
        Ok(loaded) => loaded,
        Err(error) => return Report::failure(redact::redact_line(&error.to_string())),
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
        return execute_plan(&plan, &loaded.config, exec, cli, json, stderr);
    }
    Report {
        exit: exit_for(&plan),
        stdout: vec![json],
        stderr,
    }
}

/// Converge every host of the plan, in order, stopping at the first failure.
fn execute_plan(
    plan: &ProvisionPlan,
    config: &PgctlConfig,
    args: &ProvisionExecArgs,
    cli: &Cli,
    plan_json: String,
    mut stderr: Vec<String>,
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
    let known = match KnownHosts::load(&known_path) {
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
        let Some(host) = config
            .hosts
            .iter()
            .find(|candidate| candidate.name == host_plan.id)
        else {
            stderr.push(format!(
                "host '{}' in the provision plan is not in pgctl.toml hosts[]",
                host_plan.id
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
        let ssh = SshTarget::from_host(host);
        let mut runner = match RemoteRunner::connect(&ssh, &known, sudo, false) {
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
            apply_host(plan, host_plan, &mut actuator, &secrets, &options)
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
        let secrets_note = if secrets.is_empty() {
            "no secrets".to_owned()
        } else {
            format!("{} secret(s) resolved", secrets.len())
        };
        stdout.push(format!(
            "{} {} converged ({secrets_note} from {})",
            plan.environment,
            plan.target,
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

fn load_secrets(args: &ProvisionExecArgs, refs: &[String]) -> Result<Secrets, String> {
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
    fn provision_plan_prints_json_for_every_target() {
        let dir = temp_document();
        let path = dir.path().join("pgctl.toml");
        for target in ProvisionTarget::ALL {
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
