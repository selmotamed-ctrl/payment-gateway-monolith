//! Cutover executor and rollback (D6).
//!
//! All remote work goes through [`CutoverTransport`], which the SSH implementation in this module
//! backs with the D1 [`crate::ssh::RemoteRunner`] (host-key pinning, sudo on stdin, hash-verified
//! uploads, timeouts). Tests use an in-memory transport, so the decision logic is exercised without
//! a network or a host.
//!
//! Safety rules enforced here:
//! - the preflight report must be green before the first host change;
//! - the release archive is uploaded in 32 MiB chunks (the runner has a 64 MiB per-upload cap),
//!   reassembled remotely and verified by SHA-256 before it is unpacked;
//! - a release is staged into `/opt/pg/releases/<id>` and never switches `/opt/pg/current` until a
//!   later ordinary `pgctl deploy` (D3) does it;
//! - units are staged without `enable`, so no second edge listener joins nginx;
//! - the TypeScript worker set is disabled (`WORKER_DISABLED`) before the route table moves and is
//!   verified through the Rust `/health.workers` view;
//! - a failing step triggers a best-effort rollback of the steps that were already applied.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::storage::render::shell_quote;

use crate::commands_ops::{resolve_credentials, CredentialFile};
use crate::cutover::preflight::{BackupProof, PreflightReport, MAX_BACKUP_AGE_SECONDS};
use crate::cutover::state::{CutoverState, StepStatus};
use crate::cutover::{
    CutoverPlan, CutoverService, CutoverStep, ReleaseIdentity, RollbackRecord, TrafficSwitch,
    CANARY_EDGE_PORT_OFFSET,
};
use crate::redact;
use crate::ssh::{CommandOutput, HostLock, KnownHosts, RemoteRunner, SshTarget};
use crate::util;

/// Upload chunk size; the D1 runner refuses a single upload above 64 MiB.
pub const ARCHIVE_CHUNK_BYTES: usize = 32 * 1024 * 1024;

/// Health probe attempts before a step fails.
pub const DEFAULT_HEALTH_ATTEMPTS: u32 = 30;

/// Delay between health probes.
pub const DEFAULT_HEALTH_DELAY: Duration = Duration::from_secs(2);

/// Result of a remote command (the executor decides what a status means).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    /// Exit status (`-1` when the server did not report one).
    pub status: i32,
    /// Standard output.
    pub stdout: String,
    /// Standard error.
    pub stderr: String,
}

impl CommandResult {
    /// True when the command exited 0.
    #[must_use]
    pub fn success(&self) -> bool {
        self.status == 0
    }

    /// Last non-empty stderr line, redacted.
    #[must_use]
    pub fn error_line(&self) -> String {
        let line = self
            .stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim();
        if line.is_empty() {
            format!("status {}", self.status)
        } else {
            redact::redact_line(line)
        }
    }
}

/// One HTTPS health probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeTarget {
    /// Hostname or IP.
    pub host: String,
    /// Port.
    pub port: u16,
    /// Path (`/health`).
    pub path: String,
    /// Present the internal client certificate (`pg-client`) for core mTLS.
    pub client_cert: bool,
}

/// Health answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthResponse {
    /// HTTP status.
    pub status: u16,
    /// Body (bounded by curl's default buffering; health bodies are small).
    pub body: String,
}

/// Side effects the cutover needs.
pub trait CutoverTransport {
    /// Run a bash script on a host (`privileged` wraps it in sudo).
    fn run(
        &mut self,
        host: &str,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<CommandResult, String>;

    /// Upload bytes to an absolute remote path with a mode.
    fn upload(&mut self, host: &str, path: &str, mode: u32, data: &[u8]) -> Result<(), String>;

    /// Probe an HTTPS endpoint from the operator (curl with the internal CA).
    fn health(&mut self, target: &ProbeTarget, timeout: Duration)
        -> Result<HealthResponse, String>;
}

/// Options for `cutover apply`/`rollback`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyOptions {
    /// Report the steps without touching a host.
    pub dry_run: bool,
    /// Accept a changed plan and an older backup proof; never bypasses parity/schema/TLS blockers.
    pub force: bool,
    /// Canary policy recorded in the plan (the plan itself already contains the canary steps).
    pub canary: bool,
    /// Roll back automatically when a step fails.
    pub auto_rollback: bool,
    /// Recent successful backup proof.
    pub backup_proof: Option<BackupProof>,
    /// Preflight report; apply refuses without a green one.
    pub preflight: Option<PreflightReport>,
    /// Current schema version (skips the remote `psql` probe).
    pub schema_current: Option<u32>,
    /// Per-command timeout.
    pub timeout: Duration,
    /// Health probe attempts.
    pub health_attempts: u32,
    /// Health probe delay.
    pub health_delay: Duration,
    /// Evaluation instant.
    pub now_unix: u64,
    /// Secrets store (`NAME=value`, mode 0600) for `LoadCredential` files.
    pub secrets: Option<PathBuf>,
    /// PKI directory (must match `config.tls.pki_dir`).
    pub pki_dir: PathBuf,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            force: false,
            canary: false,
            auto_rollback: true,
            backup_proof: None,
            preflight: None,
            schema_current: None,
            timeout: Duration::from_secs(15 * 60),
            health_attempts: DEFAULT_HEALTH_ATTEMPTS,
            health_delay: DEFAULT_HEALTH_DELAY,
            now_unix: crate::util::now_unix(),
            secrets: None,
            pki_dir: PathBuf::from("/etc/pg/pki"),
        }
    }
}

/// Everything one apply/rollback needs.
pub struct ApplyContext<'a> {
    /// Configuration the plan was rendered from.
    pub config: &'a PgctlConfig,
    /// Approved plan.
    pub plan: &'a CutoverPlan,
    /// Persisted state.
    pub state: &'a mut CutoverState,
    /// Remote/health transport.
    pub transport: &'a mut dyn CutoverTransport,
    /// Options.
    pub options: &'a ApplyOptions,
    /// State directory.
    pub state_dir: &'a Path,
    /// Staged release archive (may be absent when the release is already installed).
    pub archive: Option<&'a Path>,
}

/// Outcome of an apply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyReport {
    /// True when every step completed (or was skipped).
    pub ok: bool,
    /// Steps applied in this run.
    pub applied: Vec<String>,
    /// Steps already complete.
    pub skipped: Vec<String>,
    /// The failing step, when one failed.
    pub failed: Option<String>,
    /// Human-readable notes.
    pub messages: Vec<String>,
    /// True when the automatic rollback ran.
    pub rolled_back: bool,
}

/// Outcome of a rollback.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RollbackReport {
    /// True when every action succeeded.
    pub ok: bool,
    /// What was undone.
    pub actions: Vec<String>,
    /// First failure, when one happened.
    pub failed: Option<String>,
}

/// Apply the plan.
pub fn apply(ctx: &mut ApplyContext<'_>) -> ApplyReport {
    let mut report = ApplyReport::default();
    if !ctx.plan.is_ready() {
        report.failed = Some("plan".to_owned());
        report.messages.extend(
            ctx.plan
                .blockers
                .iter()
                .map(|blocker| format!("plan blocker {}: {}", blocker.code, blocker.message)),
        );
        return report;
    }
    let Some(preflight) = &ctx.options.preflight else {
        report.failed = Some("preflight".to_owned());
        report.messages.push(
            "apply requires a preflight report; run `pgctl cutover preflight` first".to_owned(),
        );
        return report;
    };
    if !preflight.ok {
        report.failed = Some("preflight".to_owned());
        report.messages.extend(
            preflight
                .blockers
                .iter()
                .map(|blocker| format!("preflight blocker: {blocker}")),
        );
        return report;
    }
    if ctx.options.dry_run {
        report.applied = ctx.plan.steps.iter().map(|step| step.id.clone()).collect();
        report.messages.push(format!(
            "dry run: {} step(s) would run",
            report.applied.len()
        ));
        report.ok = true;
        return report;
    }
    if let Err(error) = ctx
        .state
        .adopt_plan(ctx.plan, ctx.options.now_unix, ctx.options.force)
    {
        report.failed = Some("plan".to_owned());
        report.messages.push(error);
        return report;
    }
    ctx.state.preflight = Some(preflight.clone());
    ctx.state.dry_run = false;
    ctx.state.phase = crate::cutover::state::CutoverPhase::Applying;
    ctx.state
        .event("apply", "cutover apply started", ctx.options.now_unix);
    if let Err(error) = ctx.state.save(ctx.state_dir) {
        report.failed = Some("state".to_owned());
        report.messages.push(error);
        return report;
    }

    let plan = ctx.plan.clone();
    for step in &plan.steps {
        match ctx.state.step_status(&step.id) {
            StepStatus::Done | StepStatus::Skipped => {
                report.skipped.push(step.id.clone());
                continue;
            }
            StepStatus::Pending | StepStatus::Running | StepStatus::Failed => {}
        }
        if step.manual {
            ctx.state
                .skip_step(&step.id, ctx.options.now_unix, "manual step");
            report.skipped.push(step.id.clone());
            let _ = ctx.state.save(ctx.state_dir);
            continue;
        }
        ctx.state.begin_step(&step.id, ctx.options.now_unix);
        let _ = ctx.state.save(ctx.state_dir);
        match execute_step(&plan, step, ctx) {
            Ok(note) => {
                ctx.state
                    .complete_step(&step.id, ctx.options.now_unix, note.clone());
                let _ = ctx.state.save(ctx.state_dir);
                report.applied.push(step.id.clone());
                report.messages.push(format!("{}: {note}", step.id));
            }
            Err(error) => {
                ctx.state
                    .fail_step(&step.id, ctx.options.now_unix, error.clone());
                let _ = ctx.state.save(ctx.state_dir);
                report.failed = Some(step.id.clone());
                report.messages.push(format!("{} failed: {error}", step.id));
                if ctx.options.auto_rollback {
                    let rollback = rollback(ctx);
                    report.rolled_back = !rollback.actions.is_empty();
                    report.messages.extend(
                        rollback
                            .actions
                            .into_iter()
                            .map(|action| format!("rollback: {action}")),
                    );
                    if let Some(failed) = rollback.failed {
                        report.messages.push(format!("rollback problem: {failed}"));
                    }
                } else {
                    ctx.state.mark_failed(ctx.options.now_unix, error);
                    let _ = ctx.state.save(ctx.state_dir);
                }
                return report;
            }
        }
    }
    ctx.state.mark_live(ctx.options.now_unix);
    let _ = ctx.state.save(ctx.state_dir);
    report.ok = true;
    report
        .messages
        .push("cutover live: traffic is served by the Rust release".to_owned());
    report
}

/// Roll back to the TypeScript stack. Idempotent: a second call reports nothing to do.
pub fn rollback(ctx: &mut ApplyContext<'_>) -> RollbackReport {
    let mut report = RollbackReport::default();
    let plan = ctx.state.plan.clone().unwrap_or_else(|| ctx.plan.clone());
    if ctx.state.phase == crate::cutover::state::CutoverPhase::RolledBack {
        report.ok = true;
        report
            .actions
            .push("already rolled back; nothing to do".to_owned());
        return report;
    }
    if ctx.options.dry_run {
        report.ok = true;
        report
            .actions
            .push("dry run: would restore the TypeScript route table and worker set".to_owned());
        return report;
    }
    ctx.state.phase = crate::cutover::state::CutoverPhase::RollingBack;
    ctx.state
        .event("rollback", "cutover rollback started", ctx.options.now_unix);
    let _ = ctx.state.save(ctx.state_dir);

    let mut problems = Vec::new();

    // 1. Traffic back to TypeScript before anything is stopped.
    if let TrafficSwitch::RouteTable { targets, .. } = &plan.switch {
        let switched = plan
            .steps
            .iter()
            .any(|step| step.id.starts_with("switch-batch-") && attempted(ctx.state, &step.id));
        if switched {
            let content = {
                let desired = pg_deploy_plan::plan(ctx.config);
                crate::cutover::plan::render_route_table(
                    ctx.config,
                    &desired,
                    crate::cutover::plan::RouteTarget::Ts,
                )
            };
            match content {
                Ok(content) => {
                    for target in targets {
                        if let Err(error) = ctx.transport.upload(
                            &target.host,
                            &target.path,
                            0o644,
                            content.as_bytes(),
                        ) {
                            problems.push(format!("{}: {error}", target.host));
                            continue;
                        }
                        let script = format!(
                            "systemctl reload {} || systemctl restart {}",
                            shell_quote(&target.unit),
                            shell_quote(&target.unit)
                        );
                        if let Err(error) = run_ok(
                            ctx.transport,
                            &target.host,
                            &script,
                            true,
                            ctx.options.timeout,
                        ) {
                            problems.push(format!("{}: {error}", target.host));
                        }
                    }
                    report.actions.push(
                        "restored the TypeScript route table on every switched edge".to_owned(),
                    );
                }
                Err(error) => problems.push(format!("route table: {error}")),
            }
        }
    }

    // 2. TypeScript workers back on. Retired TS-only branch: reachable only through the gated
    //    historical replay (`PGCTL_ALLOW_RETIRED_CUTOVER=1`); `ts_cores` is empty for Rust-only
    //    deployments, so this loop is a no-op there.
    if attempted(ctx.state, "worker-handover") {
        let script = format!(
            "env WORKER_DISABLED= pm2 restart {} --update-env",
            shell_quote(&plan.ts_pm2_name)
        );
        for core in &plan.ts_cores {
            match run_ok(
                ctx.transport,
                &core.host,
                &script,
                false,
                ctx.options.timeout,
            ) {
                Ok(_) => report
                    .actions
                    .push(format!("re-enabled TypeScript workers on {}", core.host)),
                Err(error) => problems.push(format!("{}: {error}", core.host)),
            }
        }
    }

    // 3. Canary edge processes.
    let mut canary_units = Vec::new();
    for edge in &plan.canary_edges {
        canary_units.push(format!("pg-cutover-{}", edge.service));
    }
    if !canary_units.is_empty() {
        for unit in &canary_units {
            let mut hosts: Vec<String> = plan
                .canary_edges
                .iter()
                .filter(|edge| format!("pg-cutover-{}", edge.service) == *unit)
                .map(|edge| edge.host.clone())
                .collect();
            hosts.dedup();
            for host in hosts {
                let script = format!(
                    "systemctl stop {} 2>/dev/null || true; systemctl reset-failed {} 2>/dev/null || true",
                    shell_quote(unit),
                    shell_quote(unit)
                );
                if let Err(error) = run_ok(ctx.transport, &host, &script, true, ctx.options.timeout)
                {
                    problems.push(format!("{host}: {error}"));
                }
            }
        }
        report
            .actions
            .push("stopped the canary edge units".to_owned());
    }

    // 4. Rust core stops; the release stays installed for the rollback window.
    if attempted(ctx.state, "start-core-canary") {
        for core in &plan.core_services {
            let script = format!(
                "systemctl stop {} 2>/dev/null || true",
                shell_quote(&core.unit)
            );
            match run_ok(
                ctx.transport,
                &core.host,
                &script,
                true,
                ctx.options.timeout,
            ) {
                Ok(_) => report.actions.push(format!(
                    "stopped {} on {} (release kept installed)",
                    core.service, core.host
                )),
                Err(error) => problems.push(format!("{}: {error}", core.host)),
            }
        }
    }

    // 5. Confirm the TypeScript core answers again.
    for core in &plan.ts_cores {
        let target = ProbeTarget {
            host: host_address(ctx.config, &core.host),
            port: core.port,
            path: "/health".to_owned(),
            client_cert: true,
        };
        match health_ok(ctx.transport, &target, ctx.options) {
            Ok(_) => report
                .actions
                .push(format!("TypeScript core healthy on :{}", core.port)),
            Err(error) => problems.push(format!("TypeScript core: {error}")),
        }
    }

    report.ok = problems.is_empty();
    if let Some(first) = problems.first() {
        report.failed = Some(first.clone());
        report.actions.extend(problems);
    }
    ctx.state.mark_rolled_back(RollbackRecord {
        at_unix: ctx.options.now_unix,
        ok: report.ok,
        notes: report.actions.clone(),
    });
    let _ = ctx.state.save(ctx.state_dir);
    report
}

fn execute_step(
    plan: &CutoverPlan,
    step: &CutoverStep,
    ctx: &mut ApplyContext<'_>,
) -> Result<String, String> {
    match step.id.as_str() {
        "preflight" => Ok("preflight passed".to_owned()),
        "backup-pre-cutover" => check_backup(plan, ctx.options),
        "schema-gate" => check_schema(plan, ctx),
        "stage-release" => stage_release(plan, ctx),
        "stage-units" => stage_units(plan, ctx),
        "start-core-canary" => start_cores(plan, ctx),
        "verify-canary" => verify_canary(plan, ctx),
        "worker-handover" => handover_workers(plan, ctx),
        "verify-live" => verify_live(plan, ctx),
        "mark-live" => {
            ctx.state.mark_live(ctx.options.now_unix);
            Ok("marked live".to_owned())
        }
        id if id.starts_with("start-edge-canary-") => {
            let service = id.trim_start_matches("start-edge-canary-");
            start_canary_edge(plan, service, ctx)
        }
        id if id.starts_with("switch-batch-") => switch_batch(plan, step, ctx),
        id if id.starts_with("verify-batch-") => verify_batch(plan, step, ctx),
        other => Err(format!("unknown step '{other}'")),
    }
}

fn check_backup(plan: &CutoverPlan, options: &ApplyOptions) -> Result<String, String> {
    let Some(proof) = &options.backup_proof else {
        return Err(
            "no backup proof: save the daemon's completed run as JSON and pass --backup-proof <PATH>"
                .to_owned(),
        );
    };
    if !proof.ok {
        return Err(format!("backup run {} did not pass", proof.run_id));
    }
    let age = proof.age_seconds(options.now_unix);
    if age > MAX_BACKUP_AGE_SECONDS && !options.force {
        return Err(format!(
            "backup run {} is {age} s old (limit {MAX_BACKUP_AGE_SECONDS} s); take a fresh backup or pass --force",
            proof.run_id
        ));
    }
    if let (Some(schema), Some((min, max))) = (
        proof.schema_version,
        plan.release.schema_range(None, None).bounds(),
    ) {
        if schema < min || schema > max {
            return Err(format!(
                "backup run {} was taken at schema {schema}, outside {min}..={max}",
                proof.run_id
            ));
        }
    }
    Ok(format!(
        "backup {} accepted ({age} s old, {})",
        proof.run_id,
        if proof.kind.is_empty() {
            "kind unknown"
        } else {
            &proof.kind
        }
    ))
}

fn check_schema(plan: &CutoverPlan, ctx: &mut ApplyContext<'_>) -> Result<String, String> {
    let current = match ctx.options.schema_current {
        Some(current) => current,
        None => read_schema(ctx)?,
    };
    let range = plan.release.schema_range(None, None);
    if let Some((min, max)) = range.bounds() {
        if current < min || current > max {
            return Err(format!(
                "database schema {current} is outside the release range {min}..={max}; migrations are never rolled back"
            ));
        }
        Ok(format!("schema {current} is inside {min}..={max}"))
    } else {
        Ok(format!(
            "schema {current} read; the release declares no range (set --schema-min/--schema-max to enforce one)"
        ))
    }
}

fn read_schema(ctx: &mut ApplyContext<'_>) -> Result<u32, String> {
    let host = ctx
        .config
        .database
        .host
        .clone()
        .or_else(|| {
            ctx.config
                .hosts
                .iter()
                .find(|host| {
                    host.roles.iter().any(|role| {
                        matches!(
                            role,
                            pg_deploy_config::Role::PgPrimary
                                | pg_deploy_config::Role::Db
                                | pg_deploy_config::Role::AuditDb
                                | pg_deploy_config::Role::LogDb
                        )
                    })
                })
                .map(|host| host.peer_address().to_owned())
        })
        .ok_or_else(|| {
            "database.host is not configured; pass --current-schema <N> instead".to_owned()
        })?;
    let database = ctx.config.database.name.clone();
    let sql = "select version from schema_versions where id = 1";
    let script = format!(
        "sudo -u postgres psql -X -q -t -A -v ON_ERROR_STOP=1 -d {} -c {}",
        shell_quote(&database),
        shell_quote(sql)
    );
    let result = ctx
        .transport
        .run(&host, &script, true, ctx.options.timeout)?;
    if !result.success() {
        return Err(format!(
            "schema query on {host} failed: {}",
            result.error_line()
        ));
    }
    result
        .stdout
        .lines()
        .find_map(|line| line.trim().parse::<u32>().ok())
        .ok_or_else(|| format!("schema query on {host} returned no version"))
}

fn stage_release(plan: &CutoverPlan, ctx: &mut ApplyContext<'_>) -> Result<String, String> {
    let directory = plan.release_directory();
    let mut staged = 0usize;
    for host in plan.stage_hosts() {
        let marker = format!("{directory}/.pgctl-complete");
        let check = ctx.transport.run(
            &host,
            &format!("test -f {}", shell_quote(&marker)),
            false,
            ctx.options.timeout,
        )?;
        if check.success() {
            continue;
        }
        if let Some(archive) = ctx.archive {
            upload_archive(ctx.transport, &host, archive, &plan.release.release_id)?;
            let remote = format!("/tmp/pg-release-{}.tar.zst", plan.release.release_id);
            let digest = util::sha256_file(archive).map_err(|error| error.to_string())?;
            let script = format!(
                "set -euo pipefail\n\
                 install -d -m 0755 {directory}\n\
                 tar --zstd -xf {remote} -C {directory}\n\
                 test -x {directory}/bin/core-rs\n\
                 printf '%s\\n' {digest} > {marker}\n\
                 rm -f {remote}",
                directory = shell_quote(&directory),
                remote = shell_quote(&remote),
                digest = shell_quote(&digest),
                marker = shell_quote(&marker),
            );
            run_ok(ctx.transport, &host, &script, true, ctx.options.timeout)?;
            staged += 1;
        } else {
            let script = format!(
                "set -euo pipefail\n\
                 test -x {directory}/bin/core-rs\n\
                 printf '%s\\n' preinstalled > {marker}",
                directory = shell_quote(&directory),
                marker = shell_quote(&marker),
            );
            run_ok(ctx.transport, &host, &script, true, ctx.options.timeout)?;
            staged += 1;
        }
    }
    Ok(format!(
        "release {} staged on {staged} host(s) at {directory}",
        plan.release.release_id
    ))
}

fn upload_archive(
    transport: &mut dyn CutoverTransport,
    host: &str,
    archive: &Path,
    release_id: &str,
) -> Result<(), String> {
    let mut file =
        std::fs::File::open(archive).map_err(|error| format!("{}: {error}", archive.display()))?;
    let mut parts = Vec::new();
    let mut buffer = vec![0u8; ARCHIVE_CHUNK_BYTES];
    let mut index = 0usize;
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("{}: {error}", archive.display()))?;
        if read == 0 {
            break;
        }
        let part = format!("/tmp/pg-release-{release_id}.part-{index:04}");
        transport.upload(host, &part, 0o600, &buffer[..read])?;
        parts.push(part);
        index = index.saturating_add(1);
    }
    if parts.is_empty() {
        return Err(format!("{} is empty", archive.display()));
    }
    let remote = format!("/tmp/pg-release-{release_id}.tar.zst");
    let digest = util::sha256_file(archive).map_err(|error| error.to_string())?;
    let cat = parts
        .iter()
        .map(|part| shell_quote(part))
        .collect::<Vec<_>>()
        .join(" ");
    let script = format!(
        "set -euo pipefail\n\
         cat {cat} > {remote}\n\
         test \"$(sha256sum {remote} | cut -d' ' -f1)\" = {digest}\n\
         rm -f {cat}",
        remote = shell_quote(&remote),
        digest = shell_quote(&digest),
    );
    run_ok(
        transport,
        host,
        &script,
        false,
        Duration::from_secs(10 * 60),
    )
    .map(|_| ())
}

fn stage_units(plan: &CutoverPlan, ctx: &mut ApplyContext<'_>) -> Result<String, String> {
    let services: Vec<&CutoverService> = plan.rust_services();
    for service in &services {
        let credentials =
            resolve_credentials(ctx.config, &service.service, ctx.options.secrets.as_deref())?;
        let service_dir = format!("/etc/pg/{}", service.service);
        let credentials_dir = format!("/etc/pg/credentials/{}", service.service);
        let mut script = format!(
            "set -euo pipefail\ninstall -d -m 0750 {service_dir}\ninstall -d -m 0700 {credentials_dir}\n",
            service_dir = shell_quote(&service_dir),
            credentials_dir = shell_quote(&credentials_dir),
        );
        if let Some(writable) = pg_deploy_plan::writable_path(&service.service) {
            script.push_str(&format!("install -d -m 0750 {}\n", shell_quote(writable)));
        }
        run_ok(
            ctx.transport,
            &service.host,
            &script,
            true,
            ctx.options.timeout,
        )?;
        let unit_path = format!("/etc/systemd/system/{}.service", service.unit);
        ctx.transport.upload(
            &service.host,
            &unit_path,
            0o644,
            service.unit_content.as_bytes(),
        )?;
        for credential in &credentials {
            upload_credential(ctx.transport, &service.host, &service.service, credential)?;
        }
        if !credentials.is_empty() {
            run_ok(
                ctx.transport,
                &service.host,
                &credential_check_script(&service.service, &credentials),
                true,
                ctx.options.timeout,
            )?;
        }
        let verify = format!(
            "systemctl daemon-reload && systemctl cat {} >/dev/null",
            shell_quote(&service.unit)
        );
        run_ok(
            ctx.transport,
            &service.host,
            &verify,
            true,
            ctx.options.timeout,
        )?;
    }
    Ok(format!(
        "staged {} unit(s) and their credentials (nothing enabled)",
        services.len()
    ))
}

fn upload_credential(
    transport: &mut dyn CutoverTransport,
    host: &str,
    service: &str,
    credential: &CredentialFile,
) -> Result<(), String> {
    let path = format!("/etc/pg/credentials/{service}/{}", credential.name);
    transport.upload(host, &path, credential.mode, &credential.data)
}

fn credential_check_script(service: &str, credentials: &[CredentialFile]) -> String {
    let mut script = String::from("set -euo pipefail\n");
    for credential in credentials {
        let path = format!("/etc/pg/credentials/{service}/{}", credential.name);
        script.push_str("test -s ");
        script.push_str(&shell_quote(&path));
        script.push('\n');
        script.push_str("test \"$(stat -c '%U:%a' ");
        script.push_str(&shell_quote(&path));
        script.push_str(")\" = \"root:");
        script.push_str(&format!("{:o}", credential.mode));
        script.push_str("\"\n");
    }
    script
}

fn start_cores(plan: &CutoverPlan, ctx: &mut ApplyContext<'_>) -> Result<String, String> {
    for core in &plan.core_services {
        run_ok(
            ctx.transport,
            &core.host,
            &format!("systemctl start {}", shell_quote(&core.unit)),
            true,
            ctx.options.timeout,
        )?;
        let target = ProbeTarget {
            host: host_address(ctx.config, &core.host),
            port: core.port,
            path: "/health".to_owned(),
            client_cert: true,
        };
        wait_health(ctx.transport, &target, ctx.options)?;
        verify_release(&target, ctx.transport, ctx.options, &plan.release)?;
    }
    Ok(format!(
        "Rust core started on {} service(s)",
        plan.core_services.len()
    ))
}

fn start_canary_edge(
    plan: &CutoverPlan,
    service: &str,
    ctx: &mut ApplyContext<'_>,
) -> Result<String, String> {
    let Some(edge) = plan
        .canary_edges
        .iter()
        .find(|edge| edge.service == service)
    else {
        return Err(format!("no canary edge '{service}' in the plan"));
    };
    if edge.core_urls.is_empty() {
        return Err(format!("{} has no Rust core URL", edge.service));
    }
    let unit = format!("pg-cutover-{}", edge.service);
    let script = format!(
        "set -euo pipefail\n\
         systemctl stop {unit} 2>/dev/null || true\n\
         systemctl reset-failed {unit} 2>/dev/null || true\n\
         systemd-run --unit={unit} --collect --property=Type=simple --property=Restart=no \
         --property=EnvironmentFile=/etc/pg/{service}/config.env \
         --setenv=PORT={port} --setenv=CORE_BACK_URLS={urls} \
         {directory}/bin/{binary} serve",
        unit = shell_quote(&unit),
        service = shell_quote(&edge.service),
        port = edge.side_port,
        urls = shell_quote(&edge.core_urls.join(",")),
        directory = shell_quote(&plan.release_directory()),
        binary = shell_quote(&edge.binary),
    );
    run_ok(
        ctx.transport,
        &edge.host,
        &script,
        true,
        ctx.options.timeout,
    )?;
    let target = ProbeTarget {
        host: host_address(ctx.config, &edge.host),
        port: edge.side_port,
        path: "/health".to_owned(),
        client_cert: false,
    };
    wait_health(ctx.transport, &target, ctx.options)?;
    Ok(format!(
        "canary {} healthy on :{} (production :{} untouched)",
        edge.service, edge.side_port, edge.production_port
    ))
}

fn verify_canary(plan: &CutoverPlan, ctx: &mut ApplyContext<'_>) -> Result<String, String> {
    for core in &plan.core_services {
        let target = ProbeTarget {
            host: host_address(ctx.config, &core.host),
            port: core.port,
            path: "/health".to_owned(),
            client_cert: true,
        };
        let response = wait_health(ctx.transport, &target, ctx.options)?;
        verify_release(&target, ctx.transport, ctx.options, &plan.release)?;
        for worker in &plan.workers {
            if !response.body.contains(worker.as_str()) {
                return Err(format!(
                    "worker {worker} is not visible in {} /health",
                    core.service
                ));
            }
        }
    }
    for edge in &plan.canary_edges {
        let target = ProbeTarget {
            host: host_address(ctx.config, &edge.host),
            port: edge.side_port,
            path: "/health".to_owned(),
            client_cert: false,
        };
        health_ok(ctx.transport, &target, ctx.options)?;
    }
    // The canary proved the binary; keep production listeners untouched.
    for edge in &plan.canary_edges {
        let unit = format!("pg-cutover-{}", edge.service);
        let script = format!("systemctl stop {} 2>/dev/null || true", shell_quote(&unit));
        run_ok(
            ctx.transport,
            &edge.host,
            &script,
            true,
            ctx.options.timeout,
        )?;
    }
    Ok("canary core and edges healthy; canary edge units stopped".to_owned())
}

/// Retired TS-only step: disables the PM2 TypeScript worker set. Only reachable through the gated
/// historical cutover replay; a Rust-only plan has no `ts_cores` and returns after the loop.
fn handover_workers(plan: &CutoverPlan, ctx: &mut ApplyContext<'_>) -> Result<String, String> {
    if plan.workers.is_empty() {
        return Ok("no workers configured; advisory-lock overlap covers the handover".to_owned());
    }
    let disabled = plan.workers.join(",");
    for core in &plan.ts_cores {
        let script = format!(
            "env WORKER_DISABLED={} pm2 restart {} --update-env",
            shell_quote(&disabled),
            shell_quote(&plan.ts_pm2_name)
        );
        run_ok(
            ctx.transport,
            &core.host,
            &script,
            false,
            ctx.options.timeout,
        )
        .map_err(|error| {
            format!(
                "cannot disable TypeScript workers on {}: {error} (PM2 name {})",
                core.host, plan.ts_pm2_name
            )
        })?;
        let target = ProbeTarget {
            host: host_address(ctx.config, &core.host),
            port: core.port,
            path: "/health".to_owned(),
            client_cert: true,
        };
        health_ok(ctx.transport, &target, ctx.options)?;
    }
    Ok(format!(
        "TypeScript WORKER_DISABLED={disabled} applied; Rust /health lists the workers"
    ))
}

fn switch_batch(
    plan: &CutoverPlan,
    step: &CutoverStep,
    ctx: &mut ApplyContext<'_>,
) -> Result<String, String> {
    let TrafficSwitch::RouteTable { content, targets } = &plan.switch else {
        return Err("the plan has no route-table switch (DEV-033: Rust edges required)".to_owned());
    };
    let selected: Vec<&crate::cutover::plan::SwitchTarget> = targets
        .iter()
        .filter(|target| step.hosts.iter().any(|host| host == &target.host))
        .collect();
    if selected.is_empty() {
        return Err(format!("{} names no planned edge host", step.id));
    }
    for target in &selected {
        ctx.transport
            .upload(&target.host, &target.path, 0o644, content.as_bytes())
            .map_err(|error| format!("{}: {error}", target.host))?;
        let script = format!(
            "systemctl reload {} || systemctl restart {}",
            shell_quote(&target.unit),
            shell_quote(&target.unit)
        );
        run_ok(
            ctx.transport,
            &target.host,
            &script,
            true,
            ctx.options.timeout,
        )?;
        let probe = ProbeTarget {
            host: host_address(ctx.config, &target.host),
            port: target.port,
            path: "/health".to_owned(),
            client_cert: false,
        };
        wait_health(ctx.transport, &probe, ctx.options)?;
    }
    Ok(format!(
        "switched {} edge(s) to the Rust pool",
        selected.len()
    ))
}

fn verify_batch(
    plan: &CutoverPlan,
    step: &CutoverStep,
    ctx: &mut ApplyContext<'_>,
) -> Result<String, String> {
    for target in match &plan.switch {
        TrafficSwitch::RouteTable { targets, .. } => targets,
        TrafficSwitch::Unsupported { .. } => return Err("no route-table switch".to_owned()),
    } {
        if !step.hosts.iter().any(|host| host == &target.host) {
            continue;
        }
        let probe = ProbeTarget {
            host: host_address(ctx.config, &target.host),
            port: target.port,
            path: "/health".to_owned(),
            client_cert: false,
        };
        health_ok(ctx.transport, &probe, ctx.options)?;
    }
    for core in &plan.core_services {
        let probe = ProbeTarget {
            host: host_address(ctx.config, &core.host),
            port: core.port,
            path: "/health".to_owned(),
            client_cert: true,
        };
        health_ok(ctx.transport, &probe, ctx.options)?;
    }
    Ok(format!("{} edge(s) verified", step.hosts.len()))
}

fn verify_live(plan: &CutoverPlan, ctx: &mut ApplyContext<'_>) -> Result<String, String> {
    for core in &plan.core_services {
        let target = ProbeTarget {
            host: host_address(ctx.config, &core.host),
            port: core.port,
            path: "/health".to_owned(),
            client_cert: true,
        };
        let response = wait_health(ctx.transport, &target, ctx.options)?;
        verify_release(&target, ctx.transport, ctx.options, &plan.release)?;
        for worker in &plan.workers {
            if !response.body.contains(worker.as_str()) {
                return Err(format!(
                    "worker {worker} is not visible in {} /health after the switch",
                    core.service
                ));
            }
        }
    }
    for edge in &plan.edge_services {
        let target = ProbeTarget {
            host: host_address(ctx.config, &edge.host),
            port: edge.port,
            path: "/health".to_owned(),
            client_cert: false,
        };
        health_ok(ctx.transport, &target, ctx.options)?;
    }
    for probe in &plan.public_probes {
        let target = ProbeTarget {
            host: probe.host.clone(),
            port: 443,
            path: probe.path.clone(),
            client_cert: false,
        };
        let response = ctx.transport.health(&target, ctx.options.timeout)?;
        if !(200..400).contains(&response.status) {
            return Err(format!(
                "public vhost {} answered HTTP {}",
                probe.host, response.status
            ));
        }
    }
    let schema = ctx
        .options
        .schema_current
        .map(Ok)
        .unwrap_or_else(|| read_schema(ctx))?;
    let range = plan.release.schema_range(None, None);
    if let Some(accepted) = range.accepts(schema) {
        if !accepted {
            return Err(format!(
                "schema moved to {schema} during the cutover (range {:?})",
                range.bounds()
            ));
        }
    }
    Ok(format!(
        "{} core, {} edge and {} public endpoint(s) verified; schema {schema} unchanged",
        plan.core_services.len(),
        plan.edge_services.len(),
        plan.public_probes.len()
    ))
}

fn health_ok(
    transport: &mut dyn CutoverTransport,
    target: &ProbeTarget,
    options: &ApplyOptions,
) -> Result<HealthResponse, String> {
    let response = transport.health(target, options.timeout)?;
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "{}:{} answered HTTP {}",
            target.host, target.port, response.status
        ));
    }
    Ok(response)
}

fn wait_health(
    transport: &mut dyn CutoverTransport,
    target: &ProbeTarget,
    options: &ApplyOptions,
) -> Result<HealthResponse, String> {
    let attempts = options.health_attempts.max(1);
    let mut last = String::new();
    for attempt in 0..attempts {
        match health_ok(transport, target, options) {
            Ok(response) => {
                if health_body_ok(&response.body) {
                    return Ok(response);
                }
                last = format!("{}:{} reports an unhealthy body", target.host, target.port);
            }
            Err(error) => last = error,
        }
        if attempt + 1 < attempts {
            std::thread::sleep(options.health_delay);
        }
    }
    Err(last)
}

fn health_body_ok(body: &str) -> bool {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(status) = value.get("status").and_then(serde_json::Value::as_str) {
            return !status.eq_ignore_ascii_case("degraded")
                && !status.eq_ignore_ascii_case("down");
        }
        if let Some(message) = value.get("msg").and_then(serde_json::Value::as_str) {
            return message.eq_ignore_ascii_case("ok");
        }
    }
    !body.trim().is_empty()
}

fn verify_release(
    target: &ProbeTarget,
    transport: &mut dyn CutoverTransport,
    options: &ApplyOptions,
    release: &ReleaseIdentity,
) -> Result<(), String> {
    let response = transport.health(target, options.timeout)?;
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&response.body) {
        let seen = value
            .get("release")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                value
                    .get("release")
                    .and_then(|release| release.get("version"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            });
        if let Some(seen) = seen {
            if !seen.is_empty() && seen != release.version {
                return Err(format!(
                    "{}:{} reports release {seen}, expected {}",
                    target.host, target.port, release.version
                ));
            }
        }
    }
    Ok(())
}

fn run_ok(
    transport: &mut dyn CutoverTransport,
    host: &str,
    script: &str,
    privileged: bool,
    timeout: Duration,
) -> Result<String, String> {
    let result = transport.run(host, script, privileged, timeout)?;
    if result.success() {
        Ok(result.stdout.trim().to_owned())
    } else {
        Err(format!("{host}: {}", result.error_line()))
    }
}

fn host_address(config: &PgctlConfig, name: &str) -> String {
    config
        .hosts
        .iter()
        .find(|host| host.name == name)
        .map(|host| host.peer_address().to_owned())
        .unwrap_or_else(|| name.to_owned())
}

/// True when a step changed (or may have changed) the world: done, running or failed.
fn attempted(state: &CutoverState, id: &str) -> bool {
    matches!(
        state.step_status(id),
        StepStatus::Done | StepStatus::Running | StepStatus::Failed
    )
}

/// SSH-backed transport used by the command layer.
type RunnerSlot = (RemoteRunner, HostLock);

pub struct SshTransport<'a> {
    config: &'a PgctlConfig,
    known_hosts: &'a Path,
    state_dir: &'a Path,
    sudo_password: Option<String>,
    runners: BTreeMap<String, RunnerSlot>,
    pki_dir: PathBuf,
}

impl<'a> SshTransport<'a> {
    /// Build the transport. Runners connect lazily, once per host.
    #[must_use]
    pub fn new(
        config: &'a PgctlConfig,
        known_hosts: &'a Path,
        state_dir: &'a Path,
        sudo_password: Option<String>,
        pki_dir: PathBuf,
    ) -> Self {
        Self {
            config,
            known_hosts,
            state_dir,
            sudo_password,
            runners: BTreeMap::new(),
            pki_dir,
        }
    }

    fn runner(&mut self, host: &str) -> Result<&mut RemoteRunner, String> {
        if !self.runners.contains_key(host) {
            let target = self
                .config
                .hosts
                .iter()
                .find(|candidate| candidate.name == host)
                .map(SshTarget::from_host)
                .ok_or_else(|| format!("host '{host}' is not in hosts[]"))?;
            let lock =
                HostLock::acquire(self.state_dir, host).map_err(|error| error.to_string())?;
            let known = KnownHosts::load(self.known_hosts).map_err(|error| error.to_string())?;
            let runner = RemoteRunner::connect(&target, &known, self.sudo_password.clone(), false)
                .map_err(|error| error.to_string())?;
            self.runners.insert(host.to_owned(), (runner, lock));
        }
        self.runners
            .get_mut(host)
            .map(|(runner, _lock)| runner)
            .ok_or_else(|| format!("host '{host}' is not connected"))
    }
}

impl CutoverTransport for SshTransport<'_> {
    fn run(
        &mut self,
        host: &str,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<CommandResult, String> {
        let runner = self.runner(host)?;
        let output: CommandOutput = if privileged {
            runner.run_privileged(script, timeout)
        } else {
            runner.run_script(script, timeout)
        }
        .map_err(|error| error.to_string())?;
        Ok(CommandResult {
            status: output.status,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    fn upload(&mut self, host: &str, path: &str, mode: u32, data: &[u8]) -> Result<(), String> {
        self.runner(host)?
            .upload(path, mode, data)
            .map_err(|error| error.to_string())
    }

    fn health(
        &mut self,
        target: &ProbeTarget,
        timeout: Duration,
    ) -> Result<HealthResponse, String> {
        let ca = self.pki_dir.join("internal-ca.crt");
        let mut command = Command::new("curl");
        command
            .arg("-sS")
            .arg("--max-time")
            .arg(timeout.as_secs().max(1).to_string())
            .arg("-o")
            .arg("-")
            .arg("-w")
            .arg("\n%{http_code}");
        // Core and edge listeners use the internal CA; public vhosts (443) use the system trust
        // store, so the internal `--cacert` must not be forced on them.
        if target.client_cert || target.port != 443 {
            command.arg("--cacert").arg(&ca);
        }
        if target.client_cert {
            command
                .arg("--cert")
                .arg(self.pki_dir.join("pg-client.crt"))
                .arg("--key")
                .arg(self.pki_dir.join("pg-client.key"));
        }
        command.arg(format!(
            "https://{}:{}{}",
            target.host, target.port, target.path
        ));
        let output = command.output().map_err(|error| format!("curl: {error}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "{}:{}: {}",
                target.host,
                target.port,
                redact::redact_line(stderr.trim())
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut lines: Vec<&str> = text.lines().collect();
        let status = lines
            .pop()
            .and_then(|line| line.trim().parse::<u16>().ok())
            .unwrap_or(0);
        Ok(HealthResponse {
            status,
            body: lines.join("\n"),
        })
    }
}

impl Drop for SshTransport<'_> {
    fn drop(&mut self) {
        for (runner, _lock) in self.runners.values_mut() {
            let _ = runner.close();
        }
    }
}

/// Clears the stored route table when a release is removed (kept for D7).
#[must_use]
pub fn route_table_path(service: &str) -> String {
    format!("/etc/pg/{service}/route-table.json")
}

/// Side port helper used by the canary edge step (kept public for tests and reports).
#[must_use]
pub fn canary_port(base: u16) -> u16 {
    base.checked_add(CANARY_EDGE_PORT_OFFSET).unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutover::preflight::{PreflightFacts, PreflightReport};
    use crate::cutover::state::CutoverPhase;
    use crate::cutover::{build_plan, PlanOptions, ReleaseIdentity};
    use pg_deploy_config::{Environment, Host, ImplKind, PgctlConfig, Role};
    use std::collections::BTreeSet;

    fn host(name: &str, role: Role, ip: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: ip.to_owned(),
            roles: vec![role],
            private_ip: ip.to_owned(),
            ..Host::default()
        }
    }

    fn config(pki: &Path) -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("core-1", Role::Core, "10.0.0.11"),
            host("admin-1", Role::Admin, "10.0.0.30"),
            host("merchant-1", Role::Merchant, "10.0.0.40"),
            host("checkout-1", Role::Checkout, "10.0.0.50"),
        ];
        config.services.core.implementation = ImplKind::Both;
        config.services.edges.implementation = ImplKind::Rs;
        config.services.core.workers = vec!["OutboxRelayWorker".to_owned()];
        config.tls.pki_dir = pki.display().to_string();
        config
            .extra
            .insert("CUTOVER_TS_PM2".to_owned(), "pg-core-back".to_owned());
        config
    }

    fn release() -> ReleaseIdentity {
        ReleaseIdentity::new("1", "abc", None, None)
    }

    fn parity() -> crate::cutover::ParitySummary {
        crate::cutover::ParitySummary {
            source: "status.json".to_owned(),
            total: 10,
            live_rs: 0,
            ported: 10,
            scaffold: 0,
            deferred: 0,
            todo: 0,
        }
    }

    fn pki(dir: &Path) -> PathBuf {
        std::fs::create_dir_all(dir).expect("pki");
        for name in [
            "internal-ca.crt",
            "core-back.crt",
            "core-back.key",
            "admin-back-client.crt",
            "admin-back-client.key",
            "merchant-back-client.crt",
            "merchant-back-client.key",
            "checkout-back-client.crt",
            "checkout-back-client.key",
            "pg-client.crt",
            "pg-client.key",
            "crl.pem",
        ] {
            std::fs::write(dir.join(name), "fixture").expect("pki file");
        }
        dir.to_path_buf()
    }

    fn secrets_file(dir: &Path) -> PathBuf {
        let path = dir.join("secrets.env");
        // Fake Rails is mandatory in every deployment, so its required credentials are present
        // in the fixture store alongside the core key.
        let webhook_key = pg_deploy_config::encode_fake_rails_webhook_rsa_key(
            &pg_deploy_config::generate_fake_rails_webhook_rsa_key_pem().expect("webhook key"),
        );
        let body = format!(
            "KMS_MASTER_KEY=fixture-key\n\
             FAKE_RAILS_ADMIN_PASSWORD=T7!qZ2#vL9@wR4$xK8&mN3\n\
             FAKE_RAILS_JWT_SECRET=f3a8c2e19d7b6504a1e8c3f72b9d605e\n\
             FAKE_RAILS_SEEDER_TOKEN=7b3e9d1c6a4f80e25d9c2b7a1f603e84\n\
             FAKE_RAILS_CONTROL_TOKEN=c4f8e2a9b7d1635f0a1c9e7d2b4865f3\n\
             FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY={webhook_key}\n"
        );
        util::write_atomic(&path, body.as_bytes(), 0o600).expect("secrets");
        path
    }

    fn preflight_ok(config: &PgctlConfig) -> PreflightReport {
        PreflightReport {
            schema: 1,
            ok: true,
            generated_at_unix: 10,
            deployment: config.deployment.name.clone(),
            environment: "development".to_owned(),
            release: Some(release()),
            checks: Vec::new(),
            parity: Some(parity()),
            blockers: Vec::new(),
            warnings: Vec::new(),
            facts: PreflightFacts::default(),
        }
    }

    #[derive(Default)]
    struct FakeTransport {
        commands: Vec<(String, String)>,
        uploads: Vec<(String, String, Vec<u8>)>,
        workers: Vec<String>,
        release: String,
        version: String,
        fail_switch_health: bool,
        route_tables: usize,
        staged_hosts: BTreeSet<String>,
    }

    impl FakeTransport {
        fn with_plan(plan: &CutoverPlan) -> Self {
            Self {
                workers: plan.workers.clone(),
                release: plan.release.version.clone(),
                version: plan.release.version.clone(),
                ..Self::default()
            }
        }
    }

    impl CutoverTransport for FakeTransport {
        fn run(
            &mut self,
            host: &str,
            script: &str,
            _privileged: bool,
            _timeout: Duration,
        ) -> Result<CommandResult, String> {
            self.commands.push((host.to_owned(), script.to_owned()));
            if script.contains("tar --zstd") {
                self.staged_hosts.insert(host.to_owned());
                return Ok(CommandResult {
                    status: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                });
            }
            if script.contains(".pgctl-complete") {
                return Ok(CommandResult {
                    status: if self.staged_hosts.contains(host) {
                        0
                    } else {
                        1
                    },
                    stdout: String::new(),
                    stderr: String::new(),
                });
            }
            if script.contains("schema_versions") {
                return Ok(CommandResult {
                    status: 0,
                    stdout: "46\n".to_owned(),
                    stderr: String::new(),
                });
            }
            Ok(CommandResult {
                status: 0,
                stdout: String::new(),
                stderr: String::new(),
            })
        }

        fn upload(
            &mut self,
            host: &str,
            path: &str,
            _mode: u32,
            data: &[u8],
        ) -> Result<(), String> {
            if path.ends_with("route-table.json")
                && data.windows(5).any(|w| w == b":4010".as_slice())
            {
                self.route_tables += 1;
            }
            self.uploads
                .push((host.to_owned(), path.to_owned(), data.to_vec()));
            Ok(())
        }

        fn health(
            &mut self,
            target: &ProbeTarget,
            _timeout: Duration,
        ) -> Result<HealthResponse, String> {
            if target.port >= 4100 && self.fail_switch_health && self.route_tables > 0 {
                return Ok(HealthResponse {
                    status: 503,
                    body: "{}".to_owned(),
                });
            }
            let body = if target.port == 4000 || (target.port >= 4010 && target.port < 4100) {
                format!(
                    "{{\"status\":\"ok\",\"release\":\"{}\",\"workers\":[\"{}\"]}}",
                    self.release,
                    self.workers.join("\",\"")
                )
            } else {
                format!("{{\"status\":\"ok\",\"version\":\"{}\"}}", self.version)
            };
            Ok(HealthResponse { status: 200, body })
        }
    }

    fn fixture(dir: &Path) -> (PgctlConfig, CutoverPlan, PathBuf) {
        let pki = pki(&dir.join("pki"));
        let _ = secrets_file(dir);
        let config = config(&pki);
        let plan = build_plan(&config, &release(), Some(parity()), &PlanOptions::default());
        assert!(plan.is_ready(), "{:?}", plan.blockers);
        let archive = dir.join("pg-release-1-abc.tar.zst");
        std::fs::write(&archive, b"fixture archive").expect("archive");
        (config, plan, archive)
    }

    fn options(config: &PgctlConfig, dir: &Path) -> ApplyOptions {
        ApplyOptions {
            backup_proof: Some(BackupProof {
                run_id: "run-1".to_owned(),
                kind: "full".to_owned(),
                completed_at_unix: 100,
                ok: true,
                schema_version: Some(46),
            }),
            preflight: Some(preflight_ok(config)),
            schema_current: Some(46),
            now_unix: 200,
            secrets: Some(dir.join("secrets.env")),
            pki_dir: dir.join("pki"),
            health_attempts: 1,
            health_delay: Duration::ZERO,
            timeout: Duration::from_secs(5),
            ..ApplyOptions::default()
        }
    }

    #[test]
    fn a_dry_run_never_touches_a_host_or_the_state() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (config, plan, archive) = fixture(dir.path());
        let mut state = CutoverState::default();
        let mut transport = FakeTransport::with_plan(&plan);
        let options = ApplyOptions {
            dry_run: true,
            ..options(&config, dir.path())
        };
        let mut ctx = ApplyContext {
            config: &config,
            plan: &plan,
            state: &mut state,
            transport: &mut transport,
            options: &options,
            state_dir: dir.path(),
            archive: Some(&archive),
        };
        let report = apply(&mut ctx);
        assert!(report.ok, "{report:?}");
        assert!(state.steps.is_empty());
        assert!(transport.commands.is_empty());
        assert!(transport.uploads.is_empty());
    }

    #[test]
    fn apply_runs_the_whole_sequence_and_marks_live() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (config, plan, archive) = fixture(dir.path());
        assert!(!plan.workers.is_empty(), "workers: {:?}", plan.workers);
        assert!(!plan.ts_cores.is_empty(), "ts_cores: {:?}", plan.ts_cores);
        let mut state = CutoverState::default();
        let mut transport = FakeTransport::with_plan(&plan);
        let options = options(&config, dir.path());
        {
            let mut ctx = ApplyContext {
                config: &config,
                plan: &plan,
                state: &mut state,
                transport: &mut transport,
                options: &options,
                state_dir: dir.path(),
                archive: Some(&archive),
            };
            let report = apply(&mut ctx);
            assert!(report.ok, "{report:?}");
        }
        assert_eq!(state.phase, CutoverPhase::Live);
        assert!(state.live_since_unix.is_some());
        assert!(state.step_complete("mark-live"));
        assert!(state.step_complete("verify-live"));
        assert!(transport.commands.iter().any(|(_, script)| {
            script.contains("WORKER_DISABLED=") && script.contains("OutboxRelayWorker")
        }));
        assert!(transport
            .uploads
            .iter()
            .any(|(_, path, data)| path.ends_with("route-table.json")
                && data.windows(5).any(|w| w == b":4010".as_slice())));
        assert!(transport
            .uploads
            .iter()
            .any(|(_, path, _)| path.ends_with(".service")));
        assert!(transport
            .uploads
            .iter()
            .any(|(_, path, _)| path.contains(".part-0000")));
        assert!(state.events.iter().any(|event| event.kind == "live"));
        // A second apply is a no-op and does not repeat the mutations.
        let before = transport.commands.len();
        {
            let mut ctx = ApplyContext {
                config: &config,
                plan: &plan,
                state: &mut state,
                transport: &mut transport,
                options: &options,
                state_dir: dir.path(),
                archive: Some(&archive),
            };
            let report = apply(&mut ctx);
            assert!(report.ok);
            assert_eq!(report.applied.len(), 0);
        }
        assert_eq!(transport.commands.len(), before);
    }

    #[test]
    fn a_failing_switch_rolls_back_to_the_typescript_route_table() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (config, plan, archive) = fixture(dir.path());
        let mut state = CutoverState::default();
        let mut transport = FakeTransport {
            fail_switch_health: true,
            ..FakeTransport::with_plan(&plan)
        };
        let options = options(&config, dir.path());
        let report = {
            let mut ctx = ApplyContext {
                config: &config,
                plan: &plan,
                state: &mut state,
                transport: &mut transport,
                options: &options,
                state_dir: dir.path(),
                archive: Some(&archive),
            };
            apply(&mut ctx)
        };
        assert!(!report.ok);
        assert!(report.rolled_back, "{report:?}");
        assert_eq!(state.phase, CutoverPhase::RolledBack);
        assert!(report.messages.iter().any(|line| line.contains("rollback")));
        assert!(transport
            .commands
            .iter()
            .any(|(_, script)| script.contains("env WORKER_DISABLED= pm2 restart")));
        assert_eq!(
            transport
                .uploads
                .iter()
                .filter(|(_, path, data)| path.ends_with("route-table.json")
                    && data.windows(5).any(|w| w == b":4000".as_slice()))
                .count(),
            3,
            "the TypeScript route table must reach every edge"
        );
        // Rollback is idempotent.
        let rolled = {
            let mut ctx = ApplyContext {
                config: &config,
                plan: &plan,
                state: &mut state,
                transport: &mut transport,
                options: &options,
                state_dir: dir.path(),
                archive: Some(&archive),
            };
            rollback(&mut ctx)
        };
        assert!(rolled.ok);
        assert!(rolled
            .actions
            .iter()
            .any(|action| action.contains("already rolled back")));
    }

    #[test]
    fn a_red_preflight_blocks_before_any_work() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (config, plan, archive) = fixture(dir.path());
        let mut state = CutoverState::default();
        let mut transport = FakeTransport::with_plan(&plan);
        let mut options = options(&config, dir.path());
        let mut preflight = preflight_ok(&config);
        preflight.ok = false;
        preflight.blockers = vec!["parity: todo".to_owned()];
        options.preflight = Some(preflight);
        let mut ctx = ApplyContext {
            config: &config,
            plan: &plan,
            state: &mut state,
            transport: &mut transport,
            options: &options,
            state_dir: dir.path(),
            archive: Some(&archive),
        };
        let report = apply(&mut ctx);
        assert!(!report.ok);
        assert!(transport.commands.is_empty());
        assert!(state.steps.is_empty());
    }

    #[test]
    fn resume_skips_completed_steps() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (config, plan, archive) = fixture(dir.path());
        let mut state = CutoverState::default();
        state.adopt_plan(&plan, 1, false).expect("adopt");
        state.begin_step("preflight", 2);
        state.complete_step("preflight", 2, "ok");
        state.begin_step("backup-pre-cutover", 3);
        state.complete_step("backup-pre-cutover", 3, "ok");
        state.begin_step("schema-gate", 4);
        state.complete_step("schema-gate", 4, "ok");
        let mut transport = FakeTransport::with_plan(&plan);
        let options = options(&config, dir.path());
        let mut ctx = ApplyContext {
            config: &config,
            plan: &plan,
            state: &mut state,
            transport: &mut transport,
            options: &options,
            state_dir: dir.path(),
            archive: Some(&archive),
        };
        let report = apply(&mut ctx);
        assert!(report.ok, "{report:?}");
        assert!(report.skipped.contains(&"preflight".to_owned()));
        assert!(!report.applied.contains(&"preflight".to_owned()));
        assert!(state.steps.len() >= 3);
        let preflight = state
            .steps
            .iter()
            .find(|step| step.id == "preflight")
            .expect("preflight state");
        assert_eq!(
            preflight.attempts, 1,
            "a completed step is not attempted again"
        );
    }

    #[test]
    fn a_missing_backup_proof_fails_before_the_first_host_change() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (config, plan, archive) = fixture(dir.path());
        let mut state = CutoverState::default();
        let mut transport = FakeTransport::with_plan(&plan);
        let mut options = options(&config, dir.path());
        options.backup_proof = None;
        let mut ctx = ApplyContext {
            config: &config,
            plan: &plan,
            state: &mut state,
            transport: &mut transport,
            options: &options,
            state_dir: dir.path(),
            archive: Some(&archive),
        };
        let report = apply(&mut ctx);
        assert!(!report.ok);
        assert_eq!(report.failed.as_deref(), Some("backup-pre-cutover"));
        assert!(transport.commands.is_empty());
        assert_eq!(state.phase, CutoverPhase::RolledBack);
    }

    #[test]
    fn chunked_upload_parts_are_reassembled_and_verified() {
        let dir = tempfile::tempdir().expect("tempdir");
        let archive = dir.path().join("release.tar.zst");
        std::fs::write(&archive, vec![7u8; ARCHIVE_CHUNK_BYTES + 10]).expect("archive");
        let mut transport = FakeTransport::default();
        upload_archive(&mut transport, "core-1", &archive, "1-abc").expect("upload");
        let parts: Vec<&str> = transport
            .uploads
            .iter()
            .filter(|(_, path, _)| path.contains(".part-"))
            .map(|(_, path, _)| path.as_str())
            .collect();
        assert_eq!(parts.len(), 2);
        let digest = util::sha256_file(&archive).expect("sha");
        assert!(transport
            .commands
            .iter()
            .any(|(_, script)| { script.contains(&digest) && script.contains("cat ") }));
    }

    #[test]
    fn health_bodies_are_parsed() {
        assert!(health_body_ok("{\"status\":\"ok\"}"));
        assert!(!health_body_ok("{\"status\":\"degraded\"}"));
        assert!(health_body_ok("{\"msg\":\"OK\"}"));
        assert!(health_body_ok("plain"));
        assert!(!health_body_ok(""));
    }

    #[test]
    fn canary_ports_match_the_plan_helper() {
        assert_eq!(canary_port(4101), 4111);
        assert_eq!(crate::cutover::canary_edge_port(4101), canary_port(4101));
        assert_eq!(
            route_table_path("pg-admin-back"),
            "/etc/pg/pg-admin-back/route-table.json"
        );
    }

    #[test]
    fn host_addresses_resolve_to_the_private_ip() {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(host("core-1", Role::Core, "10.0.0.11"));
        assert_eq!(host_address(&config, "core-1"), "10.0.0.11");
        assert_eq!(host_address(&config, "unknown"), "unknown");
    }
}
