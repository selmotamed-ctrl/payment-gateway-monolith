//! `pgctl cutover plan|preflight|status|apply|rollback` (D6) — **retired**.
//!
//! The one-shot TypeScript → Rust cutover is complete and the TypeScript stack (PM2
//! `pg-core-back` and the `*-back` edges) no longer ships. `plan`, `preflight` and `status` stay
//! available read-only so historical cutover state can still be inspected; `apply` (without
//! `--dry-run`) and `rollback` drive PM2 on a TypeScript core and are refused unless the operator
//! sets `PGCTL_ALLOW_RETIRED_CUTOVER=1` (see [`retired_gate`]). Rust-to-Rust releases use
//! `pgctl deploy` (zero-downtime handoff) and `pgctl rollback`.
//!
//! Wiring (coordinator):
//! - `main.rs`: `mod cutover;` and `mod commands_cutover;`
//! - `cli.rs`: `use crate::commands_cutover::CutoverCommand;` and a `Cutover { #[command(subcommand)]
//!   command: CutoverCommand }` variant;
//! - `commands.rs`: `Command::Cutover { command } => crate::commands_cutover::run_blocking(cli, command),`.
//!
//! The command layer owns argument parsing, release discovery, config loading and report
//! formatting; the decisions live in [`crate::cutover`].

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use pg_deploy_config::{load_toml_file, validate, PgctlConfig};
use serde::Serialize;

use crate::cli::Cli;
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::cutover::preflight::{
    collect, discover_parity_ledger, evaluate, load_parity, CollectOptions, PreflightReport,
};
use crate::cutover::state::{CutoverPhase, CutoverState};
use crate::cutover::{
    apply, build_plan, rollback, ApplyContext, ApplyOptions, CutoverPlan, PlanOptions,
    PreflightFacts, ReleaseIdentity, SshTransport,
};
use crate::redact;
use crate::release::load_manifest;
use crate::state::ReleaseState;
use crate::util;

/// `pgctl cutover <command>`.
#[derive(Debug, Subcommand)]
pub enum CutoverCommand {
    /// Render the ordered, idempotent cutover plan (no remote changes).
    Plan(CutoverArgs),
    /// Read-only checks; exit 3 on a blocker.
    Preflight(CutoverArgs),
    /// Print the persisted cutover state.
    Status(CutoverArgs),
    /// Apply the plan (see --dry-run). Retired: a real apply needs PGCTL_ALLOW_RETIRED_CUTOVER=1.
    Apply(CutoverArgs),
    /// Retired: move traffic back to the TypeScript stack (needs PGCTL_ALLOW_RETIRED_CUTOVER=1).
    Rollback(CutoverArgs),
}

/// Options shared by every cutover subcommand.
#[derive(Debug, Clone, Args)]
pub struct CutoverArgs {
    /// `pgctl.toml` (or the global `--config`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Release directory, archive or manifest; defaults to the current release in the state.
    #[arg(long, value_name = "PATH")]
    pub release: Option<PathBuf>,
    /// Directory holding the compiled binaries (checked by the preflight).
    #[arg(long, value_name = "PATH")]
    pub bin_dir: Option<PathBuf>,
    /// Cutover state directory (default: /var/lib/pgctl/cutover or $PGCTL_CUTOVER_DIR).
    #[arg(long, value_name = "PATH")]
    pub state_dir: Option<PathBuf>,
    /// Parity ledger (`backend-rs/tools/parity/status.json` or the generated `PARITY.md`).
    #[arg(long, value_name = "PATH")]
    pub parity_ledger: Option<PathBuf>,
    /// Current database schema version (skips the remote psql probe).
    #[arg(long)]
    pub current_schema: Option<u32>,
    /// Release schema minimum when the manifest does not declare one.
    #[arg(long)]
    pub schema_min: Option<u32>,
    /// Release schema maximum when the manifest does not declare one.
    #[arg(long)]
    pub schema_max: Option<u32>,
    /// JSON proof of a completed backup (run id, completed_at_unix, ok).
    #[arg(long, value_name = "PATH")]
    pub backup_proof: Option<PathBuf>,
    /// Pinned host keys (default: ~/.config/pgctl/known_hosts).
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Secrets store (`NAME=value`, mode 0600) for the staged `LoadCredential` files.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Environment variable holding the sudo password (never an argv value).
    #[arg(long, value_name = "ENV", default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
    /// Per-command timeout in seconds.
    #[arg(long, value_name = "SECONDS", default_value_t = 900)]
    pub timeout_seconds: u64,
    /// Path used for the local disk headroom check.
    #[arg(long, value_name = "PATH")]
    pub disk_path: Option<PathBuf>,
    /// TCP probe timeout; 0 disables the network probes.
    #[arg(long, value_name = "MS", default_value_t = 1500)]
    pub probe_timeout_ms: u64,
    /// Start short-lived canary edges and switch one edge first.
    #[arg(long)]
    pub canary: bool,
    /// Edge hosts switched per batch (>= 1).
    #[arg(long, default_value_t = 1)]
    pub batch: u16,
    /// Accept a changed plan and an older backup proof; never bypasses parity/schema/TLS blockers.
    #[arg(long)]
    pub force: bool,
    /// Print the plan/report without touching a host or the state.
    #[arg(long)]
    pub dry_run: bool,
    /// Emergency only: apply without a green preflight (the plan blockers still apply).
    #[arg(long)]
    pub skip_preflight: bool,
    /// Health probes before a step fails.
    #[arg(long, default_value_t = 30)]
    pub health_attempts: u32,
    /// Seconds between health probes.
    #[arg(long, default_value_t = 2)]
    pub health_delay_seconds: u64,
    /// Do not roll back automatically when a step fails.
    #[arg(long)]
    pub no_auto_rollback: bool,
}

/// Run a cutover command.
pub async fn run(cli: &Cli, command: &CutoverCommand) -> Report {
    execute(cli, command)
}

/// Synchronous entry point for `commands::execute`.
#[must_use]
pub fn run_blocking(cli: &Cli, command: &CutoverCommand) -> Report {
    match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime.block_on(run(cli, command)),
        Err(error) => Report::failure(format!("cannot start the pgctl runtime: {error}")),
    }
}

/// Environment switch that re-enables the retired TS → Rust cutover mutations.
pub const ALLOW_RETIRED_CUTOVER_ENV: &str = "PGCTL_ALLOW_RETIRED_CUTOVER";

/// Refuse the retired, host-mutating cutover subcommands (a real `apply` and `rollback`) unless
/// `allow` is set. Read-only subcommands and `apply --dry-run` always pass.
#[must_use]
pub fn retired_gate(command: &CutoverCommand, allow: bool) -> Option<Report> {
    let mutating = match command {
        CutoverCommand::Apply(args) => !args.dry_run,
        CutoverCommand::Rollback(_) => true,
        CutoverCommand::Plan(_) | CutoverCommand::Preflight(_) | CutoverCommand::Status(_) => false,
    };
    if !mutating || allow {
        return None;
    }
    Some(Report {
        exit: EXIT_PRECONDITION,
        stdout: Vec::new(),
        stderr: vec![format!(
            "pgctl cutover apply/rollback is retired: the TypeScript (PM2) stack it hands over from no longer ships. \
             Use `pgctl deploy` / `pgctl rollback` for Rust releases, or set {ALLOW_RETIRED_CUTOVER_ENV}=1 to replay a historical cutover; nothing was changed"
        )],
    })
}

fn execute(cli: &Cli, command: &CutoverCommand) -> Report {
    let allow = std::env::var(ALLOW_RETIRED_CUTOVER_ENV).ok().as_deref() == Some("1");
    if let Some(report) = retired_gate(command, allow) {
        return report;
    }
    match command {
        CutoverCommand::Status(args) => run_status(cli, args),
        CutoverCommand::Plan(args) => run_plan(cli, args),
        CutoverCommand::Preflight(args) => run_preflight(cli, args),
        CutoverCommand::Apply(args) => run_apply(cli, args),
        CutoverCommand::Rollback(args) => run_rollback(cli, args),
    }
}

fn run_status(cli: &Cli, args: &CutoverArgs) -> Report {
    let dir = state_dir(args);
    let state = match CutoverState::load(&dir) {
        Ok(state) => state,
        Err(error) => return Report::failure(error),
    };
    if cli.json {
        let payload = serde_json::json!({
            "state_dir": dir.display().to_string(),
            "exists": CutoverState::exists(&dir),
            "state": state,
        });
        return Report::ok(vec![pretty(&payload)]);
    }
    if !CutoverState::exists(&dir) {
        return Report::ok(vec![format!(
            "{}: no cutover recorded (phase planned)",
            dir.display()
        )]);
    }
    let mut lines = vec![
        format!("state      {}", CutoverState::path(&dir).display()),
        format!("deployment {}", state.deployment),
        format!("environment {}", state.environment),
        format!("phase      {}", state.phase.as_str()),
        format!(
            "release    {}",
            state
                .release
                .as_ref()
                .map(|release| release.release_id.clone())
                .unwrap_or_else(|| "-".to_owned())
        ),
        format!("plan       {}…", short(&state.plan_fingerprint)),
    ];
    if let Some(live) = state.live_since_unix {
        lines.push(format!("live since {live}"));
    }
    if let Some(preflight) = &state.preflight {
        lines.push(format!(
            "preflight  {} ({} blocker(s), {} warning(s))",
            if preflight.ok { "green" } else { "red" },
            preflight.blockers.len(),
            preflight.warnings.len()
        ));
    }
    for step in &state.steps {
        lines.push(format!(
            "  {:<10} {:<28} {}",
            step.status_label(),
            step.id,
            step.note
        ));
    }
    if let Some(rollback) = &state.rollback {
        lines.push(format!(
            "rollback   {} at {}",
            if rollback.ok { "ok" } else { "failed" },
            rollback.at_unix
        ));
    }
    for event in state.events.iter().rev().take(10).rev() {
        lines.push(format!(
            "  {} {} {}",
            event.at_unix, event.kind, event.message
        ));
    }
    Report::ok(lines)
}

fn run_plan(cli: &Cli, args: &CutoverArgs) -> Report {
    let config = match load_config(cli, args) {
        Ok(config) => config,
        Err(report) => return report,
    };
    if let Some(report) = validation_report(cli, &config) {
        return report;
    }
    let resolved = match resolve_release(args.release.as_deref()) {
        Ok(resolved) => resolved,
        Err(error) => return Report::failure(error),
    };
    let parity = parity_summary(args).ok();
    let plan = build_plan(
        &config,
        &resolved.identity,
        parity,
        &PlanOptions {
            canary: args.canary,
            batch: args.batch.max(1),
        },
    );
    if cli.json {
        return Report {
            exit: if plan.is_ready() {
                EXIT_OK
            } else {
                EXIT_PRECONDITION
            },
            stdout: vec![pretty(&plan)],
            stderr: Vec::new(),
        };
    }
    let mut lines = vec![
        format!(
            "cutover plan {} ({}) release {}",
            plan.deployment, plan.environment, plan.release.release_id
        ),
        format!("coexistence {}", plan.coexistence.rule),
        format!(
            "switch      {}",
            match &plan.switch {
                crate::cutover::TrafficSwitch::RouteTable { targets, .. } =>
                    format!("route-table, {} edge(s)", targets.len()),
                crate::cutover::TrafficSwitch::Unsupported { reason } =>
                    format!("unsupported ({reason})"),
            }
        ),
        format!(
            "release dir {} (archive {})",
            plan.release_directory(),
            resolved
                .archive
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "already installed".to_owned())
        ),
    ];
    for (index, step) in plan.steps.iter().enumerate() {
        lines.push(format!(
            "{:>2}. [{:<7}] {:<28} {}",
            index + 1,
            step.phase,
            step.id,
            step.title
        ));
        if !step.hosts.is_empty() {
            lines.push(format!("      hosts   {}", step.hosts.join(", ")));
        }
        lines.push(format!("      detail  {}", step.detail));
        if !step.rollback.is_empty() {
            lines.push(format!("      undo    {}", step.rollback));
        }
        if step.manual {
            lines.push("      manual  yes".to_owned());
        }
    }
    for blocker in &plan.blockers {
        lines.push(format!("BLOCKER {}: {}", blocker.code, blocker.message));
    }
    for warning in &plan.warnings {
        lines.push(format!("warning {warning}"));
    }
    lines.push("rollback:".to_owned());
    for (index, action) in plan.rollback.iter().enumerate() {
        lines.push(format!("  {}. {action}", index + 1));
    }
    lines.push(format!("fingerprint {}", plan.fingerprint));
    let exit = if plan.is_ready() {
        EXIT_OK
    } else {
        EXIT_PRECONDITION
    };
    let mut report = Report {
        exit,
        stdout: lines,
        stderr: Vec::new(),
    };
    if !plan.is_ready() {
        report
            .stderr
            .push(format!("{} plan blocker(s)", plan.blockers.len()));
    }
    report
}

fn run_preflight(cli: &Cli, args: &CutoverArgs) -> Report {
    let config = match load_config(cli, args) {
        Ok(config) => config,
        Err(report) => return report,
    };
    let resolved = match resolve_release(args.release.as_deref()) {
        Ok(resolved) => resolved,
        Err(error) => return Report::failure(error),
    };
    let report = match preflight(&config, args, &resolved) {
        Ok(report) => report,
        Err(error) => return Report::failure(error),
    };
    if cli.json {
        return Report {
            exit: if report.ok {
                EXIT_OK
            } else {
                EXIT_PRECONDITION
            },
            stdout: vec![pretty(&report)],
            stderr: Vec::new(),
        };
    }
    let mut lines = vec![format!(
        "cutover preflight {} ({}) release {}",
        report.deployment,
        report.environment,
        report
            .release
            .as_ref()
            .map(|release| release.release_id.clone())
            .unwrap_or_else(|| "-".to_owned())
    )];
    for check in &report.checks {
        lines.push(format!(
            "  {:<5} {:<24} {}",
            check.status_label(),
            check.id,
            check.detail
        ));
    }
    for blocker in &report.blockers {
        lines.push(format!("BLOCKER {blocker}"));
    }
    for warning in &report.warnings {
        lines.push(format!("warning {warning}"));
    }
    lines.push(format!(
        "{} check(s), {} blocker(s), {} warning(s)",
        report.checks.len(),
        report.blockers.len(),
        report.warnings.len()
    ));
    Report {
        exit: if report.ok {
            EXIT_OK
        } else {
            EXIT_PRECONDITION
        },
        stdout: lines,
        stderr: Vec::new(),
    }
}

fn run_apply(cli: &Cli, args: &CutoverArgs) -> Report {
    let config = match load_config(cli, args) {
        Ok(config) => config,
        Err(report) => return report,
    };
    if let Some(report) = validation_report(cli, &config) {
        return report;
    }
    let resolved = match resolve_release(args.release.as_deref()) {
        Ok(resolved) => resolved,
        Err(error) => return Report::failure(error),
    };
    let parity = parity_summary(args).ok();
    let plan = build_plan(
        &config,
        &resolved.identity,
        parity,
        &PlanOptions {
            canary: args.canary,
            batch: args.batch.max(1),
        },
    );
    let preflight = if args.skip_preflight {
        PreflightReport {
            schema: crate::cutover::CUTOVER_SCHEMA,
            ok: true,
            generated_at_unix: util::now_unix(),
            deployment: config.deployment.name.clone(),
            environment: config.deployment.environment.as_str().to_owned(),
            release: Some(resolved.identity.clone()),
            checks: Vec::new(),
            parity: None,
            blockers: Vec::new(),
            warnings: vec![
                "preflight skipped with --skip-preflight; the plan blockers still apply".to_owned(),
            ],
            facts: PreflightFacts::default(),
        }
    } else {
        match preflight(&config, args, &resolved) {
            Ok(report) => report,
            Err(error) => return Report::failure(error),
        }
    };
    let state_dir = state_dir(args);
    if !preflight.ok {
        return blocker_report(cli, &preflight, &plan, &state_dir);
    }
    if !plan.is_ready() {
        return blocker_report(cli, &preflight, &plan, &state_dir);
    }
    let mut state = match CutoverState::load(&state_dir) {
        Ok(state) => state,
        Err(error) => return Report::failure(error),
    };
    if state.phase == CutoverPhase::Live && state.plan_fingerprint == plan.fingerprint {
        let mut lines = vec![format!(
            "cutover is already live for release {} (state {})",
            plan.release.release_id,
            CutoverState::path(&state_dir).display()
        )];
        if cli.json {
            lines = vec![pretty(&state)];
        }
        return Report::ok(lines);
    }
    let options = ApplyOptions {
        dry_run: args.dry_run,
        force: args.force,
        canary: args.canary,
        auto_rollback: !args.no_auto_rollback,
        backup_proof: match &args.backup_proof {
            Some(path) => match crate::cutover::BackupProof::load(path) {
                Ok(proof) => Some(proof),
                Err(error) => return Report::failure(error),
            },
            None => None,
        },
        preflight: Some(preflight),
        schema_current: args.current_schema,
        timeout: std::time::Duration::from_secs(args.timeout_seconds.max(1)),
        health_attempts: args.health_attempts.max(1),
        health_delay: std::time::Duration::from_secs(args.health_delay_seconds),
        now_unix: util::now_unix(),
        secrets: args.secrets.clone(),
        pki_dir: PathBuf::from(&config.tls.pki_dir),
    };
    if args.dry_run {
        let mut lines = vec![format!(
            "cutover apply --dry-run: {} step(s), state {} untouched",
            plan.steps.len(),
            CutoverState::path(&state_dir).display()
        )];
        for step in &plan.steps {
            lines.push(format!("  {:<28} {}", step.id, step.title));
        }
        if cli.json {
            return Report::ok(vec![pretty(&serde_json::json!({
                "dry_run": true,
                "plan": plan,
                "preflight": options.preflight,
                "state_dir": state_dir.display().to_string(),
            }))]);
        }
        return Report::ok(lines);
    }
    let known_hosts = default_known_hosts(args);
    let sudo = std::env::var(&args.sudo_password_env)
        .ok()
        .filter(|password| !password.is_empty());
    let mut transport = SshTransport::new(
        &config,
        &known_hosts,
        &state_dir,
        sudo,
        PathBuf::from(&config.tls.pki_dir),
    );
    let mut ctx = ApplyContext {
        config: &config,
        plan: &plan,
        state: &mut state,
        transport: &mut transport,
        options: &options,
        state_dir: &state_dir,
        archive: resolved.archive.as_deref(),
    };
    let report = apply(&mut ctx);
    if cli.json {
        return Report {
            exit: if report.ok { EXIT_OK } else { EXIT_FAILURE },
            stdout: vec![pretty(&serde_json::json!({
                "ok": report.ok,
                "applied": report.applied,
                "skipped": report.skipped,
                "failed": report.failed,
                "rolled_back": report.rolled_back,
                "messages": report.messages,
                "state": state,
            }))],
            stderr: Vec::new(),
        };
    }
    let mut lines = vec![format!(
        "cutover apply: {}",
        if report.ok { "live" } else { "failed" }
    )];
    lines.extend(report.messages.iter().cloned());
    let mut result = Report {
        exit: if report.ok { EXIT_OK } else { EXIT_FAILURE },
        stdout: lines,
        stderr: Vec::new(),
    };
    if let Some(failed) = &report.failed {
        result.stderr.push(format!("failed step: {failed}"));
    }
    result
}

fn run_rollback(cli: &Cli, args: &CutoverArgs) -> Report {
    let config = match load_config(cli, args) {
        Ok(config) => config,
        Err(report) => return report,
    };
    let state_dir = state_dir(args);
    let mut state = match CutoverState::load(&state_dir) {
        Ok(state) => state,
        Err(error) => return Report::failure(error),
    };
    let Some(plan) = state.plan.clone() else {
        return Report::failure(format!(
            "{}: no cutover plan recorded; nothing to roll back",
            CutoverState::path(&state_dir).display()
        ));
    };
    let options = ApplyOptions {
        dry_run: args.dry_run,
        force: args.force,
        canary: plan.canary,
        auto_rollback: false,
        backup_proof: None,
        preflight: None,
        schema_current: args.current_schema,
        timeout: std::time::Duration::from_secs(args.timeout_seconds.max(1)),
        health_attempts: args.health_attempts.max(1),
        health_delay: std::time::Duration::from_secs(args.health_delay_seconds),
        now_unix: util::now_unix(),
        secrets: args.secrets.clone(),
        pki_dir: PathBuf::from(&config.tls.pki_dir),
    };
    let known_hosts = default_known_hosts(args);
    let sudo = std::env::var(&args.sudo_password_env)
        .ok()
        .filter(|password| !password.is_empty());
    let mut transport = SshTransport::new(
        &config,
        &known_hosts,
        &state_dir,
        sudo,
        PathBuf::from(&config.tls.pki_dir),
    );
    let mut ctx = ApplyContext {
        config: &config,
        plan: &plan,
        state: &mut state,
        transport: &mut transport,
        options: &options,
        state_dir: &state_dir,
        archive: None,
    };
    let report = rollback(&mut ctx);
    if cli.json {
        return Report {
            exit: if report.ok { EXIT_OK } else { EXIT_FAILURE },
            stdout: vec![pretty(&serde_json::json!({
                "ok": report.ok,
                "actions": report.actions,
                "failed": report.failed,
                "state": state,
            }))],
            stderr: Vec::new(),
        };
    }
    let mut lines = vec![format!(
        "cutover rollback: {}",
        if report.ok { "complete" } else { "failed" }
    )];
    lines.extend(report.actions.iter().cloned());
    Report {
        exit: if report.ok { EXIT_OK } else { EXIT_FAILURE },
        stdout: lines,
        stderr: report.failed.map(|failed| vec![failed]).unwrap_or_default(),
    }
}

fn blocker_report(
    cli: &Cli,
    preflight: &PreflightReport,
    plan: &CutoverPlan,
    state_dir: &Path,
) -> Report {
    let mut messages = Vec::new();
    messages.extend(preflight.blockers.iter().cloned());
    messages.extend(
        plan.blockers
            .iter()
            .map(|blocker| format!("{}: {}", blocker.code, blocker.message)),
    );
    if cli.json {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: vec![pretty(&serde_json::json!({
                "ok": false,
                "preflight": preflight,
                "plan": plan,
                "blockers": messages,
                "state_dir": state_dir.display().to_string(),
            }))],
            stderr: Vec::new(),
        };
    }
    let mut report = Report {
        exit: EXIT_PRECONDITION,
        stdout: vec![format!(
            "cutover apply refused: {} blocker(s); nothing was changed",
            messages.len()
        )],
        stderr: Vec::new(),
    };
    report.stderr.extend(
        messages
            .into_iter()
            .map(|message| redact::redact_line(&message)),
    );
    report
}

fn load_config(cli: &Cli, args: &CutoverArgs) -> Result<PgctlConfig, Report> {
    let path = args.file.clone().or_else(|| cli.config.clone());
    let Some(path) = path else {
        return Err(Report::usage(
            "cutover requires --file <pgctl.toml> (or the global --config)",
        ));
    };
    let mut config = load_toml_file(&path).map_err(|error| Report::failure(error.to_string()))?;
    config.tls.pki_dir = util::expand_tilde(Path::new(&config.tls.pki_dir))
        .display()
        .to_string();
    Ok(config)
}

fn validation_report(cli: &Cli, config: &PgctlConfig) -> Option<Report> {
    let problems = validate(config);
    let errors: Vec<_> = problems
        .iter()
        .filter(|problem| problem.is_error())
        .collect();
    if errors.is_empty() {
        return None;
    }
    if cli.json {
        return Some(Report::failure(
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": false,
                "problems": errors,
            }))
            .unwrap_or_else(|_| "configuration invalid".to_owned()),
        ));
    }
    let mut report = Report::failure(format!(
        "{} configuration error(s); fix pgctl.toml first",
        errors.len()
    ));
    report.stderr.extend(
        errors
            .iter()
            .map(|problem| redact::redact_line(&problem.to_string())),
    );
    Some(report)
}

fn preflight(
    config: &PgctlConfig,
    args: &CutoverArgs,
    resolved: &ResolvedRelease,
) -> Result<PreflightReport, String> {
    let parity_ledger = parity_path(args).ok();
    let backup_proof = match &args.backup_proof {
        Some(path) => Some(crate::cutover::BackupProof::load(path)?),
        None => None,
    };
    let timeout = if args.probe_timeout_ms == 0 {
        std::time::Duration::ZERO
    } else {
        std::time::Duration::from_millis(args.probe_timeout_ms)
    };
    let options = CollectOptions {
        release: Some(resolved.identity.clone()),
        archive: resolved.archive.clone(),
        manifest: resolved.manifest.clone(),
        bin_dir: args.bin_dir.clone(),
        pki_dir: PathBuf::from(&config.tls.pki_dir),
        parity_ledger,
        schema_current: args.current_schema,
        schema_min: args.schema_min,
        schema_max: args.schema_max,
        backup_proof,
        disk_path: args.disk_path.clone(),
        probe_timeout: timeout,
        now_unix: util::now_unix(),
    };
    let facts = collect(config, &options);
    Ok(evaluate(config, facts, Some(&resolved.identity)))
}

fn parity_path(args: &CutoverArgs) -> Result<PathBuf, String> {
    if let Some(path) = &args.parity_ledger {
        return Ok(path.clone());
    }
    if let Ok(path) = std::env::var("PGCTL_PARITY_LEDGER") {
        if !path.trim().is_empty() {
            return Ok(PathBuf::from(path));
        }
    }
    if let Ok(current) = std::env::current_dir() {
        if let Some(path) = discover_parity_ledger(&current) {
            return Ok(path);
        }
    }
    Err(
        "no parity ledger found; pass --parity-ledger <backend-rs/tools/parity/status.json>"
            .to_owned(),
    )
}

fn parity_summary(args: &CutoverArgs) -> Result<crate::cutover::ParitySummary, String> {
    let path = parity_path(args)?;
    load_parity(&path)
}

#[derive(Debug, Clone)]
struct ResolvedRelease {
    identity: ReleaseIdentity,
    archive: Option<PathBuf>,
    manifest: Option<PathBuf>,
}

fn resolve_release(explicit: Option<&Path>) -> Result<ResolvedRelease, String> {
    let Some(path) = explicit else {
        let state = ReleaseState::load(&ReleaseState::default_path())?;
        let Some(record) = state.current else {
            return Err(
                "no release: pass --release <archive|manifest|dir> or record one with `pgctl deploy`"
                    .to_owned(),
            );
        };
        let archive = PathBuf::from(&record.archive);
        let manifest = PathBuf::from(&record.manifest);
        let release_id = record.release_id();
        let identity = ReleaseIdentity {
            version: record.version,
            commit: record.commit,
            release_id,
            schema_min: record.schema_min,
            schema_max: record.schema_max,
            archive_sha256: if archive.is_file() {
                util::sha256_file(&archive).ok()
            } else {
                None
            },
        };
        return Ok(ResolvedRelease {
            identity,
            archive: archive.is_file().then_some(archive),
            manifest: manifest.is_file().then_some(manifest),
        });
    };
    if path.is_dir() {
        let manifest_path = path.join("manifest.json");
        if !manifest_path.is_file() {
            return Err(format!(
                "{}: release directory has no manifest.json",
                path.display()
            ));
        }
        let manifest = load_manifest(&manifest_path)?;
        let archive = path.join(manifest.archive_name());
        let archive = archive.is_file().then_some(archive);
        let identity = identity_from_manifest(&manifest, archive.as_deref());
        return Ok(ResolvedRelease {
            identity,
            archive,
            manifest: Some(manifest_path),
        });
    }
    let text = path.to_string_lossy();
    if text.ends_with(".json") {
        let manifest = load_manifest(path)?;
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let archive = parent.join(manifest.archive_name());
        let archive = archive.is_file().then_some(archive);
        let identity = identity_from_manifest(&manifest, archive.as_deref());
        return Ok(ResolvedRelease {
            identity,
            archive,
            manifest: Some(path.to_path_buf()),
        });
    }
    if text.ends_with(".tar.zst") {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let manifest_path = parent.join("manifest.json");
        if !manifest_path.is_file() {
            return Err(format!(
                "{}: no manifest.json beside the archive (release build writes one)",
                path.display()
            ));
        }
        let manifest = load_manifest(&manifest_path)?;
        let identity = identity_from_manifest(&manifest, Some(path));
        return Ok(ResolvedRelease {
            identity,
            archive: Some(path.to_path_buf()),
            manifest: Some(manifest_path),
        });
    }
    Err(format!(
        "{}: expected a release directory, manifest.json or .tar.zst archive",
        path.display()
    ))
}

fn identity_from_manifest(
    manifest: &crate::release::manifest::Manifest,
    archive: Option<&Path>,
) -> ReleaseIdentity {
    ReleaseIdentity {
        version: manifest.version.clone(),
        commit: manifest.commit.clone(),
        release_id: manifest.release_id(),
        schema_min: manifest.schema_min,
        schema_max: manifest.schema_max,
        archive_sha256: archive.and_then(|path| util::sha256_file(path).ok()),
    }
}

fn state_dir(args: &CutoverArgs) -> PathBuf {
    args.state_dir
        .clone()
        .or_else(|| std::env::var_os(crate::cutover::STATE_DIR_ENV).map(PathBuf::from))
        .unwrap_or_else(CutoverState::default_dir)
}

fn default_known_hosts(args: &CutoverArgs) -> PathBuf {
    args.known_hosts.clone().unwrap_or_else(|| {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(".config")
            })
            .join("pgctl/known_hosts")
    })
}

fn pretty<T: Serialize>(value: &T) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_owned())
}

fn short(fingerprint: &str) -> &str {
    fingerprint.get(..12).unwrap_or(fingerprint)
}

trait StatusLabel {
    fn status_label(&self) -> &'static str;
}

impl StatusLabel for crate::cutover::preflight::PreflightCheck {
    fn status_label(&self) -> &'static str {
        match self.status {
            crate::cutover::preflight::CheckStatus::Pass => "PASS",
            crate::cutover::preflight::CheckStatus::Warn => "WARN",
            crate::cutover::preflight::CheckStatus::Fail => "FAIL",
            crate::cutover::preflight::CheckStatus::Skip => "SKIP",
        }
    }
}

impl StatusLabel for crate::cutover::state::CutoverStepState {
    fn status_label(&self) -> &'static str {
        match self.status {
            crate::cutover::state::StepStatus::Pending => "pending",
            crate::cutover::state::StepStatus::Running => "running",
            crate::cutover::state::StepStatus::Done => "done",
            crate::cutover::state::StepStatus::Failed => "failed",
            crate::cutover::state::StepStatus::Skipped => "skipped",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutover::preflight::ParitySummary;
    use clap::Parser;
    use pg_deploy_config::{Environment, Host, ImplKind, PgctlConfig, Role};

    fn host(name: &str, role: Role, ip: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: ip.to_owned(),
            roles: vec![role],
            private_ip: ip.to_owned(),
            ..Host::default()
        }
    }

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("core-1", Role::Core, "10.0.0.11"),
            host("admin-1", Role::Admin, "10.0.0.30"),
            host("merchant-1", Role::Merchant, "10.0.0.40"),
            host("checkout-1", Role::Checkout, "10.0.0.50"),
        ];
        config.services.core.implementation = ImplKind::Both;
        config.services.edges.implementation = ImplKind::Rs;
        config.database.host = Some("10.0.0.21".to_owned());
        config
    }

    fn cli() -> Cli {
        let mut cli = Cli::try_parse_from(["pgctl", "version"]).expect("cli");
        cli.json = true;
        cli
    }

    fn release_dir(dir: &Path) -> PathBuf {
        let release = dir.join("release");
        std::fs::create_dir_all(&release).expect("release");
        std::fs::write(
            release.join("manifest.json"),
            r#"{
  "schema": 1,
  "name": "pg-release",
  "version": "1",
  "commit": "abc",
  "target": "x86_64-unknown-linux-gnu",
  "built_at_unix": 0,
  "binaries": [],
  "files": [
    {"path": "sbom.json", "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "size": 1, "mode": 420}
  ],
  "sbom": "sbom.json",
  "schema_min": 46,
  "schema_max": 47
}
"#,
        )
        .expect("manifest");
        std::fs::write(release.join("pg-release-1-abc.tar.zst"), b"fixture").expect("archive");
        release
    }

    fn config_file(dir: &Path) -> PathBuf {
        let path = dir.join("pgctl.toml");
        let mut config = config();
        config.tls.pki_dir = dir.join("missing-pki").display().to_string();
        config.state_backup.enabled = false;
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("config");
        path
    }

    fn parity_file(dir: &Path) -> PathBuf {
        let path = dir.join("status.json");
        std::fs::write(
            &path,
            r#"{"version":1,"statuses":{"core GET /a":"ported","admin GET /b":"ported"}}"#,
        )
        .expect("parity");
        path
    }

    fn args(dir: &Path) -> CutoverArgs {
        CutoverArgs {
            file: Some(config_file(dir)),
            release: Some(release_dir(dir)),
            bin_dir: None,
            state_dir: Some(dir.join("state")),
            parity_ledger: Some(parity_file(dir)),
            current_schema: Some(46),
            schema_min: None,
            schema_max: None,
            backup_proof: None,
            known_hosts: None,
            secrets: None,
            sudo_password_env: "PGCTL_SUDO_PASSWORD".to_owned(),
            timeout_seconds: 5,
            disk_path: Some(dir.to_path_buf()),
            probe_timeout_ms: 0,
            canary: false,
            batch: 1,
            force: false,
            dry_run: false,
            skip_preflight: false,
            health_attempts: 1,
            health_delay_seconds: 0,
            no_auto_rollback: false,
        }
    }

    #[test]
    fn resolve_release_accepts_a_directory_and_reports_the_digest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let resolved = resolve_release(Some(&release_dir(dir.path()))).expect("resolve");
        assert_eq!(resolved.identity.release_id, "1-abc");
        assert_eq!(resolved.identity.schema_min, Some(46));
        assert!(resolved.archive.is_some());
        assert!(resolved.manifest.is_some());
        assert_eq!(
            resolved.identity.archive_sha256.map(|sha| sha.len()),
            Some(64)
        );
    }

    #[test]
    fn plan_json_is_machine_readable_and_gates_on_parity() {
        let dir = tempfile::tempdir().expect("tempdir");
        let report = run_plan(&cli(), &args(dir.path()));
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        let plan: serde_json::Value = serde_json::from_str(&report.stdout[0]).expect("json");
        assert_eq!(plan["release"]["release_id"], "1-abc");
        assert_eq!(plan["schema"], 1);
        assert!(plan["steps"]
            .as_array()
            .is_some_and(|steps| steps.len() > 5));
        assert!(plan["blockers"]
            .as_array()
            .is_some_and(|blockers| blockers.is_empty()));

        // A todo entry is a blocker and a non-zero exit.
        let parity = dir.path().join("todo.json");
        std::fs::write(&parity, r#"{"statuses":{"core GET /a":"todo"}}"#).expect("parity");
        let mut args = args(dir.path());
        args.parity_ledger = Some(parity);
        let report = run_plan(&cli(), &args);
        assert_eq!(report.exit, EXIT_PRECONDITION);
        let plan: serde_json::Value = serde_json::from_str(&report.stdout[0]).expect("json");
        assert_eq!(plan["blockers"][0]["code"], "PARITY_TODO");
    }

    #[test]
    fn preflight_reports_missing_tls_and_still_emits_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        let report = run_preflight(&cli(), &args(dir.path()));
        assert_eq!(report.exit, EXIT_PRECONDITION, "{report:?}");
        let parsed: serde_json::Value = serde_json::from_str(&report.stdout[0]).expect("json");
        assert_eq!(parsed["ok"], false);
        assert!(parsed["blockers"]
            .as_array()
            .is_some_and(|blockers| blockers.iter().any(|line| line
                .as_str()
                .is_some_and(|line| line.contains("missing or empty")))));
    }

    #[test]
    fn an_apply_dry_run_lists_the_plan_and_never_writes_state() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut args = args(dir.path());
        args.dry_run = true;
        args.skip_preflight = true;
        let report = run_apply(&cli(), &args);
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        let parsed: serde_json::Value = serde_json::from_str(&report.stdout[0]).expect("json");
        assert_eq!(parsed["dry_run"], true);
        assert!(!CutoverState::exists(&dir.path().join("state")));
    }

    #[test]
    fn retired_cutover_mutations_are_gated() {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = args(dir.path());
        let mut dry = base.clone();
        dry.dry_run = true;
        let mut real = base.clone();
        real.dry_run = false;
        assert!(retired_gate(&CutoverCommand::Plan(base.clone()), false).is_none());
        assert!(retired_gate(&CutoverCommand::Preflight(base.clone()), false).is_none());
        assert!(retired_gate(&CutoverCommand::Status(base.clone()), false).is_none());
        assert!(retired_gate(&CutoverCommand::Apply(dry), false).is_none());
        let refused = retired_gate(&CutoverCommand::Apply(real.clone()), false).expect("gated");
        assert_eq!(refused.exit, EXIT_PRECONDITION);
        assert!(refused.stderr[0].contains("retired"));
        assert!(retired_gate(&CutoverCommand::Rollback(base), false).is_some());
        assert!(retired_gate(&CutoverCommand::Apply(real), true).is_none());
    }

    #[test]
    fn status_is_empty_before_a_cutover() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut args = args(dir.path());
        args.state_dir = Some(dir.path().join("state"));
        let report = run_status(&cli(), &args);
        assert_eq!(report.exit, EXIT_OK);
        let parsed: serde_json::Value = serde_json::from_str(&report.stdout[0]).expect("json");
        assert_eq!(parsed["exists"], false);
        assert_eq!(parsed["state"]["phase"], "planned");
    }

    #[test]
    fn rollback_without_a_plan_fails_precisely() {
        let dir = tempfile::tempdir().expect("tempdir");
        let args = args(dir.path());
        let report = run_rollback(&cli(), &args);
        assert_eq!(report.exit, EXIT_FAILURE);
        assert!(report
            .stderr
            .join("\n")
            .contains("no cutover plan recorded"));
    }

    #[test]
    fn the_parity_summary_matches_the_ledger_loader() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = parity_file(dir.path());
        let expected: ParitySummary = load_parity(&path).expect("parity");
        let mut args = args(dir.path());
        args.parity_ledger = Some(path);
        assert_eq!(parity_summary(&args).expect("summary"), expected);
    }
}
