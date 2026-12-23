//! Single-node zero-downtime handoff (D3-T02 / the historical compatibility note).
//!
//! Chapter 7 §10: a stateless Rust service binds its listener with `SO_REUSEPORT`. A release
//! update starts the new binary as `pg-<service>@next.service` beside the running unit, waits for
//! the private readiness port to report the new release id, switches the per-service current link
//! (`/opt/pg/services/<service>/current`; the `/opt/pg/releases` tree stays node-wide), drains the
//! old unit with `SIGTERM` (bounded by `TimeoutStopSec=15`), starts the main unit from the new
//! release, and finally stops `@next`. There is never a window without a listener.
//!
//! The planner ([`HandoffPlan`]) is pure: it renders steps, commands, readiness probes and
//! invariants, and never touches a host. The executor ([`execute_all`]) is local-only: it refuses a
//! remote host, a missing systemd, a second `@next`, or a release that is already current before
//! it changes anything. Tests drive it with [`Runner`]/[`Prober`] fakes; no test starts systemd.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use pg_deploy_config::ImplKind;
use pg_deploy_plan::diff::{PlanDiff, RestartPlan, ServiceView};
use pg_deploy_plan::systemd::{
    binary_for, instance_unit_name, next_readiness_port, readiness_port, render_handoff_units,
    render_handoff_units_with_options, service_current_link, service_next_link, supports_handoff,
    template_unit_name, unit_name, UnitOptions, HANDOFF_DRAIN_SECONDS,
    HANDOFF_READY_TIMEOUT_SECONDS, NEXT_INSTANCE, RELEASE_ROOT, SERVICE_LINK_ROOT,
};
use pg_deploy_plan::{Plan, PlannedService};

use crate::release::manifest::Manifest;

/// `deploy-plan.json` schema written next to a release manifest.
pub const DEPLOY_PLAN_SCHEMA: u32 = 1;
/// `handoff` plan schema.
pub const HANDOFF_SCHEMA: u32 = 1;

/// The part of a release plan a deploy needs (the archive's `rendered/plan.json` is a full
/// [`Plan`]; this sidecar is small, deserialisable and written next to the manifest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployPlan {
    /// Schema.
    pub schema: u32,
    /// Release id when the sidecar belongs to a built release.
    pub release: Option<String>,
    /// Planned services.
    pub services: Vec<DeployService>,
}

/// One planned service in the deploy sidecar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployService {
    /// Service name.
    pub name: String,
    /// Host name.
    pub host: String,
    /// Implementation.
    #[serde(rename = "impl")]
    pub implementation: ImplKind,
    /// Listener port.
    pub port: u16,
    /// systemd unit base name.
    pub systemd_unit: String,
    /// Instances.
    pub replicas: u16,
}

impl DeployPlan {
    /// Project a full plan into the deploy sidecar.
    #[must_use]
    pub fn from_plan(plan: &Plan, release: Option<String>) -> Self {
        Self {
            schema: DEPLOY_PLAN_SCHEMA,
            release,
            services: plan
                .services
                .iter()
                .map(|service| DeployService {
                    name: service.name.clone(),
                    host: service.host.clone(),
                    implementation: service.impl_,
                    port: service.port,
                    systemd_unit: service.systemd_unit.clone(),
                    replicas: service.replicas,
                })
                .collect(),
        }
    }

    /// Rebuild a plan for [`pg_deploy_plan::diff::plan_diff_with_artifacts`].
    #[must_use]
    pub fn to_plan(&self) -> Plan {
        Plan {
            hosts: Vec::new(),
            services: self
                .services
                .iter()
                .map(|service| PlannedService {
                    name: service.name.clone(),
                    host: service.host.clone(),
                    impl_: service.implementation,
                    port: service.port,
                    systemd_unit: service.systemd_unit.clone(),
                    depends_on: Vec::new(),
                    replicas: service.replicas,
                    upstreams: Vec::new(),
                    sandbox_upstreams: Vec::new(),
                    tls: false,
                })
                .collect(),
            core_pools: Vec::new(),
            warnings: Vec::new(),
        }
    }

    /// Write the sidecar (0644, atomic).
    pub fn write(&self, path: &Path) -> Result<(), String> {
        let text = crate::util::json_pretty(self).map_err(|error| error.to_string())?;
        crate::util::write_atomic(path, text.as_bytes(), 0o644)
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    /// Load a sidecar and validate its schema.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let plan: Self =
            serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        if plan.schema != DEPLOY_PLAN_SCHEMA {
            return Err(format!(
                "{}: deploy plan schema {} is not supported (expected {DEPLOY_PLAN_SCHEMA})",
                path.display(),
                plan.schema
            ));
        }
        Ok(plan)
    }

    /// Load `deploy-plan.json` from a release's manifest directory when present.
    pub fn load_next_to_manifest(manifest_path: &Path) -> Result<Option<Self>, String> {
        let path = manifest_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("deploy-plan.json");
        if !path.is_file() {
            return Ok(None);
        }
        Self::load(&path).map(Some)
    }
}

/// The services whose release binary differs from the previous release.
#[must_use]
pub fn changed_services(
    previous: Option<&Manifest>,
    next: &Manifest,
    desired: &DeployPlan,
) -> BTreeSet<String> {
    let Some(previous) = previous else {
        return BTreeSet::new();
    };
    let previous_hashes = binary_hashes(previous);
    let next_hashes = binary_hashes(next);
    let mut changed = BTreeSet::new();
    for service in &desired.services {
        if service.implementation != ImplKind::Rs {
            continue;
        }
        let Some(binary) = binary_for(&service.name) else {
            continue;
        };
        let before = previous_hashes.get(binary);
        let after = next_hashes.get(binary);
        if before != after {
            changed.insert(service.name.clone());
        }
    }
    changed
}

fn binary_hashes(manifest: &Manifest) -> BTreeMap<String, String> {
    manifest
        .binaries
        .iter()
        .map(|entry| {
            let name = entry.path.strip_prefix("bin/").unwrap_or(&entry.path);
            (name.to_owned(), entry.sha256.clone())
        })
        .collect()
}

/// What `pgctl handoff` does at one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum HandoffAction {
    /// Check the preconditions without changing anything.
    Preflight,
    /// Point the per-service next link at the new release and write `next.env`.
    StageNext,
    /// `systemctl start pg-<service>@next.service`.
    StartNext,
    /// Wait for the private readiness port to report `status=ok` and the new release.
    WaitNextReady,
    /// Compare the per-service next link with the release directory.
    VerifyNextRelease,
    /// Atomically switch the per-service current link and write `current.env`.
    MarkCurrent,
    /// Send `SIGTERM` to the old unit with `systemctl stop --no-block`.
    DrainOld,
    /// Wait until the old unit is no longer active, bounded by `TimeoutStopSec`.
    WaitOldStopped,
    /// `systemctl stop` the old unit (also cancels `Restart=always`).
    StopOld,
    /// `systemctl start` the main unit, now from the new per-service current link.
    StartCurrent,
    /// Wait for the main unit's readiness port to report the new release.
    WaitCurrentReady,
    /// Drain and stop `@next`, then remove the per-service next link.
    StopNext,
    /// Assert exactly one unit is active and the current link is the new release.
    VerifyHandoff,
}

impl HandoffAction {
    /// Stable kebab-case label.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preflight => "preflight",
            Self::StageNext => "stage-next",
            Self::StartNext => "start-next",
            Self::WaitNextReady => "wait-next-ready",
            Self::VerifyNextRelease => "verify-next-release",
            Self::MarkCurrent => "mark-current",
            Self::DrainOld => "drain-old",
            Self::WaitOldStopped => "wait-old-stopped",
            Self::StopOld => "stop-old",
            Self::StartCurrent => "start-current",
            Self::WaitCurrentReady => "wait-current-ready",
            Self::StopNext => "stop-next",
            Self::VerifyHandoff => "verify-handoff",
        }
    }
}

/// What to do when a step fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailureAction {
    /// Stop before touching anything.
    Refuse,
    /// Stop `@next`, restore the per-service next link, and leave the old unit serving.
    AbortKeepOld,
    /// Restore the per-service current link, stop `@next`, and restart the old unit.
    RollbackToOld,
    /// The old unit is already stopped; keep `@next` serving and do not touch it.
    KeepNextServing,
    /// The new main unit is serving; retry stopping `@next`.
    RetryStopNext,
    /// Stop and require an operator.
    Manual,
}

impl FailureAction {
    /// Stable kebab-case label.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Refuse => "refuse",
            Self::AbortKeepOld => "abort-keep-old",
            Self::RollbackToOld => "rollback-to-old",
            Self::KeepNextServing => "keep-next-serving",
            Self::RetryStopNext => "retry-stop-next",
            Self::Manual => "manual",
        }
    }

    /// One sentence an operator can act on.
    #[must_use]
    pub fn description(self) -> &'static str {
        match self {
            Self::Refuse => "nothing was changed",
            Self::AbortKeepOld => {
                "stop @next, restore the per-service next link, and leave the old unit serving"
            }
            Self::RollbackToOld => {
                "restore the per-service current link to the previous release, stop @next, and restart the old unit"
            }
            Self::KeepNextServing => {
                "the old unit is already stopped; keep @next serving and do not stop it"
            }
            Self::RetryStopNext => "the new main unit is serving; retry stopping @next",
            Self::Manual => "stop and require an operator",
        }
    }
}

/// One step of the handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HandoffStep {
    /// 1-based order.
    pub index: u8,
    /// Action.
    pub action: HandoffAction,
    /// Shell-equivalent command (informational for probes).
    pub command: String,
    /// Why the step exists.
    pub detail: String,
    /// Wait budget for probe/poll steps.
    pub timeout_seconds: Option<u32>,
    /// Failure path.
    pub on_failure: FailureAction,
}

/// Readiness probe of one instance (loopback only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReadinessProbe {
    /// `http://127.0.0.1:<port>/health`.
    pub url: String,
    /// Loopback port.
    pub port: u16,
    /// Release id the payload must report.
    pub expected_release: String,
    /// `ok` when the probe is healthy.
    pub expected_status: String,
    /// Overall wait budget.
    pub timeout_seconds: u32,
    /// Delay between probes.
    pub interval_millis: u32,
}

/// One per-instance environment file written by the handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EnvironmentEntry {
    /// Absolute path (`/etc/pg/<service>/next.env`).
    pub path: String,
    /// File content.
    pub contents: String,
    /// Unix mode.
    pub mode: u32,
}

/// When a handoff unit file is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum HandoffInstall {
    /// Template and `@next` drop-in: installed before `@next` starts.
    Next,
    /// Current-unit drop-in: installed only after the per-service current link switches.
    Current,
}

/// One unit or drop-in installed by the handoff, relative to `/etc/systemd/system`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HandoffFile {
    /// Relative path (`pg-core-back@.service`, `pg-core-back@next.service.d/handoff.conf`).
    pub path: String,
    /// Full content.
    pub content: String,
    /// Install stage.
    pub install: HandoffInstall,
}

/// A safety property of the handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HandoffInvariant {
    /// Stable id.
    pub id: &'static str,
    /// What must hold.
    pub statement: String,
    /// How it is enforced.
    pub enforced_by: &'static str,
}

/// The complete handoff plan of one service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HandoffPlan {
    /// Schema.
    pub schema: u32,
    /// Service name.
    pub service: String,
    /// Host name.
    pub host: String,
    /// Listener port.
    pub port: u16,
    /// New release id.
    pub release: String,
    /// Release currently serving, when known.
    pub previous_release: Option<String>,
    /// Why the service is a handoff candidate.
    pub reason: String,
    /// Main unit (`pg-core-back.service`).
    pub unit: String,
    /// `@next` unit (`pg-core-back@next.service`).
    pub next_unit: String,
    /// Template unit (`pg-core-back@.service`).
    pub template_unit: String,
    /// Per-service current link (`/opt/pg/services/<service>/current`).
    pub current_link: String,
    /// Per-service next link (`/opt/pg/services/<service>/next`).
    pub next_link: String,
    /// `/opt/pg/releases`.
    pub release_root: String,
    /// Readiness probe of the current instance.
    pub current_readiness: ReadinessProbe,
    /// Readiness probe of the next instance.
    pub next_readiness: ReadinessProbe,
    /// `next.env` written before `@next` starts.
    pub next_env: EnvironmentEntry,
    /// `current.env` written when the current link switches.
    pub current_env: EnvironmentEntry,
    /// Unit files installed before `@next` starts (template, `@next` drop-in, current drop-in).
    pub units: Vec<HandoffFile>,
    /// Ordered steps.
    pub steps: Vec<HandoffStep>,
    /// Safety properties.
    pub invariants: Vec<HandoffInvariant>,
}

impl HandoffPlan {
    /// Build the plan of one service selected by the diff.
    pub fn new(
        service: &ServiceView,
        release: &str,
        previous_release: Option<&str>,
        reason: &str,
    ) -> Result<Self, String> {
        Self::new_with_options(service, release, previous_release, reason, None)
    }

    /// Build the plan of one service with explicit unit/credential/cgroup options for `@.service`.
    pub fn new_with_options(
        service: &ServiceView,
        release: &str,
        previous_release: Option<&str>,
        reason: &str,
        unit_options: Option<&UnitOptions<'_>>,
    ) -> Result<Self, String> {
        if service.implementation != ImplKind::Rs || !supports_handoff(&service.name) {
            return Err(format!(
                "service '{}' is not handoff-eligible (stateful, provisioner-managed or not Rust)",
                service.name
            ));
        }
        validate_release_id(release)?;
        if let Some(previous) = previous_release {
            validate_release_id(previous)?;
        }
        let unit = unit_name(&service.systemd_unit);
        let next_unit = instance_unit_name(&service.systemd_unit, NEXT_INSTANCE);
        let template_unit = template_unit_name(&service.systemd_unit);
        let current_port = readiness_port(service.port).ok_or_else(|| {
            format!(
                "service '{}' listens on {}; no free loopback readiness port below 65536",
                service.name, service.port
            )
        })?;
        let next_port = next_readiness_port(service.port).ok_or_else(|| {
            format!(
                "service '{}' listens on {}; no free next readiness port below 65536",
                service.name, service.port
            )
        })?;
        let current_url = format!("http://127.0.0.1:{current_port}/health");
        let next_url = format!("http://127.0.0.1:{next_port}/health");
        let release_path = format!("{}/{release}", RELEASE_ROOT);
        let next_env_path = format!("/etc/pg/{}/next.env", service.name);
        let current_env_path = format!("/etc/pg/{}/current.env", service.name);
        let next_env = EnvironmentEntry {
            path: next_env_path.clone(),
            contents: format!(
                "APP_RELEASE={release}\nPGCTL_INSTANCE={NEXT_INSTANCE}\nPGCTL_READINESS_PORT={next_port}\n"
            ),
            mode: 0o644,
        };
        let current_env = EnvironmentEntry {
            path: current_env_path.clone(),
            contents: format!(
                "APP_RELEASE={release}\nPGCTL_INSTANCE=current\nPGCTL_READINESS_PORT={current_port}\n"
            ),
            mode: 0o644,
        };
        let planned = PlannedService {
            name: service.name.clone(),
            host: service.host.clone(),
            impl_: service.implementation,
            port: service.port,
            systemd_unit: service.systemd_unit.clone(),
            depends_on: Vec::new(),
            replicas: service.replicas,
            upstreams: Vec::new(),
            sandbox_upstreams: Vec::new(),
            tls: false,
        };
        let raw_units = match unit_options {
            Some(opts) => render_handoff_units_with_options(&planned, opts),
            None => render_handoff_units(&planned),
        };
        let units: Vec<HandoffFile> = raw_units
            .into_iter()
            .map(|unit| {
                let install = if unit.path.contains("@next") || unit.path.ends_with("@.service") {
                    HandoffInstall::Next
                } else {
                    HandoffInstall::Current
                };
                HandoffFile {
                    path: unit.path,
                    content: unit.content,
                    install,
                }
            })
            .collect();
        if units.len() != 3 {
            return Err(format!(
                "service '{}' did not render the three handoff units",
                service.name
            ));
        }
        let current_link = service_current_link(&service.name);
        let next_link = service_next_link(&service.name);
        let steps = handoff_steps(
            &unit,
            &next_unit,
            &release_path,
            &current_link,
            &next_link,
            &next_env_path,
            &current_env_path,
            service.port,
            current_port,
            next_port,
        );
        let invariants = handoff_invariants(&unit, &next_unit, &current_link, &next_link);
        Ok(Self {
            schema: HANDOFF_SCHEMA,
            service: service.name.clone(),
            host: service.host.clone(),
            port: service.port,
            release: release.to_owned(),
            previous_release: previous_release.map(str::to_owned),
            reason: reason.to_owned(),
            unit,
            next_unit,
            template_unit,
            current_link,
            next_link,
            release_root: RELEASE_ROOT.to_owned(),
            current_readiness: ReadinessProbe {
                url: current_url,
                port: current_port,
                expected_release: release.to_owned(),
                expected_status: "ok".to_owned(),
                timeout_seconds: HANDOFF_READY_TIMEOUT_SECONDS,
                interval_millis: 500,
            },
            next_readiness: ReadinessProbe {
                url: next_url,
                port: next_port,
                expected_release: release.to_owned(),
                expected_status: "ok".to_owned(),
                timeout_seconds: HANDOFF_READY_TIMEOUT_SECONDS,
                interval_millis: 500,
            },
            next_env,
            current_env,
            units,
            steps,
            invariants,
        })
    }

    /// Build the plans selected by a release diff.
    pub fn from_diff(
        diff: &PlanDiff,
        release: &str,
        previous_release: Option<&str>,
    ) -> Result<Vec<Self>, String> {
        let mut plans = Vec::new();
        for change in diff
            .changes
            .iter()
            .filter(|change| change.restart == RestartPlan::Handoff)
        {
            let Some(service) = change.desired.as_ref() else {
                continue;
            };
            plans.push(Self::new(
                service,
                release,
                previous_release,
                change.restart_reason,
            )?);
        }
        Ok(plans)
    }

    /// Human-readable plan (no execution).
    #[must_use]
    pub fn render_lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!(
                "handoff {} on {} (release {}, previous {})",
                self.service,
                self.host,
                self.release,
                self.previous_release.as_deref().unwrap_or("unknown")
            ),
            format!("  unit     {} -> {}", self.unit, self.next_unit),
            format!("  links    {} / {}", self.current_link, self.next_link),
            format!(
                "  port     {} (SO_REUSEPORT); readiness {} / {}",
                self.port, self.current_readiness.url, self.next_readiness.url
            ),
            format!("  reason   {}", self.reason),
        ];
        for step in &self.steps {
            lines.push(format!(
                "  {:>2}. {:<18} {}",
                step.index,
                step.action.as_str(),
                step.command
            ));
            if step.on_failure != FailureAction::Refuse {
                lines.push(format!(
                    "      on failure: {} ({})",
                    step.on_failure.as_str(),
                    step.on_failure.description()
                ));
            }
        }
        for invariant in &self.invariants {
            lines.push(format!(
                "  invariant {:<24} {}",
                invariant.id, invariant.statement
            ));
        }
        lines
    }
}

fn validate_release_id(release: &str) -> Result<(), String> {
    if release.trim().is_empty()
        || release.starts_with('-')
        || release.contains('/')
        || release.contains('\\')
        || release.contains("..")
        || release.chars().any(char::is_whitespace)
    {
        return Err(format!(
            "release id '{release}' is not a single path component (no '/', '..' or whitespace)"
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn handoff_steps(
    unit: &str,
    next_unit: &str,
    release_path: &str,
    current_link: &str,
    next_link: &str,
    next_env: &str,
    current_env: &str,
    port: u16,
    current_ready: u16,
    next_ready: u16,
) -> Vec<HandoffStep> {
    let mut steps = Vec::new();
    let mut push = |action: HandoffAction,
                    command: String,
                    detail: &str,
                    timeout_seconds: Option<u32>,
                    on_failure: FailureAction| {
        steps.push(HandoffStep {
            index: u8::try_from(steps.len() + 1).unwrap_or(u8::MAX),
            action,
            command,
            detail: detail.to_owned(),
            timeout_seconds,
            on_failure,
        });
    };

    push(
        HandoffAction::Preflight,
        format!(
            "systemctl is-active --quiet {unit} && ! systemctl is-active --quiet {next_unit}"
        ),
        "the current unit is active, @next is not running, the release directory exists and the host is local",
        None,
        FailureAction::Refuse,
    );
    push(
        HandoffAction::StageNext,
        format!("ln -sfn {release_path} {next_link} && write {next_env}"),
        "install the handoff template/drop-ins, point the per-service next link at the new release and give @next its APP_RELEASE and readiness port",
        None,
        FailureAction::AbortKeepOld,
    );
    push(
        HandoffAction::StartNext,
        format!("systemctl daemon-reload && systemctl start {next_unit}"),
        "load the rendered template/drop-ins and start the staged release beside the current unit (SO_REUSEPORT, same port)",
        None,
        FailureAction::AbortKeepOld,
    );
    push(
        HandoffAction::WaitNextReady,
        format!("curl -fsS http://127.0.0.1:{next_ready}/health"),
        "wait until @next reports status=ok and the new release id on its private readiness port",
        Some(HANDOFF_READY_TIMEOUT_SECONDS),
        FailureAction::AbortKeepOld,
    );
    push(
        HandoffAction::VerifyNextRelease,
        format!("readlink -f {next_link}"),
        "the running @next unit must be the staged release, not a stale symlink",
        None,
        FailureAction::AbortKeepOld,
    );
    push(
        HandoffAction::MarkCurrent,
        format!("ln -sfn {release_path} {current_link}.next && mv -Tf {current_link}.next {current_link} && write {current_env}"),
        "atomically publish the new release to the main unit's ExecStart path",
        None,
        FailureAction::RollbackToOld,
    );
    push(
        HandoffAction::DrainOld,
        format!("systemctl stop --no-block {unit}"),
        "SIGTERM the old instance; it stops accepting and drains while @next serves",
        None,
        FailureAction::RollbackToOld,
    );
    push(
        HandoffAction::WaitOldStopped,
        format!("systemctl is-active {unit}"),
        "wait for the old instance to exit within TimeoutStopSec (the unit must be inactive)",
        Some(HANDOFF_DRAIN_SECONDS),
        FailureAction::RollbackToOld,
    );
    push(
        HandoffAction::StopOld,
        format!("systemctl stop {unit}"),
        "finish the stop and cancel Restart=always for the old instance",
        None,
        FailureAction::RollbackToOld,
    );
    push(
        HandoffAction::StartCurrent,
        format!("systemctl daemon-reload && systemctl start {unit}"),
        "load the current-unit drop-in and start the main unit from the new per-service current link while @next still serves",
        None,
        FailureAction::KeepNextServing,
    );
    push(
        HandoffAction::WaitCurrentReady,
        format!("curl -fsS http://127.0.0.1:{current_ready}/health"),
        "wait until the main unit reports the new release on its readiness port",
        Some(HANDOFF_READY_TIMEOUT_SECONDS),
        FailureAction::KeepNextServing,
    );
    push(
        HandoffAction::StopNext,
        format!("systemctl stop {next_unit} && rm -f {next_link}"),
        "drain @next; the new main unit now owns the port",
        None,
        FailureAction::RetryStopNext,
    );
    let verify_detail = format!(
        "exactly one unit is active on port {port} and the current link is the new release"
    );
    push(
        HandoffAction::VerifyHandoff,
        format!(
            "test \"$(readlink -f {current_link})\" = {release_path} && systemctl is-active --quiet {unit} && ! systemctl is-active --quiet {next_unit}"
        ),
        &verify_detail,
        None,
        FailureAction::Manual,
    );
    steps
}

fn handoff_invariants(
    unit: &str,
    next_unit: &str,
    current_link: &str,
    next_link: &str,
) -> Vec<HandoffInvariant> {
    vec![
        HandoffInvariant {
            id: "single-next",
            statement: format!("at most one {next_unit} runs at a time"),
            enforced_by: "flock in the template ExecStart + the preflight is-active check",
        },
        HandoffInvariant {
            id: "next-never-enabled",
            statement: format!("{next_unit} is never enabled at boot"),
            enforced_by: "the @.service template has no [Install] section and pgctl never enables it",
        },
        HandoffInvariant {
            id: "one-owner",
            statement: format!("{unit} is active before the handoff and is the only unit that reads {current_link}"),
            enforced_by: "preflight is-active check; the @next template reads the per-service next link",
        },
        HandoffInvariant {
            id: "distinct-release-links",
            statement: format!("{current_link} and {next_link} are distinct per-service symlinks"),
            enforced_by: "stage-next writes next; mark-current swaps current",
        },
        HandoffInvariant {
            id: "release-id-component",
            statement: "the release id is a single path component".to_owned(),
            enforced_by: "validate_release_id before any command is rendered",
        },
        HandoffInvariant {
            id: "final-single-instance",
            statement: format!("after the handoff exactly one unit is active: {unit}"),
            enforced_by: "verify-handoff checks is-active for both units",
        },
        HandoffInvariant {
            id: "no-concurrent-handoff",
            statement: format!("one pgctl handoff per service: {unit}"),
            enforced_by: "an exclusive lock file per service in --execute",
        },
    ]
}

// ---------------------------------------------------------------------------------------------
// Local executor
// ---------------------------------------------------------------------------------------------

/// One command result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    /// Exit status (`None` when a signal killed the process).
    pub status: Option<i32>,
    /// Captured stdout.
    pub stdout: String,
    /// Captured stderr.
    pub stderr: String,
}

impl RunOutput {
    /// True on exit code 0.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.status == Some(0)
    }

    fn summary(&self) -> String {
        let text = if self.stderr.trim().is_empty() {
            self.stdout.trim()
        } else {
            self.stderr.trim()
        };
        if text.is_empty() {
            format!("exit {:?}", self.status)
        } else {
            text.to_owned()
        }
    }
}

/// Command runner (systemd in production, a recording fake in tests).
pub trait Runner {
    /// Run a program with arguments.
    fn run(&self, program: &str, args: &[&str]) -> Result<RunOutput, String>;
}

/// Readiness probe (HTTP in production, a fake in tests).
pub trait Prober {
    /// `GET url` and return the body.
    fn get(&self, url: &str) -> Result<String, String>;
}

/// Production command runner.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<RunOutput, String> {
        let output = std::process::Command::new(program)
            .args(args)
            .output()
            .map_err(|error| format!("{program}: {error}"))?;
        Ok(RunOutput {
            status: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Production readiness probe: plain HTTP over loopback, no TLS and no external tool.
#[derive(Debug, Default, Clone, Copy)]
pub struct HttpProber;

impl Prober for HttpProber {
    fn get(&self, url: &str) -> Result<String, String> {
        http_get(url)
    }
}

fn http_get(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("{url}: only http:// readiness URLs are supported"))?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, port) = authority
        .rsplit_once(':')
        .ok_or_else(|| format!("{url}: expected host:port"))?;
    if host != "127.0.0.1" && host != "localhost" {
        return Err(format!("{url}: the readiness probe only targets loopback"));
    }
    let port: u16 = port
        .parse()
        .map_err(|_| format!("{url}: invalid port '{port}'"))?;
    let path = if path.is_empty() { "/" } else { path };
    let request_path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))
        .map_err(|error| format!("{url}: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| format!("{url}: {error}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| format!("{url}: {error}"))?;
    let request =
        format!("GET {request_path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("{url}: {error}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("{url}: {error}"))?;
    let (head, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| format!("{url}: malformed HTTP response"))?;
    let status = head.lines().next().unwrap_or_default();
    if !status.contains(" 200 ") {
        return Err(format!("{url}: {status}"));
    }
    Ok(body.to_owned())
}

/// Options of a local handoff execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecuteOptions {
    /// `/opt/pg/releases`.
    pub release_root: PathBuf,
    /// `/opt/pg/services`; the executor uses `<link_root>/<service>/current|next`.
    pub link_root: PathBuf,
    /// Node-wide current link (`/opt/pg/current`), used to bootstrap the first per-service link.
    pub node_link: PathBuf,
    /// Directory for the per-service lock files.
    pub lock_dir: PathBuf,
    /// Root of the per-service environment files (`/etc/pg` in production, a tempdir in tests).
    pub env_root: PathBuf,
    /// Root of the systemd unit files (`/etc/systemd/system` in production).
    pub unit_root: PathBuf,
    /// Host name that is allowed to execute (`None` reads `PGCTL_HANDOFF_LOCAL_HOST`, `HOSTNAME`
    /// and `/etc/hostname`).
    pub local_host: Option<String>,
    /// Require `/run/systemd/system` (false only in tests).
    pub require_systemd: bool,
}

impl Default for ExecuteOptions {
    fn default() -> Self {
        Self {
            release_root: PathBuf::from(RELEASE_ROOT),
            link_root: PathBuf::from(SERVICE_LINK_ROOT),
            node_link: PathBuf::from("/opt/pg/current"),
            lock_dir: PathBuf::from("/run/pgctl/handoff"),
            env_root: PathBuf::from("/etc/pg"),
            unit_root: PathBuf::from("/etc/systemd/system"),
            local_host: None,
            require_systemd: true,
        }
    }
}

/// Why the local executor refused before changing anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecuteRefusal {
    /// The plan targets another host.
    RemoteHost {
        /// Service name.
        service: String,
        /// Planned host.
        host: String,
        /// Hosts this process accepts.
        local: Vec<String>,
    },
    /// No local host name is known.
    UnknownLocalHost {
        /// Service name.
        service: String,
    },
    /// `/run/systemd/system` is missing.
    NoSystemd,
    /// The release directory is missing.
    ReleaseMissing {
        /// Path.
        path: String,
    },
    /// The per-service current link is missing or not a symlink.
    CurrentLinkMissing {
        /// Path.
        path: String,
    },
    /// The current link already points at the target release.
    ReleaseUnchanged {
        /// Release id.
        release: String,
    },
    /// A second `@next` is already running.
    NextAlreadyActive {
        /// Unit.
        unit: String,
    },
    /// The main unit is not active.
    MainNotActive {
        /// Unit.
        unit: String,
    },
    /// `systemctl` could not be executed.
    Systemctl {
        /// Error message.
        message: String,
    },
    /// Another handoff holds the lock.
    AlreadyExecuting {
        /// Lock path.
        lock: String,
    },
    /// A lock file could not be created.
    Lock {
        /// Lock path.
        lock: String,
        /// Error.
        message: String,
    },
    /// The release id is not a single path component.
    UnsafeRelease {
        /// Release id.
        release: String,
    },
    /// No service in the plan uses the handoff.
    NoHandoffServices,
    /// `--dry-run` and `--execute` were combined.
    DryRunConflict,
    /// The platform is not Unix.
    #[cfg_attr(unix, allow(dead_code))]
    UnsupportedPlatform,
}

impl std::fmt::Display for ExecuteRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RemoteHost {
                service,
                host,
                local,
            } => write!(
                formatter,
                "handoff for {service} is planned on host '{host}' but pgctl executes only locally ({})",
                if local.is_empty() {
                    "set PGCTL_HANDOFF_LOCAL_HOST on the target host".to_owned()
                } else {
                    format!("local host: {}", local.join(", "))
                }
            ),
            Self::UnknownLocalHost { service } => write!(
                formatter,
                "handoff for {service}: cannot determine the local host name; set PGCTL_HANDOFF_LOCAL_HOST"
            ),
            Self::NoSystemd => write!(
                formatter,
                "/run/systemd/system is missing: the local handoff executor requires systemd; render the plan or run pgctl on the host"
            ),
            Self::ReleaseMissing { path } => write!(
                formatter,
                "release directory {path} is missing: install the release before the handoff"
            ),
            Self::CurrentLinkMissing { path } => write!(
                formatter,
                "{path} is missing or not a symlink: the handoff needs a current release to roll back to"
            ),
            Self::ReleaseUnchanged { release } => write!(
                formatter,
                "release {release} is already current; nothing to hand off"
            ),
            Self::NextAlreadyActive { unit } => write!(
                formatter,
                "{unit} is already active: a second @next would break the one-instance invariant"
            ),
            Self::MainNotActive { unit } => write!(
                formatter,
                "{unit} is not active: start the current release before handing off"
            ),
            Self::Systemctl { message } => write!(
                formatter,
                "cannot run systemctl: {message}; the local handoff executor requires systemd"
            ),
            Self::AlreadyExecuting { lock } => write!(
                formatter,
                "another pgctl handoff holds {lock}; wait for it or remove a stale lock"
            ),
            Self::Lock { lock, message } => write!(formatter, "{lock}: {message}"),
            Self::UnsafeRelease { release } => write!(
                formatter,
                "release id '{release}' is not a single path component"
            ),
            Self::NoHandoffServices => write!(
                formatter,
                "no handoff-eligible service changed; use the rolling or restart path"
            ),
            Self::DryRunConflict => write!(
                formatter,
                "--dry-run cannot be combined with --execute; nothing was changed"
            ),
            Self::UnsupportedPlatform => write!(
                formatter,
                "the local handoff executor is only implemented on Unix"
            ),
        }
    }
}

/// Which instance serves after a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Serving {
    /// The previous release on the main unit.
    Old,
    /// The new release on the main unit.
    New,
    /// The new release on `@next` only.
    Next,
    /// Unknown; an operator must inspect the host.
    Unknown,
}

impl Serving {
    /// Stable lowercase label.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Old => "old",
            Self::New => "new",
            Self::Next => "next",
            Self::Unknown => "unknown",
        }
    }
}

/// What the executor did after a failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recovery {
    /// Which instance is serving.
    pub serving: Serving,
    /// Human-readable detail.
    pub detail: String,
    /// Commands that were attempted.
    pub commands: Vec<String>,
}

/// A successful handoff of one service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HandoffOutcome {
    /// Service name.
    pub service: String,
    /// New release.
    pub release: String,
    /// Previous release.
    pub previous_release: Option<String>,
    /// Steps executed.
    pub steps_run: usize,
    /// Which instance serves.
    pub serving: Serving,
}

/// A failed handoff (after an attempted recovery).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecuteFailure {
    /// Service name.
    pub service: String,
    /// Failed step.
    pub step: HandoffAction,
    /// Error message.
    pub message: String,
    /// Recovery result.
    pub recovery: Recovery,
}

impl std::fmt::Display for ExecuteFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{} failed at {}: {}; serving: {:?}; recovery: {}",
            self.service,
            self.step.as_str(),
            self.message,
            self.recovery.serving,
            self.recovery.detail
        )
    }
}

/// Result of a batch execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecuteBatchOutcome {
    /// Every service handed off.
    Completed(Vec<HandoffOutcome>),
    /// Refused before touching anything.
    Refused {
        /// Service that triggered the refusal.
        service: String,
        /// Refusal.
        refusal: ExecuteRefusal,
    },
    /// A service failed; earlier services are reported.
    Failed {
        /// Services completed before the failure.
        completed: Vec<HandoffOutcome>,
        /// Failure.
        failure: ExecuteFailure,
    },
}

#[derive(Debug, Clone)]
struct Preflight {
    previous_current: PathBuf,
    previous_next: Option<PathBuf>,
}

fn current_link(plan: &HandoffPlan, options: &ExecuteOptions) -> PathBuf {
    options
        .link_root
        .join(plan.service.as_str())
        .join("current")
}

fn next_link(plan: &HandoffPlan, options: &ExecuteOptions) -> PathBuf {
    options.link_root.join(plan.service.as_str()).join("next")
}

struct HandoffLock {
    path: PathBuf,
}

impl HandoffLock {
    fn acquire(directory: &Path, service: &str) -> Result<Self, ExecuteRefusal> {
        std::fs::create_dir_all(directory).map_err(|error| ExecuteRefusal::Lock {
            lock: directory.display().to_string(),
            message: error.to_string(),
        })?;
        let name: String = service
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                    character
                } else {
                    '-'
                }
            })
            .collect();
        let path = directory.join(format!("{name}.lock"));
        for attempt in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    let _ = writeln!(file, "{}", std::process::id());
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt == 0 => {
                    if stale_lock(&path) {
                        let _ = std::fs::remove_file(&path);
                        continue;
                    }
                    return Err(ExecuteRefusal::AlreadyExecuting {
                        lock: path.display().to_string(),
                    });
                }
                Err(error) => {
                    return Err(ExecuteRefusal::Lock {
                        lock: path.display().to_string(),
                        message: error.to_string(),
                    })
                }
            }
        }
        Err(ExecuteRefusal::AlreadyExecuting {
            lock: path.display().to_string(),
        })
    }
}

impl Drop for HandoffLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn stale_lock(path: &Path) -> bool {
    if !Path::new("/proc").is_dir() {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        return false;
    };
    !Path::new("/proc").join(pid.to_string()).exists()
}

/// Execute a batch locally. All preconditions are checked before the first change.
pub fn execute_all(
    plans: &[HandoffPlan],
    options: &ExecuteOptions,
    runner: &dyn Runner,
    prober: &dyn Prober,
) -> ExecuteBatchOutcome {
    if plans.is_empty() {
        return ExecuteBatchOutcome::Refused {
            service: "none".to_owned(),
            refusal: ExecuteRefusal::NoHandoffServices,
        };
    }
    if options.require_systemd && !Path::new("/run/systemd/system").is_dir() {
        return ExecuteBatchOutcome::Refused {
            service: plans[0].service.clone(),
            refusal: ExecuteRefusal::NoSystemd,
        };
    }
    #[cfg(not(unix))]
    {
        return ExecuteBatchOutcome::Refused {
            service: plans[0].service.clone(),
            refusal: ExecuteRefusal::UnsupportedPlatform,
        };
    }
    #[cfg(unix)]
    {
        let mut preflights = BTreeMap::new();
        for plan in plans {
            match preflight(plan, options, runner) {
                Ok(result) => {
                    preflights.insert(plan.service.clone(), result);
                }
                Err(refusal) => {
                    return ExecuteBatchOutcome::Refused {
                        service: plan.service.clone(),
                        refusal,
                    }
                }
            }
        }
        let mut locks = Vec::new();
        for plan in plans {
            match HandoffLock::acquire(&options.lock_dir, &plan.service) {
                Ok(lock) => locks.push(lock),
                Err(refusal) => {
                    return ExecuteBatchOutcome::Refused {
                        service: plan.service.clone(),
                        refusal,
                    }
                }
            }
        }
        let mut completed = Vec::new();
        for plan in plans {
            let Some(preflight) = preflights.get(&plan.service) else {
                return ExecuteBatchOutcome::Refused {
                    service: plan.service.clone(),
                    refusal: ExecuteRefusal::MainNotActive {
                        unit: plan.unit.clone(),
                    },
                };
            };
            match execute_one(plan, options, runner, prober, preflight) {
                Ok(outcome) => completed.push(outcome),
                Err(failure) => {
                    drop(locks);
                    return ExecuteBatchOutcome::Failed { completed, failure };
                }
            }
        }
        drop(locks);
        ExecuteBatchOutcome::Completed(completed)
    }
}

fn preflight(
    plan: &HandoffPlan,
    options: &ExecuteOptions,
    runner: &dyn Runner,
) -> Result<Preflight, ExecuteRefusal> {
    validate_release_id(&plan.release).map_err(|_| ExecuteRefusal::UnsafeRelease {
        release: plan.release.clone(),
    })?;
    let local_hosts = local_hosts(options);
    if local_hosts.is_empty() {
        return Err(ExecuteRefusal::UnknownLocalHost {
            service: plan.service.clone(),
        });
    }
    if !local_hosts
        .iter()
        .any(|local| local == &plan.host || local == "*")
    {
        return Err(ExecuteRefusal::RemoteHost {
            service: plan.service.clone(),
            host: plan.host.clone(),
            local: local_hosts,
        });
    }

    let release_path = options.release_root.join(&plan.release);
    if !release_path.is_dir() {
        return Err(ExecuteRefusal::ReleaseMissing {
            path: release_path.display().to_string(),
        });
    }
    let current_link = current_link(plan, options);
    let next_link = next_link(plan, options);
    // Bootstrap the first handoff from the node-wide `/opt/pg/current`: the base unit still uses
    // that link until the current drop-in is installed by mark-current.
    let (previous_current, resolved_current) = match std::fs::symlink_metadata(&current_link) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            let target = std::fs::read_link(&current_link).map_err(|_| {
                ExecuteRefusal::CurrentLinkMissing {
                    path: current_link.display().to_string(),
                }
            })?;
            let resolved = std::fs::canonicalize(&current_link).map_err(|_| {
                ExecuteRefusal::CurrentLinkMissing {
                    path: current_link.display().to_string(),
                }
            })?;
            (target, resolved)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let node_metadata = std::fs::symlink_metadata(&options.node_link).map_err(|_| {
                ExecuteRefusal::CurrentLinkMissing {
                    path: options.node_link.display().to_string(),
                }
            })?;
            if !node_metadata.file_type().is_symlink() {
                return Err(ExecuteRefusal::CurrentLinkMissing {
                    path: options.node_link.display().to_string(),
                });
            }
            let resolved = std::fs::canonicalize(&options.node_link).map_err(|_| {
                ExecuteRefusal::CurrentLinkMissing {
                    path: options.node_link.display().to_string(),
                }
            })?;
            (resolved.clone(), resolved)
        }
        Ok(_) | Err(_) => {
            return Err(ExecuteRefusal::CurrentLinkMissing {
                path: current_link.display().to_string(),
            })
        }
    };
    let resolved_release =
        std::fs::canonicalize(&release_path).map_err(|_| ExecuteRefusal::ReleaseMissing {
            path: release_path.display().to_string(),
        })?;
    if resolved_current == resolved_release {
        return Err(ExecuteRefusal::ReleaseUnchanged {
            release: plan.release.clone(),
        });
    }

    let next_active = runner
        .run(
            "systemctl",
            &["is-active", "--quiet", plan.next_unit.as_str()],
        )
        .map_err(|message| ExecuteRefusal::Systemctl { message })?;
    if next_active.is_ok() {
        return Err(ExecuteRefusal::NextAlreadyActive {
            unit: plan.next_unit.clone(),
        });
    }
    let main_active = runner
        .run("systemctl", &["is-active", "--quiet", plan.unit.as_str()])
        .map_err(|message| ExecuteRefusal::Systemctl { message })?;
    if main_active.status != Some(0) {
        return Err(ExecuteRefusal::MainNotActive {
            unit: plan.unit.clone(),
        });
    }

    Ok(Preflight {
        previous_current,
        previous_next: std::fs::read_link(&next_link).ok(),
    })
}

fn local_hosts(options: &ExecuteOptions) -> Vec<String> {
    if let Some(host) = &options.local_host {
        return vec![host.clone()];
    }
    let mut hosts = Vec::new();
    for key in ["PGCTL_HANDOFF_LOCAL_HOST", "HOSTNAME"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if !value.is_empty() {
                hosts.push(value.to_owned());
            }
        }
    }
    if let Ok(value) = std::fs::read_to_string("/etc/hostname") {
        let value = value.trim();
        if !value.is_empty() {
            hosts.push(value.to_owned());
        }
    }
    hosts.sort_unstable();
    hosts.dedup();
    hosts
}

fn execute_one(
    plan: &HandoffPlan,
    options: &ExecuteOptions,
    runner: &dyn Runner,
    prober: &dyn Prober,
    preflight: &Preflight,
) -> Result<HandoffOutcome, ExecuteFailure> {
    let release_path = options.release_root.join(&plan.release);
    let mut steps_run = 0usize;
    for step in &plan.steps {
        let result = match step.action {
            HandoffAction::Preflight => Ok(()),
            HandoffAction::StageNext => stage_next(plan, options, &release_path),
            HandoffAction::StartNext => command(runner, "systemctl", &["daemon-reload"])
                .and_then(|()| command(runner, "systemctl", &["start", plan.next_unit.as_str()])),
            HandoffAction::WaitNextReady => wait_ready(&plan.next_readiness, prober),
            HandoffAction::VerifyNextRelease => {
                verify_link(&next_link(plan, options), &release_path)
            }
            HandoffAction::MarkCurrent => mark_current(plan, options, &release_path),
            HandoffAction::DrainOld => systemctl_stop_no_block(runner, plan.unit.as_str()),
            HandoffAction::WaitOldStopped => wait_inactive(
                runner,
                plan.unit.as_str(),
                u64::from(step.timeout_seconds.unwrap_or(HANDOFF_DRAIN_SECONDS)),
            ),
            HandoffAction::StopOld => command(runner, "systemctl", &["stop", plan.unit.as_str()]),
            HandoffAction::StartCurrent => command(runner, "systemctl", &["daemon-reload"])
                .and_then(|()| command(runner, "systemctl", &["start", plan.unit.as_str()])),
            HandoffAction::WaitCurrentReady => wait_ready(&plan.current_readiness, prober),
            HandoffAction::StopNext => stop_next(plan, options, runner),
            HandoffAction::VerifyHandoff => verify_handoff(plan, options, &release_path, runner),
        };
        match result {
            Ok(()) => steps_run += 1,
            Err(message) => {
                let recovery = recover(step.on_failure, plan, options, runner, prober, preflight);
                return Err(ExecuteFailure {
                    service: plan.service.clone(),
                    step: step.action,
                    message,
                    recovery,
                });
            }
        }
    }
    Ok(HandoffOutcome {
        service: plan.service.clone(),
        release: plan.release.clone(),
        previous_release: plan.previous_release.clone(),
        steps_run,
        serving: Serving::New,
    })
}

fn stage_next(
    plan: &HandoffPlan,
    options: &ExecuteOptions,
    release_path: &Path,
) -> Result<(), String> {
    for unit in plan
        .units
        .iter()
        .filter(|unit| unit.install == HandoffInstall::Next)
    {
        write_unit(&options.unit_root, unit)?;
    }
    write_environment(&plan.next_env, options)?;
    switch_symlink(&next_link(plan, options), release_path)
}

fn write_unit(root: &Path, unit: &HandoffFile) -> Result<(), String> {
    let path = root.join(unit.path.as_str());
    crate::util::write_atomic(&path, unit.content.as_bytes(), 0o644)
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn mark_current(
    plan: &HandoffPlan,
    options: &ExecuteOptions,
    release_path: &Path,
) -> Result<(), String> {
    // Switch the symlink first: if the environment or drop-in write fails afterwards, a rollback
    // restores the old link, never a new release label on an old binary.
    switch_symlink(&current_link(plan, options), release_path)?;
    for unit in plan
        .units
        .iter()
        .filter(|unit| unit.install == HandoffInstall::Current)
    {
        write_unit(&options.unit_root, unit)?;
    }
    write_environment(&plan.current_env, options)
}

fn write_current_env_for(
    plan: &HandoffPlan,
    options: &ExecuteOptions,
    release: &str,
) -> Result<(), String> {
    let entry = EnvironmentEntry {
        path: plan.current_env.path.clone(),
        contents: format!(
            "APP_RELEASE={release}\nPGCTL_INSTANCE=current\nPGCTL_READINESS_PORT={}\n",
            plan.current_readiness.port
        ),
        mode: plan.current_env.mode,
    };
    write_environment(&entry, options)
}

fn stop_next(
    plan: &HandoffPlan,
    options: &ExecuteOptions,
    runner: &dyn Runner,
) -> Result<(), String> {
    command(runner, "systemctl", &["stop", plan.next_unit.as_str()])?;
    let _ = std::fs::remove_file(next_link(plan, options));
    Ok(())
}

/// Execute a [`HandoffPlan`] remotely over an open [`crate::ssh::RemoteRunner`] (Phase V3-5).
///
/// Mirrors the dual-instance `@next` `SO_REUSEPORT` state machine (`StageNext` -> `StartNext` ->
/// `WaitNextReady` -> `MarkCurrent` -> `DrainOld` -> `StartCurrent` -> `WaitCurrentReady` ->
/// `StopNext`) over SSH, falling back to restarting the service in place when this is the initial
/// install (`main` not yet running). Automatically restores `previous_release` if `MarkCurrent`
/// succeeded and `StartCurrent` / readiness fails.
pub fn execute_remote_handoff(
    ssh: &mut crate::ssh::RemoteRunner,
    plan: &HandoffPlan,
    release_root: &str,
    link_root: &str,
) -> Result<HandoffOutcome, ExecuteFailure> {
    use pg_deploy_plan::storage::render::shell_quote;

    let release_path = format!("{release_root}/{}", plan.release);
    let svc_dir = format!("{link_root}/{}", plan.service);
    let current_link = format!("{svc_dir}/current");
    let next_link = format!("{svc_dir}/next");
    let timeout_cmd = Duration::from_secs(120);

    // Read current target for recovery if any
    let prev_target = ssh
        .run_privileged_checked(
            &format!(
                "readlink -f {} 2>/dev/null || readlink -f /opt/pg/current 2>/dev/null || true",
                shell_quote(&current_link)
            ),
            Duration::from_secs(15),
        )
        .unwrap_or_default();
    let prev_target = prev_target.trim().to_owned();

    let main_running = ssh
        .run_privileged(
            &format!("systemctl is-active --quiet {}", shell_quote(&plan.unit)),
            Duration::from_secs(15),
        )
        .is_ok_and(|o| o.success());

    // Ensure service dir exists
    let _ = ssh.run_privileged_checked(
        &format!("install -d -m 0755 {}", shell_quote(&svc_dir)),
        Duration::from_secs(15),
    );

    if !main_running {
        // Initial start / inactive unit: point current directly and start cleanly
        for unit in &plan.units {
            let dest = format!("/etc/systemd/system/{}", unit.path);
            let _ = ssh.upload(&dest, 0o644, unit.content.as_bytes());
        }
        let _ = ssh.upload(
            &plan.current_env.path,
            plan.current_env.mode,
            plan.current_env.contents.as_bytes(),
        );
        if let Err(e) = ssh.run_privileged_checked(
            &format!(
                "ln -sfn {} {} && ln -sfn {} /opt/pg/current && systemctl daemon-reload && systemctl enable --now {}",
                shell_quote(&release_path),
                shell_quote(&current_link),
                shell_quote(&release_path),
                shell_quote(&plan.unit),
            ),
            timeout_cmd,
        ) {
            return Err(ExecuteFailure {
                service: plan.service.clone(),
                step: HandoffAction::StartCurrent,
                message: e.to_string(),
                recovery: Recovery {
                    serving: Serving::Unknown,
                    detail: "initial start failed".to_owned(),
                    commands: Vec::new(),
                },
            });
        }
        return Ok(HandoffOutcome {
            service: plan.service.clone(),
            release: plan.release.clone(),
            previous_release: plan.previous_release.clone(),
            steps_run: 2,
            serving: Serving::New,
        });
    }

    // 1. Stage @next
    for unit in plan
        .units
        .iter()
        .filter(|u| u.install == HandoffInstall::Next)
    {
        let dest = format!("/etc/systemd/system/{}", unit.path);
        if let Err(e) = ssh.upload(&dest, 0o644, unit.content.as_bytes()) {
            return Err(ExecuteFailure {
                service: plan.service.clone(),
                step: HandoffAction::StageNext,
                message: e.to_string(),
                recovery: Recovery {
                    serving: Serving::Old,
                    detail: "kept running current unit unchanged".to_owned(),
                    commands: Vec::new(),
                },
            });
        }
    }
    if let Err(e) = ssh.upload(
        &plan.next_env.path,
        plan.next_env.mode,
        plan.next_env.contents.as_bytes(),
    ) {
        return Err(ExecuteFailure {
            service: plan.service.clone(),
            step: HandoffAction::StageNext,
            message: e.to_string(),
            recovery: Recovery {
                serving: Serving::Old,
                detail: "failed uploading next.env".to_owned(),
                commands: Vec::new(),
            },
        });
    }
    if let Err(e) = ssh.run_privileged_checked(
        &format!(
            "systemctl stop {} 2>/dev/null || true; \
             systemctl reset-failed {} 2>/dev/null || true; \
             ln -sfn {} {} && systemctl daemon-reload && systemctl start {}",
            shell_quote(&plan.next_unit),
            shell_quote(&plan.next_unit),
            shell_quote(&release_path),
            shell_quote(&next_link),
            shell_quote(&plan.next_unit),
        ),
        timeout_cmd,
    ) {
        let _ = ssh.run_privileged(
            &format!(
                "systemctl stop {} 2>/dev/null || true; rm -f {}",
                shell_quote(&plan.next_unit),
                shell_quote(&next_link)
            ),
            Duration::from_secs(30),
        );
        let log = ssh
            .run_privileged(
                &format!(
                    "journalctl -u {} -n 25 --no-pager 2>&1 | tail -n 25",
                    shell_quote(&plan.next_unit)
                ),
                Duration::from_secs(20),
            )
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap_or_default();
        let message = if log.is_empty() {
            e.to_string()
        } else {
            format!("{e}\n{log}")
        };
        return Err(ExecuteFailure {
            service: plan.service.clone(),
            step: HandoffAction::StartNext,
            message,
            recovery: Recovery {
                serving: Serving::Old,
                detail: "stopped @next cleanly; old unit still serving".to_owned(),
                commands: vec!["systemctl stop".to_owned()],
            },
        });
    }

    // 2. Wait @next ready on remote loopback readiness port
    let next_url = format!("http://127.0.0.1:{}/health", plan.next_readiness.port);
    let wait_next_script = format!(
        "for i in $(seq 1 {}); do if out=$(curl -fsS --max-time 2 {} 2>/dev/null) && echo \"$out\" | grep -q {}; then exit 0; fi; sleep 1; done; exit 1",
        plan.next_readiness.timeout_seconds.max(10),
        shell_quote(&next_url),
        shell_quote(&plan.release),
    );
    if let Err(e) = ssh.run_privileged_checked(&wait_next_script, timeout_cmd) {
        let _ = ssh.run_privileged(
            &format!(
                "systemctl stop {} 2>/dev/null || true; rm -f {}",
                shell_quote(&plan.next_unit),
                shell_quote(&next_link)
            ),
            Duration::from_secs(30),
        );
        return Err(ExecuteFailure {
            service: plan.service.clone(),
            step: HandoffAction::WaitNextReady,
            message: e.to_string(),
            recovery: Recovery {
                serving: Serving::Old,
                detail: "@next failed readiness check; stopped @next cleanly".to_owned(),
                commands: vec!["systemctl stop".to_owned()],
            },
        });
    }

    // 3. MarkCurrent + upload current drop-in/env + drain old + start current + wait ready + stop @next
    for unit in plan
        .units
        .iter()
        .filter(|u| u.install == HandoffInstall::Current)
    {
        let dest = format!("/etc/systemd/system/{}", unit.path);
        let _ = ssh.upload(&dest, 0o644, unit.content.as_bytes());
    }
    let _ = ssh.upload(
        &plan.current_env.path,
        plan.current_env.mode,
        plan.current_env.contents.as_bytes(),
    );

    let switch_and_swap = format!(
        "ln -sfn {rel} {cur} && ln -sfn {rel} /opt/pg/current && systemctl daemon-reload && \
         systemctl stop --no-block {unit} && \
         for i in $(seq 1 {drain}); do systemctl is-active --quiet {unit} || break; sleep 1; done && \
         systemctl start {unit}",
        rel = shell_quote(&release_path),
        cur = shell_quote(&current_link),
        unit = shell_quote(&plan.unit),
        drain = HANDOFF_DRAIN_SECONDS,
    );
    if let Err(e) = ssh.run_privileged_checked(&switch_and_swap, timeout_cmd) {
        if !prev_target.is_empty() {
            let _ = ssh.run_privileged(
                &format!(
                    "ln -sfn {} {} && systemctl restart {}",
                    shell_quote(&prev_target),
                    shell_quote(&current_link),
                    shell_quote(&plan.unit)
                ),
                timeout_cmd,
            );
        }
        let _ = ssh.run_privileged(
            &format!(
                "systemctl stop {} 2>/dev/null || true",
                shell_quote(&plan.next_unit)
            ),
            Duration::from_secs(30),
        );
        return Err(ExecuteFailure {
            service: plan.service.clone(),
            step: HandoffAction::StartCurrent,
            message: e.to_string(),
            recovery: Recovery {
                serving: Serving::Old,
                detail: "restored previous current symlink and restarted unit".to_owned(),
                commands: vec!["ln -sfn".to_owned(), "systemctl restart".to_owned()],
            },
        });
    }

    let cur_url = format!("http://127.0.0.1:{}/health", plan.current_readiness.port);
    let wait_cur_script = format!(
        "for i in $(seq 1 {}); do if out=$(curl -fsS --max-time 2 {} 2>/dev/null) && echo \"$out\" | grep -q {}; then exit 0; fi; sleep 1; done; exit 1",
        plan.current_readiness.timeout_seconds.max(10),
        shell_quote(&cur_url),
        shell_quote(&plan.release),
    );
    if let Err(e) = ssh.run_privileged_checked(&wait_cur_script, timeout_cmd) {
        if !prev_target.is_empty() {
            let _ = ssh.run_privileged(
                &format!(
                    "ln -sfn {} {} && systemctl restart {}",
                    shell_quote(&prev_target),
                    shell_quote(&current_link),
                    shell_quote(&plan.unit)
                ),
                timeout_cmd,
            );
        }
        let _ = ssh.run_privileged(
            &format!(
                "systemctl stop {} 2>/dev/null || true",
                shell_quote(&plan.next_unit)
            ),
            Duration::from_secs(30),
        );
        return Err(ExecuteFailure {
            service: plan.service.clone(),
            step: HandoffAction::WaitCurrentReady,
            message: e.to_string(),
            recovery: Recovery {
                serving: Serving::Old,
                detail: "new current unit failed readiness; restored previous release".to_owned(),
                commands: vec!["ln -sfn".to_owned(), "systemctl restart".to_owned()],
            },
        });
    }

    let _ = ssh.run_privileged(
        &format!(
            "systemctl stop {} 2>/dev/null || true; rm -f {}",
            shell_quote(&plan.next_unit),
            shell_quote(&next_link)
        ),
        Duration::from_secs(30),
    );

    Ok(HandoffOutcome {
        service: plan.service.clone(),
        release: plan.release.clone(),
        previous_release: plan.previous_release.clone(),
        steps_run: plan.steps.len(),
        serving: Serving::New,
    })
}

/// Generate a safe remote shell snippet pruning releases beyond `keep_releases`, never deleting
/// any target referenced by `/opt/pg/current` or `/opt/pg/services/*/current`.
#[must_use]
pub fn prune_old_releases_script(
    release_root: &str,
    service_link_root: &str,
    keep_releases: u32,
) -> String {
    use pg_deploy_plan::storage::render::shell_quote;
    let keep = keep_releases.max(1);
    format!(
        "set -u\n\
         KEEP={keep}\n\
         REL_ROOT={rel_q}\n\
         LINK_ROOT={link_q}\n\
         [ -d \"$REL_ROOT\" ] || exit 0\n\
         PINNED=$(readlink -f /opt/pg/current 2>/dev/null || true)\n\
         for l in \"$LINK_ROOT\"/*/current; do\n\
           [ -L \"$l\" ] && PINNED=\"$PINNED $(readlink -f \"$l\" 2>/dev/null || true)\"\n\
         done\n\
         COUNT=0\n\
         for d in $(ls -1dt \"$REL_ROOT\"/*/ 2>/dev/null); do\n\
           d=${{d%/}}\n\
           COUNT=$((COUNT + 1))\n\
           [ \"$COUNT\" -le \"$KEEP\" ] && continue\n\
           case \" $PINNED \" in\n\
             *\" $d \"*) continue ;;\n\
           esac\n\
           rm -rf -- \"$d\"\n\
         done",
        rel_q = shell_quote(release_root),
        link_q = shell_quote(service_link_root),
    )
}

fn verify_handoff(
    plan: &HandoffPlan,
    options: &ExecuteOptions,
    release_path: &Path,
    runner: &dyn Runner,
) -> Result<(), String> {
    let active = runner.run("systemctl", &["is-active", "--quiet", plan.unit.as_str()])?;
    if active.status != Some(0) {
        return Err(format!("{} is not active after the handoff", plan.unit));
    }
    let next_active = runner.run(
        "systemctl",
        &["is-active", "--quiet", plan.next_unit.as_str()],
    )?;
    if next_active.is_ok() {
        return Err(format!(
            "{} is still active after stop-next",
            plan.next_unit
        ));
    }
    verify_link(&current_link(plan, options), release_path)
}

fn command(runner: &dyn Runner, program: &str, args: &[&str]) -> Result<(), String> {
    let output = runner.run(program, args)?;
    if output.is_ok() {
        Ok(())
    } else {
        Err(format!(
            "{program} {}: {}",
            args.join(" "),
            output.summary()
        ))
    }
}

fn systemctl_stop_no_block(runner: &dyn Runner, unit: &str) -> Result<(), String> {
    command(runner, "systemctl", &["stop", "--no-block", unit])
}

fn wait_inactive(runner: &dyn Runner, unit: &str, timeout_seconds: u64) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(timeout_seconds);
    loop {
        let output = runner.run("systemctl", &["is-active", unit])?;
        let state = output.stdout.trim();
        if !matches!(
            state,
            "active" | "activating" | "deactivating" | "reloading"
        ) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "{unit} is still '{state}' after {timeout_seconds} s (TimeoutStopSec)"
            ));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn wait_ready(probe: &ReadinessProbe, prober: &dyn Prober) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(u64::from(probe.timeout_seconds));
    let mut last_error: Option<String>;
    loop {
        let error = match prober.get(&probe.url) {
            Ok(body) => match readiness(&body, probe) {
                Ok(()) => return Ok(()),
                Err(error) => error,
            },
            Err(error) => error,
        };
        last_error = Some(error);
        if Instant::now() >= deadline {
            let detail = last_error.as_deref().unwrap_or("no probe attempted");
            return Err(format!(
                "{} was not ready after {} s: {detail}",
                probe.url, probe.timeout_seconds
            ));
        }
        std::thread::sleep(Duration::from_millis(u64::from(
            probe.interval_millis.max(1),
        )));
    }
}

fn readiness(body: &str, probe: &ReadinessProbe) -> Result<(), String> {
    let value: Value =
        serde_json::from_str(body).map_err(|error| format!("invalid health JSON: {error}"))?;
    let status = value
        .get("status")
        .and_then(Value::as_str)
        .or_else(|| value.get("msg").and_then(Value::as_str))
        .unwrap_or_default();
    if status != probe.expected_status.as_str() {
        return Err(format!(
            "health status is '{status}', not '{}'",
            probe.expected_status
        ));
    }
    let release = value
        .get("release")
        .and_then(Value::as_str)
        .ok_or_else(|| "health payload has no release field".to_owned())?;
    if release != probe.expected_release.as_str() {
        return Err(format!(
            "health release is '{release}', not '{}'",
            probe.expected_release
        ));
    }
    Ok(())
}

fn verify_link(link: &Path, release_path: &Path) -> Result<(), String> {
    let resolved =
        std::fs::canonicalize(link).map_err(|error| format!("{}: {error}", link.display()))?;
    let expected = std::fs::canonicalize(release_path)
        .map_err(|error| format!("{}: {error}", release_path.display()))?;
    if resolved == expected {
        Ok(())
    } else {
        Err(format!(
            "{} resolves to {} but the release is {}",
            link.display(),
            resolved.display(),
            expected.display()
        ))
    }
}

fn switch_symlink(link: &Path, target: &Path) -> Result<(), String> {
    let parent = link.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let file_name = link
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "release".to_owned());
    let temporary = parent.join(format!(".{file_name}.pgctl-tmp-{}", std::process::id()));
    let _ = std::fs::remove_file(&temporary);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, &temporary)
            .map_err(|error| format!("{}: {error}", temporary.display()))?;
        std::fs::rename(&temporary, link)
            .map_err(|error| format!("{}: {error}", link.display()))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (temporary, target);
        Err("the handoff executor is only implemented on Unix".to_owned())
    }
}

fn write_environment(entry: &EnvironmentEntry, options: &ExecuteOptions) -> Result<(), String> {
    let path = entry.path.strip_prefix("/etc/pg/").map_or_else(
        || PathBuf::from(&entry.path),
        |relative| options.env_root.join(relative),
    );
    crate::util::write_atomic(&path, entry.contents.as_bytes(), entry.mode)
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn recover(
    action: FailureAction,
    plan: &HandoffPlan,
    options: &ExecuteOptions,
    runner: &dyn Runner,
    prober: &dyn Prober,
    preflight: &Preflight,
) -> Recovery {
    match action {
        FailureAction::Refuse => Recovery {
            serving: Serving::Unknown,
            detail: "preflight refused before changing anything".to_owned(),
            commands: Vec::new(),
        },
        FailureAction::AbortKeepOld => {
            let mut commands = Vec::new();
            best_effort(runner, "systemctl", &["stop", "--no-block", plan.next_unit.as_str()], &mut commands);
            best_effort(runner, "systemctl", &["stop", plan.next_unit.as_str()], &mut commands);
            best_effort(
                runner,
                "systemctl",
                &["start", plan.unit.as_str()],
                &mut commands,
            );
            restore_symlink(&next_link(plan, options), preflight.previous_next.as_deref());
            Recovery {
                serving: Serving::Old,
                detail: format!(
                    "stopped @next and restored {}; the old unit keeps serving",
                    plan.next_link
                ),
                commands,
            }
        }
        FailureAction::RollbackToOld => {
            let mut commands = Vec::new();
            restore_symlink(
                &current_link(plan, options),
                Some(preflight.previous_current.as_path()),
            );
            if let Some(previous) = &plan.previous_release {
                let _ = write_current_env_for(plan, options, previous);
            }
            best_effort(runner, "systemctl", &["stop", "--no-block", plan.next_unit.as_str()], &mut commands);
            best_effort(runner, "systemctl", &["stop", plan.next_unit.as_str()], &mut commands);
            best_effort(runner, "systemctl", &["daemon-reload"], &mut commands);
            best_effort(runner, "systemctl", &["start", plan.unit.as_str()], &mut commands);
            let _ = std::fs::remove_file(next_link(plan, options));
            let detail = match &plan.previous_release {
                Some(previous) => {
                    let mut probe = plan.current_readiness.clone();
                    probe.expected_release = previous.clone();
                    probe.timeout_seconds = HANDOFF_READY_TIMEOUT_SECONDS;
                    match wait_ready(&probe, prober) {
                        Ok(()) => format!(
                            "restored {} to {previous} and restarted {}",
                            plan.current_link, plan.unit
                        ),
                        Err(error) => format!(
                            "restored {} to {previous}; {} did not report ready: {error}",
                            plan.current_link, plan.unit
                        ),
                    }
                }
                None => format!(
                    "restored {} and restarted {} (previous release unknown)",
                    plan.current_link, plan.unit
                ),
            };
            Recovery {
                serving: Serving::Old,
                detail,
                commands,
            }
        }
        FailureAction::KeepNextServing => Recovery {
            serving: Serving::Next,
            detail: format!(
                "{} is serving the new release; the old unit is already stopped, so @next was left running",
                plan.next_unit
            ),
            commands: Vec::new(),
        },
        FailureAction::RetryStopNext => Recovery {
            serving: Serving::New,
            detail: format!(
                "{} is serving the new release; retry `systemctl stop {}`",
                plan.unit, plan.next_unit
            ),
            commands: Vec::new(),
        },
        FailureAction::Manual => Recovery {
            serving: Serving::Unknown,
            detail: "post-condition failed; inspect the host before changing anything else".to_owned(),
            commands: Vec::new(),
        },
    }
}

fn best_effort(runner: &dyn Runner, program: &str, args: &[&str], commands: &mut Vec<String>) {
    commands.push(format!("{program} {}", args.join(" ")));
    let _ = runner.run(program, args);
}

fn restore_symlink(link: &Path, target: Option<&Path>) {
    match target {
        Some(target) => {
            let _ = switch_symlink(link, target);
        }
        None => {
            let _ = std::fs::remove_file(link);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::fs;

    use pg_deploy_plan::systemd::is_provisioner_managed;

    fn view(name: &str, port: u16) -> ServiceView {
        ServiceView {
            name: name.to_owned(),
            host: "core-1".to_owned(),
            port,
            implementation: ImplKind::Rs,
            replicas: 1,
            systemd_unit: name.to_owned(),
        }
    }

    fn plan(release: &str, previous: Option<&str>) -> HandoffPlan {
        let service = view("pg-core-back", 4000);
        HandoffPlan::new(&service, release, previous, "single-instance-rust").expect("handoff plan")
    }

    struct FakeRunner {
        calls: RefCell<Vec<String>>,
        active: RefCell<BTreeMap<String, bool>>,
        fail: RefCell<Option<String>>,
    }

    impl FakeRunner {
        fn new() -> Self {
            let mut active = BTreeMap::new();
            active.insert("pg-core-back.service".to_owned(), true);
            active.insert("pg-core-back@next.service".to_owned(), false);
            Self {
                calls: RefCell::new(Vec::new()),
                active: RefCell::new(active),
                fail: RefCell::new(None),
            }
        }

        fn failing(needle: &str) -> Self {
            let runner = Self::new();
            *runner.fail.borrow_mut() = Some(needle.to_owned());
            runner
        }

        fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }

        fn is_active(&self, unit: &str) -> bool {
            self.active.borrow().get(unit).copied().unwrap_or(false)
        }
    }

    impl Runner for FakeRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<RunOutput, String> {
            let line = format!("{program} {}", args.join(" "));
            self.calls.borrow_mut().push(line.clone());
            if self
                .fail
                .borrow()
                .as_deref()
                .is_some_and(|needle| line.contains(needle))
            {
                return Ok(RunOutput {
                    status: Some(1),
                    stdout: String::new(),
                    stderr: "injected failure".to_owned(),
                });
            }
            let (status, stdout) = match args {
                ["start", unit] => {
                    self.active.borrow_mut().insert((*unit).to_owned(), true);
                    (0, String::new())
                }
                ["stop", "--no-block", unit] | ["stop", unit] => {
                    self.active.borrow_mut().insert((*unit).to_owned(), false);
                    (0, String::new())
                }
                ["is-active", "--quiet", unit] => {
                    if self.is_active(unit) {
                        (0, String::new())
                    } else {
                        (3, String::new())
                    }
                }
                ["is-active", unit] => {
                    if self.is_active(unit) {
                        (0, "active\n".to_owned())
                    } else {
                        (3, "inactive\n".to_owned())
                    }
                }
                _ => (0, String::new()),
            };
            Ok(RunOutput {
                status: Some(status),
                stdout,
                stderr: String::new(),
            })
        }
    }

    struct FileProber {
        links: BTreeMap<u16, PathBuf>,
    }

    impl Prober for FileProber {
        fn get(&self, url: &str) -> Result<String, String> {
            let port = url
                .rsplit_once(':')
                .and_then(|(_, rest)| rest.split('/').next())
                .and_then(|port| port.parse::<u16>().ok())
                .ok_or_else(|| format!("{url}: no port"))?;
            let link = self
                .links
                .get(&port)
                .ok_or_else(|| format!("{url}: no link for {port}"))?;
            let target =
                fs::read_link(link).map_err(|error| format!("{}: {error}", link.display()))?;
            let release = target
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .ok_or_else(|| format!("{}: no release", target.display()))?;
            Ok(format!(r#"{{"status":"ok","release":"{release}"}}"#))
        }
    }

    struct Layout {
        _dir: tempfile::TempDir,
        current: PathBuf,
        next: PathBuf,
        node_link: PathBuf,
        link_root: PathBuf,
        releases: PathBuf,
        lock_dir: PathBuf,
        env_root: PathBuf,
        unit_root: PathBuf,
    }

    fn layout() -> Layout {
        let dir = tempfile::tempdir().expect("tempdir");
        let releases = dir.path().join("releases");
        fs::create_dir_all(releases.join("1-aaa")).expect("release 1");
        fs::create_dir_all(releases.join("2-bbb")).expect("release 2");
        let link_root = dir.path().join("links");
        let current = link_root.join("pg-core-back/current");
        let next = link_root.join("pg-core-back/next");
        let node_link = dir.path().join("opt-current");
        fs::create_dir_all(current.parent().unwrap_or(link_root.as_path())).expect("link dir");
        std::os::unix::fs::symlink(releases.join("1-aaa"), &current).expect("current link");
        std::os::unix::fs::symlink(releases.join("1-aaa"), &node_link).expect("node link");
        let lock_dir = dir.path().join("locks");
        let env_root = dir.path().join("etc-pg");
        let unit_root = dir.path().join("systemd");
        Layout {
            _dir: dir,
            current,
            next,
            node_link,
            link_root,
            releases,
            lock_dir,
            env_root,
            unit_root,
        }
    }

    fn options(layout: &Layout) -> ExecuteOptions {
        ExecuteOptions {
            release_root: layout.releases.clone(),
            link_root: layout.link_root.clone(),
            node_link: layout.node_link.clone(),
            lock_dir: layout.lock_dir.clone(),
            env_root: layout.env_root.clone(),
            unit_root: layout.unit_root.clone(),
            local_host: Some("core-1".to_owned()),
            require_systemd: false,
        }
    }

    fn prober(layout: &Layout) -> FileProber {
        let mut links = BTreeMap::new();
        links.insert(24_000, layout.current.clone());
        links.insert(25_000, layout.next.clone());
        FileProber { links }
    }

    #[test]
    fn the_step_order_is_exact() {
        let plan = plan("2-bbb", Some("1-aaa"));
        let actions: Vec<HandoffAction> = plan.steps.iter().map(|step| step.action).collect();
        assert_eq!(
            actions,
            vec![
                HandoffAction::Preflight,
                HandoffAction::StageNext,
                HandoffAction::StartNext,
                HandoffAction::WaitNextReady,
                HandoffAction::VerifyNextRelease,
                HandoffAction::MarkCurrent,
                HandoffAction::DrainOld,
                HandoffAction::WaitOldStopped,
                HandoffAction::StopOld,
                HandoffAction::StartCurrent,
                HandoffAction::WaitCurrentReady,
                HandoffAction::StopNext,
                HandoffAction::VerifyHandoff,
            ]
        );
        assert_eq!(plan.steps[0].on_failure, FailureAction::Refuse);
        assert_eq!(plan.steps[3].on_failure, FailureAction::AbortKeepOld);
        assert_eq!(plan.steps[5].on_failure, FailureAction::RollbackToOld);
        assert_eq!(plan.steps[9].on_failure, FailureAction::KeepNextServing);
        assert_eq!(plan.steps[11].on_failure, FailureAction::RetryStopNext);
        assert_eq!(plan.steps[12].on_failure, FailureAction::Manual);
        assert_eq!(
            plan.steps[3].timeout_seconds,
            Some(HANDOFF_READY_TIMEOUT_SECONDS)
        );
        assert_eq!(plan.steps[7].timeout_seconds, Some(HANDOFF_DRAIN_SECONDS));
    }

    #[test]
    fn the_plan_names_the_units_and_the_readiness_ports() {
        let plan = plan("2-bbb", Some("1-aaa"));
        assert_eq!(plan.unit, "pg-core-back.service");
        assert_eq!(plan.next_unit, "pg-core-back@next.service");
        assert_eq!(plan.template_unit, "pg-core-back@.service");
        assert_eq!(plan.current_link, "/opt/pg/services/pg-core-back/current");
        assert_eq!(plan.next_link, "/opt/pg/services/pg-core-back/next");
        assert_eq!(plan.current_readiness.url, "http://127.0.0.1:24000/health");
        assert_eq!(plan.next_readiness.url, "http://127.0.0.1:25000/health");
        assert!(plan.next_env.contents.contains("APP_RELEASE=2-bbb"));
        assert!(plan.next_env.contents.contains("PGCTL_INSTANCE=next"));
        assert_eq!(plan.next_env.mode, 0o644);
        assert_eq!(plan.units.len(), 3);
        assert_eq!(plan.units[0].install, HandoffInstall::Next);
        assert_eq!(plan.units[1].install, HandoffInstall::Next);
        assert_eq!(plan.units[2].install, HandoffInstall::Current);
        assert!(plan.units[0]
            .content
            .contains("flock -n /run/%p-%i/handoff.lock"));
        assert!(plan.units[0].content.contains("SO_REUSEPORT"));
        assert!(plan.units[1].content.contains("PGCTL_READINESS_PORT=25000"));
        assert!(plan.units[2]
            .content
            .contains("ExecStart=/opt/pg/services/pg-core-back/current/bin/core-rs serve"));
        let rendered = plan.render_lines().join("\n");
        assert!(rendered.contains("start-next"));
        assert!(rendered.contains("stop-next"));
        assert!(rendered.contains("single-instance-rust"));
    }

    #[test]
    fn a_stateful_or_unsafe_service_has_no_plan() {
        let backup = view("pg-backup-daemon", 4090);
        assert!(HandoffPlan::new(&backup, "2-bbb", None, "stateful-service").is_err());
        let core = view("pg-core-back", 4000);
        assert!(HandoffPlan::new(&core, "../2", None, "single-instance-rust").is_err());
        assert!(HandoffPlan::new(&core, "2/bbb", None, "single-instance-rust").is_err());
        assert!(HandoffPlan::new(&core, "2 bbb", None, "single-instance-rust").is_err());
        let overflow = view("pg-core-back", 60_000);
        assert!(HandoffPlan::new(&overflow, "2-bbb", None, "single-instance-rust").is_err());
    }

    #[test]
    fn the_plan_has_the_one_instance_invariants() {
        let plan = plan("2-bbb", Some("1-aaa"));
        let ids: Vec<&str> = plan
            .invariants
            .iter()
            .map(|invariant| invariant.id)
            .collect();
        for expected in [
            "single-next",
            "next-never-enabled",
            "one-owner",
            "distinct-release-links",
            "release-id-component",
            "final-single-instance",
            "no-concurrent-handoff",
        ] {
            assert!(ids.contains(&expected), "{expected}");
        }
        assert_eq!(
            plan.steps.last().map(|step| step.action),
            Some(HandoffAction::VerifyHandoff)
        );
    }

    #[test]
    fn a_successful_handoff_switches_and_stops_next() {
        let layout = layout();
        let plan = plan("2-bbb", Some("1-aaa"));
        let runner = FakeRunner::new();
        let outcome = execute_all(
            std::slice::from_ref(&plan),
            &options(&layout),
            &runner,
            &prober(&layout),
        );
        let ExecuteBatchOutcome::Completed(outcomes) = outcome else {
            panic!("handoff failed: {outcome:?}");
        };
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].serving, Serving::New);
        assert_eq!(outcomes[0].release, "2-bbb");
        assert_eq!(
            fs::canonicalize(&layout.current).expect("current"),
            fs::canonicalize(layout.releases.join("2-bbb")).expect("release")
        );
        assert!(
            !layout.next.exists(),
            "the per-service next link is removed after the handoff"
        );
        let template = fs::read_to_string(layout.unit_root.join("pg-core-back@.service"))
            .expect("template unit written");
        assert!(
            template.contains("flock -n /run/%p-%i/handoff.lock"),
            "{template}"
        );
        assert!(layout
            .unit_root
            .join("pg-core-back@next.service.d/handoff.conf")
            .is_file());
        assert!(layout
            .unit_root
            .join("pg-core-back.service.d/handoff.conf")
            .is_file());
        let calls = runner.calls();
        let joined = calls.join("\n");
        assert!(joined.contains("systemctl daemon-reload"), "{joined}");
        assert!(
            joined.contains("systemctl start pg-core-back@next.service"),
            "{joined}"
        );
        let reload = calls
            .iter()
            .position(|call| call == "systemctl daemon-reload");
        let start = calls
            .iter()
            .position(|call| call == "systemctl start pg-core-back@next.service");
        assert!(
            reload.is_some() && start.is_some() && reload < start,
            "daemon-reload must precede the @next start: {joined}"
        );
        assert!(
            joined.contains("systemctl stop --no-block pg-core-back.service"),
            "{joined}"
        );
        assert!(
            joined.contains("systemctl stop pg-core-back.service"),
            "{joined}"
        );
        assert!(
            joined.contains("systemctl start pg-core-back.service"),
            "{joined}"
        );
        assert!(
            joined.contains("systemctl stop pg-core-back@next.service"),
            "{joined}"
        );
        assert!(runner.is_active("pg-core-back.service"));
        assert!(!runner.is_active("pg-core-back@next.service"));
        assert!(
            !layout.lock_dir.join("pg-core-back.lock").exists(),
            "lock released"
        );
        let current_env = fs::read_to_string(layout.env_root.join("pg-core-back/current.env"))
            .expect("current env");
        assert!(current_env.contains("APP_RELEASE=2-bbb"), "{current_env}");
        let next_env =
            fs::read_to_string(layout.env_root.join("pg-core-back/next.env")).expect("next env");
        assert!(next_env.contains("APP_RELEASE=2-bbb"), "{next_env}");
    }

    #[test]
    fn the_first_handoff_bootstraps_the_per_service_current_link() {
        let layout = layout();
        fs::remove_file(&layout.current).expect("remove per-service current");
        let plan = plan("2-bbb", Some("1-aaa"));
        let runner = FakeRunner::new();
        let outcome = execute_all(
            std::slice::from_ref(&plan),
            &options(&layout),
            &runner,
            &prober(&layout),
        );
        let ExecuteBatchOutcome::Completed(outcomes) = outcome else {
            panic!("first handoff failed: {outcome:?}");
        };
        assert_eq!(outcomes[0].serving, Serving::New);
        assert_eq!(
            fs::canonicalize(&layout.current).expect("bootstrapped current"),
            fs::canonicalize(layout.releases.join("2-bbb")).expect("new release")
        );
        assert_eq!(
            fs::canonicalize(&layout.node_link).expect("node link"),
            fs::canonicalize(layout.releases.join("1-aaa")).expect("old release"),
            "the handoff is per service and leaves the node-wide link to apply"
        );
    }

    #[test]
    fn a_failed_readiness_check_keeps_the_old_instance() {
        let layout = layout();
        let mut plan = plan("2-bbb", Some("1-aaa"));
        plan.next_readiness.timeout_seconds = 0;
        let runner = FakeRunner::new();
        let mut prober = prober(&layout);
        prober.links.remove(&25_000);
        let outcome = execute_all(
            std::slice::from_ref(&plan),
            &options(&layout),
            &runner,
            &prober,
        );
        let ExecuteBatchOutcome::Failed { failure, .. } = outcome else {
            panic!("expected a failure");
        };
        assert_eq!(failure.step, HandoffAction::WaitNextReady);
        assert_eq!(failure.recovery.serving, Serving::Old);
        assert_eq!(
            fs::canonicalize(&layout.current).expect("current"),
            fs::canonicalize(layout.releases.join("1-aaa")).expect("old release")
        );
        assert!(runner.is_active("pg-core-back.service"));
        assert!(!runner.is_active("pg-core-back@next.service"));
        assert!(
            !layout
                .unit_root
                .join("pg-core-back.service.d/handoff.conf")
                .exists(),
            "the current-unit drop-in must only be installed after mark-current"
        );
        let calls = runner.calls().join("\n");
        assert!(
            !calls.contains("systemctl stop --no-block pg-core-back.service"),
            "{calls}"
        );
    }

    #[test]
    fn a_stop_old_failure_rolls_back_to_the_old_release() {
        let layout = layout();
        let plan = plan("2-bbb", Some("1-aaa"));
        let runner = FakeRunner::failing("systemctl stop pg-core-back.service");
        let outcome = execute_all(
            std::slice::from_ref(&plan),
            &options(&layout),
            &runner,
            &prober(&layout),
        );
        let ExecuteBatchOutcome::Failed { failure, .. } = outcome else {
            panic!("expected a failure");
        };
        assert_eq!(failure.step, HandoffAction::StopOld);
        assert_eq!(failure.recovery.serving, Serving::Old);
        assert_eq!(
            fs::canonicalize(&layout.current).expect("current"),
            fs::canonicalize(layout.releases.join("1-aaa")).expect("old release")
        );
        assert!(runner.is_active("pg-core-back.service"));
        assert!(!layout.next.exists());
        let calls = runner.calls().join("\n");
        assert!(
            calls.contains("systemctl start pg-core-back.service"),
            "{calls}"
        );
        let current_env = fs::read_to_string(layout.env_root.join("pg-core-back/current.env"))
            .expect("current env");
        assert!(
            current_env.contains("APP_RELEASE=1-aaa"),
            "a rollback must restore the old APP_RELEASE: {current_env}"
        );
    }

    #[test]
    fn a_start_current_failure_keeps_next_serving() {
        let layout = layout();
        let plan = plan("2-bbb", Some("1-aaa"));
        let runner = FakeRunner::failing("systemctl start pg-core-back.service");
        let outcome = execute_all(
            std::slice::from_ref(&plan),
            &options(&layout),
            &runner,
            &prober(&layout),
        );
        let ExecuteBatchOutcome::Failed { failure, .. } = outcome else {
            panic!("expected a failure");
        };
        assert_eq!(failure.step, HandoffAction::StartCurrent);
        assert_eq!(failure.recovery.serving, Serving::Next);
        assert_eq!(
            fs::canonicalize(&layout.current).expect("current"),
            fs::canonicalize(layout.releases.join("2-bbb")).expect("new release")
        );
        assert!(
            runner.is_active("pg-core-back@next.service"),
            "@next must keep serving"
        );
        let calls = runner.calls().join("\n");
        assert!(
            !calls.contains("systemctl stop pg-core-back@next.service"),
            "@next was stopped after the old instance was already gone: {calls}"
        );
    }

    #[test]
    fn a_second_next_is_refused_before_anything_changes() {
        let layout = layout();
        let plan = plan("2-bbb", Some("1-aaa"));
        let runner = FakeRunner::new();
        runner
            .active
            .borrow_mut()
            .insert("pg-core-back@next.service".to_owned(), true);
        let outcome = execute_all(
            std::slice::from_ref(&plan),
            &options(&layout),
            &runner,
            &prober(&layout),
        );
        let ExecuteBatchOutcome::Refused { refusal, .. } = outcome else {
            panic!("expected a refusal");
        };
        assert!(matches!(refusal, ExecuteRefusal::NextAlreadyActive { .. }));
        let calls = runner.calls().join("\n");
        assert!(!calls.contains("systemctl start"), "{calls}");
        assert!(!calls.contains("systemctl stop"), "{calls}");
    }

    #[test]
    fn a_remote_host_and_a_missing_release_are_refused() {
        let layout = layout();
        let plan = plan("2-bbb", Some("1-aaa"));
        let mut remote = options(&layout);
        remote.local_host = Some("other-1".to_owned());
        let runner = FakeRunner::new();
        let outcome = execute_all(
            std::slice::from_ref(&plan),
            &remote,
            &runner,
            &prober(&layout),
        );
        assert!(matches!(
            outcome,
            ExecuteBatchOutcome::Refused {
                refusal: ExecuteRefusal::RemoteHost { .. },
                ..
            }
        ));

        let mut missing = options(&layout);
        missing.release_root = layout.releases.join("absent");
        let outcome = execute_all(
            std::slice::from_ref(&plan),
            &missing,
            &runner,
            &prober(&layout),
        );
        assert!(matches!(
            outcome,
            ExecuteBatchOutcome::Refused {
                refusal: ExecuteRefusal::ReleaseMissing { .. },
                ..
            }
        ));
    }

    #[test]
    fn an_already_current_release_is_refused() {
        let layout = layout();
        let plan = plan("1-aaa", None);
        let runner = FakeRunner::new();
        let outcome = execute_all(
            std::slice::from_ref(&plan),
            &options(&layout),
            &runner,
            &prober(&layout),
        );
        assert!(matches!(
            outcome,
            ExecuteBatchOutcome::Refused {
                refusal: ExecuteRefusal::ReleaseUnchanged { .. },
                ..
            }
        ));
    }

    #[test]
    fn changed_services_follow_the_binary_hashes() {
        let mut next = Manifest {
            schema: crate::release::manifest::MANIFEST_SCHEMA,
            name: "pg-release".to_owned(),
            version: "2".to_owned(),
            commit: "bbb".to_owned(),
            target: "x86_64-unknown-linux-gnu".to_owned(),
            built_at_unix: 0,
            binaries: Vec::new(),
            files: Vec::new(),
            sbom: "sbom.json".to_owned(),
            schema_min: None,
            schema_max: None,
        };
        let mut previous = next.clone();
        let entry = |name: &str, hash: String| crate::release::manifest::FileEntry {
            path: format!("bin/{name}"),
            sha256: hash,
            size: 1,
            mode: 0o755,
        };
        previous.binaries = vec![
            entry("core-rs", "a".repeat(64)),
            entry("admin-edge", "b".repeat(64)),
        ];
        next.binaries = vec![
            entry("core-rs", "c".repeat(64)),
            entry("admin-edge", "b".repeat(64)),
        ];
        let desired = DeployPlan {
            schema: DEPLOY_PLAN_SCHEMA,
            release: Some("2-bbb".to_owned()),
            services: vec![
                DeployService {
                    name: "pg-core-back".to_owned(),
                    host: "core-1".to_owned(),
                    implementation: ImplKind::Rs,
                    port: 4000,
                    systemd_unit: "pg-core-back".to_owned(),
                    replicas: 1,
                },
                DeployService {
                    name: "pg-admin-back".to_owned(),
                    host: "admin-1".to_owned(),
                    implementation: ImplKind::Rs,
                    port: 4101,
                    systemd_unit: "pg-admin-back".to_owned(),
                    replicas: 1,
                },
            ],
        };
        let changed = changed_services(Some(&previous), &next, &desired);
        assert!(changed.contains("pg-core-back"));
        assert!(!changed.contains("pg-admin-back"));
        assert_eq!(changed.len(), 1);
    }

    #[test]
    fn the_deploy_plan_sidecar_round_trips() {
        let plan = Plan {
            hosts: Vec::new(),
            services: vec![PlannedService {
                name: "pg-core-back".to_owned(),
                host: "core-1".to_owned(),
                impl_: ImplKind::Rs,
                port: 4000,
                systemd_unit: "pg-core-back".to_owned(),
                depends_on: Vec::new(),
                replicas: 1,
                upstreams: Vec::new(),
                sandbox_upstreams: Vec::new(),
                tls: false,
            }],
            core_pools: Vec::new(),
            warnings: Vec::new(),
        };
        let sidecar = DeployPlan::from_plan(&plan, Some("2-bbb".to_owned()));
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("deploy-plan.json");
        sidecar.write(&path).expect("write");
        let loaded = DeployPlan::load(&path).expect("load");
        assert_eq!(loaded, sidecar);
        assert_eq!(loaded.to_plan().services.len(), 1);
        assert!(is_provisioner_managed("pg-postgres-primary"));
    }
}
