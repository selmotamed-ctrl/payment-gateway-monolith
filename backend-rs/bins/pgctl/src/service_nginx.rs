//! `pgctl provision … --target nginx` — edge reverse-proxy vhosts, TLS and rate-limit
//! configuration (D5-T04).
//!
//! Port of `deploy/lib/hostPlanner.ts:buildNginx` and `deploy/deploy.ts:renderNginx` (plus the
//! certbot renewal units of `deploy/lib/certRenewal.ts`).
//!
//! The pure plan comes from [`pg_deploy_plan::nginx::plan_nginx`]; this module prints the
//! redacted plan JSON, writes optional `--out` snapshots (mode 0600), and converges hosts via
//! [`crate::commands_provision::execute_plan`] and [`crate::provision_exec`] when `--execute` or
//! `provision apply` is passed.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::nginx::plan_nginx;
use pg_deploy_plan::storage::{load_storage_file, ProvisionMode, ProvisionPlan};

use crate::cli::{Cli, ProvisionExecArgs};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK};
use crate::redact;
use crate::util;

fn load_config(cli: &Cli, file: &Option<PathBuf>) -> Result<PgctlConfig, Report> {
    let path = file.clone().or_else(|| cli.config.clone()).ok_or_else(|| {
        Report::usage("provision nginx requires --file <pgctl.toml> (or the global --config)")
    })?;
    load_storage_file(&path)
        .map(|loaded| loaded.config)
        .map_err(|error| Report::failure(redact::redact_line(&error.to_string())))
}

fn dry_run_summary(plan: &ProvisionPlan) -> String {
    let mut lines = crate::commands_provision::plan_summary_lines(plan, "nginx");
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

/// `pgctl provision plan|apply --target nginx`.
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

    let plan = plan_nginx(&config, mode);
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
            vec![json, dry_run_summary(&provision_plan)]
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
        stderr.push("the plan has no Nginx host (are the edge portals enabled and assigned?); nothing was changed".to_owned());
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![json],
            stderr,
        };
    }

    crate::commands_provision::execute_plan(
        &provision_plan,
        &config,
        exec,
        cli,
        json,
        stderr,
        "nginx",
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
        let c = cli(&["pgctl", "provision", "plan", "--target", "nginx"]);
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
        let out = dir.path().join("nginx-plan.json");

        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(Host {
            name: "edge-1".to_owned(),
            address: "10.0.0.30".to_owned(),
            private_ip: "10.0.0.30".to_owned(),
            roles: vec![Role::Admin, Role::Merchant, Role::Checkout],
            ..Host::default()
        });
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let c = cli(&["pgctl", "--json", "provision", "plan", "--target", "nginx"]);
        let report = run(&c, Some(path), "update", false, Some(&out), &exec_args());
        assert_eq!(report.stdout.len(), 1);
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("plan is valid JSON");
        assert!(parsed.is_object());
        let written = std::fs::read_to_string(&out).expect("plan written");
        assert_eq!(written.trim(), report.stdout[0].trim());
    }

    #[test]
    fn execute_without_a_planned_host_fails_before_any_connection() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let mut config = PgctlConfig::new(Environment::Development);
        config.services.edges.enabled = false;
        config.services.fake_rails.enabled = false;
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let c = cli(&["pgctl", "provision", "apply", "--target", "nginx"]);
        let report = run(&c, Some(path), "update", true, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_FAILURE);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("no Nginx host")));
    }
}
