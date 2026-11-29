//! `pgctl stress list|run` (D6-T02).
//!
//! The command is a thin shell around [`crate::stress`]: `list` is documentation, `run` loads and
//! guards the document **before** connecting, then executes one scenario through the real SSH/HTTP
//! transport and prints a redacted report. Exit codes follow the CLI contract: 0 pass/skip, 1
//! failed checks, 2 usage, 3 precondition (guard refusal, missing document, no host key).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use crate::cli::{Cli, StressCommand};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::stress::transport::SshTransport;
use crate::stress::{RunOptions, StressError, DEFAULT_REPORTS_SUBDIR};

/// `pgctl stress …`.
#[must_use]
pub fn run(cli: &Cli, command: &StressCommand) -> Report {
    match command {
        StressCommand::List => list(cli),
        StressCommand::Run {
            scenario,
            destructive,
            env,
            out,
            intensity,
            budget_factor,
            seed,
            known_hosts,
            sudo_password_env,
        } => run_one(
            cli,
            scenario,
            *destructive,
            env.as_deref(),
            out.as_deref(),
            *intensity,
            *budget_factor,
            *seed,
            known_hosts.as_deref(),
            sudo_password_env,
        ),
    }
}

fn list(cli: &Cli) -> Report {
    let scenarios: Vec<serde_json::Value> = crate::stress::registry()
        .iter()
        .map(|scenario| {
            serde_json::json!({
                "id": scenario.id(),
                "title": scenario.title(),
                "why": scenario.why(),
                "destructive": scenario.destructive(),
                "defaults": {
                    "intensity": 1.0,
                    "budget_factor": 1.0,
                    "seed": "random",
                },
            })
        })
        .collect();
    if cli.json {
        let payload = serde_json::json!({
            "scenarios": scenarios,
            "defaults": {
                "destructive": false,
                "intensity": 1.0,
                "budget_factor": 1.0,
                "seed": "random",
                "env": "deploy/deploy.env",
                "reports": DEFAULT_REPORTS_SUBDIR,
            },
        });
        return Report::ok(vec![
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned()),
        ]);
    }
    let mut lines = vec![
        "deploy stress scenarios (real deploy engine + real services; nothing is mocked)".to_owned(),
        "defaults: destructive=off intensity=1 budget-factor=1 seed=random".to_owned(),
        format!(
            "          env=deploy/deploy.env reports={DEFAULT_REPORTS_SUBDIR}/<run-id>/"
        ),
        "destructive scenarios also need PGCTL_STRESS_CONFIRM=<id> and PGCTL_STRESS_ALLOW_DB=<PG_DB_NAME>".to_owned(),
        String::new(),
    ];
    for scenario in crate::stress::registry() {
        lines.push(format!(
            "{:<30} {}{}",
            scenario.id(),
            if scenario.destructive() {
                "[destructive] "
            } else {
                ""
            },
            scenario.title()
        ));
        lines.push(format!("{:<31}{}", "", scenario.why()));
    }
    lines.push(String::new());
    lines.push("run: pgctl stress run --scenario <id> [--destructive] [--env <deploy.env>] [--out <dir>] [--json]".to_owned());
    Report::ok(lines)
}

#[allow(clippy::too_many_arguments)]
fn run_one(
    cli: &Cli,
    scenario: &str,
    destructive: bool,
    env: Option<&Path>,
    out: Option<&Path>,
    intensity: f64,
    budget_factor: f64,
    seed: Option<u64>,
    known_hosts: Option<&Path>,
    sudo_password_env: &str,
) -> Report {
    let repo_root = repo_root();
    let options = RunOptions {
        env_path: env
            .map(Path::to_path_buf)
            .unwrap_or_else(|| repo_root.join(crate::stress::DEFAULT_ENV_SUBDIR)),
        scenario: scenario.to_owned(),
        destructive,
        intensity,
        budget_factor,
        seed,
        reports_dir: out
            .map(Path::to_path_buf)
            .unwrap_or_else(|| repo_root.join(DEFAULT_REPORTS_SUBDIR)),
        repo_root: repo_root.clone(),
        quiet: cli.json,
        run_id: None,
    };
    let prepared = match crate::stress::load_run(&options) {
        Ok(prepared) => prepared,
        Err(error) => return report_error(error),
    };
    let address = crate::stress::transport::SshTransport::target_from_env(&prepared.env)
        .map(|target| target.address)
        .unwrap_or_else(|_| "127.0.0.1".to_owned());
    let allow_unpinned = crate::commands_local::is_loopback(&address);
    let known = known_hosts
        .map(Path::to_path_buf)
        .unwrap_or_else(default_known_hosts);
    let mut transport = match SshTransport::connect(
        &prepared.env,
        &known,
        sudo_password_env,
        allow_unpinned,
    ) {
        Ok(transport) => transport,
        Err(error) => {
            return precondition(format!(
                "{error}; pin the host with `pgctl hosts enrol` (non-loopback hosts are never accepted unpinned)"
            ))
        }
    };
    let outcome = match crate::stress::execute(&prepared, &mut transport) {
        Ok(outcome) => outcome,
        Err(error) => return report_error(error),
    };
    if cli.json {
        return Report::ok(vec![
            serde_json::to_string_pretty(&outcome.to_json()).unwrap_or_else(|_| "{}".to_owned()),
        ]);
    }
    let ok_checks = outcome
        .result
        .checks
        .iter()
        .filter(|check| check.ok)
        .count();
    let mut lines = vec![
        format!(
            "{}: {} ({:.1}s)",
            outcome.result.id,
            outcome.result.status.label(),
            outcome.result.ms as f64 / 1000.0
        ),
        format!(
            "checks {ok_checks}/{}",
            outcome.result.checks.len()
        ),
        format!("report {}", outcome.paths.markdown.display()),
        format!("report {}", outcome.paths.json.display()),
    ];
    if let Some(reason) = &outcome.result.skip_reason {
        lines.push(format!("skipped: {reason}"));
    }
    let mut stderr = Vec::new();
    for check in outcome
        .result
        .checks
        .iter()
        .filter(|check| !check.ok)
    {
        stderr.push(format!(
            "FAILED {}: {}{}",
            outcome.result.id,
            check.name,
            check
                .detail
                .as_deref()
                .map(|detail| format!(" - {detail}"))
                .unwrap_or_default()
        ));
    }
    if let Some(error) = &outcome.result.error {
        stderr.push(format!("FAILED {}: {error}", outcome.result.id));
    }
    Report {
        exit: if outcome.failed() {
            EXIT_FAILURE
        } else {
            EXIT_OK
        },
        stdout: lines,
        stderr,
    }
}

fn repo_root() -> PathBuf {
    if let Some(root) = std::env::var_os("PGCTL_STRESS_REPO_ROOT") {
        return PathBuf::from(root);
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

fn default_known_hosts() -> PathBuf {
    config_home().join("pgctl/known_hosts")
}

fn report_error(error: StressError) -> Report {
    match error {
        StressError::Usage(message) => Report::usage(message),
        StressError::Precondition(message) => precondition(message),
        StressError::Failed(message) => Report::failure(message),
    }
}

fn precondition(message: impl Into<String>) -> Report {
    Report {
        exit: EXIT_PRECONDITION,
        stdout: Vec::new(),
        stderr: vec![message.into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn temp_env(environment: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("deploy.env");
        std::fs::write(
            &path,
            format!(
                "DEPLOY_ENV=\"{environment}\"\nPG_DB_NAME=\"payment_gateway_prod\"\nPG_DB_USER=\"u\"\nPG_DB_PASSWORD=\"p\"\nPG_PRIMARY_NODE=\"db-1@127.0.0.1:22:127.0.0.1:5432\"\nPGBOUNCER_PORT=\"6432\"\nREDIS_NODES=\"r@127.0.0.1:22:127.0.0.1:6379\"\nREDIS_PASSWORD=\"r\"\n"
            ),
        )
        .expect("env");
        (dir, path)
    }

    #[test]
    fn list_names_every_scenario_and_marks_the_destructive_one() {
        let report = run(&cli(&["pgctl", "stress", "list"]), &StressCommand::List);
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        let text = report.stdout.join("\n");
        for id in [
            "noop-redeploy",
            "chaos-recovery",
            "fresh-database-stress-seed",
            "object-storage-restart",
            "backup-restore-under-load",
            "deploy-under-payments",
            "resource-pressure",
        ] {
            assert!(text.contains(id), "missing {id}");
        }
        assert!(text.contains("fresh-database-stress-seed"));
        assert!(text.contains("[destructive]"));
        assert!(text.contains("PGCTL_STRESS_CONFIRM"));
    }

    #[test]
    fn list_json_is_machine_readable() {
        let report = run(
            &cli(&["pgctl", "stress", "list", "--json"]),
            &StressCommand::List,
        );
        assert_eq!(report.exit, EXIT_OK);
        let value: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("json");
        assert!(value["scenarios"].as_array().is_some_and(|items| items.len() >= 15));
        assert!(value["scenarios"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["id"] == "soak")));
    }

    #[test]
    fn an_unknown_scenario_is_a_usage_error() {
        let (_dir, env) = temp_env("development");
        let report = run(
            &cli(&[
                "pgctl",
                "stress",
                "run",
                "--scenario",
                "nope",
                "--env",
                env.to_str().unwrap_or_default(),
            ]),
            &StressCommand::Run {
                scenario: "nope".to_owned(),
                destructive: false,
                env: Some(env),
                out: None,
                intensity: 1.0,
                budget_factor: 1.0,
                seed: None,
                known_hosts: None,
                sudo_password_env: "PGCTL_SUDO_PASSWORD".to_owned(),
            },
        );
        assert_eq!(report.exit, 2, "{report:?}");
        assert!(report.stderr[0].contains("unknown scenario"), "{report:?}");
    }

    #[test]
    fn a_production_document_is_refused_before_a_connection() {
        let (_dir, env) = temp_env("production");
        let report = run(
            &cli(&[
                "pgctl",
                "stress",
                "run",
                "--scenario",
                "noop-redeploy",
                "--env",
                env.to_str().unwrap_or_default(),
            ]),
            &StressCommand::Run {
                scenario: "noop-redeploy".to_owned(),
                destructive: false,
                env: Some(env),
                out: None,
                intensity: 1.0,
                budget_factor: 1.0,
                seed: None,
                known_hosts: None,
                sudo_password_env: "PGCTL_SUDO_PASSWORD".to_owned(),
            },
        );
        assert_eq!(report.exit, 3, "{report:?}");
        assert!(report.stderr[0].contains("production"), "{report:?}");
    }

    #[test]
    fn destructive_without_the_token_is_refused_before_a_connection() {
        let (_dir, env) = temp_env("development");
        let report = run(
            &cli(&[
                "pgctl",
                "stress",
                "run",
                "--scenario",
                "fresh-database-stress-seed",
                "--destructive",
                "--env",
                env.to_str().unwrap_or_default(),
            ]),
            &StressCommand::Run {
                scenario: "fresh-database-stress-seed".to_owned(),
                destructive: true,
                env: Some(env),
                out: None,
                intensity: 1.0,
                budget_factor: 1.0,
                seed: None,
                known_hosts: None,
                sudo_password_env: "PGCTL_SUDO_PASSWORD".to_owned(),
            },
        );
        assert_eq!(report.exit, 3, "{report:?}");
        assert!(report.stderr[0].contains("PGCTL_STRESS_CONFIRM"), "{report:?}");
    }

    #[test]
    fn a_missing_document_is_a_precondition() {
        let report = run(
            &cli(&[
                "pgctl",
                "stress",
                "run",
                "--scenario",
                "noop-redeploy",
                "--env",
                "/nonexistent/deploy.env",
            ]),
            &StressCommand::Run {
                scenario: "noop-redeploy".to_owned(),
                destructive: false,
                env: Some(PathBuf::from("/nonexistent/deploy.env")),
                out: None,
                intensity: 1.0,
                budget_factor: 1.0,
                seed: None,
                known_hosts: None,
                sudo_password_env: "PGCTL_SUDO_PASSWORD".to_owned(),
            },
        );
        assert_eq!(report.exit, 3, "{report:?}");
        assert!(report.stderr[0].contains("deploy.env"), "{report:?}");
    }
}
