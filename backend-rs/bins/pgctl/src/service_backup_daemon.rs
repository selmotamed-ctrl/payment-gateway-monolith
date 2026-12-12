//! `pgctl provision … --target backup-daemon` — backup & DR daemon provisioning (D5-T08).
//!
//! Port of `deploy/provisioners/backupEngineProvisioner.ts` (daemon env/unit) and the backup
//! daemon steps of `deploy/deploy.ts`.
//!
//! The pure plan comes from [`pg_deploy_plan::backup_daemon::plan_backup_daemon`]; this module
//! prints the redacted plan JSON, writes optional `--out` snapshots (mode 0600), resolves the
//! mTLS material, backup key and optional S3 keys on the control host, and converges the backup
//! host via [`crate::commands_provision::execute_plan_with_bindings`] when `--execute` or
//! `provision apply` is passed.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::backup_daemon::{plan_backup_daemon, s3_credentials_enabled, SERVICE_NAME};
use pg_deploy_plan::storage::{load_storage_file, ProvisionMode, ProvisionPlan};

use crate::cli::{Cli, ProvisionExecArgs};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::credential_upload::{self, CredentialBinding};
use crate::redact;
use crate::util;

/// Steps that verify/consume the daemon `LoadCredential` files.
const CREDENTIAL_STEPS: [&str; 2] = ["credentials", "service"];

fn load_config(cli: &Cli, file: &Option<PathBuf>) -> Result<PgctlConfig, Report> {
    let path = file.clone().or_else(|| cli.config.clone()).ok_or_else(|| {
        Report::usage(
            "provision backup-daemon requires --file <pgctl.toml> (or the global --config)",
        )
    })?;
    load_storage_file(&path)
        .map(|loaded| loaded.config)
        .map_err(|error| Report::failure(redact::redact_line(&error.to_string())))
}

fn dry_run_summary(plan: &ProvisionPlan) -> String {
    let mut lines = crate::commands_provision::plan_summary_lines(plan, "backup-daemon");
    for host in &plan.hosts {
        lines.push(format!(
            "  {} step(s) on {} ({}), dry run",
            host.steps.len(),
            host.id,
            host.address
        ));
        for step in &host.steps {
            lines.push(format!("    {:<24} {}", step.id, step.description));
        }
    }
    lines.join("\n")
}

/// `pgctl provision plan|apply --target backup-daemon`.
#[must_use]
pub fn run(
    cli: &Cli,
    file: Option<PathBuf>,
    mode: &str,
    execute: bool,
    out: Option<&Path>,
    exec: &ProvisionExecArgs,
) -> Report {
    let Some(mode) = ProvisionMode::parse(mode) else {
        return Report::usage("--mode must be fresh or update");
    };
    let config = match load_config(cli, &file) {
        Ok(config) => config,
        Err(report) => return report,
    };

    let plan = plan_backup_daemon(&config, mode);
    let has_errors = plan.has_errors();
    let json = crate::commands_provision::redact_plan_json(&plan.to_json_pretty());
    let provision_plan = plan.to_provision_plan();

    let mut stderr: Vec<String> = provision_plan
        .findings
        .iter()
        .map(|finding| redact::redact_line(&finding.to_string()))
        .collect();

    if let Some(out) = out {
        let payload = format!("{json}\n");
        if let Err(error) = util::write_atomic(out, payload.as_bytes(), 0o600) {
            return Report::failure(format!("{}: {error}", out.display()));
        }
        stderr.push(format!("wrote {}", out.display()));
    }

    let blocking = has_errors || !provision_plan.is_applicable();
    if !execute {
        let exit = if blocking { EXIT_FAILURE } else { EXIT_OK };
        let stdout = if cli.json {
            vec![json]
        } else {
            let mut text = dry_run_summary(&provision_plan);
            text.push_str(&format!(
                "\n  {} LoadCredential file(s) resolved on the control host and uploaded with --execute (S3 keys: {})",
                credential_upload::service_specs(&config, SERVICE_NAME)
                    .map(|specs| specs.len())
                    .unwrap_or(0),
                if s3_credentials_enabled(&config) { "yes" } else { "no" }
            ));
            vec![json, text]
        };
        return Report {
            exit,
            stdout,
            stderr,
        };
    }

    if blocking {
        stderr.push("the plan has blocking findings; nothing was changed".to_owned());
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![json],
            stderr,
        };
    }

    if provision_plan.hosts.is_empty() {
        stderr.push(
            "the plan has no backup host (role = \"backup\"); nothing was changed".to_owned(),
        );
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![json],
            stderr,
        };
    }

    // Fail closed before any connection: systemd refuses a unit whose LoadCredential files are
    // missing, and the TLS/key bytes are uploaded from the control host.
    let specs = match credential_upload::service_specs(&config, SERVICE_NAME) {
        Ok(specs) => specs,
        Err(message) => {
            stderr.push(redact::redact_line(&message));
            stderr.push("nothing was changed".to_owned());
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: vec![json],
                stderr,
            };
        }
    };
    let resolved = match credential_upload::resolve_specs(&config, &specs, exec.secrets.as_deref())
    {
        Ok(resolved) => resolved,
        Err(message) => {
            stderr.push(redact::redact_line(&message));
            stderr.push("nothing was changed".to_owned());
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: vec![json],
                stderr,
            };
        }
    };
    if let Err(message) = credential_upload::ensure_complete(&specs, &resolved) {
        stderr.push(redact::redact_line(&message));
        stderr.push("nothing was changed".to_owned());
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: vec![json],
            stderr,
        };
    }
    let mut bindings_by_host = BTreeMap::new();
    if let Some(host) = provision_plan.hosts.first() {
        bindings_by_host.insert(
            host.id.clone(),
            vec![CredentialBinding::new(&CREDENTIAL_STEPS, resolved)],
        );
    }

    crate::commands_provision::execute_plan_with_bindings(
        &provision_plan,
        &config,
        exec,
        cli,
        json,
        stderr,
        "backup-daemon",
        &bindings_by_host,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use pg_deploy_config::{Environment, Host, Role};

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn exec_args() -> ProvisionExecArgs {
        ProvisionExecArgs {
            secrets: None,
            known_hosts: None,
            state_dir: None,
            sudo_password_env: "PGCTL_SUDO_PASSWORD".to_owned(),
            timeout_seconds: 60,
        }
    }

    #[test]
    fn usage_and_mode_errors_fail_without_connecting() {
        let c = cli(&["pgctl", "provision", "plan", "--target", "backup-daemon"]);
        let missing_file = run(&c, None, "update", false, None, &exec_args());
        assert_eq!(missing_file.exit, crate::commands::EXIT_USAGE);

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        std::fs::write(&path, "").expect("config");
        let bad_mode = run(&c, Some(path), "sideways", false, None, &exec_args());
        assert_eq!(bad_mode.exit, crate::commands::EXIT_USAGE);
    }

    #[test]
    fn dry_run_prints_valid_json_and_writes_out() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let out = dir.path().join("backup-daemon-plan.json");

        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(Host {
            name: "backup-1".to_owned(),
            address: "10.0.0.60".to_owned(),
            private_ip: "10.0.0.60".to_owned(),
            roles: vec![Role::Backup],
            ..Host::default()
        });
        config.services.backup.enabled = true;
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let c = cli(&[
            "pgctl",
            "--json",
            "provision",
            "plan",
            "--target",
            "backup-daemon",
        ]);
        let report = run(&c, Some(path), "update", false, Some(&out), &exec_args());
        assert_eq!(report.stdout.len(), 1);
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("plan is valid JSON");
        assert!(parsed.is_object());
        let written = std::fs::read_to_string(&out).expect("plan written");
        assert_eq!(written.trim(), report.stdout[0].trim());
    }

    #[test]
    fn execute_without_a_backup_host_is_refused_before_connecting() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let config = PgctlConfig::new(Environment::Development);
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let c = cli(&["pgctl", "provision", "apply", "--target", "backup-daemon"]);
        let report = run(&c, Some(path), "update", true, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_FAILURE);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("blocking findings")));
    }

    #[test]
    fn execute_fails_closed_on_missing_credential_material_before_connecting() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(Host {
            name: "backup-1".to_owned(),
            address: "10.0.0.60".to_owned(),
            private_ip: "10.0.0.60".to_owned(),
            roles: vec![Role::Backup],
            ..Host::default()
        });
        config.services.backup.enabled = true;
        config.services.backup.enabled = true;
        config.backup.encryption_key = Some("secret:backup_encryption_key".to_owned());
        // An empty PKI directory: every leaf is missing, so the run must stop before SSH.
        config.tls.pki_dir = dir.path().join("pki").display().to_string();
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let c = cli(&["pgctl", "provision", "apply", "--target", "backup-daemon"]);
        let report = run(&c, Some(path), "update", true, None, &exec_args());
        assert_eq!(
            report.exit,
            crate::commands::EXIT_PRECONDITION,
            "{report:?}"
        );
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("pgctl pki issue") || line.contains("internal-ca.crt")));
        assert!(!report.stderr.iter().any(|line| line.contains("ssh")));
    }
}
