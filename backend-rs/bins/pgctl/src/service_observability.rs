//! `pgctl provision … --target observability` — ship the optional Prometheus, Alertmanager,
//! Grafana and exporter monitoring stack (D5-T07).
//!
//! Port of `design/14-rust-port/07_deploy_engine_v2.md` (chapter 7 §9/§13; the TypeScript deploy
//! engine has no observability provisioner).
//!
//! The pure plan comes from [`pg_deploy_plan::observability::plan_observability`]; this module
//! converts the rendered configuration files, systemd units and `LoadCredential` placements into
//! per-host convergence steps and applies them through the same SSH runner, convergence markers
//! and secret-handling invariants as [`crate::service_object_storage`] and
//! [`crate::provision_exec`].
//!
//! Secrets: Grafana administrator passwords and `postgres_exporter` DSNs are resolved on the
//! control host from the 0600/age secret store and uploaded straight to
//! `/etc/pg/credentials/<service>/` (mode 0400, root-owned). The Rust services expose their
//! Prometheus text on plaintext loopback `METRICS_BIND` sockets, so no mTLS client leaf is needed
//! for scraping. Values are never printed, never embedded in a rendered plan and never placed in
//! unit files.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use pg_deploy_config::{Host, PgctlConfig};
use pg_deploy_plan::observability::{
    plan_observability, ConfigFile, CredentialFile, CredentialSource, ObservabilityPlan,
    ObservabilityService, UnitFile, ALERTMANAGER_BIN, ALERTMANAGER_CONFIG, ALERTMANAGER_DATA_DIR,
    BIN_DIR, CREDENTIALS_ROOT, GRAFANA_BIN, GRAFANA_DASHBOARD, GRAFANA_DASHBOARD_PROVIDER,
    GRAFANA_DATASOURCE, GRAFANA_DATA_DIR, GRAFANA_LOG_DIR, MONITOR_USER, NODE_EXPORTER_BIN,
    POSTGRES_EXPORTER_BIN, PROMETHEUS_BASELINE_RULES, PROMETHEUS_BIN, PROMETHEUS_CONFIG,
    PROMETHEUS_DATA_DIR, PROMETHEUS_RULES_DIR,
};
use pg_deploy_plan::storage::render::shell_quote;
use pg_deploy_plan::storage::{
    load_storage_file, sha256_hex, FileSpec, ProvisionHost, ProvisionMode, ProvisionStep,
    RestartPolicy, ScriptSpec, StepApply, StepKind, UnitAction, VerifyExpect, VerifySpec,
};

use crate::cli::{Cli, ProvisionExecArgs};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::provision_exec::{
    Actuator, ApplyOptions, HostReport, RemoteActuator, Secrets, StepFailure,
};
use crate::redact;
use crate::ssh::{HostLock, KnownHosts, RemoteRunner, SshTarget};
use crate::util;

/// Convergence markers of the observability target (`provision_exec::MARKER_ROOT` layout).
const MARKER_ROOT: &str = "/var/lib/pgctl/state/provision/observability";

/// Step id that verifies uploaded `LoadCredential` files on a host.
const CREDENTIALS_STEP_ID: &str = "install-credentials";

/// Prefix of per-service apply steps (`apply-<service>`).
const APPLY_STEP_PREFIX: &str = "apply-";

/// Bytes of one `LoadCredential` file, resolved on the control host and never printed.
#[derive(Clone)]
struct PlacementBytes {
    service: String,
    id: String,
    path: String,
    mode: u32,
    data: Vec<u8>,
}

impl std::fmt::Debug for PlacementBytes {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlacementBytes")
            .field("service", &self.service)
            .field("id", &self.id)
            .field("path", &self.path)
            .field("mode", &format_args!("{:04o}", self.mode))
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// Marker path of one step on one monitored host.
fn marker_path(host: &str, step: &str) -> String {
    format!(
        "{}/{}/{}.check",
        MARKER_ROOT,
        util::sanitize_component(host),
        util::sanitize_component(step)
    )
}

/// Convert an [`ObservabilityPlan`] into per-host convergence steps.
///
/// Pure and deterministic: hosts are ordered by host id, files and units are already sorted by
/// [`plan_observability`], and no secret values are embedded.
#[must_use]
pub fn build_host_plans(
    config: &PgctlConfig,
    plan: &ObservabilityPlan,
    mode: ProvisionMode,
) -> Vec<ProvisionHost> {
    if !plan.enabled || plan.services.is_empty() {
        return Vec::new();
    }

    let mut by_host: BTreeMap<String, Vec<&ObservabilityService>> = BTreeMap::new();
    for service in &plan.services {
        by_host
            .entry(service.host.clone())
            .or_default()
            .push(service);
    }

    let mut hosts = Vec::with_capacity(by_host.len());
    for (host_name, services) in by_host {
        let address = find_host(config, &host_name)
            .map(|host| host.address.clone())
            .unwrap_or_else(|| "127.0.0.1".to_owned());

        let roles: BTreeSet<&str> = services.iter().map(|s| s.role.as_str()).collect();
        let service_names: BTreeSet<&str> = services.iter().map(|s| s.name.as_str()).collect();
        let unit_names: BTreeSet<&str> = services.iter().map(|s| s.unit.as_str()).collect();

        let host_files: Vec<&ConfigFile> = plan
            .files
            .iter()
            .filter(|file| file_belongs_to_host(file, &roles))
            .collect();
        let host_units: Vec<&UnitFile> = plan
            .units
            .iter()
            .filter(|unit| unit_names.contains(unit.name.as_str()))
            .collect();
        let host_credentials: Vec<&CredentialFile> = plan
            .credentials
            .iter()
            .filter(|cred| service_names.contains(cred.service.as_str()))
            .collect();

        let mut steps = Vec::new();
        steps.push(account_and_dirs_step(&roles, &host_credentials));

        if mode == ProvisionMode::Fresh {
            steps.push(verify_binaries_step(&roles));
        }

        for file in &host_files {
            steps.push(config_file_step(file));
        }

        if !host_credentials.is_empty() {
            steps.push(credentials_verify_step(&host_credentials));
        }

        for unit in &host_units {
            steps.push(unit_file_step(unit));
        }

        if !host_units.is_empty() {
            steps.push(daemon_reload_step(&host_units));
        }

        for service in &services {
            steps.push(apply_service_step(service, &host_units, &host_files));
        }

        for service in &services {
            steps.push(verify_service_step(service));
        }

        steps.push(probe_restarts_step(&services));

        let primary_service = services
            .first()
            .map(|service| service.name.clone())
            .unwrap_or_default();
        let primary_port = services.first().map_or(0, |service| service.port);
        let role_summary = roles.into_iter().collect::<Vec<_>>().join(",");

        hosts.push(ProvisionHost {
            id: host_name,
            address,
            role: role_summary,
            service: primary_service,
            port: primary_port,
            cluster: None,
            steps,
        });
    }

    hosts
}

fn file_role(path: &str) -> &'static str {
    match path {
        PROMETHEUS_CONFIG | PROMETHEUS_BASELINE_RULES => "prometheus",
        ALERTMANAGER_CONFIG => "alertmanager",
        GRAFANA_DATASOURCE | GRAFANA_DASHBOARD_PROVIDER | GRAFANA_DASHBOARD => "grafana",
        _ => "prometheus",
    }
}

fn file_belongs_to_host(file: &ConfigFile, roles: &BTreeSet<&str>) -> bool {
    roles.contains(file_role(&file.path))
}

fn binary_for_role(role: &str) -> Option<&'static str> {
    match role {
        "prometheus" => Some(PROMETHEUS_BIN),
        "alertmanager" => Some(ALERTMANAGER_BIN),
        "grafana" => Some(GRAFANA_BIN),
        "node-exporter" => Some(NODE_EXPORTER_BIN),
        "postgres-exporter" => Some(POSTGRES_EXPORTER_BIN),
        _ => None,
    }
}

fn account_and_dirs_step(roles: &BTreeSet<&str>, credentials: &[&CredentialFile]) -> ProvisionStep {
    let mut script = String::from("set -euo pipefail\n");
    script.push_str(&format!(
        "getent group {user} >/dev/null 2>&1 || groupadd --system {user}\nid -u {user} >/dev/null 2>&1 || useradd --system --gid {user} --no-create-home --shell /usr/sbin/nologin {user}\n",
        user = shell_quote(MONITOR_USER)
    ));
    script.push_str(&format!(
        "install -d -m 0755 -o root -g root {bin}\n",
        bin = shell_quote(BIN_DIR)
    ));
    script.push_str(&format!(
        "install -d -m 0700 -o root -g root {creds}\n",
        creds = shell_quote(CREDENTIALS_ROOT)
    ));

    if roles.contains("prometheus") {
        script.push_str(&format!(
            "install -d -m 0755 -o root -g {u} /etc/prometheus {rules}\n",
            u = shell_quote(MONITOR_USER),
            rules = shell_quote(PROMETHEUS_RULES_DIR)
        ));
        script.push_str(&format!(
            "install -d -m 0750 -o {u} -g {u} {data}\n",
            u = shell_quote(MONITOR_USER),
            data = shell_quote(PROMETHEUS_DATA_DIR)
        ));
    }
    if roles.contains("alertmanager") {
        script.push_str(&format!(
            "install -d -m 0755 -o root -g {u} /etc/alertmanager\n",
            u = shell_quote(MONITOR_USER)
        ));
        script.push_str(&format!(
            "install -d -m 0750 -o {u} -g {u} {data}\n",
            u = shell_quote(MONITOR_USER),
            data = shell_quote(ALERTMANAGER_DATA_DIR)
        ));
    }
    if roles.contains("grafana") {
        script.push_str(&format!(
            "install -d -m 0755 -o root -g {u} /etc/grafana/provisioning/datasources /etc/grafana/provisioning/dashboards\n",
            u = shell_quote(MONITOR_USER)
        ));
        script.push_str(&format!(
            "install -d -m 0750 -o {u} -g {u} {data} {data}/dashboards {data}/plugins {logs}\n",
            u = shell_quote(MONITOR_USER),
            data = shell_quote(GRAFANA_DATA_DIR),
            logs = shell_quote(GRAFANA_LOG_DIR)
        ));
    }

    let cred_services: BTreeSet<&str> = credentials.iter().map(|c| c.service.as_str()).collect();
    for service in cred_services {
        let dir = format!("{CREDENTIALS_ROOT}/{service}");
        script.push_str(&format!(
            "install -d -m 0700 -o root -g root {}\n",
            shell_quote(&dir)
        ));
    }

    let check = format!("{}:account-and-dirs", sha256_hex(script.as_bytes()));
    ProvisionStep {
        id: "account-and-dirs".to_owned(),
        description: format!("create {MONITOR_USER} account and observability directories"),
        kind: StepKind::Cluster,
        sensitive: false,
        restart: RestartPolicy::None,
        idempotency_check: check,
        apply: StepApply::RunScript(ScriptSpec {
            privileged: true,
            script,
            secret_refs: Vec::new(),
        }),
    }
}

fn verify_binaries_step(roles: &BTreeSet<&str>) -> ProvisionStep {
    let mut script = String::from("set -euo pipefail\n");
    for role in roles {
        if let Some(binary) = binary_for_role(role) {
            script.push_str(&format!(
                "test -x {bin} || {{ echo 'missing pinned binary {raw}' >&2; exit 3; }}\n",
                bin = shell_quote(binary),
                raw = binary
            ));
        }
    }
    let check = format!("{}:verify-binaries", sha256_hex(script.as_bytes()));
    ProvisionStep {
        id: "verify-binaries".to_owned(),
        description: "verify pinned observability binaries are installed".to_owned(),
        kind: StepKind::Packages,
        sensitive: false,
        restart: RestartPolicy::None,
        idempotency_check: check,
        apply: StepApply::RunScript(ScriptSpec {
            privileged: true,
            script,
            secret_refs: Vec::new(),
        }),
    }
}

fn config_file_step(file: &ConfigFile) -> ProvisionStep {
    let id = format!("config-{}", util::sanitize_component(file_name(&file.path)));
    let owner = if file.path.starts_with(GRAFANA_DATA_DIR) {
        MONITOR_USER
    } else {
        "root"
    };
    let restart = match file_role(&file.path) {
        "prometheus" | "alertmanager" => RestartPolicy::Reload,
        _ => RestartPolicy::RestartIfChanged,
    };
    let check = format!("{}:{}", sha256_hex(file.content.as_bytes()), file.path);
    ProvisionStep {
        id,
        description: format!("write {}", file.path),
        kind: StepKind::ConfigFile,
        sensitive: false,
        restart,
        idempotency_check: check,
        apply: StepApply::WriteFile(FileSpec {
            path: file.path.clone(),
            mode: file.mode,
            owner: owner.to_owned(),
            group: MONITOR_USER.to_owned(),
            content: file.content.clone(),
            secret_refs: Vec::new(),
        }),
    }
}

fn credentials_verify_step(credentials: &[&CredentialFile]) -> ProvisionStep {
    let mut script = String::from("set -euo pipefail\n");
    for cred in credentials {
        let quoted = shell_quote(&cred.path);
        script.push_str(&format!(
            "chown root:root {quoted}\nchmod {mode:04o} {quoted}\ntest -s {quoted}\ntest \"$(stat -c '%U:%a' {quoted})\" = \"root:{mode:o}\"\n",
            mode = cred.mode
        ));
    }
    let check = format!("{}:{CREDENTIALS_STEP_ID}", sha256_hex(script.as_bytes()));
    ProvisionStep {
        id: CREDENTIALS_STEP_ID.to_owned(),
        description: format!(
            "upload and verify {} LoadCredential file(s)",
            credentials.len()
        ),
        kind: StepKind::TlsMaterial,
        sensitive: true,
        restart: RestartPolicy::RestartIfChanged,
        idempotency_check: check,
        apply: StepApply::RunScript(ScriptSpec {
            privileged: true,
            script,
            secret_refs: Vec::new(),
        }),
    }
}

fn unit_file_step(unit: &UnitFile) -> ProvisionStep {
    let id = format!("unit-{}", util::sanitize_component(&unit.name));
    let check = format!("{}:{}", sha256_hex(unit.content.as_bytes()), unit.path);
    ProvisionStep {
        id,
        description: format!("install systemd unit {}", unit.path),
        kind: StepKind::Unit,
        sensitive: false,
        restart: RestartPolicy::RestartIfChanged,
        idempotency_check: check,
        apply: StepApply::WriteFile(FileSpec {
            path: unit.path.clone(),
            mode: 0o644,
            owner: "root".to_owned(),
            group: "root".to_owned(),
            content: unit.content.clone(),
            secret_refs: Vec::new(),
        }),
    }
}

fn daemon_reload_step(units: &[&UnitFile]) -> ProvisionStep {
    let mut digest_input = Vec::new();
    for unit in units {
        digest_input.extend_from_slice(unit.path.as_bytes());
        digest_input.push(0);
        digest_input.extend_from_slice(unit.content.as_bytes());
        digest_input.push(0);
    }
    ProvisionStep {
        id: "daemon-reload".to_owned(),
        description: "systemctl daemon-reload".to_owned(),
        kind: StepKind::Service,
        sensitive: false,
        restart: RestartPolicy::None,
        idempotency_check: format!("daemon-reload:{}", sha256_hex(&digest_input)),
        apply: StepApply::Systemd {
            unit: String::new(),
            action: UnitAction::DaemonReload,
        },
    }
}

fn apply_service_step(
    service: &ObservabilityService,
    units: &[&UnitFile],
    files: &[&ConfigFile],
) -> ProvisionStep {
    let id = format!(
        "{APPLY_STEP_PREFIX}{}",
        util::sanitize_component(&service.name)
    );
    let mut digest_input = Vec::new();
    digest_input.extend_from_slice(service.unit.as_bytes());
    digest_input.push(0);
    for unit in units.iter().filter(|u| u.name == service.unit) {
        digest_input.extend_from_slice(unit.content.as_bytes());
        digest_input.push(0);
    }
    for file in files
        .iter()
        .filter(|f| file_role(&f.path) == service.role.as_str())
    {
        digest_input.extend_from_slice(file.path.as_bytes());
        digest_input.push(0);
        digest_input.extend_from_slice(file.content.as_bytes());
        digest_input.push(0);
    }
    let quoted_unit = shell_quote(&service.unit);
    let script = format!(
        "set -euo pipefail\nsystemctl enable {quoted_unit}\nsystemctl restart {quoted_unit}\nsystemctl is-active --quiet {quoted_unit}\n"
    );
    ProvisionStep {
        id,
        description: format!("enable and start/restart {}", service.unit),
        kind: StepKind::Service,
        sensitive: false,
        restart: RestartPolicy::RestartIfChanged,
        idempotency_check: format!("apply:{}:{}", service.name, sha256_hex(&digest_input)),
        apply: StepApply::RunScript(ScriptSpec {
            privileged: true,
            script,
            secret_refs: Vec::new(),
        }),
    }
}

fn verify_service_step(service: &ObservabilityService) -> ProvisionStep {
    let id = format!("verify-{}", util::sanitize_component(&service.name));
    let command = format!("systemctl is-active {}", shell_quote(&service.unit));
    ProvisionStep {
        id: id.clone(),
        description: format!("verify {} is active", service.unit),
        kind: StepKind::Verify,
        sensitive: false,
        restart: RestartPolicy::None,
        idempotency_check: format!("verify:{}:{id}", sha256_hex(command.as_bytes())),
        apply: StepApply::Verify(VerifySpec {
            command,
            expect: VerifyExpect::Equals {
                value: "active".to_owned(),
            },
        }),
    }
}

fn probe_restarts_step(services: &[&ObservabilityService]) -> ProvisionStep {
    let units: Vec<String> = services.iter().map(|s| shell_quote(&s.unit)).collect();
    let command = format!(
        "systemctl show --property=Id,ActiveState,NRestarts --value {}",
        units.join(" ")
    );
    ProvisionStep {
        id: "probe-restarts".to_owned(),
        description: "read ActiveState/NRestarts of observability units".to_owned(),
        kind: StepKind::Probe,
        sensitive: false,
        restart: RestartPolicy::None,
        idempotency_check: format!("probe:{}:probe-restarts", sha256_hex(command.as_bytes())),
        apply: StepApply::Verify(VerifySpec {
            command,
            expect: VerifyExpect::ExitZero,
        }),
    }
}

/// Convergence loop for one host in the observability plan (mirrors `service_object_storage`).
fn apply_host_steps(
    host: &ProvisionHost,
    host_credentials: &[&CredentialFile],
    resolved: &[PlacementBytes],
    actuator: &mut dyn Actuator,
    options: &ApplyOptions,
) -> Result<HostReport, StepFailure> {
    let host_cred_digest = credential_digest_for(resolved, |cred| {
        host_credentials
            .iter()
            .any(|expected| expected.path == cred.path)
    });
    let mut report = HostReport {
        host: host.id.clone(),
        ..HostReport::default()
    };

    for step in &host.steps {
        let marker = marker_path(&host.id, &step.id);
        let expected = effective_check(step, host_credentials, resolved, &host_cred_digest);
        let current = actuator
            .read_marker(&marker)
            .map_err(|message| failure(host, step, message))?;
        if current.trim() == expected {
            report.skipped.push(step.id.clone());
            continue;
        }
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
        if step.id == CREDENTIALS_STEP_ID {
            upload_credentials(host_credentials, resolved, actuator)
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

fn credential_digest_for(
    credentials: &[PlacementBytes],
    predicate: impl Fn(&PlacementBytes) -> bool,
) -> String {
    let mut buffer: Vec<u8> = Vec::new();
    for credential in credentials.iter().filter(|cred| predicate(cred)) {
        buffer.extend_from_slice(credential.path.as_bytes());
        buffer.push(0);
        buffer.extend_from_slice(&credential.mode.to_le_bytes());
        buffer.push(0);
        buffer.extend_from_slice(&credential.data);
        buffer.push(0);
    }
    util::sha256_bytes(&buffer)
}

fn effective_check(
    step: &ProvisionStep,
    host_credentials: &[&CredentialFile],
    resolved: &[PlacementBytes],
    host_cred_digest: &str,
) -> String {
    if step.id == CREDENTIALS_STEP_ID {
        return format!("{}:{host_cred_digest}", step.idempotency_check);
    }
    if let Some(service_slug) = step.id.strip_prefix(APPLY_STEP_PREFIX) {
        let matching: Vec<&CredentialFile> = host_credentials
            .iter()
            .copied()
            .filter(|cred| util::sanitize_component(&cred.service) == service_slug)
            .collect();
        if !matching.is_empty() {
            let service_digest = credential_digest_for(resolved, |cred| {
                matching.iter().any(|expected| expected.path == cred.path)
            });
            return format!("{}:{service_digest}", step.idempotency_check);
        }
    }
    step.idempotency_check.clone()
}

fn failure(host: &ProvisionHost, step: &ProvisionStep, message: impl Into<String>) -> StepFailure {
    StepFailure {
        host: host.id.clone(),
        step: step.id.clone(),
        message: message.into(),
    }
}

fn upload_credentials(
    expected: &[&CredentialFile],
    resolved: &[PlacementBytes],
    actuator: &mut dyn Actuator,
) -> Result<(), String> {
    for placement in expected {
        let Some(bytes) = resolved
            .iter()
            .find(|candidate| candidate.path == placement.path)
        else {
            return Err(format!(
                "credential {}:{} ({}) was not resolved; nothing after this step was applied",
                placement.service, placement.id, placement.path
            ));
        };
        actuator
            .write_file(&bytes.path, bytes.mode, &bytes.data)
            .map_err(|error| {
                format!(
                    "cannot upload credential {}:{}: {error}",
                    placement.service, placement.id
                )
            })?;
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
                    "the observability plan never carries a secret value in a file".to_owned(),
                );
            }
            actuator.write_file(&file.path, file.mode, file.content.as_bytes())?;
            let script = ownership_script(&file.path, file.mode, &file.owner, &file.group);
            run_checked(actuator, &script, options)
        }
        StepApply::RunScript(script) => {
            if !script.secret_refs.is_empty() {
                return Err(
                    "the observability plan never carries a secret value in a script".to_owned(),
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
                UnitAction::DaemonReload => "systemctl daemon-reload".to_owned(),
                UnitAction::EnableNow => format!("systemctl enable --now {}", shell_quote(unit)),
                UnitAction::Start => format!("systemctl start {}", shell_quote(unit)),
                UnitAction::Reload => format!("systemctl reload {}", shell_quote(unit)),
                UnitAction::Restart => format!("systemctl restart {}", shell_quote(unit)),
                UnitAction::DisableNow => format!("systemctl disable --now {}", shell_quote(unit)),
            };
            run_checked(actuator, &command, options)
        }
        StepApply::Packages { .. } | StepApply::Sql(_) => Err(
            "the observability plan does not use package or SQL steps; refuse to guess".to_owned(),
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

fn resolve_placements(
    config: &PgctlConfig,
    plan: &ObservabilityPlan,
    secrets_path: Option<&Path>,
) -> Result<Vec<PlacementBytes>, String> {
    if plan.credentials.is_empty() {
        return Ok(Vec::new());
    }
    let pki_dir = util::expand_tilde(Path::new(&config.tls.pki_dir));
    let store_path = secrets_path
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("PGCTL_SECRETS_FILE").map(PathBuf::from));
    let mut loaded_secrets: Option<Secrets> = None;

    let mut resolved = Vec::with_capacity(plan.credentials.len());
    for placement in &plan.credentials {
        let data = match placement.source {
            CredentialSource::InternalCa
            | CredentialSource::PrometheusClientCert
            | CredentialSource::PrometheusClientKey => {
                let file = file_name(&placement.path);
                let path = pki_dir.join(file);
                std::fs::read(&path).map_err(|error| {
                    format!(
                        "credential {}:{} needs {}: {error} (run `pgctl pki issue` first)",
                        placement.service,
                        placement.id,
                        path.display()
                    )
                })?
            }
            CredentialSource::GrafanaAdminPassword => {
                let reference = config
                    .observability
                    .grafana
                    .admin_password
                    .as_deref()
                    .ok_or_else(|| {
                        "observability.grafana.admin_password reference is missing".to_owned()
                    })?;
                let secret_name =
                    secret_name_from_ref(reference, "observability.grafana.admin_password")?;
                let secrets =
                    ensure_loaded_secrets(&mut loaded_secrets, store_path.as_deref(), secret_name)?;
                secrets
                    .get(secret_name)
                    .ok_or_else(|| {
                        format!(
                            "secret '{secret_name}' for {}:{} is not in the secrets store",
                            placement.service, placement.id
                        )
                    })?
                    .as_bytes()
                    .to_vec()
            }
            CredentialSource::PostgresDsn => {
                let reference = config
                    .observability
                    .postgres_exporter
                    .data_source
                    .as_deref()
                    .ok_or_else(|| {
                        "observability.postgres_exporter.data_source reference is missing"
                            .to_owned()
                    })?;
                let secret_name =
                    secret_name_from_ref(reference, "observability.postgres_exporter.data_source")?;
                let secrets =
                    ensure_loaded_secrets(&mut loaded_secrets, store_path.as_deref(), secret_name)?;
                secrets
                    .get(secret_name)
                    .ok_or_else(|| {
                        format!(
                            "secret '{secret_name}' for {}:{} is not in the secrets store",
                            placement.service, placement.id
                        )
                    })?
                    .as_bytes()
                    .to_vec()
            }
        };
        resolved.push(PlacementBytes {
            service: placement.service.clone(),
            id: placement.id.clone(),
            path: placement.path.clone(),
            mode: placement.mode,
            data,
        });
    }
    Ok(resolved)
}

fn secret_name_from_ref<'a>(reference: &'a str, field: &str) -> Result<&'a str, String> {
    reference
        .trim()
        .strip_prefix("secret:")
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| format!("{field} must be a secret:<name> reference"))
}

fn ensure_loaded_secrets<'a>(
    cache: &'a mut Option<Secrets>,
    store_path: Option<&Path>,
    needed_name: &str,
) -> Result<&'a Secrets, String> {
    if cache.is_none() {
        let path = store_path.ok_or_else(|| {
            format!(
                "observability needs secret '{needed_name}'; pass --secrets <PATH> with a 0600 NAME=value file or an age-encrypted store"
            )
        })?;
        let map = crate::secrets::load_secret_map_at(path)?;
        *cache = Some(Secrets::from_map(&map));
    }
    cache
        .as_ref()
        .ok_or_else(|| "secrets store failed to initialise".to_owned())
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
            "provision observability requires --file <pgctl.toml> (or the global --config)",
        )
    })?;
    load_storage_file(&path)
        .map(|loaded| loaded.config)
        .map_err(|error| Report::failure(redact::redact_line(&error.to_string())))
}

fn find_host<'a>(config: &'a PgctlConfig, name: &str) -> Option<&'a Host> {
    config.hosts.iter().find(|host| host.name == name)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

fn credential_summary_lines(plan: &ObservabilityPlan) -> Vec<String> {
    plan.credentials
        .iter()
        .map(|placement| {
            format!(
                "  {:<14} {} ({:04o}, {} -> {})",
                "credential",
                placement.path,
                placement.mode,
                placement.service,
                placement.source.as_str()
            )
        })
        .collect()
}

fn run_json(plan: &ObservabilityPlan, reports: &[HostReport], ok: bool) -> String {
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
    serde_json::to_string_pretty(&serde_json::json!({
        "ok": ok,
        "enabled": plan.enabled,
        "monitor_host": plan.monitor_host,
        "hosts": hosts,
    }))
    .unwrap_or_else(|_| "{}".to_owned())
}

/// `pgctl provision plan|apply --target observability`.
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
    let desired = pg_deploy_plan::plan(&config);
    let plan = plan_observability(&config, &desired.services);
    let host_plans = build_host_plans(&config, &plan, mode);
    let json = crate::commands_provision::redact_plan_json(&plan.to_json_pretty());

    let mut stderr: Vec<String> = plan
        .notes
        .iter()
        .map(|note| {
            redact::redact_line(&format!(
                "note [{}] {}: {}",
                note.code, note.path, note.message
            ))
        })
        .collect();

    if let Some(out) = out {
        let payload = format!("{json}\n");
        if let Err(error) = util::write_atomic(out, payload.as_bytes(), 0o600) {
            return Report::failure(format!("{}: {error}", out.display()));
        }
        stderr.push(format!("wrote {}", out.display()));
    }

    if !execute {
        let mut lines = plan.summary_lines();
        for host in &host_plans {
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
        if !plan.credentials.is_empty() {
            lines.push("  credentials (resolved and uploaded with --execute)".to_owned());
            lines.extend(credential_summary_lines(&plan));
        }
        let stdout = if cli.json {
            vec![json]
        } else {
            vec![json, lines.join("\n")]
        };
        return Report {
            exit: EXIT_OK,
            stdout,
            stderr,
        };
    }

    if !plan.enabled || host_plans.is_empty() {
        let summary = if cli.json {
            run_json(&plan, &[], true)
        } else if plan.enabled {
            "observability: enabled but no monitor host was planned; nothing was changed".to_owned()
        } else {
            "observability: disabled; nothing was changed".to_owned()
        };
        return Report {
            exit: EXIT_OK,
            stdout: vec![json, summary],
            stderr,
        };
    }

    // Fail closed before opening any SSH connection: every planned host must exist in `hosts[]`.
    for host_plan in &host_plans {
        if find_host(&config, &host_plan.id).is_none() {
            stderr.push(format!(
                "host '{}' is not in pgctl.toml hosts[]; nothing was changed",
                host_plan.id
            ));
            return Report {
                exit: EXIT_FAILURE,
                stdout: vec![json],
                stderr,
            };
        }
    }

    // Resolve every PKI and secret-store credential before touching any host.
    let credentials = match resolve_placements(&config, &plan, exec.secrets.as_deref()) {
        Ok(credentials) => credentials,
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

    let known_path = exec.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known = match KnownHosts::load(&known_path) {
        Ok(known) => known,
        Err(error) => {
            return Report::failure(format!("{}: {error}", known_path.display()));
        }
    };
    let state = exec.state_dir.clone().unwrap_or_else(default_state_dir);
    let secret_map = exec
        .secrets
        .clone()
        .or_else(|| std::env::var_os("PGCTL_SECRETS_FILE").map(PathBuf::from))
        .and_then(|path| crate::secrets::load_secret_map_at(&path).ok());
    let policy = config.deployment.known_hosts_policy;
    let options = ApplyOptions {
        dry_run: false,
        timeout: Duration::from_secs(exec.timeout_seconds.max(1)),
    };

    let mut reports = Vec::with_capacity(host_plans.len());
    for host_plan in &host_plans {
        let Some(host) = find_host(&config, &host_plan.id) else {
            stderr.push(format!(
                "host '{}' is not in pgctl.toml hosts[]; nothing was changed",
                host_plan.id
            ));
            return Report {
                exit: EXIT_FAILURE,
                stdout: vec![json],
                stderr,
            };
        };
        let lock = match HostLock::acquire(&state, &host_plan.id) {
            Ok(lock) => lock,
            Err(error) => {
                stderr.push(format!("{}: {error}", host_plan.id));
                return Report {
                    exit: EXIT_FAILURE,
                    stdout: vec![json],
                    stderr,
                };
            }
        };
        let mut target = SshTarget::from_host(host);
        if crate::ssh::is_local_host(&target.address) && target.key_path.is_none() {
            target.address = format!("local://{}", target.address);
        }
        let sudo = crate::config_load::resolve_sudo_password(
            host,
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
                    stderr.push(format!("{}: {error}", host_plan.id));
                    return Report {
                        exit: EXIT_FAILURE,
                        stdout: vec![json],
                        stderr,
                    };
                }
            };
        let service_names: BTreeSet<&str> = plan
            .services
            .iter()
            .filter(|service| service.host == host_plan.id)
            .map(|service| service.name.as_str())
            .collect();
        let host_creds: Vec<&CredentialFile> = plan
            .credentials
            .iter()
            .filter(|cred| service_names.contains(cred.service.as_str()))
            .collect();

        let outcome = {
            let mut actuator = RemoteActuator::new(&mut runner);
            apply_host_steps(
                host_plan,
                &host_creds,
                &credentials,
                &mut actuator,
                &options,
            )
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
                let partial = run_json(&plan, &reports, false);
                return Report {
                    exit: EXIT_FAILURE,
                    stdout: vec![json, partial],
                    stderr,
                };
            }
        }
    }

    let summary = if cli.json {
        run_json(&plan, &reports, true)
    } else {
        let mut lines = vec![format!(
            "observability converged across {} host(s); {} credential file(s) placed",
            reports.len(),
            credentials.len()
        )];
        for report in &reports {
            lines.push(format!(
                "  {}: {} changed, {} unchanged, {} fact(s)",
                report.host,
                report.changed.len(),
                report.skipped.len(),
                report.facts.len()
            ));
        }
        lines.join("\n")
    };
    Report {
        exit: EXIT_OK,
        stdout: vec![json, summary],
        stderr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use pg_deploy_config::{Environment, Role};

    use crate::ssh::CommandOutput;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn test_cli() -> Cli {
        cli(&["pgctl", "provision", "plan", "--target", "observability"])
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

    fn enabled_config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("db-1", Role::PgPrimary, "10.0.0.21"),
            host("core-1", Role::Core, "10.0.0.11"),
            host("mon-1", Role::Admin, "10.0.0.40"),
        ];
        config.observability.enabled = true;
        config.observability.host = Some("mon-1".to_owned());
        config.observability.grafana.admin_password = Some("secret:grafana_admin_pw".to_owned());
        config.observability.postgres_exporter.data_source =
            Some("secret:pg_exporter_dsn".to_owned());
        config
    }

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
            let stdout = if script.starts_with("systemctl is-active ") {
                b"active\n".to_vec()
            } else {
                b"0\n".to_vec()
            };
            Ok(CommandOutput {
                status: 0,
                stdout,
                stderr: Vec::new(),
            })
        }
    }

    fn fixture_credentials(plan: &ObservabilityPlan) -> Vec<PlacementBytes> {
        plan.credentials
            .iter()
            .map(|cred| PlacementBytes {
                service: cred.service.clone(),
                id: cred.id.clone(),
                path: cred.path.clone(),
                mode: cred.mode,
                data: format!("fixture-{}-{}", cred.service, cred.id).into_bytes(),
            })
            .collect()
    }

    #[test]
    fn disabled_observability_prints_disabled_json_and_exits_ok() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let config = PgctlConfig::new(Environment::Development);
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let report = run(
            &test_cli(),
            Some(path.clone()),
            "update",
            false,
            None,
            &exec_args(),
        );
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("valid JSON");
        assert_eq!(parsed["schema"], "pgctl.observability-plan/v1");
        assert_eq!(parsed["enabled"], false);
        assert!(report.stdout[1].contains("observability: disabled"));

        // Executing a disabled stack succeeds without touching SSH or known_hosts.
        let applied = run(&test_cli(), Some(path), "update", true, None, &exec_args());
        assert_eq!(applied.exit, EXIT_OK, "{applied:?}");
    }

    #[test]
    fn dry_run_lists_hosts_steps_and_credentials_and_writes_out() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let out = dir.path().join("obs-plan.json");
        std::fs::write(
            &path,
            toml::to_string_pretty(&enabled_config()).expect("toml"),
        )
        .expect("write");

        let report = run(
            &test_cli(),
            Some(path),
            "fresh",
            false,
            Some(&out),
            &exec_args(),
        );
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("valid JSON");
        assert_eq!(parsed["enabled"], true);
        assert_eq!(parsed["monitor_host"], "mon-1");
        let summary = &report.stdout[1];
        assert!(summary.contains("mon-1"), "{summary}");
        assert!(summary.contains("verify-binaries"), "{summary}");
        assert!(summary.contains("credential"), "{summary}");
        assert!(summary.contains("grafana-admin-password"), "{summary}");
        let written = std::fs::read_to_string(&out).expect("written plan");
        assert!(written.contains("pgctl.observability-plan/v1"));
    }

    #[test]
    fn execute_converges_and_second_run_is_idempotent() {
        let config = enabled_config();
        let desired = pg_deploy_plan::plan(&config);
        let plan = plan_observability(&config, &desired.services);
        let hosts = build_host_plans(&config, &plan, ProvisionMode::Update);
        let mon = hosts
            .iter()
            .find(|h| h.id == "mon-1")
            .expect("monitor host plan");
        let mon_services: BTreeSet<&str> = plan
            .services
            .iter()
            .filter(|s| s.host == "mon-1")
            .map(|s| s.name.as_str())
            .collect();
        let mon_creds: Vec<&CredentialFile> = plan
            .credentials
            .iter()
            .filter(|c| mon_services.contains(c.service.as_str()))
            .collect();
        let resolved = fixture_credentials(&plan);
        let mut actuator = FakeHost::default();

        let first = apply_host_steps(
            mon,
            &mon_creds,
            &resolved,
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("first apply");
        assert!(!first.changed.is_empty());
        assert!(first.skipped.is_empty());
        assert!(actuator.files.contains_key(PROMETHEUS_CONFIG));
        assert!(actuator.files.contains_key(GRAFANA_DASHBOARD));
        let grafana_cred = mon_creds
            .iter()
            .find(|c| c.source == CredentialSource::GrafanaAdminPassword)
            .expect("grafana cred");
        assert_eq!(actuator.files[&grafana_cred.path].0, 0o400);

        let probes = mon
            .steps
            .iter()
            .filter(|step| step.kind == StepKind::Probe)
            .count();
        let second = apply_host_steps(
            mon,
            &mon_creds,
            &resolved,
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("second apply");
        assert!(second.changed.is_empty(), "{second:?}");
        assert_eq!(second.skipped.len(), mon.steps.len() - probes);
        assert_eq!(second.facts.len(), probes);

        // Rotating Grafana's password re-uploads credentials and restarts Grafana only.
        let mut rotated = resolved.clone();
        for item in &mut rotated {
            if item.path == grafana_cred.path {
                item.data = b"rotated-pw".to_vec();
            }
        }
        let third = apply_host_steps(
            mon,
            &mon_creds,
            &rotated,
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("third apply");
        assert!(third.changed.contains(&CREDENTIALS_STEP_ID.to_owned()));
        assert!(third.changed.contains(&"apply-pg-grafana".to_owned()));
        assert!(!third.changed.contains(&"apply-pg-alertmanager".to_owned()));
    }

    #[test]
    fn execute_without_secrets_or_hosts_fails_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        std::fs::write(
            &path,
            toml::to_string_pretty(&enabled_config()).expect("toml"),
        )
        .expect("write");

        let missing_secrets = run(&test_cli(), Some(path), "update", true, None, &exec_args());
        assert_eq!(missing_secrets.exit, EXIT_PRECONDITION);
        assert!(missing_secrets
            .stderr
            .iter()
            .any(|line| line.contains("--secrets") || line.contains("secret")));

        let mut no_hosts = PgctlConfig::new(Environment::Development);
        no_hosts.observability.enabled = true;
        let path2 = dir.path().join("no-hosts.toml");
        std::fs::write(&path2, toml::to_string_pretty(&no_hosts).expect("toml")).expect("write");
        let unassigned = run(&test_cli(), Some(path2), "update", true, None, &exec_args());
        assert_eq!(unassigned.exit, EXIT_FAILURE);
        assert!(unassigned
            .stderr
            .iter()
            .any(|line| line.contains("unassigned")));
    }

    #[test]
    fn usage_and_mode_errors_return_exit_usage() {
        let report = run(&test_cli(), None, "update", false, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_USAGE);

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        std::fs::write(&path, "").expect("write");
        let bad_mode = run(
            &test_cli(),
            Some(path),
            "invalid",
            false,
            None,
            &exec_args(),
        );
        assert_eq!(bad_mode.exit, crate::commands::EXIT_USAGE);
    }

    #[test]
    fn markers_are_path_safe() {
        assert_eq!(
            marker_path("mon-1", "config-prometheus.yml"),
            "/var/lib/pgctl/state/provision/observability/mon-1/config-prometheus.yml.check"
        );
        let hostile = marker_path("../etc", "a b");
        assert!(hostile.starts_with("/var/lib/pgctl/state/provision/observability/"));
        assert!(!hostile.contains("/etc/"));
    }
}
