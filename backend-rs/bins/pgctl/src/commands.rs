//! Command implementations.
//!
//! Everything returns a [`Report`] instead of printing directly, so the exit-code contract
//! (chapter 3 §10: 0 success, 1 failure, 2 usage, 3 precondition) is testable without capturing
//! stdout. `main` prints the report and maps it to a process exit code.

#![forbid(unsafe_code)]

use std::path::Path;

use pg_deploy_config::{
    import_env_detailed, json_schema_pretty, parse_env_file, save_toml_file, ConfigProblem,
    PgctlConfig, Severity,
};
use pg_deploy_plan::plan;

use crate::cli::{
    Cli, Command, ConfigCommand, EnvCommand, OpsCommand, ReleaseCommand, SandboxCommand,
};
use crate::config_load;
use crate::redact;

/// Success.
pub const EXIT_OK: u8 = 0;
/// The command ran and failed (invalid config, IO error, failed check).
pub const EXIT_FAILURE: u8 = 1;
/// The command line is wrong.
pub const EXIT_USAGE: u8 = 2;
/// A precondition is missing: the environment cannot satisfy the command (missing document,
/// credentials, database URL, privileges, ...).
pub const EXIT_PRECONDITION: u8 = 3;
/// Post-deploy watch window breached SLO thresholds and automatic rollback succeeded.
pub const EXIT_ROLLBACK_OK: u8 = 4;
/// Post-deploy watch window breached SLO thresholds and automatic rollback failed.
pub const EXIT_ROLLBACK_FAILED: u8 = 5;

/// What a command produced.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// Process exit code.
    pub exit: u8,
    /// Lines for stdout.
    pub stdout: Vec<String>,
    /// Lines for stderr.
    pub stderr: Vec<String>,
}

impl Report {
    /// A successful report with stdout lines.
    #[must_use]
    pub fn ok(stdout: Vec<String>) -> Self {
        Self {
            exit: EXIT_OK,
            stdout,
            stderr: Vec::new(),
        }
    }

    /// A failed report (exit 1) with a stderr line.
    #[must_use]
    pub fn failure(message: impl Into<String>) -> Self {
        Self {
            exit: EXIT_FAILURE,
            stdout: Vec::new(),
            stderr: vec![message.into()],
        }
    }

    /// A usage error (exit 2).
    #[must_use]
    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            exit: EXIT_USAGE,
            stdout: Vec::new(),
            stderr: vec![message.into()],
        }
    }
}

/// Run the parsed command.
#[must_use]
pub fn execute(cli: &Cli) -> Report {
    match &cli.command {
        Command::Version => {
            if cli.json {
                let payload = serde_json::json!({
                    "name": "pgctl",
                    "version": env!("CARGO_PKG_VERSION"),
                    "config_schema_version": pg_deploy_config::CONFIG_VERSION,
                    "engine": "rust",
                });
                Report::ok(vec![
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
                ])
            } else {
                Report::ok(vec![format!(
                    "pgctl {} (pgctl.toml schema v{}, Rust deploy engine)",
                    env!("CARGO_PKG_VERSION"),
                    pg_deploy_config::CONFIG_VERSION
                )])
            }
        }
        Command::Config { command } => match command {
            ConfigCommand::Validate(args) => run_validate(cli, args.file.as_deref()),
            ConfigCommand::Import(args) => {
                run_import(cli, &args.env_file, &args.out, args.secrets_out.as_deref())
            }
            ConfigCommand::Schema => {
                Report::ok(json_schema_pretty().lines().map(str::to_owned).collect())
            }
        },
        Command::Env { command } => match command {
            EnvCommand::Init(args) => {
                config_load::run_env_init(cli, &args.preset, &args.out, args.force)
            }
        },
        Command::Plan(args) => run_plan(cli, args),
        Command::Preflight(args) => crate::preflight::run(cli, args),
        Command::Provision { command } => crate::commands_provision::run(cli, command),
        Command::Db { command } => crate::commands_ops::run_db(cli, command),
        Command::Hosts { command } => crate::commands_ops::run_hosts(cli, command),
        Command::Service { command } => crate::commands_ops::run_service(cli, command),
        Command::Deploy(args) => crate::commands_release::run_deploy(cli, args),
        Command::Rollback(args) => crate::commands_release::run_rollback(cli, args),
        Command::Watch(args) => crate::commands_release::run_watch(cli, args),
        Command::Verify(args) => crate::commands_verify::run(cli, args),
        Command::Up(args) => crate::orchestrate::run_up(cli, args),
        Command::Status(args) => crate::orchestrate::run_status(cli, args),
        Command::Logs(args) => crate::orchestrate::run_logs(cli, args),
        Command::Destroy(args) => crate::orchestrate::run_destroy(cli, args),
        Command::RouteTable(args) => crate::commands_ops::run_route_table(cli, args),
        Command::Workers { command } => crate::commands_ops::run_workers(cli, command),
        Command::Push(args) => crate::commands_ops::run_push(cli, args),
        Command::Firewall { command } => crate::commands_firewall::run(cli, command),
        Command::Release { command } => match command {
            ReleaseCommand::Build(args) => crate::commands_release::run_release_build(cli, args),
            ReleaseCommand::Sign(args) => crate::commands_release::run_release_sign(cli, args),
            ReleaseCommand::Verify(args) => crate::commands_release::run_release_verify(cli, args),
        },
        Command::Pki { command } => crate::pki::commands::run(cli, command),
        Command::Secrets { command } => crate::commands_secrets::run(cli, command),
        Command::Local { command } => crate::commands_local::run(cli, command),
        Command::Lab { command } => crate::commands_lab::run(cli, command),
        Command::Cutover { command } => crate::commands_cutover::run_blocking(cli, command),
        Command::Stress { command } => crate::commands_stress::run(cli, command),
        Command::Sandbox { command } => run_sandbox(cli, command),
        Command::Ops { command } => run_ops(cli, command),
        Command::State { command } => crate::commands_state::run(cli, command),
    }
}

fn run_ops(cli: &Cli, command: &OpsCommand) -> Report {
    match command {
        OpsCommand::VaultRewrap(args) => {
            let instruction = "Vault v2 rewrap is not wired to a standalone binary yet. Run it from a \
                 core maintenance build (or a one-off Rust task) with the active versions from \
                 VAULT_V2_ACTIVE_VERSIONS:\n  \
                 let ring = pg_crypto::VersionedVaultKeyRing::from_settings(&settings)?;\n  \
                 let vault = pg_crypto::VaultV2::new(ring, Some(pg_crypto::Vault::new(resolver)));\n  \
                 vault.rewrap_batch(target_key_id, rows) // rows: (payload, aad_context)\n\
                 Each batch must be committed by the caller; v1 payloads stay readable while the \
                 rewrap is incomplete.";
            if args.execute {
                return Report {
                    exit: EXIT_PRECONDITION,
                    stdout: Vec::new(),
                    stderr: vec![format!(
                        "pgctl ops vault-rewrap --execute is a stub: no database rewrap loop is \
                         compiled into pgctl yet. Nothing was changed.\n{instruction}"
                    )],
                };
            }
            let lines = vec![
                format!(
                    "pgctl ops vault-rewrap (dry-run, batch-size {}): no rows are touched",
                    args.batch_size
                ),
                instruction.to_owned(),
            ];
            if cli.json {
                Report::ok(vec![serde_json::to_string_pretty(&serde_json::json!({
                    "command": "vault-rewrap",
                    "execute": false,
                    "batchSize": args.batch_size,
                    "wired": false,
                    "instruction": instruction,
                }))
                .unwrap_or_else(|_| "{}".to_owned())])
            } else {
                Report::ok(lines)
            }
        }
    }
}

fn run_sandbox(cli: &Cli, command: &SandboxCommand) -> Report {
    match command {
        SandboxCommand::Sync {
            tables,
            execute,
            live_url,
            sandbox_url,
        } => {
            let table_refs: Vec<&str> = tables.iter().map(String::as_str).collect();
            let plan = pg_config::plan_sandbox_sync(&table_refs, !*execute);
            if !plan.rejected_tables.is_empty() {
                let err = format!(
                    "Forbidden PII/ledger tables refused: {}",
                    plan.rejected_tables.join(", ")
                );
                return if cli.json {
                    let text =
                        serde_json::to_string_pretty(&plan).unwrap_or_else(|_| "{}".to_owned());
                    Report {
                        exit: EXIT_FAILURE,
                        stdout: vec![text],
                        stderr: vec![err],
                    }
                } else {
                    Report::failure(err)
                };
            }
            if !*execute {
                return if cli.json {
                    let text =
                        serde_json::to_string_pretty(&plan).unwrap_or_else(|_| "{}".to_owned());
                    Report::ok(vec![text])
                } else {
                    Report::ok(vec![format!(
                        "sandbox sync (dry-run): {} table(s): {}",
                        plan.allowed_tables.len(),
                        plan.allowed_tables.join(", ")
                    )])
                };
            }
            let live = live_url
                .clone()
                .or_else(|| std::env::var("LIVE_DATABASE_URL").ok())
                .or_else(|| std::env::var("DATABASE_URL").ok())
                .unwrap_or_default();
            let sandbox = sandbox_url
                .clone()
                .or_else(|| std::env::var("SANDBOX_DATABASE_URL").ok())
                .unwrap_or_default();
            if live.trim().is_empty() || sandbox.trim().is_empty() {
                return Report {
                    exit: EXIT_PRECONDITION,
                    stdout: Vec::new(),
                    stderr: vec![
                        "sandbox sync --execute requires --live-url (or LIVE_DATABASE_URL/DATABASE_URL) and --sandbox-url (or SANDBOX_DATABASE_URL)"
                            .to_owned(),
                    ],
                };
            }
            match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => match runtime
                    .block_on(crate::sandbox_sync::execute(&live, &sandbox, &plan))
                {
                    Ok(summary) => {
                        if cli.json {
                            let text = serde_json::to_string_pretty(&summary)
                                .unwrap_or_else(|_| "{}".to_owned());
                            Report::ok(vec![text])
                        } else {
                            let mut lines = vec![format!(
                                "sandbox sync (execute): {} -> {} (revision {} -> {})",
                                summary.source_database,
                                summary.target_database,
                                summary.previous_revision,
                                summary.blueprint_revision
                            )];
                            for table in &summary.tables {
                                lines.push(format!(
                                    "  merged {}: {} row(s)",
                                    table.table, table.rows
                                ));
                            }
                            for table in &summary.skipped {
                                lines.push(format!("  skipped {}: {}", table.table, table.reason));
                            }
                            if let Some(note) = &summary.note {
                                lines.push(format!("  note: {note}"));
                            }
                            Report::ok(lines)
                        }
                    }
                    Err(error) => Report::failure(redact::redact_line(&error)),
                },
                Err(error) => Report::failure(format!("cannot start the pgctl runtime: {error}")),
            }
        }
    }
}

fn run_validate(cli: &Cli, file: Option<&Path>) -> Report {
    let loaded = match config_load::load_deployment_source(cli, file, None) {
        Ok(loaded) => loaded,
        Err(error) => return error.into_report(),
    };
    let problems = &loaded.problems;
    let errors = problems.iter().filter(|problem| problem.is_error()).count();
    let warnings = problems.len() - errors;
    let mut report = Report {
        exit: if errors > 0 { EXIT_FAILURE } else { EXIT_OK },
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    if cli.json {
        let payload = serde_json::json!({
            "file": loaded.source_path.display().to_string(),
            "source_type": if loaded.is_env_source { "env" } else { "toml" },
            "ok": errors == 0,
            "errors": errors,
            "warnings": warnings,
            "generated_secrets": loaded.generated_secrets,
            "problems": problems,
        });
        report
            .stdout
            .push(serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned()));
    } else {
        for problem in problems {
            let line = redact::redact_line(&problem.to_string());
            if problem.is_error() {
                report.stderr.push(line);
            } else {
                report.stdout.push(line);
            }
        }
        report.stdout.push(if errors == 0 {
            format!(
                "{}: ok ({errors} error(s), {warnings} warning(s))",
                loaded.source_path.display()
            )
        } else {
            format!(
                "{}: failed ({errors} error(s), {warnings} warning(s))",
                loaded.source_path.display()
            )
        });
    }
    report
}

fn run_import(cli: &Cli, env_file: &Path, out: &Path, secrets_out: Option<&Path>) -> Report {
    let env = match parse_env_file(env_file) {
        Ok(env) => env,
        Err(error) => {
            return Report::failure(format!("cannot read {}: {error}", env_file.display()))
        }
    };
    let outcome = import_env_detailed(&env);
    let errors: Vec<&ConfigProblem> = outcome
        .problems
        .iter()
        .filter(|problem| problem.is_error())
        .collect();
    let mut report = Report {
        exit: if errors.is_empty() {
            EXIT_OK
        } else {
            EXIT_FAILURE
        },
        stdout: Vec::new(),
        stderr: Vec::new(),
    };

    if !errors.is_empty() {
        for problem in &errors {
            report
                .stderr
                .push(redact::redact_line(&problem.to_string()));
        }
        report.stderr.push(format!(
            "{} key(s) were not imported; fix the findings above and run the import again",
            errors.len()
        ));
        if cli.json {
            report.stdout.push(
                serde_json::to_string_pretty(&serde_json::json!({
                    "ok": false,
                    "problems": outcome.problems,
                }))
                .unwrap_or_else(|_| "{}".to_owned()),
            );
        }
        return report;
    }

    if let Err(error) = save_toml_file(out, &outcome.config) {
        return Report::failure(redact::redact_line(&error.to_string()));
    }

    // Opt-in secret values: a 0600 `NAME=value` file the operator moves into the encrypted store.
    // Never printed, never part of the TOML. Written with `write_atomic` so a temporary file with
    // the same mode exists for a moment at most.
    let mut secrets_written = 0usize;
    if let Some(path) = secrets_out {
        let mut text = String::from(
            "# pgctl secrets extracted from deploy.env; move into secrets.age and delete this file\n",
        );
        for key in &outcome.extracted_secrets {
            if let Some(value) = env.get(key) {
                if value.trim().is_empty() {
                    continue;
                }
                text.push_str(key);
                text.push('=');
                text.push_str(value);
                text.push('\n');
                secrets_written += 1;
            }
        }
        if let Err(error) = crate::util::write_atomic(path, text.as_bytes(), 0o600) {
            return Report::failure(format!("{}: {error}", path.display()));
        }
    }

    let secret_names = outcome.extracted_secrets.len();
    let unmapped = outcome.unmapped.len();
    let empty_values = env.values().filter(|value| value.trim().is_empty()).count();
    let secret_inputs = env
        .iter()
        .filter(|(key, value)| {
            pg_deploy_config::import_env::is_secret_key(key.as_str()) && !value.trim().is_empty()
        })
        .count();
    let mapped = env
        .len()
        .saturating_sub(empty_values)
        .saturating_sub(unmapped)
        .saturating_sub(secret_inputs);

    if cli.json {
        report.stdout.push(
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": true,
                "out": out.display().to_string(),
                "secrets_out": secrets_out.map(|path| path.display().to_string()),
                "secrets_written": secrets_written,
                "mapped": mapped,
                "unmapped": outcome.unmapped,
                "extracted_secrets": outcome.extracted_secrets,
                "problems": outcome.problems,
            }))
            .unwrap_or_else(|_| "{}".to_owned()),
        );
    } else {
        report
            .stdout
            .push(format!("wrote {} (mode 0600)", out.display()));
        report.stdout.push(format!(
            "{mapped} key(s) mapped, {unmapped} unmapped, {secret_names} secret(s) extracted"
        ));
        if !outcome.unmapped.is_empty() {
            report.stdout.push(format!(
                "{} key(s) have no typed home and were written verbatim under [extra]: {}",
                outcome.unmapped.len(),
                outcome.unmapped.join(", ")
            ));
        }
        if let Some(path) = secrets_out {
            report.stdout.push(format!(
                "wrote {secrets_written} secret value(s) to {} (mode 0600); move them into secrets.age and delete the file",
                path.display()
            ));
        }
        if !outcome.extracted_secrets.is_empty() {
            report.stdout.push(format!(
                "secret values were NOT written; store these in secrets.age: {}",
                outcome.extracted_secrets.join(", ")
            ));
        }
        for problem in outcome
            .problems
            .iter()
            .filter(|problem| problem.severity == Severity::Warning)
        {
            report
                .stdout
                .push(redact::redact_line(&problem.to_string()));
        }
    }
    report
}

fn run_plan(cli: &Cli, args: &crate::cli::PlanArgs) -> Report {
    let loaded = match config_load::load_deployment_source(
        cli,
        args.file.as_deref(),
        args.secrets.as_deref(),
    ) {
        Ok(loaded) => loaded,
        Err(error) => return error.into_report(),
    };
    let config: PgctlConfig = loaded.config.clone();
    let desired = plan(&config);
    let telemetry = if args.probe {
        crate::preflight::evaluate_preflight(
            &loaded,
            true,
            false,
            args.known_hosts.as_deref(),
            &args.sudo_password_env,
            None,
            false,
        )
        .telemetry
    } else {
        std::collections::BTreeMap::new()
    };
    let mode_plan = pg_deploy_plan::mode::resolve_modes(&config, &telemetry);
    let resource_plan = pg_deploy_plan::resources::ResourcePlan::compute(&config, &telemetry);
    // D4-T02: the storage TLS section is part of the deploy plan. Paths and SANs come from the
    // certificate catalogue, so the storage provisioners consume one source of truth.
    let storage_tls = crate::pki::storage::plan_for_config(&config, None);
    let mut report = Report {
        exit: if desired.has_errors() {
            EXIT_FAILURE
        } else {
            EXIT_OK
        },
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    if cli.json {
        match serde_json::to_value(&desired) {
            Ok(mut value) => {
                if let Ok(section) = serde_json::to_value(&storage_tls) {
                    value["pki"] = section;
                }
                if let Ok(m) = serde_json::to_value(&mode_plan) {
                    value["mode_plan"] = m;
                }
                if let Ok(r) = serde_json::to_value(&resource_plan) {
                    value["resource_plan"] = r;
                }
                report
                    .stdout
                    .push(serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned()));
            }
            Err(_) => report
                .stdout
                .push(serde_json::to_string_pretty(&desired).unwrap_or_else(|_| "{}".to_owned())),
        }
    } else {
        report.stdout.push(format!(
            "Topology: {} host(s), {} service(s), deploy mode: {} ({})",
            desired.hosts.len(),
            desired.services.len(),
            mode_plan.fleet_mode.as_str(),
            if args.probe { "probed" } else { "offline" }
        ));
        for host in &desired.hosts {
            let mode_note = mode_plan
                .hosts
                .get(&host.name)
                .map(|m| m.mode.as_str())
                .unwrap_or("auto");
            let res_note = resource_plan
                .hosts
                .get(&host.name)
                .map(|r| {
                    format!(
                        "{} MiB RAM, {} CPU, profile={:?}",
                        r.total_ram_mb, r.cpu_cores, r.profile
                    )
                })
                .unwrap_or_default();
            report.stdout.push(format!(
                "  {}  {}:{}  [{}]  mode={mode_note}  ({res_note})",
                host.name,
                host.address,
                host.ssh_port,
                host.roles
                    .iter()
                    .map(|role| role.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
            for service in &host.services {
                if let Some(planned) = desired.service(service) {
                    report.stdout.push(format!(
                        "    - {} :{}  ({} -> {})",
                        planned.name,
                        planned.port,
                        planned.impl_.as_str(),
                        planned.systemd_unit
                    ));
                }
            }
        }
        report.stdout.push(format!(
            "Resources: core_workers={}, edge_workers={}, core_db_pool_max={}, worker_db_pool_max={}, pgbouncer_pool={}/{}",
            resource_plan.pool_and_workers.core_workers,
            resource_plan.pool_and_workers.edge_workers,
            resource_plan.pool_and_workers.core_db_pool_max,
            resource_plan.pool_and_workers.worker_db_pool_max,
            resource_plan.pool_and_workers.pgbouncer_default_pool_size,
            resource_plan.pool_and_workers.pgbouncer_max_client_conn
        ));
        report.stdout.push(format!(
            "PKI: {} (root + intermediate CA, {} storage client certificate(s)); storage TLS: {} PostgreSQL, {} PgBouncer, {} Redis, {} Sentinel endpoint(s) — see 'pgctl pki storage'",
            storage_tls.dir,
            storage_tls.clients.len(),
            storage_tls.postgres.len(),
            storage_tls.pgbouncer.len(),
            storage_tls.redis.len(),
            storage_tls.sentinels.len()
        ));
    }
    for warning in &desired.warnings {
        let line = format!(
            "{} [{}] {}: {}",
            warning.severity, warning.code, warning.path, warning.message
        );
        if warning.severity.is_error() {
            report.stderr.push(redact::redact_line(&line));
        } else if !cli.json {
            // In JSON mode stdout must stay a single JSON document; the warnings are already in
            // `plan.warnings`.
            report.stdout.push(redact::redact_line(&line));
        }
    }
    if !cli.json {
        report.stdout.push(format!(
            "{} error(s), {} warning(s)",
            desired
                .warnings
                .iter()
                .filter(|warning| warning.severity.is_error())
                .count(),
            desired
                .warnings
                .iter()
                .filter(|warning| !warning.severity.is_error())
                .count()
        ));
    }
    report
}

/// Write a report and return its exit code.
pub fn print(report: &Report) -> u8 {
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    for line in &report.stdout {
        let _ = writeln!(stdout, "{line}");
    }
    let _ = stdout.flush();
    let mut stderr = std::io::stderr().lock();
    for line in &report.stderr {
        let _ = writeln!(stderr, "{line}");
    }
    let _ = stderr.flush();
    report.exit
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        let unique = format!(
            "pgctl-cmd-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    const VALID: &str = r#"
version = 1
[deployment]
environment = "development"
[state_backup]
enabled = false
[[hosts]]
name = "core-1"
address = "10.0.0.11"
ssh_user = "deploy"
roles = ["core"]
private_ip = "10.0.0.11"
"#;

    #[test]
    fn version_is_successful_in_both_modes() {
        let report = execute(&cli(&["pgctl", "version"]));
        assert_eq!(report.exit, EXIT_OK);
        assert!(report.stdout[0].contains("pgctl"));
        let report = execute(&cli(&["pgctl", "version", "--json"]));
        assert_eq!(report.exit, EXIT_OK);
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("valid JSON");
        assert_eq!(parsed["name"], "pgctl");
        assert_eq!(parsed["config_schema_version"], 1);
    }

    #[test]
    fn validate_reports_success_and_failure() {
        let dir = temp_path("validate");
        let good = dir.join("good.toml");
        std::fs::write(&good, VALID).expect("write");
        let report = execute(&cli(&[
            "pgctl",
            "config",
            "validate",
            "--file",
            good.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        assert!(report.stdout.iter().any(|line| line.contains("ok")));

        let bad = dir.join("bad.toml");
        std::fs::write(&bad, "version = 1\n[deployment]\nenvironment = \"production\"\n[tls]\nmode = \"self-signed\"\n[[hosts]]\nname = \"core-1\"\naddress = \"10.0.0.11\"\nroles = [\"core\"]\nprivate_ip = \"10.0.0.11\"\n").expect("write");
        let report = execute(&cli(&[
            "pgctl",
            "config",
            "validate",
            "--file",
            bad.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, EXIT_FAILURE);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("PRODUCTION_REQUIRES_TLS")));
    }

    #[test]
    fn validate_a_missing_file_fails_without_a_panic() {
        let report = execute(&cli(&[
            "pgctl",
            "config",
            "validate",
            "--file",
            "/nonexistent/pgctl.toml",
        ]));
        assert_eq!(report.exit, EXIT_FAILURE);
        assert!(report.stderr[0].contains("cannot read"));
    }

    #[test]
    fn validate_json_is_machine_readable() {
        let dir = temp_path("validate-json");
        let good = dir.join("good.toml");
        std::fs::write(&good, VALID).expect("write");
        let report = execute(&cli(&[
            "pgctl",
            "config",
            "validate",
            "--file",
            good.to_str().unwrap_or_default(),
            "--json",
        ]));
        assert_eq!(report.exit, EXIT_OK);
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("valid JSON");
        assert_eq!(parsed["ok"], true);
    }

    #[test]
    fn import_writes_a_secret_free_document_that_validates() {
        let dir = temp_path("import");
        let env = dir.join("deploy.env");
        std::fs::write(
            &env,
            "\
DEPLOY_ENV=\"development\"
CORE_SSH_HOST=\"10.0.0.11\"
CORE_SSH_USER=\"deploy\"
CORE_PRIVATE_IP=\"10.0.0.11\"
CORE_PORT=\"4000\"
ADMIN_SSH_HOST=\"10.0.0.30\"
ADMIN_SSH_USER=\"deploy\"
ADMIN_PRIVATE_IP=\"10.0.0.30\"
DB_MANAGE_VIA_SSH=\"false\"
DB_NAME=\"payment_gateway_prod\"
DB_USER=\"gw_core_user\"
DB_PASSWORD=\"Kf9mQ2vLx7Rw4nZt8B\"
DATABASE_URL=\"postgresql://gw_core_user:Kf9mQ2vLx7@10.0.0.21:5432/payment_gateway_prod\"
DEPLOY_STATE_BACKUP_ENABLED=\"false\"
",
        )
        .expect("write env");
        let out = dir.join("pgctl.toml");
        let report = execute(&cli(&[
            "pgctl",
            "config",
            "import",
            "--env-file",
            env.to_str().unwrap_or_default(),
            "--out",
            out.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        let text = std::fs::read_to_string(&out).expect("written");
        assert!(
            !text.contains("Kf9mQ2vLx7"),
            "a secret value leaked into pgctl.toml"
        );
        assert!(text.contains("secret:db_password"));
        assert!(report
            .stdout
            .iter()
            .any(|line| line.contains("secret values were NOT written")));

        let report = execute(&cli(&[
            "pgctl",
            "config",
            "validate",
            "--file",
            out.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
    }

    #[test]
    fn import_refuses_card_data_and_writes_nothing() {
        let dir = temp_path("import-pan");
        let env = dir.join("deploy.env");
        std::fs::write(&env, "DEPLOY_ENV=development\nPAN_RAIL=edfali\n").expect("write env");
        let out = dir.join("pgctl.toml");
        let report = execute(&cli(&[
            "pgctl",
            "config",
            "import",
            "--env-file",
            env.to_str().unwrap_or_default(),
            "--out",
            out.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, EXIT_FAILURE);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("PAN_RAIL_GUARD")));
        assert!(!out.exists());
    }

    #[test]
    fn import_a_missing_env_file_fails() {
        let report = execute(&cli(&[
            "pgctl",
            "config",
            "import",
            "--env-file",
            "/nonexistent/deploy.env",
            "--out",
            "/tmp/never.toml",
        ]));
        assert_eq!(report.exit, EXIT_FAILURE);
        assert!(report.stderr[0].contains("cannot read"));
    }

    #[test]
    fn schema_prints_json() {
        let report = execute(&cli(&["pgctl", "config", "schema"]));
        assert_eq!(report.exit, EXIT_OK);
        let joined = report.stdout.join("\n");
        let parsed: serde_json::Value = serde_json::from_str(&joined).expect("valid JSON schema");
        assert!(parsed.is_object());
    }

    #[test]
    fn plan_requires_a_file() {
        let report = execute(&cli(&["pgctl", "plan"]));
        assert_eq!(report.exit, EXIT_USAGE);
        assert!(report.stderr[0].contains("requires --file"));
    }

    #[test]
    fn plan_prints_human_and_json_forms() {
        let dir = temp_path("plan");
        let file = dir.join("pgctl.toml");
        std::fs::write(&file, VALID).expect("write");
        let path = file.to_str().unwrap_or_default().to_owned();

        let report = execute(&cli(&["pgctl", "plan", "--file", &path]));
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        let text = report.stdout.join("\n");
        assert!(text.contains("pg-core-back"));
        assert!(text.contains(":4000"));

        let report = execute(&cli(&["pgctl", "plan", "--file", &path, "--json"]));
        assert_eq!(report.exit, EXIT_OK);
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("valid JSON plan");
        assert!(parsed["services"].is_array());
        assert_eq!(parsed["services"][0]["host"], "core-1");
    }

    #[test]
    fn plan_json_embeds_the_storage_tls_section() {
        let dir = temp_path("plan-pki");
        let file = dir.join("pgctl.toml");
        std::fs::write(&file, VALID).expect("write");
        let report = execute(&cli(&[
            "pgctl",
            "plan",
            "--file",
            file.to_str().unwrap_or_default(),
            "--json",
        ]));
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("valid JSON plan");
        assert_eq!(parsed["pki"]["section"], "storage-tls");
        assert!(parsed["pki"]["guidance"].is_array());
        assert!(parsed["pki"]["ca_chain_file"]
            .as_str()
            .is_some_and(|path| path.ends_with("ca-chain.crt")));
    }

    #[test]
    fn plan_uses_the_global_config_flag() {
        let dir = temp_path("plan-global");
        let file = dir.join("pgctl.toml");
        std::fs::write(&file, VALID).expect("write");
        let report = execute(&cli(&[
            "pgctl",
            "--config",
            file.to_str().unwrap_or_default(),
            "plan",
        ]));
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
    }

    #[test]
    fn an_invalid_document_plans_but_fails() {
        let dir = temp_path("plan-invalid");
        let file = dir.join("pgctl.toml");
        std::fs::write(
            &file,
            "version = 1\n[deployment]\nenvironment = \"production\"\n[tls]\nmode = \"self-signed\"\n[[hosts]]\nname = \"core-1\"\naddress = \"10.0.0.11\"\nroles = [\"core\"]\nprivate_ip = \"10.0.0.11\"\n",
        )
        .expect("write");
        let report = execute(&cli(&[
            "pgctl",
            "plan",
            "--file",
            file.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, EXIT_FAILURE);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("PRODUCTION_REQUIRES_TLS")));
    }

    #[test]
    fn implemented_commands_do_not_claim_they_are_missing() {
        // `local up` is implemented; without a document it asks for one instead of claiming the
        // feature is missing.
        let report = execute(&cli(&["pgctl", "local", "up"]));
        assert_eq!(report.exit, EXIT_PRECONDITION);
        assert!(report.stderr[0].contains("needs a document"), "{report:?}");
        // `lab` and `stress` are implemented: without a document they are usage/config errors,
        // never the "not implemented" precondition.
        for args in [vec!["pgctl", "lab", "run"], vec!["pgctl", "stress", "list"]] {
            let report = execute(&cli(&args));
            assert_ne!(report.exit, EXIT_PRECONDITION, "{args:?}");
        }
        // `local smoke` exists now; without a document it is a usage error, not "not implemented".
        let report = execute(&cli(&["pgctl", "local", "smoke"]));
        assert_eq!(report.exit, EXIT_USAGE);
        assert!(report.stderr[0].contains("--file"), "{report:?}");
    }

    #[test]
    fn vault_rewrap_is_an_explicit_stub() {
        let plan = execute(&cli(&["pgctl", "ops", "vault-rewrap"]));
        assert_eq!(plan.exit, EXIT_OK, "{plan:?}");
        assert!(plan.stdout.join("\n").contains("no rows are touched"));
        let execute = execute(&cli(&["pgctl", "ops", "vault-rewrap", "--execute"]));
        assert_eq!(execute.exit, EXIT_PRECONDITION, "{execute:?}");
        assert!(execute.stderr.join("\n").contains("rewrap_batch"));
        assert!(execute.stderr.join("\n").contains("Nothing was changed"));
    }

    #[test]
    fn sandbox_sync_refuses_forbidden_tables_and_requires_urls_to_execute() {
        let forbidden = execute(&cli(&[
            "pgctl",
            "sandbox",
            "sync",
            "--tables",
            "currencies,users",
        ]));
        assert_eq!(forbidden.exit, EXIT_FAILURE);
        assert!(forbidden.stderr.join("\n").contains("users"));

        let dry_run = execute(&cli(&[
            "pgctl",
            "sandbox",
            "sync",
            "--tables",
            "currencies,gateways",
        ]));
        assert_eq!(dry_run.exit, EXIT_OK, "{dry_run:?}");
        assert!(dry_run.stdout.join("\n").contains("dry-run"));

        let missing_urls = execute(&cli(&[
            "pgctl",
            "sandbox",
            "sync",
            "--tables",
            "currencies",
            "--execute",
            "--live-url",
            "",
            "--sandbox-url",
            "",
        ]));
        assert_eq!(missing_urls.exit, EXIT_PRECONDITION, "{missing_urls:?}");
    }
}
