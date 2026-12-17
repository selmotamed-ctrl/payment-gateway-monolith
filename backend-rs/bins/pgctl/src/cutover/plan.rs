//! Ordered, idempotent cutover plan (D6) — historical TS → Rust cutover (TS stack retired;
//! see `commands_cutover::retired_gate`).
//!
//! The plan is rendered from `pgctl.toml`, the release identity and the parity ledger. It never
//! contains a secret: unit files carry paths, route tables carry URLs, and worker names are public.
//! Every step has a stable id, an idempotency marker and a rollback note, so `cutover apply` can
//! resume after a crash and `cutover rollback` knows what to undo.
//!
//! Order (chapter 8 §6.3-6.6):
//! 1. preflight (local facts, no host change);
//! 2. backup proof (a recent successful backup);
//! 3. schema gate (`schema_min <= current <= schema_max`);
//! 4. stage the release beside the running stack (immutable directory, units written, not started);
//! 5. start the Rust core on 4010/4015 and verify it;
//! 6. optional canary edges on side ports;
//! 7. disable the TypeScript worker set (`WORKER_DISABLED`) and verify the Rust worker view;
//! 8. switch edge route-table pools in batches (Rust edges), verifying after every batch;
//! 9. full verification (core, edges, public vhosts, worker leaders);
//! 10. mark live, then the manual watch window and TS retirement.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use pg_deploy_config::{ImplKind, PgctlConfig};
use pg_deploy_plan::{
    plan, render_systemd_unit_with_options, CoreRoutes, EdgeRoutes, Plan, PlannedService,
    RouteTable, UnitOptions, GENERATOR, ROUTE_TABLE_SCHEMA,
};
use serde::{Deserialize, Serialize};

use crate::cutover::{
    canary_edge_port, ParitySummary, PlanBlocker, ReleaseIdentity, COEXISTENCE_RULE,
    CUTOVER_SCHEMA, RELEASE_ROOT,
};

/// Plan inputs that are policy, not topology.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanOptions {
    /// Start short-lived canary edges on side ports and switch the first edge alone.
    pub canary: bool,
    /// Edge hosts switched per batch (>= 1).
    pub batch: u16,
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            canary: false,
            batch: 1,
        }
    }
}

/// What the plan will switch traffic through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum TrafficSwitch {
    /// Rust edges read `route-table.json` and hot-reload it; this is the D2 mechanism.
    RouteTable {
        /// Rendered Rust-only route table (non-secret JSON).
        content: String,
        /// Edge targets, one per Rust edge service.
        targets: Vec<SwitchTarget>,
    },
    /// The edge tier is not Rust, so no supported switch exists (see DEV-033).
    Unsupported {
        /// Why the switch cannot run.
        reason: String,
    },
}

/// One edge whose route table is switched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchTarget {
    /// Host name from `hosts[]`.
    pub host: String,
    /// Planned service name (`pg-admin-back`).
    pub service: String,
    /// systemd unit to reload after the upload.
    pub unit: String,
    /// Absolute path of `route-table.json` on the host.
    pub path: String,
    /// Production listener probed after the reload.
    pub port: u16,
}

/// One Rust service the release must stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutoverService {
    /// Host name.
    pub host: String,
    /// Planned service name.
    pub service: String,
    /// systemd unit name.
    pub unit: String,
    /// Binary name inside `bin/`.
    pub binary: String,
    /// Production listener.
    pub port: u16,
    /// Rendered unit file (paths and credential references only, no secret values).
    pub unit_content: String,
}

/// A short-lived canary edge process (never registered in nginx).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanaryEdge {
    /// Host name.
    pub host: String,
    /// Planned service name.
    pub service: String,
    /// Binary name.
    pub binary: String,
    /// Production listener (untouched by the canary).
    pub production_port: u16,
    /// Side listener the canary binds.
    pub side_port: u16,
    /// Rust core URLs the canary proxies to (4010/4015).
    pub core_urls: Vec<String>,
}

/// A public vhost probed during verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicProbe {
    /// Hostname from `services.edges.*.public_host`.
    pub host: String,
    /// Path to request.
    pub path: String,
}

/// One ordered cutover step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutoverStep {
    /// Stable id (`preflight`, `switch-batch-1`, ...).
    pub id: String,
    /// Phase grouping for the human report.
    pub phase: String,
    /// Short title.
    pub title: String,
    /// Exact action (paths, units, commands) for the operator log.
    pub detail: String,
    /// Hosts touched (empty for local/state steps).
    pub hosts: Vec<String>,
    /// Marker that makes a repeated apply a no-op.
    pub idempotency: String,
    /// How to undo the step (empty when it needs no undo).
    pub rollback: String,
    /// Steps that cannot be automated (watch window, TS retirement).
    pub manual: bool,
}

/// How the TS and Rust stacks coexist during this cutover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coexistence {
    /// The implemented rule (DEV-033).
    pub rule: String,
    /// TypeScript core services.
    pub ts_core: Vec<String>,
    /// Rust core services.
    pub rs_core: Vec<String>,
    /// TypeScript listeners.
    pub ts_ports: Vec<u16>,
    /// Rust listeners (4010/4015).
    pub rs_ports: Vec<u16>,
    /// Canary edge side ports.
    pub canary_ports: Vec<u16>,
    /// Notes the operator must read.
    pub notes: Vec<String>,
}

/// The cutover plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutoverPlan {
    /// Plan schema.
    pub schema: u32,
    /// Installation name.
    pub deployment: String,
    /// Environment.
    pub environment: String,
    /// Release under test.
    pub release: ReleaseIdentity,
    /// Policy input.
    pub canary: bool,
    /// Edge hosts per batch (>= 1).
    pub batch: u16,
    /// Traffic switch.
    pub switch: TrafficSwitch,
    /// Coexistence contract.
    pub coexistence: Coexistence,
    /// Rust core services to stage/start.
    pub core_services: Vec<CutoverService>,
    /// Rust edge services to stage/switch.
    pub edge_services: Vec<CutoverService>,
    /// Rust daemons already deployed (staged but not switched by this plan).
    pub daemon_services: Vec<CutoverService>,
    /// Retired: TypeScript core services (worker disable/rollback of a historical cutover).
    pub ts_cores: Vec<CutoverService>,
    /// Retired: PM2 application name of the historical TypeScript core. Only used by the gated
    /// `cutover apply|rollback` replay; Rust releases never touch PM2.
    pub ts_pm2_name: String,
    /// Worker names the Rust core owns after the handover.
    pub workers: Vec<String>,
    /// Short-lived canary edges (`--canary` only).
    pub canary_edges: Vec<CanaryEdge>,
    /// Public vhosts probed by the verification step.
    pub public_probes: Vec<PublicProbe>,
    /// Parity ledger summary, when the file could be read.
    pub parity: Option<ParitySummary>,
    /// Ordered steps.
    pub steps: Vec<CutoverStep>,
    /// Reasons the plan cannot be applied.
    pub blockers: Vec<PlanBlocker>,
    /// Non-blocking observations.
    pub warnings: Vec<String>,
    /// Ordered rollback actions (reverse of the forward changes).
    pub rollback: Vec<String>,
    /// SHA-256 of the plan (without this field); a resumed apply must match it.
    pub fingerprint: String,
}

impl CutoverPlan {
    /// True when no blocker was found.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.blockers.is_empty()
    }

    /// Look a step up by id.
    #[must_use]
    pub fn step(&self, id: &str) -> Option<&CutoverStep> {
        self.steps.iter().find(|step| step.id == id)
    }

    /// Directory of the staged release on every host.
    #[must_use]
    pub fn release_directory(&self) -> String {
        format!("{RELEASE_ROOT}/{}", self.release.release_id)
    }

    /// Hosts that receive the release archive (all Rust services, unique, sorted).
    #[must_use]
    pub fn stage_hosts(&self) -> Vec<String> {
        let mut hosts = BTreeSet::new();
        for service in self
            .core_services
            .iter()
            .chain(self.edge_services.iter())
            .chain(self.daemon_services.iter())
        {
            hosts.insert(service.host.clone());
        }
        hosts.into_iter().collect()
    }

    /// All Rust services.
    #[must_use]
    pub fn rust_services(&self) -> Vec<&CutoverService> {
        self.core_services
            .iter()
            .chain(self.edge_services.iter())
            .chain(self.daemon_services.iter())
            .collect()
    }
}

/// Build the plan. Never fails: problems become [`CutoverPlan::blockers`].
#[must_use]
pub fn build_plan(
    config: &PgctlConfig,
    release: &ReleaseIdentity,
    parity: Option<ParitySummary>,
    options: &PlanOptions,
) -> CutoverPlan {
    let batch = options.batch.max(1);
    let desired = plan(config);
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();

    let rust_service = |service: &&PlannedService| {
        service.impl_ == ImplKind::Rs
            && !pg_deploy_plan::is_provisioner_managed(&service.name)
            && !service.name.ends_with("-nginx")
    };

    let mut core_services = Vec::new();
    let mut edge_services = Vec::new();
    let mut daemon_services = Vec::new();
    let mut ts_cores = Vec::new();

    for service in desired.services.iter().filter(rust_service) {
        let staged = staged_service(config, service);
        if service.name.starts_with("pg-core-back") || service.name.starts_with("pg-core-sandbox") {
            core_services.push(staged);
        } else if service.name.starts_with("pg-admin-back")
            || service.name.starts_with("pg-merchant-back")
            || service.name.starts_with("pg-checkout-back")
        {
            edge_services.push(staged);
        } else if service.name.starts_with("pg-fake-rails-back")
            || service.name.starts_with("pg-backup-daemon")
            || service.name.starts_with("pg-object-storage-daemon")
        {
            daemon_services.push(staged);
        }
    }
    let ts_pm2_name = config
        .extra
        .get("CUTOVER_TS_PM2")
        .or_else(|| config.extra.get("TS_CORE_PM2"))
        .cloned()
        .unwrap_or_else(|| "pg-core-back".to_owned());
    for service in desired
        .services
        .iter()
        .filter(|service| service.impl_ == ImplKind::Ts)
    {
        if service.name.starts_with("pg-core-back") || service.name.starts_with("pg-core-sandbox") {
            ts_cores.push(ts_service(service));
        }
    }
    // A `both` deployment runs the TypeScript core beside the Rust one on the same host. The
    // planner models the Rust unit, so synthesize the TS handover target from it when the planner
    // did not emit a separate TS service. Without this the worker handover (and the TS health
    // probe in the rollback) would silently be skipped.
    if ts_cores.is_empty() {
        if let Some(core) = desired.services.iter().find(|service| {
            (service.name == "pg-core-back" || service.name.starts_with("pg-core-back-"))
                && service.port == 4000
        }) {
            ts_cores.push(CutoverService {
                host: core.host.clone(),
                service: ts_pm2_name.clone(),
                unit: ts_pm2_name.clone(),
                binary: String::new(),
                port: 4000,
                unit_content: String::new(),
            });
        }
    }

    if core_services.is_empty() {
        blockers.push(PlanBlocker {
            code: "RS_CORE_NOT_PLANNED".to_owned(),
            message: "no Rust core is planned; set services.core.impl = \"both\" (or \"rs\") and deploy the 4010/4015 units first"
                .to_owned(),
        });
    }
    if ts_cores.is_empty() {
        blockers.push(PlanBlocker {
            code: "TS_CORE_NOT_PLANNED".to_owned(),
            message: "no TypeScript core is planned, so there is nothing to cut over".to_owned(),
        });
    }
    if edge_services.is_empty() {
        blockers.push(PlanBlocker {
            code: "EDGES_NOT_RS".to_owned(),
            message: "cutover switches the route-table pools, which requires Rust edges; set services.edges.impl = \"rs\" and deploy them first (DEV-033)"
                .to_owned(),
        });
    }

    let mut workers = config.services.core.workers.clone();
    workers.sort();
    workers.dedup();
    if workers.is_empty() {
        warnings.push(
            "services.core.workers is empty: no TypeScript worker set will be disabled and the handover is only the advisory-lock overlap"
                .to_owned(),
        );
    }

    let switch = if edge_services.is_empty() {
        TrafficSwitch::Unsupported {
            reason:
                "the edge tier is not Rust; a TypeScript edge cannot honour the Rust route table"
                    .to_owned(),
        }
    } else {
        match render_route_table(config, &desired, RouteTarget::Rust) {
            Ok(content) => TrafficSwitch::RouteTable {
                content,
                targets: edge_services
                    .iter()
                    .map(|service| SwitchTarget {
                        host: service.host.clone(),
                        service: service.service.clone(),
                        unit: service.unit.clone(),
                        path: format!("/etc/pg/{}/route-table.json", service.service),
                        port: service.port,
                    })
                    .collect(),
            },
            Err(error) => {
                blockers.push(PlanBlocker {
                    code: "ROUTE_TABLE_RENDER".to_owned(),
                    message: format!("cannot render the Rust route table: {error}"),
                });
                TrafficSwitch::Unsupported { reason: error }
            }
        }
    };

    let canary_edges = if options.canary {
        edge_services
            .iter()
            .map(|service| CanaryEdge {
                host: service.host.clone(),
                service: service.service.clone(),
                binary: service.binary.clone(),
                production_port: service.port,
                side_port: canary_edge_port(service.port),
                core_urls: core_services
                    .iter()
                    .filter(|core| !core.service.contains("sandbox"))
                    .map(|core| format!("https://{}:{}", core.host, core.port))
                    .collect(),
            })
            .collect()
    } else {
        Vec::new()
    };

    let mut public_probes = Vec::new();
    if let Some(host) = config.services.edges.admin.public_host.clone() {
        public_probes.push(PublicProbe {
            host,
            path: "/".to_owned(),
        });
    }
    for edge in [
        &config.services.edges.merchant,
        &config.services.edges.checkout,
    ] {
        if let Some(host) = edge.public_host.clone() {
            public_probes.push(PublicProbe {
                host,
                path: "/".to_owned(),
            });
        }
    }

    let mut coercion_ports = Vec::new();
    for core in &core_services {
        coercion_ports.push(core.port);
    }
    let mut ts_ports = Vec::new();
    for core in &ts_cores {
        ts_ports.push(core.port);
    }
    let coexistence = Coexistence {
        rule: COEXISTENCE_RULE.to_owned(),
        ts_core: ts_cores.iter().map(|core| core.service.clone()).collect(),
        rs_core: core_services
            .iter()
            .map(|core| core.service.clone())
            .collect(),
        ts_ports,
        rs_ports: coercion_ports,
        canary_ports: canary_edges.iter().map(|edge| edge.side_port).collect(),
        notes: vec![
            "singleton workers are cluster advisory locks in both implementations, so the overlap cannot double-process them"
                .to_owned(),
            "queue workers use SKIP LOCKED and may run in both during the overlap".to_owned(),
            "the TypeScript release stays installed for the rollback window; only traffic and worker ownership move"
                .to_owned(),
        ],
    };

    // A missing ledger no longer blocks: the TypeScript backend and its parity ledger are retired
    // (tag `ts-backend-final`). A ledger that is passed still contributes its blockers.
    if let Some(parity) = &parity {
        blockers.extend(parity.blockers());
    }

    let mut steps = Vec::new();
    steps.push(step(
        "preflight",
        "preflight",
        "Preflight",
        "read-only checks: release, binaries, schema, endpoints, TLS, parity, disk and memory",
        Vec::new(),
        "preflight/v1",
        "",
    ));
    steps.push(step(
        "backup-pre-cutover",
        "backup",
        "Backup proof",
        "require a successful backup completed within 26 h before any host changes",
        Vec::new(),
        format!("backup/{}", release.release_id),
        "no host change yet; keep the proof for the audit trail",
    ));
    steps.push(step(
        "schema-gate",
        "schema",
        "Schema gate",
        "verify schema_min <= current <= schema_max and never roll migrations back",
        Vec::new(),
        "schema/v1",
        "migrations are never rolled back automatically (N-1 rule)",
    ));
    steps.push(step(
        "stage-release",
        "stage",
        "Stage release",
        {
            let release_dir = format!("{RELEASE_ROOT}/{}", release.release_id);
            format!(
                "upload and unpack the release into {release_dir} on every Rust host (do not switch /opt/pg/current)"
            )
        },
        plan_stage_hosts(&core_services, &edge_services, &daemon_services),
        format!("stage/{}", release.release_id),
        "remove the staged directory after the rollback window",
    ));
    steps.push(step(
        "stage-units",
        "stage",
        "Stage units",
        "write the systemd units and LoadCredential files; daemon-reload only, nothing enabled",
        plan_stage_hosts(&core_services, &edge_services, &daemon_services),
        "units/v1",
        "units point at /opt/pg/current; a rollback switches the symlink back",
    ));
    steps.push(step(
        "start-core-canary",
        "canary",
        "Start Rust core",
        format!(
            "systemctl start the Rust core and probe /health on {}",
            coexistence
                .rs_ports
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        core_services.iter().map(|core| core.host.clone()).collect(),
        format!("start-core/{}", release.release_id),
        "systemctl stop the Rust core unit (the release stays installed)",
    ));
    if options.canary {
        for edge in &canary_edges {
            steps.push(step(
                &format!("start-edge-canary-{}", edge.service),
                "canary",
                "Canary edge",
                format!(
                    "systemd-run a short-lived {} on :{} proxying to {} (production :{} untouched, never in nginx)",
                    edge.binary,
                    edge.side_port,
                    edge.core_urls.join(", "),
                    edge.production_port
                ),
                vec![edge.host.clone()],
                format!("canary-edge/{}/{}", release.release_id, edge.service),
                "stop and remove the canary unit",
            ));
        }
    }
    steps.push(step(
        "verify-canary",
        "canary",
        "Verify canary",
        "core health/release, optional edge canaries, worker list visible in /health",
        core_services
            .iter()
            .map(|core| core.host.clone())
            .chain(canary_edges.iter().map(|edge| edge.host.clone()))
            .collect(),
        format!("verify-canary/{}", release.release_id),
        "stop the canaries; traffic was never switched",
    ));
    steps.push(step(
        "worker-handover",
        "workers",
        "Worker handover",
        format!(
            "set WORKER_DISABLED=<{}> on the TypeScript PM2 process {} and verify the Rust /health.workers view",
            workers.join(","),
            ts_pm2_name
        ),
        ts_cores.iter().map(|core| core.host.clone()).collect(),
        format!("workers/{}", release.release_id),
        "restart the TypeScript core with WORKER_DISABLED unset",
    ));

    if let TrafficSwitch::RouteTable { targets, .. } = &switch {
        let mut hosts: Vec<String> = targets.iter().map(|target| target.host.clone()).collect();
        hosts.sort();
        hosts.dedup();
        let effective_batch = if options.canary { 1 } else { batch };
        let chunks = chunk_hosts(&hosts, effective_batch);
        for (index, chunk) in chunks.iter().enumerate() {
            let number = index + 1;
            steps.push(step(
                &format!("switch-batch-{number}"),
                "switch",
                "Switch route table",
                format!(
                    "upload the Rust route table to {} and reload the Rust edge",
                    chunk.join(", ")
                ),
                chunk.clone(),
                format!("switch/{}/batch-{number}", release.release_id),
                "upload the TypeScript route table and reload the same edges",
            ));
            steps.push(step(
                &format!("verify-batch-{number}"),
                "switch",
                "Verify batch",
                "probe every switched edge and the Rust core; stop on the first failure",
                chunk.clone(),
                format!("verify/{}/batch-{number}", release.release_id),
                "the rollback of the switch step covers this verification",
            ));
        }
    }

    steps.push(step(
        "verify-live",
        "verify",
        "Verify live",
        format!(
            "core/edge /health, {} public vhost(s), worker leaders and an unchanged schema",
            public_probes.len()
        ),
        {
            let mut hosts = plan_stage_hosts(&core_services, &edge_services, &daemon_services);
            hosts.sort();
            hosts.dedup();
            hosts
        },
        format!("verify-live/{}", release.release_id),
        "roll back the switch and worker handover",
    ));
    steps.push(step(
        "mark-live",
        "live",
        "Mark live",
        "persist the live phase, release identity and timestamp in the cutover state",
        Vec::new(),
        format!("live/{}", release.release_id),
        "cutover rollback moves the state back to rolled-back",
    ));
    steps.push(manual_step(
        "watch-window",
        "live",
        "Watch window",
        "observe 5xx, p95 and worker errors for the configured watch window; `pgctl watch` evaluates the samples",
        format!("watch/{}", release.release_id),
    ));
    steps.push(manual_step(
        "retire-ts",
        "live",
        "Retire TypeScript",
        "after 7 days without rollback: stop the TypeScript services, keep the release installed for 30 days",
        format!("retire-ts/{}", release.release_id),
    ));
    steps.push(manual_step(
        "finalize-ports",
        "live",
        "Final ports",
        "after retirement: move Rust to 4000/4005 and update the edge pools in a normal pgctl release",
        format!("finalize-ports/{}", release.release_id),
    ));

    let mut cutover = CutoverPlan {
        schema: CUTOVER_SCHEMA,
        deployment: config.deployment.name.clone(),
        environment: config.deployment.environment.as_str().to_owned(),
        release: release.clone(),
        canary: options.canary,
        batch,
        switch,
        coexistence,
        core_services,
        edge_services,
        daemon_services,
        ts_cores,
        ts_pm2_name,
        workers,
        canary_edges,
        public_probes,
        parity,
        steps,
        blockers,
        warnings,
        rollback: vec![
            "restore the TypeScript route table on every switched edge and reload it".to_owned(),
            "restart the TypeScript core with WORKER_DISABLED unset".to_owned(),
            "stop the canary edge units".to_owned(),
            "stop the Rust core units; keep the release installed for the rollback window"
                .to_owned(),
            "verify the TypeScript core and edges answer /health".to_owned(),
            "migrations are never rolled back (N-1 rule)".to_owned(),
        ],
        fingerprint: String::new(),
    };
    cutover.fingerprint = fingerprint(&cutover).unwrap_or_default();
    cutover
}

fn plan_stage_hosts(
    cores: &[CutoverService],
    edges: &[CutoverService],
    daemons: &[CutoverService],
) -> Vec<String> {
    let mut hosts = BTreeSet::new();
    for service in cores.iter().chain(edges.iter()).chain(daemons.iter()) {
        hosts.insert(service.host.clone());
    }
    hosts.into_iter().collect()
}

fn ts_service(service: &PlannedService) -> CutoverService {
    CutoverService {
        host: service.host.clone(),
        service: service.name.clone(),
        unit: service.systemd_unit.clone(),
        binary: String::new(),
        port: service.port,
        unit_content: String::new(),
    }
}

fn staged_service(config: &PgctlConfig, service: &PlannedService) -> CutoverService {
    let credentials = pg_deploy_plan::credentials_for_config(config, &service.name);
    let user = crate::commands_ops::service_account(config, &service.name);
    let metrics_bind = pg_deploy_plan::metrics_bind_for(config, &service.name);
    CutoverService {
        host: service.host.clone(),
        service: service.name.clone(),
        unit: service.systemd_unit.clone(),
        binary: binary_for(&service.name).to_owned(),
        port: service.port,
        unit_content: render_systemd_unit_with_options(
            service,
            &UnitOptions {
                user,
                group: user,
                credentials: Some(credentials.as_slice()),
                metrics_bind: metrics_bind.as_deref(),
                ..UnitOptions::default()
            },
        ),
    }
}

/// The binary a planned service runs (mirrors `pg-deploy-plan`'s runtime table).
#[must_use]
pub fn binary_for(service: &str) -> &'static str {
    if service.starts_with("pg-core") {
        "core-rs"
    } else if service.starts_with("pg-admin-back") {
        "admin-edge"
    } else if service.starts_with("pg-merchant-back") {
        "merchant-edge"
    } else if service.starts_with("pg-checkout-back") {
        "checkout-edge"
    } else if service.starts_with("pg-fake-rails-back") {
        "fake-rails-rs"
    } else if service.starts_with("pg-backup-daemon") {
        "backup-daemon-rs"
    } else if service.starts_with("pg-object-storage-daemon") {
        "object-storage-daemon-rs"
    } else {
        ""
    }
}

#[allow(clippy::too_many_arguments)]
fn step(
    id: &str,
    phase: &str,
    title: &str,
    detail: impl Into<String>,
    hosts: Vec<String>,
    idempotency: impl Into<String>,
    rollback: impl Into<String>,
) -> CutoverStep {
    CutoverStep {
        id: id.to_owned(),
        phase: phase.to_owned(),
        title: title.to_owned(),
        detail: detail.into(),
        hosts,
        idempotency: idempotency.into(),
        rollback: rollback.into(),
        manual: false,
    }
}

fn manual_step(
    id: &str,
    phase: &str,
    title: &str,
    detail: impl Into<String>,
    idempotency: impl Into<String>,
) -> CutoverStep {
    CutoverStep {
        id: id.to_owned(),
        phase: phase.to_owned(),
        title: title.to_owned(),
        detail: detail.into(),
        hosts: Vec::new(),
        idempotency: idempotency.into(),
        rollback: String::new(),
        manual: true,
    }
}

fn chunk_hosts(hosts: &[String], batch: u16) -> Vec<Vec<String>> {
    let size = usize::from(batch.max(1));
    let mut chunks = Vec::new();
    let mut current = Vec::new();
    for host in hosts {
        current.push(host.clone());
        if current.len() == size {
            chunks.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// Which pool a rendered route table should select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteTarget {
    /// TypeScript core services (rollback).
    Ts,
    /// Rust core services (cutover).
    Rust,
}

/// Render a route table that points every edge at one implementation.
pub fn render_route_table(
    config: &PgctlConfig,
    desired: &Plan,
    target: RouteTarget,
) -> Result<String, String> {
    let mut urls: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for service in &desired.services {
        let wanted = match target {
            RouteTarget::Ts => service.impl_ == ImplKind::Ts,
            RouteTarget::Rust => service.impl_ == ImplKind::Rs,
        };
        if !wanted {
            continue;
        }
        if service.name.starts_with("pg-core-back") || service.name.starts_with("pg-core-sandbox") {
            let host = desired
                .host(&service.host)
                .map(|host| host.peer_address())
                .unwrap_or(service.host.as_str());
            let entry = urls.entry(service.name.as_str()).or_default();
            entry.push(format!("https://{host}:{}", service.port));
        }
    }
    let live: Vec<String> = desired
        .core_pools
        .iter()
        .find(|pool| pool.plane == pg_deploy_plan::Plane::Live)
        .map(|pool| match target {
            RouteTarget::Ts => pool.ts.clone(),
            RouteTarget::Rust => pool.rust.clone(),
        })
        .unwrap_or_default();
    let sandbox: Vec<String> = desired
        .core_pools
        .iter()
        .find(|pool| pool.plane == pg_deploy_plan::Plane::Sandbox)
        .map(|pool| match target {
            RouteTarget::Ts => pool.ts.clone(),
            RouteTarget::Rust => pool.rust.clone(),
        })
        .unwrap_or_default();
    let lookup = |names: &[String]| -> Vec<String> {
        let mut out = Vec::new();
        for name in names {
            if let Some(list) = urls.get(name.as_str()) {
                out.extend(list.iter().cloned());
            }
        }
        out.sort();
        out.dedup();
        out
    };
    let live_urls = lookup(&live);
    let sandbox_urls = lookup(&sandbox);
    let route_table = RouteTable {
        schema: ROUTE_TABLE_SCHEMA,
        generator: GENERATOR,
        deployment: config.deployment.name.clone(),
        environment: config.deployment.environment.as_str().to_owned(),
        cores: vec![
            CoreRoutes {
                plane: "live",
                ts: if target == RouteTarget::Ts {
                    live.clone()
                } else {
                    Vec::new()
                },
                rust: if target == RouteTarget::Rust {
                    live.clone()
                } else {
                    Vec::new()
                },
                urls: live_urls.clone(),
            },
            CoreRoutes {
                plane: "sandbox",
                ts: if target == RouteTarget::Ts {
                    sandbox.clone()
                } else {
                    Vec::new()
                },
                rust: if target == RouteTarget::Rust {
                    sandbox.clone()
                } else {
                    Vec::new()
                },
                urls: sandbox_urls.clone(),
            },
        ],
        edges: desired
            .services
            .iter()
            .filter(|service| {
                service.impl_ == ImplKind::Rs
                    && (service.name.starts_with("pg-admin-back")
                        || service.name.starts_with("pg-merchant-back")
                        || service.name.starts_with("pg-checkout-back"))
            })
            .map(|service| EdgeRoutes {
                name: service.name.clone(),
                host: service.host.clone(),
                upstreams: live_urls.clone(),
                sandbox_upstreams: sandbox_urls.clone(),
            })
            .collect(),
    };
    let mut text = serde_json::to_string_pretty(&route_table).map_err(|error| error.to_string())?;
    text.push('\n');
    Ok(text)
}

fn fingerprint(plan: &CutoverPlan) -> Result<String, String> {
    let mut copy = plan.clone();
    copy.fingerprint = String::new();
    let bytes = serde_json::to_vec(&copy).map_err(|error| error.to_string())?;
    Ok(crate::util::sha256_bytes(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Environment, Host, Role};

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
        config.services.core.workers = vec![
            "OutboxRelayWorker".to_owned(),
            "LedgerCheckpointWorker".to_owned(),
        ];
        config
    }

    fn parity() -> ParitySummary {
        ParitySummary {
            source: "status.json".to_owned(),
            total: 1152,
            live_rs: 0,
            ported: 1150,
            scaffold: 0,
            deferred: 2,
            todo: 0,
        }
    }

    fn release() -> ReleaseIdentity {
        ReleaseIdentity::new("2026.11.29", "abc1234", Some(46), Some(47))
    }

    #[test]
    fn the_plan_is_ordered_and_switches_in_batches() {
        let plan = build_plan(
            &config(),
            &release(),
            Some(parity()),
            &PlanOptions {
                canary: false,
                batch: 2,
            },
        );
        assert!(plan.is_ready(), "{:?}", plan.blockers);
        let ids: Vec<&str> = plan.steps.iter().map(|step| step.id.as_str()).collect();
        assert_eq!(ids[0], "preflight");
        assert_eq!(ids[1], "backup-pre-cutover");
        assert_eq!(ids[2], "schema-gate");
        assert!(ids.contains(&"start-core-canary"));
        assert!(ids.contains(&"worker-handover"));
        assert_eq!(
            ids.iter()
                .filter(|id| id.starts_with("switch-batch-"))
                .count(),
            2
        );
        assert_eq!(
            ids.iter()
                .filter(|id| id.starts_with("verify-batch-"))
                .count(),
            2
        );
        assert_eq!(ids.last().copied(), Some("finalize-ports"));
        assert_eq!(
            plan.release_directory(),
            "/opt/pg/releases/2026.11.29-abc1234"
        );
        // Live + mandatory Sandbox Rust cores coexist beside the TypeScript Live core.
        assert_eq!(plan.coexistence.rs_ports, vec![4010, 4015]);
        assert!(plan.coexistence.ts_ports.contains(&4000));
        // The switch targets are the three Rust edges, not the core.
        match &plan.switch {
            TrafficSwitch::RouteTable { targets, content } => {
                assert_eq!(targets.len(), 3);
                assert!(content.contains(":4010"));
                assert!(!content.contains(":4000"));
            }
            TrafficSwitch::Unsupported { reason } => panic!("unexpected: {reason}"),
        }
    }

    #[test]
    fn canary_batches_one_edge_and_adds_side_port_units() {
        let plan = build_plan(
            &config(),
            &release(),
            Some(parity()),
            &PlanOptions {
                canary: true,
                batch: 3,
            },
        );
        let side_ports: Vec<u16> = plan
            .canary_edges
            .iter()
            .map(|edge| edge.side_port)
            .collect();
        assert_eq!(side_ports, vec![4111, 4113, 4112]);
        let switch_steps = plan
            .steps
            .iter()
            .filter(|step| step.id.starts_with("switch-batch-"))
            .count();
        assert_eq!(switch_steps, 3, "canary overrides the batch size");
        assert!(plan
            .steps
            .iter()
            .any(|step| step.id == "start-edge-canary-pg-admin-back"));
    }

    #[test]
    fn a_typescript_edge_tier_is_a_blocker() {
        let mut config = config();
        config.services.edges.implementation = ImplKind::Ts;
        let plan = build_plan(&config, &release(), Some(parity()), &PlanOptions::default());
        assert!(!plan.is_ready());
        assert!(plan
            .blockers
            .iter()
            .any(|blocker| blocker.code == "EDGES_NOT_RS"));
        assert!(matches!(plan.switch, TrafficSwitch::Unsupported { .. }));
    }

    #[test]
    fn a_missing_ledger_is_not_a_blocker_but_a_todo_ledger_is() {
        // The TypeScript backend is retired, so no ledger means nothing to compare against.
        let plan = build_plan(&config(), &release(), None, &PlanOptions::default());
        assert!(!plan
            .blockers
            .iter()
            .any(|blocker| blocker.code.starts_with("PARITY")));
        let mut parity = parity();
        parity.todo = 2;
        let plan = build_plan(&config(), &release(), Some(parity), &PlanOptions::default());
        assert!(plan
            .blockers
            .iter()
            .any(|blocker| blocker.code == "PARITY_TODO"));
    }

    #[test]
    fn the_fingerprint_is_deterministic_and_changes_with_policy() {
        let first = build_plan(
            &config(),
            &release(),
            Some(parity()),
            &PlanOptions::default(),
        );
        let second = build_plan(
            &config(),
            &release(),
            Some(parity()),
            &PlanOptions::default(),
        );
        assert_eq!(first.fingerprint, second.fingerprint);
        assert_eq!(first.fingerprint.len(), 64);
        let canary = build_plan(
            &config(),
            &release(),
            Some(parity()),
            &PlanOptions {
                canary: true,
                batch: 1,
            },
        );
        assert_ne!(first.fingerprint, canary.fingerprint);
    }

    #[test]
    fn the_rollback_route_table_selects_the_typescript_core() {
        let config = config();
        let desired = plan(&config);
        let text = render_route_table(&config, &desired, RouteTarget::Ts).expect("route table");
        assert!(text.contains(":4000"));
        assert!(!text.contains(":4010"));
        let parsed: serde_json::Value = serde_json::from_str(&text).expect("json");
        let edges = parsed["edges"].as_array().expect("edges");
        assert_eq!(edges.len(), 3);
        assert_eq!(edges[0]["upstreams"][0], "https://10.0.0.11:4000");
    }

    #[test]
    fn chunking_covers_every_host_once() {
        let hosts: Vec<String> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        let chunks = chunk_hosts(&hosts, 2);
        assert_eq!(chunks.len(), 3);
        let flattened: Vec<String> = chunks.into_iter().flatten().collect();
        assert_eq!(flattened, hosts);
        assert!(chunk_hosts(&[], 3).is_empty());
    }
}
