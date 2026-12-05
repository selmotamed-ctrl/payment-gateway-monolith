//! `pgctl provision … --target object-storage` — ship the shared object vault (P1-T04).
//!
//! The pure plan comes from [`pg_deploy_plan::object_storage`]; this module converges one host
//! through the same SSH runner, convergence markers and secret handling the storage provisioner
//! uses (`crate::provision_exec`), then proves the daemon answers `/v1/health` over mTLS from the
//! control host with the operator's `object-storage-client` certificate.
//!
//! It is the Rust counterpart of `deploy/provisioners/objectStorageProvisioner.ts` +
//! `deployObjectStorageDaemon()` (`deploy/deploy.ts`):
//!
//! - first install: account, vault tree, credentials, env file, unit + drop-ins, journald cap,
//!   `enable --now`, readiness wait;
//! - reconfigure: only the steps whose managed content changed run again (the service step's
//!   marker is derived from the env file, the unit and the drop-ins), so an unchanged host reports
//!   "nothing to do" and the daemon is not bounced;
//! - verification: unit active, env/unit modes, listener, vault writability, mTLS refusal,
//!   restart count, and the real mTLS health probe.
//!
//! Secrets: the KEK keyring and the server key are read from the operator's PKI directory and the
//! 0600 secret store and uploaded straight to `/etc/pg/credentials/<service>/` (mode 0400). They
//! are never printed, never written to a plan and never placed in `object-storage.env`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pg_deploy_config::{Host, PgctlConfig};
use pg_deploy_plan::object_storage::{
    classify_probe, plan_object_storage, CredentialPlacement, HealthBody, HealthProbe,
    HealthProbeError, ObjectStoragePlan, CREDENTIALS_STEP_ID, SERVICE_STEP_ID,
};
use pg_deploy_plan::storage::load_storage_file;
use pg_deploy_plan::storage::render::shell_quote;
use pg_deploy_plan::storage::{
    ProvisionHost, ProvisionMode, ProvisionStep, RestartPolicy, StepApply, StepKind, VerifyExpect,
};

use crate::cli::{Cli, ProvisionExecArgs};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::provision_exec::{Actuator, ApplyOptions, HostReport, RemoteActuator, StepFailure};
use crate::redact;
use crate::ssh::{HostLock, KnownHosts, RemoteRunner, SshTarget};
use crate::util;

/// Convergence markers of the object-storage target (`provision_exec::MARKER_ROOT` layout).
const MARKER_ROOT: &str = "/var/lib/pgctl/state/provision/object-storage";

/// Bytes of one `LoadCredential` file, resolved on the control host and never printed.
#[derive(Clone)]
struct PlacementBytes {
    id: String,
    path: String,
    mode: u32,
    data: Vec<u8>,
}

impl std::fmt::Debug for PlacementBytes {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlacementBytes")
            .field("id", &self.id)
            .field("path", &self.path)
            .field("mode", &format_args!("{:04o}", self.mode))
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// One control-host command result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutcome {
    /// Exit status (`-1` when the process was killed by a signal).
    pub status: i32,
    /// Captured stdout (the HTTP response for a health probe).
    pub stdout: String,
    /// Captured stderr (the TLS log).
    pub stderr: String,
}

/// Runs the health probe on the control host. Tests substitute a deterministic implementation.
pub trait ProbeRunner {
    /// Run a `bash -c` command and capture its streams.
    fn run(&mut self, command: &str) -> Result<CommandOutcome, String>;
}

/// `bash -c` on the operator machine.
pub struct LocalProbeRunner;

impl ProbeRunner for LocalProbeRunner {
    fn run(&mut self, command: &str) -> Result<CommandOutcome, String> {
        let output = std::process::Command::new("bash")
            .arg("-c")
            .arg(command)
            .output()
            .map_err(|error| format!("cannot run the health probe: {error}"))?;
        Ok(CommandOutcome {
            status: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Runs the health probe on the daemon host through the SSH session.
///
/// The probe command names control-host paths (`[tls].pki_dir`); they are uploaded to
/// [`REMOTE_PROBE_DIR`] (root-only) and rewritten in the command. The CA file is replaced by the
/// full chain because the daemon presents only its leaf.
pub struct RemoteProbeRunner<'a> {
    runner: &'a mut RemoteRunner,
    files: Vec<(String, String, Vec<u8>)>,
}

/// Root-only tmpfs directory for remote probe material.
pub const REMOTE_PROBE_DIR: &str = "/run/pgctl/object-storage-probe";

impl<'a> RemoteProbeRunner<'a> {
    pub fn new(runner: &'a mut RemoteRunner, probe: &HealthProbe) -> Self {
        let mut files = Vec::new();
        for (local, name, chain) in [
            (probe.ca_path.as_deref(), "ca.crt", true),
            (probe.client_cert_path.as_deref(), "client.crt", false),
            (probe.client_key_path.as_deref(), "client.key", false),
        ] {
            let Some(local) = local else { continue };
            let source = if chain {
                let sibling = Path::new(local).with_file_name("ca-chain.crt");
                if sibling.is_file() {
                    sibling
                } else {
                    PathBuf::from(local)
                }
            } else {
                PathBuf::from(local)
            };
            if let Ok(data) = std::fs::read(&source) {
                files.push((local.to_owned(), format!("{REMOTE_PROBE_DIR}/{name}"), data));
            }
        }
        Self { runner, files }
    }

    /// Upload the probe material (mode 0600, root).
    pub fn prepare(&mut self) -> Result<(), String> {
        for (_, remote, data) in &self.files {
            self.runner
                .upload(remote, 0o600, data)
                .map_err(|error| format!("upload probe material: {error}"))?;
        }
        Ok(())
    }

    /// Remove the uploaded material (best effort).
    pub fn cleanup(&mut self) {
        let _ = self.runner.run_privileged(
            &format!("rm -rf {}", shell_quote(REMOTE_PROBE_DIR)),
            Duration::from_secs(15),
        );
    }
}

impl ProbeRunner for RemoteProbeRunner<'_> {
    fn run(&mut self, command: &str) -> Result<CommandOutcome, String> {
        let mut command = command.to_owned();
        for (local, remote, _) in &self.files {
            command = command.replace(local.as_str(), remote);
        }
        let output = self
            .runner
            .run_privileged(&command, Duration::from_secs(60))
            .map_err(|error| format!("remote health probe: {error}"))?;
        Ok(CommandOutcome {
            status: output.status,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Marker path of one step on the daemon host.
fn marker_path(host: &str, step: &str) -> String {
    format!(
        "{}/{}/{}.check",
        MARKER_ROOT,
        util::sanitize_component(host),
        util::sanitize_component(step)
    )
}

/// Files the mTLS probe needs on the control host, checked with the given existence predicate.
fn missing_material(probe: &HealthProbe, exists: &dyn Fn(&str) -> bool) -> Vec<String> {
    probe
        .material_paths()
        .into_iter()
        .filter(|path| !exists(path))
        .map(str::to_owned)
        .collect()
}

/// Convergence loop for one daemon host (mirrors `provision_exec::apply_host`).
///
/// Two steps carry the certificate/key bytes, which the pure plan cannot hash: the credential
/// placement and the service action. Their markers are extended with a digest of the resolved
/// material, so rotating a leaf re-uploads it and restarts the daemon instead of being skipped as
/// "unchanged".
fn apply_steps(
    plan: &ObjectStoragePlan,
    host: &ProvisionHost,
    credentials: &[PlacementBytes],
    actuator: &mut dyn Actuator,
    options: &ApplyOptions,
) -> Result<HostReport, StepFailure> {
    let digest = credential_digest(credentials);
    let mut report = HostReport {
        host: host.id.clone(),
        ..HostReport::default()
    };
    for step in &host.steps {
        let marker = marker_path(&host.id, &step.id);
        let expected = effective_check(step, &digest);
        let current = actuator
            .read_marker(&marker)
            .map_err(|message| failure(host, step, message))?;
        if current.trim() == expected {
            report.skipped.push(step.id.clone());
            continue;
        }
        // The probe steps are read-only facts: they never block convergence.
        if step.kind == StepKind::Probe {
            if let StepApply::Verify(spec) = &step.apply {
                if !options.dry_run {
                    let output = actuator
                        .exec(&spec.command, true, options.timeout)
                        .map_err(|message| failure(host, step, message))?;
                    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                    report.facts.push((step.id.clone(), value));
                }
            }
            continue;
        }
        if options.dry_run {
            report.would_change.push(step.id.clone());
            continue;
        }
        // The credential upload happens immediately before the step that verifies owner and mode,
        // so a missing secret stops the run before the unit could be installed.
        if step.id == CREDENTIALS_STEP_ID {
            upload_credentials(plan, credentials, actuator)
                .map_err(|message| failure(host, step, message))?;
        }
        run_step(step, actuator, options).map_err(|message| failure(host, step, message))?;
        actuator
            .write_marker(&marker, &expected)
            .map_err(|message| failure(host, step, message))?;
        if step.restart != RestartPolicy::None {
            report
                .restarts
                .push(format!("{}: restart if changed", step.id));
        }
        report.changed.push(step.id.clone());
    }
    Ok(report)
}

/// Digest of the resolved `LoadCredential` material (paths, modes and bytes).
fn credential_digest(credentials: &[PlacementBytes]) -> String {
    let mut buffer: Vec<u8> = Vec::new();
    for credential in credentials {
        buffer.extend_from_slice(credential.path.as_bytes());
        buffer.push(0);
        buffer.extend_from_slice(&credential.mode.to_le_bytes());
        buffer.push(0);
        buffer.extend_from_slice(&credential.data);
        buffer.push(0);
    }
    util::sha256_bytes(&buffer)
}

/// Marker value of a step: the plan's check, extended where secret bytes are involved.
fn effective_check(step: &ProvisionStep, digest: &str) -> String {
    if step.id == CREDENTIALS_STEP_ID || step.id == SERVICE_STEP_ID {
        format!("{}:{digest}", step.idempotency_check)
    } else {
        step.idempotency_check.clone()
    }
}

fn failure(host: &ProvisionHost, step: &ProvisionStep, message: impl Into<String>) -> StepFailure {
    StepFailure {
        host: host.id.clone(),
        step: step.id.clone(),
        message: message.into(),
    }
}

fn upload_credentials(
    plan: &ObjectStoragePlan,
    credentials: &[PlacementBytes],
    actuator: &mut dyn Actuator,
) -> Result<(), String> {
    for placement in &plan.credentials {
        let Some(resolved) = credentials
            .iter()
            .find(|candidate| candidate.path == placement.path)
        else {
            return Err(format!(
                "credential {} ({}) was not resolved; nothing after this step was applied",
                placement.id, placement.path
            ));
        };
        actuator
            .write_file(&resolved.path, resolved.mode, &resolved.data)
            .map_err(|error| format!("cannot upload credential {}: {error}", placement.id))?;
    }
    Ok(())
}

fn run_step(
    step: &ProvisionStep,
    actuator: &mut dyn Actuator,
    options: &ApplyOptions,
) -> Result<(), String> {
    match &step.apply {
        StepApply::WriteFile(file) => {
            if !file.secret_refs.is_empty() {
                return Err(
                    "the object-storage plan never carries a secret value in a file".to_owned(),
                );
            }
            actuator.write_file(&file.path, file.mode, file.content.as_bytes())?;
            let script = ownership_script(&file.path, file.mode, &file.owner, &file.group);
            run_checked(actuator, &script, options)
        }
        StepApply::RunScript(script) => {
            if !script.secret_refs.is_empty() {
                return Err(
                    "the object-storage plan never carries a secret value in a script".to_owned(),
                );
            }
            run_checked(actuator, &script.script, options)
        }
        StepApply::Verify(spec) => {
            let output = actuator.exec(&spec.command, true, options.timeout)?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            match &spec.expect {
                VerifyExpect::ExitZero => {
                    if output.status == 0 {
                        Ok(())
                    } else {
                        Err(format!("verification failed with status {}", output.status))
                    }
                }
                VerifyExpect::Equals { value } => {
                    if stdout.trim() == value.trim() {
                        Ok(())
                    } else {
                        Err(format!(
                            "expected {:?}, got {:?}",
                            value.trim(),
                            stdout.trim()
                        ))
                    }
                }
                VerifyExpect::Contains { value } => {
                    if stdout.contains(value) {
                        Ok(())
                    } else {
                        Err(format!("output does not contain {value:?}"))
                    }
                }
            }
        }
        StepApply::Systemd { unit, action } => {
            let command = match action {
                pg_deploy_plan::storage::UnitAction::DaemonReload => {
                    "systemctl daemon-reload".to_owned()
                }
                pg_deploy_plan::storage::UnitAction::EnableNow => {
                    format!("systemctl enable --now {}", shell_quote(unit))
                }
                pg_deploy_plan::storage::UnitAction::Start => {
                    format!("systemctl start {}", shell_quote(unit))
                }
                pg_deploy_plan::storage::UnitAction::Reload => {
                    format!("systemctl reload {}", shell_quote(unit))
                }
                pg_deploy_plan::storage::UnitAction::Restart => {
                    format!("systemctl restart {}", shell_quote(unit))
                }
                pg_deploy_plan::storage::UnitAction::DisableNow => {
                    format!("systemctl disable --now {}", shell_quote(unit))
                }
            };
            run_checked(actuator, &command, options)
        }
        StepApply::Packages { .. } | StepApply::Sql(_) => Err(
            "the object-storage plan does not use package or SQL steps; refuse to guess".to_owned(),
        ),
    }
}

fn run_checked(
    actuator: &mut dyn Actuator,
    script: &str,
    options: &ApplyOptions,
) -> Result<(), String> {
    let output = actuator.exec(script, true, options.timeout)?;
    if output.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let last = stderr.lines().last().unwrap_or("").trim();
    if last.is_empty() {
        Err(format!("command failed with status {}", output.status))
    } else {
        Err(format!(
            "command failed with status {}: {last}",
            output.status
        ))
    }
}

fn ownership_script(path: &str, mode: u32, owner: &str, group: &str) -> String {
    let quoted = shell_quote(path);
    format!(
        "set -euo pipefail\nchown {owner} {quoted}\nchmod {mode:04o} {quoted}\ntest \"$(stat -c '%a' {quoted})\" = \"{mode:o}\"\n",
        owner = shell_quote(&format!("{owner}:{group}")),
    )
}

/// Map a probe command outcome to a health answer.
fn health_from_outcome(outcome: &CommandOutcome) -> Result<HealthBody, HealthProbeError> {
    classify_probe(outcome.status, &outcome.stdout, &outcome.stderr)
}

/// Run the mTLS health probe on the control host.
fn probe_health<R: ProbeRunner>(
    probe: &HealthProbe,
    runner: &mut R,
) -> Result<(HealthBody, u64), HealthProbeError> {
    let missing = missing_material(probe, &|path| Path::new(path).is_file());
    if !missing.is_empty() {
        return Err(HealthProbeError::MissingMaterial(missing));
    }
    let started = Instant::now();
    let outcome = runner
        .run(&probe.command())
        .map_err(HealthProbeError::Connect)?;
    let body = health_from_outcome(&outcome).map_err(|error| {
        // Keep the TLS log's last lines: "no HTTP response" alone does not say why.
        let tail: Vec<&str> = outcome.stderr.lines().rev().take(4).collect();
        if tail.is_empty() {
            error
        } else {
            HealthProbeError::Connect(format!(
                "{error}; openssl (status {}): {}",
                outcome.status,
                tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
            ))
        }
    })?;
    Ok((body, started.elapsed().as_millis() as u64))
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn default_known_hosts() -> PathBuf {
    std::env::var_os("PGCTL_KNOWN_HOSTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config/pgctl/known_hosts"))
}

fn default_state_dir() -> PathBuf {
    std::env::var_os("PGCTL_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/state/pgctl"))
}

fn load_config(cli: &Cli, file: &Option<PathBuf>) -> Result<PgctlConfig, Report> {
    let path = file.clone().or_else(|| cli.config.clone()).ok_or_else(|| {
        Report::usage(
            "provision object-storage requires --file <pgctl.toml> (or the global --config)",
        )
    })?;
    load_storage_file(&path)
        .map(|loaded| loaded.config)
        .map_err(|error| Report::failure(redact::redact_line(&error.to_string())))
}

fn find_host<'a>(config: &'a PgctlConfig, name: &str) -> Option<&'a Host> {
    config.hosts.iter().find(|host| host.name == name)
}

fn resolve_placements(
    config: &PgctlConfig,
    plan: &ObjectStoragePlan,
    secrets_path: Option<&Path>,
) -> Result<Vec<PlacementBytes>, Report> {
    let Some(settings) = plan.settings.as_ref() else {
        return Err(Report::failure("the plan has no settings"));
    };
    let resolved =
        crate::credential_upload::resolve_service(config, &settings.service, secrets_path)
            .map_err(Report::failure)?;
    let mut placements = Vec::with_capacity(plan.credentials.len());
    for placement in &plan.credentials {
        let Some(credential) = resolved
            .iter()
            .find(|candidate| candidate.path == placement.path)
        else {
            return Err(Report::failure(format!(
                "credential {} ({}) could not be resolved",
                placement.id, placement.path
            )));
        };
        placements.push(PlacementBytes {
            id: placement.id.clone(),
            path: placement.path.clone(),
            mode: placement.mode,
            data: credential.data.clone(),
        });
    }
    Ok(placements)
}

fn credential_summary_lines(plan: &ObjectStoragePlan) -> Vec<String> {
    let mut lines = Vec::new();
    for placement in &plan.credentials {
        lines.push(format!(
            "  {:<14} {} ({:04o}, {})",
            "credential",
            placement.path,
            placement.mode,
            credential_source_label(placement)
        ));
    }
    lines
}

fn credential_source_label(placement: &CredentialPlacement) -> String {
    match placement.source {
        pg_deploy_plan::object_storage::CredentialSource::Ca => "internal CA".to_owned(),
        pg_deploy_plan::object_storage::CredentialSource::ServerCert => "server leaf".to_owned(),
        pg_deploy_plan::object_storage::CredentialSource::ServerKey => "server key".to_owned(),
        pg_deploy_plan::object_storage::CredentialSource::Crl => "signed CRL".to_owned(),
        pg_deploy_plan::object_storage::CredentialSource::KekSecret => placement
            .secret_name
            .as_deref()
            .map(|name| format!("secret {name}"))
            .unwrap_or_else(|| "secret".to_owned()),
    }
}

fn probe_exit(error: &HealthProbeError) -> u8 {
    match error {
        HealthProbeError::MissingTool(_) | HealthProbeError::MissingMaterial(_) => {
            EXIT_PRECONDITION
        }
        _ => EXIT_FAILURE,
    }
}

/// `pgctl provision plan|apply --target object-storage`.
///
/// Wired from `commands_provision::execute`; see the P1-T04 report for the exact patch.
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
    let plan = plan_object_storage(&config, mode);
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
        stderr.push(format!("wrote {}", out.display()));
    }
    let exit = if plan.error_count() > 0 {
        EXIT_FAILURE
    } else {
        EXIT_OK
    };
    if !execute {
        let mut lines = plan.summary_lines();
        if let Some(host) = &plan.host {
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
        if let Some(settings) = plan.settings.as_ref() {
            lines.push(format!(
                "  credentials for {} (resolved and uploaded with --execute)",
                settings.service
            ));
        }
        lines.extend(credential_summary_lines(&plan));
        let stdout = if cli.json {
            vec![json]
        } else {
            vec![json, lines.join("\n")]
        };
        return Report {
            exit,
            stdout,
            stderr,
        };
    }
    if !plan.is_applicable() {
        stderr.push("the plan has blocking findings; nothing was changed".to_owned());
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![json],
            stderr,
        };
    }
    let Some(host_plan) = plan.host.clone() else {
        stderr.push("the plan has no host; nothing was changed".to_owned());
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![json],
            stderr,
        };
    };
    let Some(host) = find_host(&config, &host_plan.id).cloned() else {
        stderr.push(format!(
            "host '{}' is not in pgctl.toml hosts[]",
            host_plan.id
        ));
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![json],
            stderr,
        };
    };
    // Fail closed before any connection: a missing certificate or KEK would only be discovered by
    // systemd after the unit is installed.
    let credentials = match resolve_placements(&config, &plan, exec.secrets.as_deref()) {
        Ok(credentials) => credentials,
        Err(report) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: vec![json],
                stderr: report.stderr,
            }
        }
    };

    let known_path = exec.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known = match KnownHosts::load(&known_path) {
        Ok(known) => known,
        Err(error) => {
            return Report::failure(format!("{}: {error}", known_path.display()));
        }
    };
    let state = exec.state_dir.clone().unwrap_or_else(default_state_dir);
    let lock = match HostLock::acquire(&state, &host_plan.id) {
        Ok(lock) => lock,
        Err(error) => return Report::failure(format!("{}: {error}", host_plan.id)),
    };
    let secret_map = exec
        .secrets
        .clone()
        .or_else(|| std::env::var_os("PGCTL_SECRETS_FILE").map(PathBuf::from))
        .and_then(|path| crate::secrets::load_secret_map_at(&path).ok());
    let mut target = SshTarget::from_host(&host);
    if crate::ssh::is_local_host(&target.address) && target.key_path.is_none() {
        target.address = format!("local://{}", target.address);
    }
    let policy = config.deployment.known_hosts_policy;
    let sudo = crate::config_load::resolve_sudo_password(
        &host,
        secret_map.as_ref(),
        &exec.sudo_password_env,
    );
    let mut runner =
        match RemoteRunner::connect_with_policy(&target, &mut known, policy, sudo, |_, _| {
            policy == pg_deploy_config::KnownHostsPolicy::Tofu
        }) {
            Ok(runner) => runner,
            Err(error) => {
                drop(lock);
                return Report::failure(format!("{}: {error}", host_plan.id));
            }
        };
    let options = ApplyOptions {
        dry_run: false,
        timeout: Duration::from_secs(exec.timeout_seconds.max(1)),
    };
    let outcome = {
        let mut actuator = RemoteActuator::new(&mut runner);
        apply_steps(&plan, &host_plan, &credentials, &mut actuator, &options)
    };
    // The daemon listens on a private mTLS port that the host firewall does not expose to the
    // operator machine, so the health probe runs *on the daemon host* over the SSH session, with
    // the probe material uploaded to a root-only tmpfs directory and removed afterwards.
    let remote_probe = match (&outcome, plan.readiness.as_ref()) {
        (Ok(_), Some(probe)) => {
            let mut probe_runner = RemoteProbeRunner::new(&mut runner, probe);
            let result = probe_runner
                .prepare()
                .map_err(HealthProbeError::Connect)
                .and_then(|()| probe_health(probe, &mut probe_runner));
            probe_runner.cleanup();
            Some(result)
        }
        _ => None,
    };
    let _ = runner.close();
    drop(lock);

    let report = match outcome {
        Ok(report) => report,
        Err(failure) => {
            stderr.push(redact::redact_line(&failure.to_string()));
            stderr.push(format!(
                "{} stopped at {}; nothing after this step was applied",
                failure.host, failure.step
            ));
            return Report {
                exit: EXIT_FAILURE,
                stdout: vec![json],
                stderr,
            };
        }
    };

    let mut passes = 0usize;
    let mut failures = 0usize;
    let mut lines = vec![format!(
        "{} object-storage daemon on {} ({}:{})",
        plan.environment,
        host_plan.id,
        plan.settings
            .as_ref()
            .map_or("", |settings| settings.private_ip.as_str()),
        host_plan.port
    )];
    lines.push(format!(
        "  {:<6}{:<12}{} step(s)",
        "PASS",
        "plan",
        host_plan.steps.len()
    ));
    passes += 1;
    lines.push(format!(
        "  {:<6}{:<12}{} changed, {} unchanged, {} fact(s)",
        "PASS",
        "apply",
        report.changed.len(),
        report.skipped.len(),
        report.facts.len()
    ));
    passes += 1;
    for (step, value) in &report.facts {
        lines.push(format!("  {:<6}{:<12}{step} = {value}", "FACT", ""));
    }
    let mut health: Option<Result<HealthBody, HealthProbeError>> = None;
    match plan.readiness.as_ref() {
        Some(probe) => {
            let result = match remote_probe {
                Some(result) => result,
                None => probe_health(probe, &mut LocalProbeRunner),
            };
            match result {
                Ok((body, elapsed_ms)) => {
                    lines.push(format!(
                        "  {:<6}{:<12}{} ok={} freeBytes={} latency={}ms",
                        "PASS", "mTLS health", probe.url, body.ok, body.free_bytes, elapsed_ms
                    ));
                    passes += 1;
                    health = Some(Ok(body));
                }
                Err(error) => {
                    lines.push(format!(
                        "  {:<6}{:<12}{} ({})",
                        "FAIL", "mTLS health", probe.url, error
                    ));
                    failures += 1;
                    stderr.push(format!("mTLS health probe failed: {error}"));
                    stderr.push(redact::redact_line(&probe.command()));
                    health = Some(Err(error));
                }
            }
        }
        None => {
            lines.push(format!(
                "  {:<6}{:<12}the plan carries no readiness probe",
                "FAIL", "mTLS health"
            ));
            failures += 1;
        }
    }
    if failures > 0 {
        let exit = health
            .as_ref()
            .and_then(|health| health.as_ref().err())
            .map_or(EXIT_FAILURE, probe_exit);
        if cli.json {
            lines = vec![run_json(&plan, &report, &health, false)];
        }
        return Report {
            exit,
            stdout: vec![json, lines.join("\n")],
            stderr,
        };
    }
    lines.push(format!(
        "  {passes} check(s) PASS, 0 FAIL; secrets never printed ({} credential file(s) placed)",
        credentials.len()
    ));
    let summary = if cli.json {
        run_json(&plan, &report, &health, true)
    } else {
        lines.join("\n")
    };
    Report {
        exit: EXIT_OK,
        stdout: vec![json, summary],
        stderr,
    }
}

fn run_json(
    plan: &ObjectStoragePlan,
    report: &HostReport,
    health: &Option<Result<HealthBody, HealthProbeError>>,
    ok: bool,
) -> String {
    let health_value = match health {
        Some(Ok(body)) => serde_json::json!({
            "ok": body.ok,
            "freeBytes": body.free_bytes,
            "mode": body.mode,
        }),
        Some(Err(error)) => serde_json::json!({ "ok": false, "error": error.to_string() }),
        None => serde_json::Value::Null,
    };
    serde_json::to_string_pretty(&serde_json::json!({
        "ok": ok,
        "service": plan.settings.as_ref().map(|settings| settings.service.clone()),
        "host": report.host,
        "changed": report.changed,
        "skipped": report.skipped,
        "facts": report.facts,
        "health": health_value,
    }))
    .unwrap_or_else(|_| "{}".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    use clap::Parser;
    use pg_deploy_config::{Environment, ImplKind, Role};

    use crate::ssh::CommandOutput;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn test_cli() -> Cli {
        cli(&["pgctl", "provision", "plan", "--target", "object-storage"])
    }

    fn host(name: &str, role: Role, address: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: address.to_owned(),
            roles: vec![role],
            private_ip: address.to_owned(),
            ssh_user: "deploy".to_owned(),
            ..Host::default()
        }
    }

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("core-1", Role::Core, "10.0.0.11"),
            host("obj-1", Role::ObjectStorage, "10.0.0.50"),
        ];
        config.services.object_storage.enabled = true;
        config.services.object_storage.implementation = ImplKind::Rs;
        config.object_storage.kek = Some("secret:object_storage_kek_keyring".to_owned());
        config
    }

    fn plan() -> ObjectStoragePlan {
        plan_object_storage(&config(), ProvisionMode::Update)
    }

    /// In-memory host: markers, uploaded files and executed scripts.
    #[derive(Default)]
    struct FakeHost {
        markers: BTreeMap<String, String>,
        files: BTreeMap<String, (u32, Vec<u8>)>,
        scripts: Vec<String>,
        fail_on: Option<String>,
    }

    impl Actuator for FakeHost {
        fn read_marker(&mut self, path: &str) -> Result<String, String> {
            Ok(self.markers.get(path).cloned().unwrap_or_default())
        }

        fn write_marker(&mut self, path: &str, check: &str) -> Result<(), String> {
            self.markers.insert(path.to_owned(), check.to_owned());
            Ok(())
        }

        fn write_file(&mut self, path: &str, mode: u32, data: &[u8]) -> Result<(), String> {
            self.files.insert(path.to_owned(), (mode, data.to_vec()));
            Ok(())
        }

        fn exec(
            &mut self,
            script: &str,
            _privileged: bool,
            _timeout: Duration,
        ) -> Result<CommandOutput, String> {
            self.scripts.push(script.to_owned());
            if let Some(marker) = &self.fail_on {
                if script.contains(marker.as_str()) {
                    return Ok(CommandOutput {
                        status: 1,
                        stdout: Vec::new(),
                        stderr: b"boom".to_vec(),
                    });
                }
            }
            // Answer the plan's assertions like a converged host.
            let stdout: Vec<u8> = if script.contains("stat -c '%U:%G %a'") {
                b"root:pgobjstore 640\n".to_vec()
            } else if script.contains("stat -c '%a'") {
                b"644\n".to_vec()
            } else if script.contains("NRestarts") {
                b"0\n".to_vec()
            } else {
                b"active\n".to_vec()
            };
            Ok(CommandOutput {
                status: 0,
                stdout,
                stderr: Vec::new(),
            })
        }
    }

    fn credentials(plan: &ObjectStoragePlan) -> Vec<PlacementBytes> {
        plan.credentials
            .iter()
            .map(|placement| PlacementBytes {
                id: placement.id.clone(),
                path: placement.path.clone(),
                mode: placement.mode,
                data: format!("fixture-{}", placement.id).into_bytes(),
            })
            .collect()
    }

    fn execute(
        plan: &ObjectStoragePlan,
        credentials: &[PlacementBytes],
        actuator: &mut FakeHost,
    ) -> Result<HostReport, StepFailure> {
        let host = plan.host.clone().expect("planned host");
        apply_steps(plan, &host, credentials, actuator, &ApplyOptions::default())
    }

    #[test]
    fn the_first_run_converges_and_the_second_reports_nothing_to_do() {
        let plan = plan();
        let credentials = credentials(&plan);
        let mut actuator = FakeHost::default();
        let first = execute(&plan, &credentials, &mut actuator).expect("first apply");
        assert!(!first.changed.is_empty());
        assert!(first.skipped.is_empty());
        assert_eq!(actuator.markers.len(), first.changed.len());
        // The KEK and the server key are uploaded, never printed and never in the plan JSON.
        let kek = plan
            .credentials
            .iter()
            .find(|placement| placement.id == "kek")
            .expect("kek placement");
        assert!(actuator.files.contains_key(&kek.path));
        assert_eq!(actuator.files[&kek.path].0, 0o400);
        assert!(!plan.to_json_pretty().contains("fixture-kek"));

        let probes = plan
            .host
            .as_ref()
            .map(|host| {
                host.steps
                    .iter()
                    .filter(|step| step.kind == StepKind::Probe)
                    .count()
            })
            .unwrap_or(0);
        let second = execute(&plan, &credentials, &mut actuator).expect("second apply");
        assert!(second.changed.is_empty(), "{second:?}");
        assert_eq!(
            second.skipped.len(),
            plan.step_count() - probes,
            "every non-probe step is skipped on a converged host"
        );
        assert_eq!(second.facts.len(), probes);
    }

    #[test]
    fn a_missing_credential_stops_before_the_unit_is_installed() {
        let plan = plan();
        let mut actuator = FakeHost::default();
        let failure = execute(&plan, &[], &mut actuator).expect_err("must fail closed");
        assert_eq!(failure.step, CREDENTIALS_STEP_ID);
        assert!(failure.message.contains("not resolved"), "{failure}");
        assert!(
            !actuator
                .files
                .keys()
                .any(|path| path.ends_with("pg-object-storage-daemon.service")),
            "the unit must not be installed without its credentials"
        );
    }

    #[test]
    fn rotating_a_leaf_reuploads_it_and_restarts_the_daemon() {
        let plan = plan();
        let credentials = credentials(&plan);
        let mut actuator = FakeHost::default();
        execute(&plan, &credentials, &mut actuator).expect("first apply");
        let mut rotated = credentials.clone();
        let kek = plan
            .credentials
            .iter()
            .find(|placement| placement.id == "kek")
            .expect("kek placement")
            .clone();
        for candidate in &mut rotated {
            if candidate.path == kek.path {
                candidate.data = b"rotated".to_vec();
            }
        }
        let second = execute(&plan, &rotated, &mut actuator).expect("second apply");
        assert!(second.changed.contains(&CREDENTIALS_STEP_ID.to_owned()));
        assert!(
            second.changed.contains(&SERVICE_STEP_ID.to_owned()),
            "{second:?}"
        );
        assert_eq!(actuator.files[&kek.path].1, b"rotated".to_vec());
        // A third run with the same material is a no-op again.
        let third = execute(&plan, &rotated, &mut actuator).expect("third apply");
        assert!(third.changed.is_empty(), "{third:?}");
    }

    #[test]
    fn a_failing_step_names_the_host_and_step_and_records_no_marker() {
        let plan = plan();
        let credentials = credentials(&plan);
        let mut actuator = FakeHost {
            fail_on: Some("systemctl is-active --quiet".to_owned()),
            ..FakeHost::default()
        };
        let failure = execute(&plan, &credentials, &mut actuator).expect_err("must fail");
        assert_eq!(failure.host, "obj-1");
        assert!(failure.message.contains("status 1"), "{failure}");
        let marker = marker_path("obj-1", &failure.step);
        assert!(!actuator.markers.contains_key(&marker));
    }

    #[test]
    fn dry_run_touches_nothing() {
        let plan = plan();
        let credentials = credentials(&plan);
        let host = plan.host.clone().expect("planned host");
        let mut actuator = FakeHost::default();
        let options = ApplyOptions {
            dry_run: true,
            ..ApplyOptions::default()
        };
        let report =
            apply_steps(&plan, &host, &credentials, &mut actuator, &options).expect("dry run");
        let probes = host
            .steps
            .iter()
            .filter(|step| step.kind == StepKind::Probe)
            .count();
        assert!(report.changed.is_empty());
        assert_eq!(report.would_change.len(), host.steps.len() - probes);
        assert!(actuator.markers.is_empty());
        assert!(actuator.files.is_empty());
        assert!(actuator.scripts.is_empty());
    }

    #[test]
    fn file_modes_and_ownership_are_asserted_and_secret_files_are_never_planned() {
        let plan = plan();
        let credentials = credentials(&plan);
        let mut actuator = FakeHost::default();
        execute(&plan, &credentials, &mut actuator).expect("apply");
        let (_, (env_mode, _)) = actuator
            .files
            .iter()
            .find(|(path, _)| path.ends_with("object-storage.env"))
            .expect("env file");
        assert_eq!(*env_mode, 0o640);
        let (_, (unit_mode, _)) = actuator
            .files
            .iter()
            .find(|(path, _)| path.ends_with(".service"))
            .expect("unit file");
        assert_eq!(*unit_mode, 0o644);
        assert!(actuator
            .scripts
            .iter()
            .any(|script| script.contains("chown 'root:pgobjstore'")));
        assert!(actuator
            .scripts
            .iter()
            .any(|script| script.contains("systemctl restart")));
        // No file the plan writes carries a `{{secret:...}}` placeholder.
        for (_, bytes) in actuator.files.values() {
            let text = String::from_utf8_lossy(bytes);
            assert!(
                !text.contains("{{secret:"),
                "a placeholder reached the host"
            );
        }
    }

    #[test]
    fn the_probe_needs_its_material_and_is_classified() {
        let plan = plan();
        let probe = plan.readiness.as_ref().expect("probe");
        let missing = missing_material(probe, &|_| false);
        assert_eq!(missing.len(), 3);
        assert!(missing
            .iter()
            .any(|path| path.ends_with("object-storage-client.key")));
        assert!(missing_material(probe, &|_| true).is_empty());
        // The client command only references files, never their content.
        let command = probe.command();
        assert!(command.contains("openssl s_client"));
        assert!(command.contains("object-storage-client.crt"));
        assert!(!command.contains("BEGIN"));
    }

    /// A probe runner that returns a canned outcome.
    struct CannedProbe {
        status: i32,
        stdout: String,
        stderr: String,
        commands: Vec<String>,
    }

    impl ProbeRunner for CannedProbe {
        fn run(&mut self, command: &str) -> Result<CommandOutcome, String> {
            self.commands.push(command.to_owned());
            Ok(CommandOutcome {
                status: self.status,
                stdout: self.stdout.clone(),
                stderr: self.stderr.clone(),
            })
        }
    }

    #[test]
    fn health_errors_map_to_pass_and_fail_reports() {
        let body = health_from_outcome(&CommandOutcome {
            status: 0,
            stdout: "HTTP/1.1 200 OK\r\n\r\n{\"ok\":true,\"freeBytes\":99,\"mode\":\"FS_LOCAL\"}"
                .to_owned(),
            stderr: String::new(),
        })
        .expect("healthy");
        assert_eq!(body.free_bytes, 99);
        let rejected = health_from_outcome(&CommandOutcome {
            status: 0,
            stdout: "HTTP/1.1 403 Forbidden\r\n\r\n{\"error\":{\"code\":\"forbidden\"}}".to_owned(),
            stderr: String::new(),
        })
        .expect_err("403");
        assert_eq!(rejected, HealthProbeError::ClientCertificateRejected);
        assert_eq!(probe_exit(&rejected), EXIT_FAILURE);
        let handshake = health_from_outcome(&CommandOutcome {
            status: 1,
            stdout: String::new(),
            stderr: "certificate verify failed: unable to get local issuer certificate".to_owned(),
        })
        .expect_err("tls");
        assert!(matches!(handshake, HealthProbeError::TlsVerification(_)));
        assert_eq!(
            probe_exit(&HealthProbeError::MissingTool("openssl".to_owned())),
            EXIT_PRECONDITION
        );
        // Missing material is classified as a precondition, not as a daemon failure.
        let dir = tempfile::tempdir().expect("tempdir");
        let mut missing_probe = plan();
        let mut probe = missing_probe.readiness.take().expect("probe");
        let missing_dir = dir.path().join("missing");
        probe.ca_path = Some(missing_dir.join("internal-ca.crt").display().to_string());
        probe.client_cert_path = Some(
            missing_dir
                .join("object-storage-client.crt")
                .display()
                .to_string(),
        );
        probe.client_key_path = Some(
            missing_dir
                .join("object-storage-client.key")
                .display()
                .to_string(),
        );
        let mut runner = CannedProbe {
            status: 0,
            stdout: "HTTP/1.1 200 OK\r\n\r\n{\"ok\":true}".to_owned(),
            stderr: String::new(),
            commands: Vec::new(),
        };
        let error = probe_health(&probe, &mut runner).expect_err("material");
        assert_eq!(probe_exit(&error), EXIT_PRECONDITION);
        assert!(runner.commands.is_empty(), "no probe runs without material");
    }

    #[test]
    fn a_healthy_probe_runs_the_command_and_reports_bytes() {
        let plan = plan();
        let probe = plan.readiness.as_ref().expect("probe");
        let dir = tempfile::tempdir().expect("tempdir");
        for name in [
            "internal-ca.crt",
            "object-storage-client.crt",
            "object-storage-client.key",
        ] {
            std::fs::write(dir.path().join(name), "fixture").expect("material");
        }
        let mut probe = probe.clone();
        probe.ca_path = Some(dir.path().join("internal-ca.crt").display().to_string());
        probe.client_cert_path = Some(
            dir.path()
                .join("object-storage-client.crt")
                .display()
                .to_string(),
        );
        probe.client_key_path = Some(
            dir.path()
                .join("object-storage-client.key")
                .display()
                .to_string(),
        );
        let mut runner = CannedProbe {
            status: 0,
            stdout: "HTTP/1.1 200 OK\r\n\r\n{\"ok\":true,\"freeBytes\":5}".to_owned(),
            stderr: String::new(),
            commands: Vec::new(),
        };
        let (body, _) = probe_health(&probe, &mut runner).expect("healthy");
        assert_eq!(body.free_bytes, 5);
        assert_eq!(runner.commands.len(), 1);
    }

    #[test]
    fn usage_and_mode_errors_are_reported_without_touching_a_host() {
        let cli = test_cli();
        let report = run(&cli, None, "update", true, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_USAGE);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        std::fs::write(&path, "").expect("config");
        let report = run(&cli, Some(path), "sideways", true, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_USAGE);
    }

    #[test]
    fn a_dry_run_prints_the_steps_and_the_credentials_without_a_connection() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config_path = dir.path().join("pgctl.toml");
        std::fs::write(
            &config_path,
            toml::to_string_pretty(&config()).expect("toml"),
        )
        .expect("config");
        let cli = test_cli();
        let report = run(&cli, Some(config_path), "update", false, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_OK, "{report:?}");
        let text = report.stdout.join("\n");
        assert!(text.contains("object-storage plan"));
        assert!(text.contains("apply-daemon"));
        assert!(text.contains("dry run"));
        assert!(text.contains("credential"));
        assert!(text.contains("secret OBJECT_STORAGE_KEK_KEYRING"));
        assert!(!text.contains("fixture"));
    }

    #[test]
    fn an_inapplicable_plan_never_connects() {
        let mut config = config();
        config.services.object_storage.implementation = ImplKind::Ts;
        let dir = tempfile::tempdir().expect("tempdir");
        let config_path = dir.path().join("pgctl.toml");
        std::fs::write(&config_path, toml::to_string_pretty(&config).expect("toml"))
            .expect("config");
        let cli = test_cli();
        let report = run(&cli, Some(config_path), "update", true, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_FAILURE);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("blocking findings")));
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
    fn markers_are_stable_and_path_safe() {
        assert_eq!(
            marker_path("obj-1", "env-file"),
            "/var/lib/pgctl/state/provision/object-storage/obj-1/env-file.check"
        );
        let hostile = marker_path("../etc", "a b");
        assert!(hostile.starts_with("/var/lib/pgctl/state/provision/object-storage/"));
        assert!(!hostile.contains("/etc/"));
        assert!(hostile.ends_with("/a-b.check"));
    }
}
