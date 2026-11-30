//! Topology derivation, intensity presets, deterministic plan and `deploy.env` projection.
//!
//! This is the port of `deploy/test-matrix/topologyDerivation.ts`, `intensity.ts`,
//! `topologies.ts` and `generateTopologyConfigs.ts`. A family is a placement *rule*, not a fixed
//! host list: it enumerates the variants the declared machines allow, applies each machine's
//! `maxNodesPerTier`, allocates ports per machine so co-located instances never collide and records
//! why a family produced nothing. Two machines keep the archived T1-T8 aliases.
//!
//! Values that would be secrets in `deploy.env` are rendered as `***` in the projection: the plan,
//! its JSON and its hash are safe to print, and the real values never leave the secrets file except
//! as arguments to the provisioner executor (which passes them over stdin).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;

use crate::lab::model::{
    document_hash, hash_value, validate_document, ChaosFaultKind, IntensityOverrides,
    IntensityPreset, LabDocument, LabError, LabProblem, LabRole, ScenarioKind, TopologyFamily,
};
use crate::lab::secrets::{
    AUDIT_DB_PASSWORD, BACKUP_ENCRYPTION_KEY_HEX, FAKE_RAILS_ADMIN_PASSWORD, FAKE_RAILS_JWT_SECRET,
    FAKE_RAILS_SEEDER_TOKEN, KMS_MASTER_KEY_HEX, LOG_DB_PASSWORD, OBJECT_STORE_ACCESS_KEY,
    OBJECT_STORE_SECRET_KEY, PG_DB_PASSWORD, PG_REPLICATION_PASSWORD, REDIS_PASSWORD,
};

/// Resolved intensity: the preset plus every override, fully specified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedIntensity {
    /// Preset name.
    pub preset: IntensityPreset,
    /// Steady-state duration.
    pub duration_sec: u64,
    /// Linear ramp before the steady window.
    pub ramp_up_sec: u64,
    /// Offered requests per second.
    pub target_tps: u32,
    /// Maximum in-flight requests.
    pub concurrency: u32,
    /// Per-request timeout.
    pub request_timeout_ms: u64,
    /// Admin list reads used by the routing gate.
    pub read_samples: u32,
    /// Time allowed for a full backup.
    pub backup_timeout_sec: u64,
    /// Time allowed for queues to drain.
    pub queue_drain_sec: u64,
    /// Time allowed for checkouts to succeed again after a fault.
    pub recovery_sec: u64,
    /// Deploy+gate attempts per topology.
    pub attempts: u8,
    /// Fault injection armed.
    pub chaos_enabled: bool,
    /// Destructive faults allowed.
    pub chaos_allow_destructive: bool,
    /// How long a fault's target stays down.
    pub chaos_down_sec: u64,
    /// Faults to inject.
    pub chaos_faults: Vec<ChaosFaultKind>,
    /// Dotted paths of the knobs that differ from the preset.
    pub overridden: Vec<String>,
}

impl ResolvedIntensity {
    fn preset_base(preset: IntensityPreset) -> Self {
        let mut resolved = Self {
            preset,
            duration_sec: 60,
            ramp_up_sec: 10,
            target_tps: 200,
            concurrency: 100,
            request_timeout_ms: 30_000,
            read_samples: 20,
            backup_timeout_sec: 600,
            queue_drain_sec: 30,
            recovery_sec: 30,
            attempts: 2,
            chaos_enabled: false,
            chaos_allow_destructive: false,
            chaos_down_sec: 10,
            chaos_faults: vec![ChaosFaultKind::CoreRestart],
            overridden: Vec::new(),
        };
        match preset {
            IntensityPreset::Smoke => {
                resolved.duration_sec = 10;
                resolved.ramp_up_sec = 2;
                resolved.target_tps = 20;
                resolved.concurrency = 10;
                resolved.read_samples = 10;
                resolved.backup_timeout_sec = 300;
                resolved.attempts = 1;
                resolved.chaos_down_sec = 5;
            }
            IntensityPreset::Standard => {}
            IntensityPreset::Stress => {
                resolved.duration_sec = 300;
                resolved.ramp_up_sec = 30;
                resolved.target_tps = 500;
                resolved.concurrency = 200;
                resolved.request_timeout_ms = 10_000;
                resolved.read_samples = 50;
                resolved.backup_timeout_sec = 900;
                resolved.attempts = 1;
                resolved.chaos_faults = vec![
                    ChaosFaultKind::CoreRestart,
                    ChaosFaultKind::RedisStop,
                    ChaosFaultKind::PgStop,
                ];
            }
            IntensityPreset::Chaos => {
                resolved.duration_sec = 300;
                resolved.ramp_up_sec = 30;
                resolved.concurrency = 100;
                resolved.read_samples = 20;
                resolved.recovery_sec = 45;
                resolved.attempts = 1;
                resolved.chaos_enabled = true;
                resolved.chaos_down_sec = 20;
                resolved.chaos_faults = vec![
                    ChaosFaultKind::CoreKill,
                    ChaosFaultKind::RedisStop,
                    ChaosFaultKind::PgStop,
                ];
            }
        }
        resolved
    }

    /// The seed profile the deploy projection requests.
    #[must_use]
    pub fn seed_profile(&self) -> &'static str {
        match self.preset {
            IntensityPreset::Smoke | IntensityPreset::Standard | IntensityPreset::Chaos => {
                "COMPACT"
            }
            IntensityPreset::Stress => "STANDARD",
        }
    }

    /// The synthetic history span in years (as the TS env string).
    #[must_use]
    pub fn seed_years_span(&self) -> &'static str {
        match self.preset {
            IntensityPreset::Smoke => "1",
            IntensityPreset::Standard | IntensityPreset::Stress | IntensityPreset::Chaos => "3.5",
        }
    }
}

/// Resolve a preset plus overrides, validating every knob.
pub fn resolve_intensity(
    preset: IntensityPreset,
    overrides: &IntensityOverrides,
) -> Result<ResolvedIntensity, LabError> {
    let mut resolved = ResolvedIntensity::preset_base(preset);
    let mut changed: Vec<String> = Vec::new();
    apply(
        &mut resolved.duration_sec,
        overrides.duration_sec,
        "durationSec",
        &mut changed,
    );
    apply(
        &mut resolved.ramp_up_sec,
        overrides.ramp_up_sec,
        "rampUpSec",
        &mut changed,
    );
    apply(
        &mut resolved.target_tps,
        overrides.target_tps,
        "targetTps",
        &mut changed,
    );
    apply(
        &mut resolved.concurrency,
        overrides.concurrency,
        "concurrency",
        &mut changed,
    );
    apply(
        &mut resolved.request_timeout_ms,
        overrides.request_timeout_ms,
        "requestTimeoutMs",
        &mut changed,
    );
    apply(
        &mut resolved.read_samples,
        overrides.read_samples,
        "readSamples",
        &mut changed,
    );
    apply(
        &mut resolved.backup_timeout_sec,
        overrides.backup_timeout_sec,
        "backupTimeoutSec",
        &mut changed,
    );
    apply(
        &mut resolved.queue_drain_sec,
        overrides.queue_drain_sec,
        "queueDrainSec",
        &mut changed,
    );
    apply(
        &mut resolved.recovery_sec,
        overrides.recovery_sec,
        "recoverySec",
        &mut changed,
    );
    apply(
        &mut resolved.attempts,
        overrides.attempts,
        "attempts",
        &mut changed,
    );
    if let Some(chaos) = &overrides.chaos {
        apply(
            &mut resolved.chaos_enabled,
            chaos.enabled,
            "chaos.enabled",
            &mut changed,
        );
        apply(
            &mut resolved.chaos_allow_destructive,
            chaos.allow_destructive,
            "chaos.allowDestructive",
            &mut changed,
        );
        apply(
            &mut resolved.chaos_down_sec,
            chaos.down_sec,
            "chaos.downSec",
            &mut changed,
        );
        if let Some(faults) = &chaos.faults {
            if faults != &resolved.chaos_faults {
                changed.push("chaos.faults".to_owned());
            }
            resolved.chaos_faults = faults.clone();
        }
    }
    validate_resolved(&resolved)?;
    changed.sort();
    changed.dedup();
    resolved.overridden = changed;
    Ok(resolved)
}

fn apply<T: Copy + PartialEq>(
    target: &mut T,
    value: Option<T>,
    path: &str,
    changed: &mut Vec<String>,
) {
    if let Some(value) = value {
        if *target != value {
            changed.push(path.to_owned());
        }
        *target = value;
    }
}

fn validate_resolved(intensity: &ResolvedIntensity) -> Result<(), LabError> {
    let check = |ok: bool, path: &str, message: &str| -> Result<(), LabError> {
        if ok {
            Ok(())
        } else {
            Err(LabError::invalid(
                format!("intensity.{path}"),
                "LAB_INTENSITY",
                message,
            ))
        }
    };
    check(
        intensity.duration_sec > 0 && intensity.duration_sec <= 86_400,
        "durationSec",
        "must be 1-86400",
    )?;
    check(
        intensity.ramp_up_sec <= 3_600,
        "rampUpSec",
        "must be 0-3600",
    )?;
    check(
        intensity.target_tps > 0 && intensity.target_tps <= 100_000,
        "targetTps",
        "must be 1-100000",
    )?;
    check(
        intensity.concurrency > 0 && intensity.concurrency <= 10_000,
        "concurrency",
        "must be 1-10000",
    )?;
    check(
        intensity.request_timeout_ms > 0,
        "requestTimeoutMs",
        "must be positive",
    )?;
    check(
        intensity.attempts >= 1 && intensity.attempts <= 5,
        "attempts",
        "must be 1-5",
    )?;
    check(
        intensity.chaos_down_sec <= 3_600,
        "chaos.downSec",
        "must be 0-3600",
    )?;
    Ok(())
}

/// How the backup engine is deployed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackupMode {
    /// The Rust backup daemon's PostgreSQL-native engine (the lab default).
    PgNative,
    /// WAL-G, retained for parity with the TypeScript harness.
    WalG,
    /// Barman, retained for parity with the TypeScript harness.
    Barman,
}

impl BackupMode {
    /// The canonical spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PgNative => "pg-native",
            Self::WalG => "wal-g",
            Self::Barman => "barman",
        }
    }
}

/// Deploy mode of a topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeployMode {
    /// Replace the stack.
    Fresh,
    /// Converge and restart in batches.
    RollingUpdate,
}

impl DeployMode {
    /// The `DEPLOY_MODE` spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::RollingUpdate => "rolling_update",
        }
    }
}

/// One node of a topology.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeRef {
    /// Node id (`core-1`, `pg-pri`, ...).
    pub node_id: String,
    /// Machine id.
    pub machine_id: String,
    /// Listener.
    pub port: u16,
}

/// Compute tiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputeNodes {
    /// Core nodes.
    pub core: Vec<NodeRef>,
    /// Admin nodes.
    pub admin: Vec<NodeRef>,
    /// Merchant nodes.
    pub merchant: Vec<NodeRef>,
    /// Checkout nodes.
    pub checkout: Vec<NodeRef>,
}

/// Secondary SSH vault placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultRef {
    /// Machine id.
    pub machine_id: String,
    /// Absolute path for this topology.
    pub path: String,
}

/// Features the gates use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyFeatures {
    /// Edge machines that must not reach private storage ports.
    pub dmz_machines: Vec<String>,
    /// Compute nodes a scale scenario may stop.
    pub scalable_node_ids: Vec<String>,
    /// Chaos family.
    pub chaos: bool,
}

/// A derived deployable topology.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedTopology {
    /// Stable id (`single-host@vm1`, `split@vm1/vm2`, `mesh`).
    pub id: String,
    /// Filesystem-safe id.
    pub slug: String,
    /// Family.
    pub family: TopologyFamily,
    /// Human name.
    pub name: String,
    /// Human description.
    pub description: String,
    /// Legacy T1-T8 aliases.
    pub aliases: Vec<String>,
    /// `STORAGE_SHARD_COUNT`.
    pub shard_count: u16,
    /// Backup engine.
    pub backup_mode: BackupMode,
    /// Deploy mode.
    pub deploy_mode: DeployMode,
    /// Compute tiers.
    pub nodes: ComputeNodes,
    /// Fake Rails node.
    pub fake_rails: NodeRef,
    /// PostgreSQL primary.
    pub pg_primary: NodeRef,
    /// Streaming replicas (may include the primary, as the TS lab does).
    pub pg_replicas: Vec<NodeRef>,
    /// Redis nodes.
    pub redis: Vec<NodeRef>,
    /// Audit database.
    pub audit_db: NodeRef,
    /// Log database.
    pub log_db: NodeRef,
    /// Backup daemon.
    pub backup: NodeRef,
    /// Shared object-storage vault.
    pub object_storage: NodeRef,
    /// Optional secondary SSH vault.
    pub vault: Option<VaultRef>,
    /// Gate features.
    pub features: TopologyFeatures,
    /// Machines the topology touches, in document order.
    pub machines_used: Vec<String>,
}

impl DerivedTopology {
    /// The node whose health proves the core tier.
    #[must_use]
    pub fn first_core(&self) -> Option<&NodeRef> {
        self.nodes.core.first()
    }

    /// Every compute node, in tier order.
    #[must_use]
    pub fn compute_nodes(&self) -> Vec<&NodeRef> {
        let mut nodes: Vec<&NodeRef> = Vec::new();
        nodes.extend(self.nodes.core.iter());
        nodes.extend(self.nodes.admin.iter());
        nodes.extend(self.nodes.merchant.iter());
        nodes.extend(self.nodes.checkout.iter());
        nodes
    }
}

/// A family that produced no topology, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedFamily {
    /// Family.
    pub family: TopologyFamily,
    /// Why nothing was derived.
    pub reason: String,
}

/// Derivation output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Derivation {
    /// Derived topologies.
    pub topologies: Vec<DerivedTopology>,
    /// Families that produced nothing.
    pub skipped: Vec<SkippedFamily>,
}

/// One machine as the plan renders it (no secret).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanMachine {
    /// Machine id.
    pub id: String,
    /// SSH address.
    pub address: String,
    /// LAN address.
    pub private_ip: String,
    /// SSH port.
    pub ssh_port: u16,
    /// SSH user.
    pub ssh_user: String,
    /// Roles.
    pub roles: Vec<LabRole>,
}

/// One ordered plan step (what `bootstrap`/`run` would do, without connecting).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    /// 1-based position.
    pub order: usize,
    /// `host`, `topology:<id>` or `gate:<id>`.
    pub scope: String,
    /// Machine id, when the step targets one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// Stable step id.
    pub id: String,
    /// Operator-facing description.
    pub description: String,
}

/// The complete plan.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabPlan {
    /// Lab name.
    pub lab: String,
    /// Canonical document hash.
    pub document_hash: String,
    /// Resolved intensity.
    pub intensity: ResolvedIntensity,
    /// Canonical intensity hash.
    pub intensity_hash: String,
    /// Machines, in document order.
    pub machines: Vec<PlanMachine>,
    /// Selected topologies.
    pub topologies: Vec<DerivedTopology>,
    /// Families that produced nothing.
    pub skipped: Vec<SkippedFamily>,
    /// Scenarios in execution order.
    pub scenarios: Vec<ScenarioKind>,
    /// Deterministic step list.
    pub steps: Vec<PlanStep>,
    /// Validation findings (only warnings/notes reach a plan).
    pub problems: Vec<LabProblem>,
    /// `deploy.env` projection per topology, with secret values replaced by `***`.
    pub deploy_env: BTreeMap<String, BTreeMap<String, String>>,
    /// SHA-256 of each projection (safe: secrets are already redacted).
    pub deploy_env_hashes: BTreeMap<String, String>,
}

impl LabPlan {
    /// Pretty JSON.
    #[must_use]
    pub fn to_json_pretty(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned());
        text.push('\n');
        text
    }
}

/// Build the plan (pure: no network, no secret value in the output).
pub fn build_plan(doc: &LabDocument, selected: &[String]) -> Result<LabPlan, LabError> {
    let problems = validate_document(doc);
    if let Some(blocking) = problems.iter().find(|problem| problem.is_error()) {
        return Err(LabError::invalid(
            blocking.path.clone(),
            &blocking.code,
            blocking.message.clone(),
        ));
    }
    let intensity = resolve_intensity(doc.intensity.preset, &doc.intensity.overrides)?;
    let derivation = select_topologies(doc, selected)?;
    let scenarios = ordered_scenarios(doc);
    let mut plan = LabPlan {
        lab: doc.lab.name.clone(),
        document_hash: document_hash(doc),
        intensity_hash: String::new(),
        intensity,
        machines: doc
            .machines
            .iter()
            .map(|machine| PlanMachine {
                id: machine.id.clone(),
                address: machine.address.clone(),
                private_ip: machine.private_ip().to_owned(),
                ssh_port: doc.ssh_port(machine),
                ssh_user: doc.ssh_user(machine).to_owned(),
                roles: machine.roles.clone(),
            })
            .collect(),
        topologies: derivation.topologies,
        skipped: derivation.skipped,
        scenarios,
        steps: Vec::new(),
        problems,
        deploy_env: BTreeMap::new(),
        deploy_env_hashes: BTreeMap::new(),
    };
    plan.intensity_hash = match serde_json::to_value(&plan.intensity) {
        Ok(value) => hash_value(&value),
        Err(_) => String::new(),
    };
    let topologies = plan.topologies.clone();
    for topology in &topologies {
        let env = render_deploy_env(doc, topology, &plan.intensity);
        let hash = match serde_json::to_value(&env) {
            Ok(value) => hash_value(&value),
            Err(_) => String::new(),
        };
        plan.deploy_env_hashes.insert(topology.id.clone(), hash);
        plan.deploy_env.insert(topology.id.clone(), env);
    }
    plan.steps = plan_steps(doc, &plan.topologies, &plan.scenarios);
    Ok(plan)
}

/// Every scenario in the safe execution order, deduplicated.
#[must_use]
pub fn ordered_scenarios(doc: &LabDocument) -> Vec<ScenarioKind> {
    ScenarioKind::all()
        .into_iter()
        .filter(|scenario| doc.scenarios.contains(scenario))
        .collect()
}

fn plan_steps(
    doc: &LabDocument,
    topologies: &[DerivedTopology],
    scenarios: &[ScenarioKind],
) -> Vec<PlanStep> {
    let mut steps: Vec<PlanStep> = Vec::new();
    let mut push = |scope: String, machine: Option<String>, id: &str, description: String| {
        let order = steps.len() + 1;
        steps.push(PlanStep {
            order,
            scope,
            machine,
            id: id.to_owned(),
            description,
        });
    };
    for machine in &doc.machines {
        let scope = "host".to_owned();
        push(
            scope.clone(),
            Some(machine.id.clone()),
            "pin",
            format!(
                "pin the SSH host key of {} ({})",
                machine.id, machine.address
            ),
        );
        push(
            scope.clone(),
            Some(machine.id.clone()),
            "verify",
            format!("verify key-based SSH and sudo on {}", machine.id),
        );
        push(
            scope.clone(),
            Some(machine.id.clone()),
            "marker",
            format!(
                "install the disposable-lab marker {} on {}",
                doc.lab.marker_file, machine.id
            ),
        );
        if machine.has_role(LabRole::Storage)
            || machine.has_role(LabRole::Backup)
            || machine.has_role(LabRole::Vault)
        {
            push(
                scope.clone(),
                Some(machine.id.clone()),
                "peer-key",
                format!(
                    "authorise the peer SSH key on {} (restricted to the lab IPs)",
                    machine.id
                ),
            );
        }
    }
    if let Some(store) = &doc.services.object_store {
        if store.provision {
            push(
                "service".to_owned(),
                Some(store.machine.clone()),
                "object-store",
                format!(
                    "install and start the S3-compatible store on {}:{}",
                    store.machine, store.port
                ),
            );
        }
    }
    if let Some(vault) = &doc.services.vault {
        push(
            "service".to_owned(),
            Some(vault.machine.clone()),
            "vault",
            format!(
                "create the backup vault {} on {}",
                vault.base_path, vault.machine
            ),
        );
    }
    for topology in topologies {
        let scope = format!("topology:{}", topology.id);
        let targets: [(LabRole, String, &str); 4] = [
            (
                LabRole::Storage,
                topology.pg_primary.machine_id.clone(),
                "postgres",
            ),
            (
                LabRole::Storage,
                topology.pg_primary.machine_id.clone(),
                "pgbouncer",
            ),
            (
                LabRole::Cache,
                topology.redis[0].machine_id.clone(),
                "redis",
            ),
            (
                LabRole::Logs,
                topology.audit_db.machine_id.clone(),
                "audit-log",
            ),
        ];
        for (role, machine, component) in targets {
            if doc.first_with_role(role).is_some() {
                push(
                    scope.clone(),
                    Some(machine.clone()),
                    &format!("provision:{component}"),
                    format!(
                        "converge the D5 {component} provisioner on {machine} ({})",
                        topology.id
                    ),
                );
            }
        }
        if doc.release.is_some() {
            push(
                scope.clone(),
                None,
                "release",
                format!(
                    "install the configured release on {} services ({})",
                    topology.id, topology.id
                ),
            );
        }
        for scenario in scenarios {
            push(
                format!("scenario:{}", scenario.as_str()),
                None,
                &format!("scenario:{}", scenario.as_str()),
                format!("run {} on {}", scenario.as_str(), topology.id),
            );
        }
        push(
            scope.clone(),
            None,
            "gates",
            format!(
                "run the health, PgBouncer, Redis, migrations, ledger, object-storage and TLS gates on {}",
                topology.id
            ),
        );
    }
    steps
}

const PORT_CORE: u16 = 4000;
const PORT_CORE_STEP: u16 = 1;
const PORT_ADMIN: u16 = 4101;
const PORT_MERCHANT: u16 = 4102;
const PORT_CHECKOUT: u16 = 4103;
const PORT_COMPUTE_STEP: u16 = 10;
const PORT_FAKE_RAILS: u16 = 4400;
const PORT_BACKUP: u16 = 4090;
const PORT_POSTGRES: u16 = 5432;
const PORT_REDIS: u16 = 6379;
const PORT_PGBOUNCER: u16 = 6432;
const PORT_OBJECT_STORAGE: u16 = 4095;

#[derive(Debug, Default)]
struct PortBook {
    used: BTreeMap<String, BTreeSet<u16>>,
}

impl PortBook {
    fn take(&mut self, machine: &str, base: u16, step: u16) -> u16 {
        let set = self.used.entry(machine.to_owned()).or_default();
        let mut port = base;
        while set.contains(&port) {
            port = port.saturating_add(step);
        }
        set.insert(port);
        port
    }
}

struct Layout {
    core: Vec<String>,
    admin: Vec<String>,
    merchant: Vec<String>,
    checkout: Vec<String>,
    fake_rails: String,
    primary: String,
    replicas: Vec<String>,
    redis: String,
    audit: String,
    log: String,
    backup: String,
    backup_mode: BackupMode,
    deploy_mode: DeployMode,
    dmz_machines: Vec<String>,
    scalable: bool,
    chaos: bool,
}

fn cap(doc: &LabDocument, machine_id: &str) -> usize {
    doc.machine(machine_id)
        .map(|machine| usize::from(machine.capacity.max_nodes_per_tier))
        .unwrap_or(1)
}

fn times(doc: &LabDocument, machine_id: &str, wanted: usize) -> Vec<String> {
    let count = wanted.max(1).min(cap(doc, machine_id));
    std::iter::repeat_n(machine_id.to_owned(), count).collect()
}

fn across(doc: &LabDocument, machine_ids: &[String], per_machine: usize) -> Vec<String> {
    let mut out = Vec::new();
    for machine_id in machine_ids {
        out.extend(times(doc, machine_id, per_machine));
    }
    out
}

fn pick(
    doc: &LabDocument,
    role: LabRole,
    prefer: &[&str],
    avoid: &[&str],
    within: Option<&[String]>,
) -> Option<String> {
    let candidates: Vec<&crate::lab::model::LabMachine> = doc
        .with_role(role)
        .into_iter()
        .filter(|machine| within.is_none_or(|ids| ids.iter().any(|id| id == &machine.id)))
        .collect();
    for id in prefer {
        if let Some(machine) = candidates
            .iter()
            .find(|machine| machine.id == *id && !avoid.contains(&machine.id.as_str()))
        {
            return Some(machine.id.clone());
        }
    }
    candidates
        .iter()
        .find(|machine| !avoid.contains(&machine.id.as_str()))
        .map(|machine| machine.id.clone())
}

fn backup_for(doc: &LabDocument, primary: &str, avoid: &[&str]) -> Option<(String, BackupMode)> {
    if let Some(machine) = pick(doc, LabRole::Backup, &[], avoid, None) {
        return Some((machine, BackupMode::PgNative));
    }
    if doc
        .machine(primary)
        .is_some_and(|machine| machine.has_role(LabRole::Backup))
    {
        return Some((primary.to_owned(), BackupMode::PgNative));
    }
    pick(doc, LabRole::Backup, &[], &[], None).map(|machine| (machine, BackupMode::PgNative))
}

fn slugify(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

fn default_backup_mode(_doc: &LabDocument, _machine_id: &str) -> BackupMode {
    // The Rust daemon is PostgreSQL-native; WAL-G/Barman stay parsed for parity with the
    // TypeScript harness but a Rust lab never selects them.
    BackupMode::PgNative
}

fn build_topology(
    doc: &LabDocument,
    family: TopologyFamily,
    id: &str,
    name: &str,
    description: &str,
    layout: Layout,
) -> Result<DerivedTopology, LabError> {
    let mut ports = PortBook::default();
    let mut counters: BTreeMap<&'static str, usize> = BTreeMap::new();
    let core = compute_nodes(
        &mut counters,
        &mut ports,
        "core",
        &layout.core,
        PORT_CORE,
        PORT_CORE_STEP,
    );
    let admin = compute_nodes(
        &mut counters,
        &mut ports,
        "admin",
        &layout.admin,
        PORT_ADMIN,
        PORT_COMPUTE_STEP,
    );
    let merchant = compute_nodes(
        &mut counters,
        &mut ports,
        "merch",
        &layout.merchant,
        PORT_MERCHANT,
        PORT_COMPUTE_STEP,
    );
    let checkout = compute_nodes(
        &mut counters,
        &mut ports,
        "chk",
        &layout.checkout,
        PORT_CHECKOUT,
        PORT_COMPUTE_STEP,
    );
    let fake_rails = NodeRef {
        node_id: "fakerails-1".to_owned(),
        machine_id: layout.fake_rails.clone(),
        port: ports.take(&layout.fake_rails, PORT_FAKE_RAILS, 1),
    };
    let backup = NodeRef {
        node_id: "backup-1".to_owned(),
        machine_id: layout.backup.clone(),
        port: ports.take(&layout.backup, PORT_BACKUP, 1),
    };
    let pg_primary = NodeRef {
        node_id: "pg-pri".to_owned(),
        machine_id: layout.primary.clone(),
        port: ports.take(&layout.primary, PORT_POSTGRES, 1),
    };
    let pg_replicas: Vec<NodeRef> = layout
        .replicas
        .iter()
        .map(|machine| NodeRef {
            node_id: format!("pg-rep-{}", next_counter(&mut counters, "pg-rep")),
            machine_id: machine.clone(),
            port: ports.take(machine, PORT_POSTGRES, 1),
        })
        .collect();
    let audit_db = NodeRef {
        node_id: "audit-1".to_owned(),
        machine_id: layout.audit.clone(),
        port: ports.take(&layout.audit, PORT_POSTGRES, 1),
    };
    let log_db = NodeRef {
        node_id: "log-1".to_owned(),
        machine_id: layout.log.clone(),
        port: ports.take(&layout.log, PORT_POSTGRES, 1),
    };
    let redis = vec![NodeRef {
        node_id: "redis-1".to_owned(),
        machine_id: layout.redis.clone(),
        port: ports.take(&layout.redis, PORT_REDIS, 1),
    }];
    let object_machine = doc
        .services
        .object_store
        .as_ref()
        .map(|store| store.machine.clone())
        .or_else(|| pick(doc, LabRole::Object, &[], &[], None))
        .ok_or_else(|| {
            LabError::invalid("machines", "LAB_ROLE_MISSING", "no object-storage machine")
        })?;
    let object_storage = NodeRef {
        node_id: "obj-1".to_owned(),
        machine_id: object_machine.clone(),
        port: ports.take(&object_machine, PORT_OBJECT_STORAGE, 1),
    };
    let slug = slugify(id);
    let vault = doc.services.vault.as_ref().map(|vault| VaultRef {
        machine_id: vault.machine.clone(),
        path: format!("{}/{}", vault.base_path.trim_end_matches('/'), slug),
    });
    let used: BTreeSet<String> = core
        .iter()
        .chain(admin.iter())
        .chain(merchant.iter())
        .chain(checkout.iter())
        .map(|node| node.machine_id.clone())
        .chain(std::iter::once(fake_rails.machine_id.clone()))
        .chain(std::iter::once(backup.machine_id.clone()))
        .chain(std::iter::once(pg_primary.machine_id.clone()))
        .chain(pg_replicas.iter().map(|node| node.machine_id.clone()))
        .chain(std::iter::once(audit_db.machine_id.clone()))
        .chain(std::iter::once(log_db.machine_id.clone()))
        .chain(redis.iter().map(|node| node.machine_id.clone()))
        .chain(std::iter::once(object_storage.machine_id.clone()))
        .collect();
    let machines_used: Vec<String> = doc
        .machines
        .iter()
        .map(|machine| machine.id.clone())
        .filter(|id| used.contains(id))
        .collect();
    let scalable_node_ids = if layout.scalable {
        let mut ids: Vec<String> = core
            .iter()
            .skip(core.len().div_ceil(2))
            .chain(checkout.iter().skip(checkout.len().div_ceil(2)))
            .map(|node| node.node_id.clone())
            .collect();
        ids.sort();
        ids
    } else {
        Vec::new()
    };
    Ok(DerivedTopology {
        id: id.to_owned(),
        slug,
        family,
        name: name.to_owned(),
        description: description.to_owned(),
        aliases: Vec::new(),
        shard_count: doc
            .topologies
            .shard_count
            .unwrap_or_else(|| family.default_shards()),
        backup_mode: layout.backup_mode,
        deploy_mode: layout.deploy_mode,
        nodes: ComputeNodes {
            core,
            admin,
            merchant,
            checkout,
        },
        fake_rails,
        pg_primary,
        pg_replicas,
        redis,
        audit_db,
        log_db,
        backup,
        object_storage,
        vault,
        features: TopologyFeatures {
            dmz_machines: layout.dmz_machines,
            scalable_node_ids,
            chaos: layout.chaos,
        },
        machines_used,
    })
}

fn compute_nodes(
    counters: &mut BTreeMap<&'static str, usize>,
    ports: &mut PortBook,
    prefix: &'static str,
    machines: &[String],
    base: u16,
    step: u16,
) -> Vec<NodeRef> {
    machines
        .iter()
        .map(|machine| NodeRef {
            node_id: format!("{prefix}-{}", next_counter(counters, prefix)),
            machine_id: machine.clone(),
            port: ports.take(machine, base, step),
        })
        .collect()
}

fn next_counter(counters: &mut BTreeMap<&'static str, usize>, prefix: &'static str) -> usize {
    let counter = counters.entry(prefix).or_insert(0);
    *counter += 1;
    *counter
}

fn single_host(doc: &LabDocument) -> Result<Vec<DerivedTopology>, LabError> {
    let mut out = Vec::new();
    for machine in &doc.machines {
        if !(machine.has_role(LabRole::Core)
            && machine.has_role(LabRole::Storage)
            && machine.has_role(LabRole::Cache)
            && machine.has_role(LabRole::Logs)
            && machine.has_role(LabRole::Backup))
        {
            continue;
        }
        let id = format!("single-host@{}", machine.id);
        let layout = Layout {
            core: times(doc, &machine.id, 2),
            admin: vec![machine.id.clone()],
            merchant: vec![machine.id.clone()],
            checkout: times(doc, &machine.id, 2),
            fake_rails: machine.id.clone(),
            primary: machine.id.clone(),
            replicas: vec![machine.id.clone()],
            redis: machine.id.clone(),
            audit: machine.id.clone(),
            log: machine.id.clone(),
            backup: machine.id.clone(),
            backup_mode: default_backup_mode(doc, &machine.id),
            deploy_mode: DeployMode::Fresh,
            dmz_machines: Vec::new(),
            scalable: false,
            chaos: false,
        };
        out.push(build_topology(
            doc,
            TopologyFamily::SingleHost,
            &id,
            &format!("Single-host density on {}", machine.id),
            &format!(
                "2 core, 1 admin, 1 merchant, 2 checkout, primary + local replica, Redis, audit/log and the backup engine all on {}",
                machine.id
            ),
            layout,
        )?);
    }
    Ok(out)
}

fn split(doc: &LabDocument) -> Result<Vec<DerivedTopology>, LabError> {
    let mut out = Vec::new();
    for compute in doc.with_role(LabRole::Core) {
        for storage in doc.with_role(LabRole::Storage) {
            if storage.id == compute.id {
                continue;
            }
            let avoid = [compute.id.as_str()];
            let Some(redis) = pick(doc, LabRole::Cache, &[storage.id.as_str()], &avoid, None)
            else {
                continue;
            };
            let Some(logs) = pick(doc, LabRole::Logs, &[storage.id.as_str()], &avoid, None) else {
                continue;
            };
            let Some((backup, backup_mode)) = backup_for(doc, &storage.id, &avoid) else {
                continue;
            };
            let id = format!("split@{}/{}", compute.id, storage.id);
            let layout = Layout {
                core: times(doc, &compute.id, 3),
                admin: vec![compute.id.clone()],
                merchant: times(doc, &compute.id, 2),
                checkout: times(doc, &compute.id, 2),
                fake_rails: compute.id.clone(),
                primary: storage.id.clone(),
                replicas: Vec::new(),
                redis,
                audit: logs.clone(),
                log: logs,
                backup: backup.clone(),
                backup_mode,
                deploy_mode: DeployMode::Fresh,
                dmz_machines: Vec::new(),
                scalable: false,
                chaos: false,
            };
            out.push(build_topology(
                doc,
                TopologyFamily::Split,
                &id,
                &format!("Compute on {}, storage on {}", compute.id, storage.id),
                &format!(
                    "Every compute tier on {}; primary, Redis, audit and log database on separate storage; {} on {}",
                    compute.id,
                    backup_mode.as_str(),
                    backup
                ),
                layout,
            )?);
        }
    }
    Ok(out)
}

fn replicated(doc: &LabDocument) -> Result<Vec<DerivedTopology>, LabError> {
    let dbs = doc.with_role(LabRole::Storage);
    if dbs.len() < 2 {
        return Ok(Vec::new());
    }
    let apps: Vec<String> = doc
        .with_role(LabRole::Core)
        .into_iter()
        .map(|machine| machine.id.clone())
        .collect();
    let Some(first_app) = apps.first() else {
        return Ok(Vec::new());
    };
    let last_app = apps.last().unwrap_or(first_app).clone();
    let mut out = Vec::new();
    for (index, primary) in dbs.iter().enumerate() {
        let others: Vec<String> = dbs
            .iter()
            .filter(|machine| machine.id != primary.id)
            .map(|machine| machine.id.clone())
            .collect();
        let Some(redis) = pick(doc, LabRole::Cache, &[], &[primary.id.as_str()], None)
            .or_else(|| pick(doc, LabRole::Cache, &[], &[], None))
        else {
            continue;
        };
        let Some(logs) = pick(doc, LabRole::Logs, &[], &[primary.id.as_str()], None)
            .or_else(|| pick(doc, LabRole::Logs, &[], &[], None))
        else {
            continue;
        };
        let prefer_remote = index % 2 == 1;
        let backup = if prefer_remote {
            pick(doc, LabRole::Backup, &[], &[primary.id.as_str()], None)
                .map(|machine| (machine, BackupMode::PgNative))
        } else {
            backup_for(doc, &primary.id, &[])
        };
        let Some((backup, backup_mode)) = backup else {
            continue;
        };
        let core = if apps.len() >= 2 {
            apps.clone()
        } else {
            times(doc, first_app, 2)
        };
        let mut replicas = vec![primary.id.clone()];
        replicas.extend(others.iter().cloned());
        let id = format!("replicated@{}", primary.id);
        let layout = Layout {
            core: core.clone(),
            admin: vec![first_app.clone()],
            merchant: vec![last_app.clone()],
            checkout: core,
            fake_rails: last_app.clone(),
            primary: primary.id.clone(),
            replicas,
            redis,
            audit: logs.clone(),
            log: logs,
            backup: backup.clone(),
            backup_mode,
            deploy_mode: DeployMode::Fresh,
            dmz_machines: Vec::new(),
            scalable: false,
            chaos: false,
        };
        let replicas_text = layout_replicas(&layout);
        out.push(build_topology(
            doc,
            TopologyFamily::Replicated,
            &id,
            &format!(
                "Primary on {} with local + cross-host streaming replicas",
                primary.id
            ),
            &format!(
                "Primary on {}; replicas on {}; {} on {}",
                primary.id,
                replicas_text,
                backup_mode.as_str(),
                backup
            ),
            layout,
        )?);
    }
    Ok(out)
}

fn layout_replicas(layout: &Layout) -> String {
    layout.replicas.join(", ")
}

fn dmz(doc: &LabDocument) -> Result<Vec<DerivedTopology>, LabError> {
    let mut out = Vec::new();
    for edge in doc.with_role(LabRole::Edge) {
        let private_ids: Vec<String> = doc
            .machines
            .iter()
            .filter(|machine| machine.id != edge.id)
            .map(|machine| machine.id.clone())
            .collect();
        let Some(core) = pick(doc, LabRole::Core, &[], &[], Some(private_ids.as_slice())) else {
            continue;
        };
        let Some(primary) = pick(
            doc,
            LabRole::Storage,
            &[core.as_str()],
            &[],
            Some(private_ids.as_slice()),
        ) else {
            continue;
        };
        let Some(redis) = pick(
            doc,
            LabRole::Cache,
            &[primary.as_str()],
            &[],
            Some(private_ids.as_slice()),
        )
        .or_else(|| pick(doc, LabRole::Cache, &[], &[], Some(private_ids.as_slice()))) else {
            continue;
        };
        let Some(logs) = pick(
            doc,
            LabRole::Logs,
            &[primary.as_str()],
            &[],
            Some(private_ids.as_slice()),
        )
        .or_else(|| pick(doc, LabRole::Logs, &[], &[], Some(private_ids.as_slice()))) else {
            continue;
        };
        let Some(backup) = pick(
            doc,
            LabRole::Backup,
            &[primary.as_str()],
            &[],
            Some(private_ids.as_slice()),
        ) else {
            continue;
        };
        let backup_mode = BackupMode::PgNative;
        let id = format!("dmz@{}", edge.id);
        let layout = Layout {
            core: times(doc, &core, 2),
            admin: vec![core.clone()],
            merchant: times(doc, &edge.id, 2),
            checkout: times(doc, &edge.id, 3),
            fake_rails: edge.id.clone(),
            primary: primary.clone(),
            replicas: vec![primary.clone()],
            redis,
            audit: logs.clone(),
            log: logs,
            backup: backup.clone(),
            backup_mode,
            deploy_mode: DeployMode::Fresh,
            dmz_machines: vec![edge.id.clone()],
            scalable: false,
            chaos: false,
        };
        out.push(build_topology(
            doc,
            TopologyFamily::Dmz,
            &id,
            &format!("Public edge DMZ on {}, private core/storage", edge.id),
            &format!(
                "Merchant + checkout + Fake Rails on {}; core, admin, PostgreSQL, Redis, audit/log and backup on private machines; the edge must not reach storage ports",
                edge.id
            ),
            layout,
        )?);
    }
    Ok(out)
}

fn mesh_layout(doc: &LabDocument) -> Option<Layout> {
    let apps: Vec<String> = doc
        .with_role(LabRole::Core)
        .into_iter()
        .map(|machine| machine.id.clone())
        .collect();
    let primary = pick(doc, LabRole::Storage, &[], &[], None)?;
    if apps.is_empty() {
        return None;
    }
    let other_dbs: Vec<String> = doc
        .with_role(LabRole::Storage)
        .into_iter()
        .map(|machine| machine.id.clone())
        .filter(|id| id != &primary)
        .collect();
    let redis = pick(doc, LabRole::Cache, &[], &[primary.as_str()], None)
        .or_else(|| pick(doc, LabRole::Cache, &[], &[], None))?;
    let logs = pick(doc, LabRole::Logs, &[], &[primary.as_str()], None)
        .or_else(|| pick(doc, LabRole::Logs, &[], &[], None))?;
    let (backup, backup_mode) = backup_for(doc, &primary, &[])?;
    let last = apps.last().cloned()?;
    Some(Layout {
        core: across(doc, &apps, 2),
        admin: apps.iter().take(2).cloned().collect(),
        merchant: across(doc, &apps, 2),
        checkout: across(doc, &apps, 2),
        fake_rails: last,
        primary: primary.clone(),
        replicas: std::iter::once(primary).chain(other_dbs).collect(),
        redis,
        audit: logs.clone(),
        log: logs,
        backup,
        backup_mode,
        deploy_mode: DeployMode::Fresh,
        dmz_machines: Vec::new(),
        scalable: false,
        chaos: false,
    })
}

fn mesh_family(
    doc: &LabDocument,
    family: TopologyFamily,
) -> Result<Vec<DerivedTopology>, LabError> {
    if doc.machines.len() < 2 {
        return Ok(Vec::new());
    }
    let Some(layout) = mesh_layout(doc) else {
        return Ok(Vec::new());
    };
    let id = match family {
        TopologyFamily::Mesh => "mesh",
        TopologyFamily::Scale => "scale",
        TopologyFamily::Chaos => "chaos",
        _ => "mesh",
    };
    match family {
        TopologyFamily::Scale => {
            if layout.core.len() < 2 || layout.checkout.len() < 2 {
                return Ok(Vec::new());
            }
            let mut layout = layout;
            layout.deploy_mode = DeployMode::RollingUpdate;
            layout.scalable = true;
            Ok(vec![build_topology(
                doc,
                family,
                id,
                "Live scale-in/scale-out under sustained load",
                "Mesh layout deployed rolling; the scale scenario stops and restarts half of the core/checkout nodes while the workload runs",
                layout,
            )?])
        }
        TopologyFamily::Chaos => {
            let mut layout = layout;
            layout.chaos = true;
            Ok(vec![build_topology(
                doc,
                family,
                id,
                "Chaos and failover gauntlet",
                "Mesh layout; the chaos scenario injects the configured faults under load",
                layout,
            )?])
        }
        _ => Ok(vec![build_topology(
            doc,
            TopologyFamily::Mesh,
            id,
            "Symmetric mesh across every core machine",
            "Every compute tier spread across all core machines; primary + local and cross-host replicas; separate Redis/log storage where possible",
            layout,
        )?]),
    }
}

/// Derive every topology the machines allow, for the selected families.
pub fn derive_topologies(doc: &LabDocument) -> Result<Derivation, LabError> {
    let mut topologies: Vec<DerivedTopology> = Vec::new();
    let mut skipped: Vec<SkippedFamily> = Vec::new();
    for family in &doc.topologies.families {
        let mut produced = match family {
            TopologyFamily::SingleHost => single_host(doc)?,
            TopologyFamily::Split => split(doc)?,
            TopologyFamily::Replicated => replicated(doc)?,
            TopologyFamily::Dmz => dmz(doc)?,
            TopologyFamily::Mesh | TopologyFamily::Scale | TopologyFamily::Chaos => {
                mesh_family(doc, *family)?
            }
        };
        if let Some(max) = doc.topologies.max_per_family {
            produced.truncate(max);
        }
        if produced.is_empty() {
            skipped.push(SkippedFamily {
                family: *family,
                reason: skip_reason(*family),
            });
        }
        topologies.extend(produced);
    }
    assign_aliases(doc, &mut topologies);
    Ok(Derivation {
        topologies,
        skipped,
    })
}

fn skip_reason(family: TopologyFamily) -> String {
    match family {
        TopologyFamily::SingleHost => {
            "no machine carries core, storage, cache, logs and backup together".to_owned()
        }
        TopologyFamily::Split => {
            "needs a core machine and a different storage machine, with cache/logs available"
                .to_owned()
        }
        TopologyFamily::Replicated => "needs at least two storage machines".to_owned(),
        TopologyFamily::Dmz => {
            "needs an edge machine plus private core, storage, cache, logs and backup machines"
                .to_owned()
        }
        TopologyFamily::Mesh | TopologyFamily::Scale | TopologyFamily::Chaos => {
            "needs at least two machines with core, storage, cache, logs and backup".to_owned()
        }
    }
}

/// The archived T1-T8 ids become aliases when exactly two machines are declared.
#[must_use]
pub fn legacy_alias_rules(a: &str, b: &str) -> BTreeMap<&'static str, String> {
    BTreeMap::from([
        ("T1", format!("single-host@{a}")),
        ("T2", format!("split@{a}/{b}")),
        ("T3", format!("replicated@{a}")),
        ("T4", format!("replicated@{b}")),
        ("T5", format!("dmz@{b}")),
        ("T6", "mesh".to_owned()),
        ("T7", "scale".to_owned()),
        ("T8", "chaos".to_owned()),
    ])
}

fn assign_aliases(doc: &LabDocument, topologies: &mut [DerivedTopology]) {
    if doc.machines.len() != 2 {
        return;
    }
    let Some(first) = doc.machines.first() else {
        return;
    };
    let Some(second) = doc.machines.get(1) else {
        return;
    };
    let rules = legacy_alias_rules(&first.id, &second.id);
    for (alias, id) in rules {
        if let Some(topology) = topologies.iter_mut().find(|topology| topology.id == id) {
            topology.aliases.push(alias.to_owned());
        }
    }
}

fn matches(topology: &DerivedTopology, key: &str) -> bool {
    topology.id == key
        || topology.slug == key
        || topology
            .aliases
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(key))
}

/// Apply `topologies.include/exclude` plus an optional command-line selection.
pub fn select_topologies(
    doc: &LabDocument,
    cli_selection: &[String],
) -> Result<Derivation, LabError> {
    let derived = derive_topologies(doc)?;
    let include: Vec<String> = if cli_selection.is_empty() {
        doc.topologies.include.clone()
    } else {
        cli_selection.to_vec()
    };
    let unknown = |keys: &[String]| -> Vec<String> {
        keys.iter()
            .filter(|key| {
                !derived
                    .topologies
                    .iter()
                    .any(|topology| matches(topology, key))
            })
            .cloned()
            .collect()
    };
    let mut problems = unknown(&include);
    problems.extend(unknown(&doc.topologies.exclude));
    if !problems.is_empty() {
        let mut available: Vec<String> = derived
            .topologies
            .iter()
            .map(|topology| {
                if topology.aliases.is_empty() {
                    topology.id.clone()
                } else {
                    format!("{} ({})", topology.id, topology.aliases.join(","))
                }
            })
            .collect();
        if available.is_empty() {
            available.push("(none)".to_owned());
        }
        return Err(LabError::invalid(
            "topologies",
            "LAB_TOPOLOGY_SELECTION",
            format!(
                "unknown topology selection: {}; derived: {}",
                problems.join(", "),
                available.join(", ")
            ),
        ));
    }
    let mut selected: Vec<DerivedTopology> = if include.is_empty() {
        derived.topologies.clone()
    } else {
        include
            .iter()
            .filter_map(|key| {
                derived
                    .topologies
                    .iter()
                    .find(|topology| matches(topology, key))
                    .cloned()
            })
            .collect()
    };
    let mut seen: BTreeSet<String> = BTreeSet::new();
    selected.retain(|topology| seen.insert(topology.id.clone()));
    selected.retain(|topology| {
        !doc.topologies
            .exclude
            .iter()
            .any(|key| matches(topology, key))
    });
    Ok(Derivation {
        topologies: selected,
        skipped: derived.skipped,
    })
}

/// Format of the deploy node grammar (`nodeId@sshHost:sshPort:privateIp:servicePort`).
#[must_use]
pub fn node_spec(doc: &LabDocument, node: &NodeRef) -> String {
    let Some(machine) = doc.machine(&node.machine_id) else {
        return format!(
            "{}@unknown:{}:unknown:{}",
            node.node_id, node.port, node.port
        );
    };
    format!(
        "{}@{}:{}:{}:{}",
        node.node_id,
        machine.address,
        doc.ssh_port(machine),
        machine.private_ip(),
        node.port
    )
}

fn node_list(doc: &LabDocument, nodes: &[NodeRef]) -> String {
    nodes
        .iter()
        .map(|node| node_spec(doc, node))
        .collect::<Vec<_>>()
        .join(",")
}

fn lan_cidrs(doc: &LabDocument) -> String {
    let mut cidrs: Vec<String> = if doc.lab.lan_cidrs.is_empty() {
        doc.machines
            .iter()
            .map(|machine| format!("{}/32", machine.private_ip()))
            .collect()
    } else {
        doc.lab.lan_cidrs.clone()
    };
    cidrs.push("127.0.0.0/8".to_owned());
    let mut seen = BTreeSet::new();
    cidrs.retain(|cidr| seen.insert(cidr.clone()));
    cidrs.join(",")
}

fn machine_of<'a>(
    doc: &'a LabDocument,
    node: &NodeRef,
) -> Option<&'a crate::lab::model::LabMachine> {
    doc.machine(&node.machine_id)
}

const SSH_PREFIXES: [&str; 11] = [
    "CORE",
    "ADMIN",
    "MERCHANT",
    "CHECKOUT",
    "FAKE_RAILS",
    "PG",
    "REDIS",
    "AUDIT_DB",
    "LOG_DB",
    "BACKUP",
    "OBJECT_STORAGE",
];

fn set_env(env: &mut BTreeMap<String, String>, key: &str, value: impl Into<String>) {
    env.insert(key.to_owned(), value.into());
}

/// Render the `deploy.env` projection for one topology. Secret values are `***`.
#[must_use]
pub fn render_deploy_env(
    doc: &LabDocument,
    topology: &DerivedTopology,
    intensity: &ResolvedIntensity,
) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    set_env(&mut env, "DEPLOY_MODE", topology.deploy_mode.as_str());
    set_env(&mut env, "DEPLOY_ENV", "test");
    set_env(&mut env, "ROLLING_BATCH_SIZE", "1");
    set_env(&mut env, "KEEP_RELEASES", "3");
    set_env(&mut env, "LAN_ALLOWED_CIDRS", lan_cidrs(doc));
    set_env(&mut env, "KMS_MASTER_KEY_ID", "v1");
    set_env(&mut env, "KMS_MASTER_KEY_HEX", "***");
    set_env(&mut env, "KMS_MASTER_KEY", "***");
    set_env(&mut env, "BASE_CURRENCY", "LYD");
    set_env(&mut env, "GATEWAY_TIMEZONE", "Africa/Tripoli");
    set_env(&mut env, "IS_TEST_SERVER", "true");
    for prefix in SSH_PREFIXES {
        set_env(
            &mut env,
            &format!("{prefix}_SSH_USER"),
            doc.ssh.user.clone(),
        );
        set_env(
            &mut env,
            &format!("{prefix}_SSH_KEY_PATH"),
            doc.ssh.key_path.clone(),
        );
        set_env(&mut env, &format!("{prefix}_SUDO_PASSWORD"), "***");
    }
    set_env(&mut env, "FAKE_RAILS_ENABLED", "true");
    set_env(&mut env, "FAKE_RAILS_ALLOW_IN_PRODUCTION", "true");
    let mut hosts: Vec<String> = doc
        .machines
        .iter()
        .flat_map(|machine| [machine.address.clone(), machine.private_ip().to_owned()])
        .collect();
    hosts.push("127.0.0.1".to_owned());
    hosts.push("localhost".to_owned());
    let mut seen = BTreeSet::new();
    hosts.retain(|host| seen.insert(host.clone()));
    set_env(&mut env, "FAKE_RAILS_ALLOWED_HOSTS", hosts.join(","));
    set_env(&mut env, "FAKE_RAILS_ADMIN_USER", "tester");
    set_env(&mut env, "FAKE_RAILS_ADMIN_PASSWORD", "***");
    set_env(&mut env, "FAKE_RAILS_JWT_SECRET", "***");
    set_env(&mut env, "FAKE_RAILS_SEEDER_TOKEN", "***");
    set_env(&mut env, "FAKE_RAILS_NGINX_PORT", "8444");
    set_env(&mut env, "FAKE_RAILS_SSL", "false");
    set_env(
        &mut env,
        "FAKE_RAILS_NODE",
        node_spec(doc, &topology.fake_rails),
    );
    set_env(
        &mut env,
        "FAKE_RAILS_PUBLIC_BASE_URL",
        machine_of(doc, &topology.fake_rails)
            .map(|machine| format!("http://{}:8444", machine.private_ip()))
            .unwrap_or_default(),
    );
    set_env(&mut env, "RUN_PRISMA_SEED", "true");
    set_env(&mut env, "RUN_SYNTHETIC_HISTORY_SEED", "true");
    set_env(&mut env, "SYNTHETIC_SEED_PROFILE", intensity.seed_profile());
    set_env(
        &mut env,
        "SYNTHETIC_YEARS_SPAN",
        intensity.seed_years_span(),
    );
    set_env(
        &mut env,
        "STORAGE_SHARD_COUNT",
        topology.shard_count.to_string(),
    );
    set_env(&mut env, "PG_MANAGE_VIA_SSH", "true");
    set_env(&mut env, "PG_VERSION", "18");
    set_env(&mut env, "PG_DB_NAME", "payment_gateway_prod");
    set_env(&mut env, "PG_DB_USER", "core_user");
    set_env(&mut env, "PG_DB_PASSWORD", "***");
    set_env(&mut env, "PG_REPLICATION_USER", "replicator");
    set_env(&mut env, "PG_REPLICATION_PASSWORD", "***");
    set_env(&mut env, "READ_REPLICA_MAX_LAG_MS", "60000");
    set_env(&mut env, "PGBOUNCER_ENABLED", "true");
    set_env(&mut env, "PGBOUNCER_PORT", PORT_PGBOUNCER.to_string());
    set_env(&mut env, "PGBOUNCER_DEFAULT_POOL_SIZE", "40");
    set_env(&mut env, "PGBOUNCER_MAX_CLIENT_CONN", "1000");
    set_env(&mut env, "PGBOUNCER_MAX_PREPARED_STATEMENTS", "256");
    set_env(
        &mut env,
        "PG_PRIMARY_NODE",
        node_spec(doc, &topology.pg_primary),
    );
    set_env(
        &mut env,
        "PG_REPLICA_NODES",
        node_list(doc, &topology.pg_replicas),
    );
    set_env(&mut env, "REDIS_MANAGE_VIA_SSH", "true");
    set_env(&mut env, "REDIS_PASSWORD", "***");
    set_env(&mut env, "REDIS_NODES", node_list(doc, &topology.redis));
    set_env(&mut env, "AUDIT_DB_MANAGE_VIA_SSH", "true");
    set_env(&mut env, "AUDIT_DB_NAME", "pg_audit_db");
    set_env(&mut env, "AUDIT_DB_USER", "audit_writer");
    set_env(&mut env, "AUDIT_DB_PASSWORD", "***");
    set_env(
        &mut env,
        "AUDIT_DB_NODE",
        node_spec(doc, &topology.audit_db),
    );
    set_env(&mut env, "LOG_DB_MANAGE_VIA_SSH", "true");
    set_env(&mut env, "LOG_DB_NAME", "pg_logs_db");
    set_env(&mut env, "LOG_DB_USER", "log_writer");
    set_env(&mut env, "LOG_DB_PASSWORD", "***");
    set_env(&mut env, "LOG_DB_NODE", node_spec(doc, &topology.log_db));
    set_env(&mut env, "BACKUP_ENABLED", "true");
    set_env(&mut env, "BACKUP_NODE", node_spec(doc, &topology.backup));
    set_env(
        &mut env,
        "BACKUP_ENGINE_MODE",
        topology.backup_mode.as_str(),
    );
    set_env(&mut env, "BACKUP_COMPRESSION", "zstd");
    set_env(&mut env, "BACKUP_ENCRYPTION_KEY_HEX", "***");
    set_env(&mut env, "BACKUP_S3_MODE", "external");
    set_env(&mut env, "BACKUP_ALLOW_INSECURE_HTTP", "false");
    set_env(&mut env, "OBJECT_STORAGE_ENABLED", "true");
    set_env(&mut env, "OBJECT_STORAGE_MANAGE_VIA_SSH", "true");
    set_env(
        &mut env,
        "OBJECT_STORAGE_NODE",
        node_spec(doc, &topology.object_storage),
    );
    set_env(&mut env, "OBJECT_STORAGE_KEK_KEYRING", "***");
    set_env(&mut env, "OBJECT_STORAGE_ACTIVE_KEK_VERSION", "1");
    if let Some(store) = &doc.services.object_store {
        let endpoint = doc
            .machine(&store.machine)
            .map(|machine| format!("http://{}:{}", machine.private_ip(), store.port))
            .unwrap_or_default();
        set_env(&mut env, "BACKUP_PRIMARY_S3_ENDPOINT", endpoint);
        set_env(
            &mut env,
            "BACKUP_PRIMARY_S3_BUCKET",
            format!("s3://{}", store.bucket),
        );
        set_env(&mut env, "BACKUP_PRIMARY_S3_ACCESS_KEY", "***");
        set_env(&mut env, "BACKUP_PRIMARY_S3_SECRET_KEY", "***");
    }
    set_env(
        &mut env,
        "BACKUP_SECONDARY_SSH_TARGET",
        topology
            .vault
            .as_ref()
            .and_then(|vault| {
                doc.machine(&vault.machine_id).map(|machine| {
                    format!(
                        "{}@{}:{}",
                        doc.ssh_user(machine),
                        machine.address,
                        vault.path
                    )
                })
            })
            .unwrap_or_default(),
    );
    set_env(&mut env, "CORE_NODES", node_list(doc, &topology.nodes.core));
    set_env(
        &mut env,
        "ADMIN_NODES",
        node_list(doc, &topology.nodes.admin),
    );
    set_env(
        &mut env,
        "MERCHANT_NODES",
        node_list(doc, &topology.nodes.merchant),
    );
    set_env(
        &mut env,
        "CHECKOUT_NODES",
        node_list(doc, &topology.nodes.checkout),
    );
    set_env(
        &mut env,
        "PAY_RATE_LIMIT_MAX",
        (u64::from(intensity.target_tps) * 120)
            .clamp(10_000, 1_000_000)
            .to_string(),
    );
    set_env(&mut env, "MERCHANT_DOMAIN", "merchant.lab.internal");
    set_env(&mut env, "CHECKOUT_DOMAIN", "checkout.lab.internal");
    set_env(&mut env, "MERCHANT_SSL", "false");
    set_env(&mut env, "CHECKOUT_SSL", "false");
    set_env(&mut env, "MERCHANT_LAN_PORT", "0");
    set_env(&mut env, "CHECKOUT_LAN_PORT", "0");
    set_env(&mut env, "ADMIN_SSL", "false");
    set_env(&mut env, "ADMIN_NGINX_LAN_PORT", "8443");
    set_env(&mut env, "ADMIN_DOMAIN", "_");
    env
}

/// Names of the values that must be redacted from a projection (defence in depth; the projection
/// already replaces them with `***`).
#[must_use]
pub fn deploy_env_secret_keys() -> Vec<&'static str> {
    vec![
        KMS_MASTER_KEY_HEX,
        FAKE_RAILS_ADMIN_PASSWORD,
        FAKE_RAILS_JWT_SECRET,
        FAKE_RAILS_SEEDER_TOKEN,
        PG_DB_PASSWORD,
        PG_REPLICATION_PASSWORD,
        REDIS_PASSWORD,
        AUDIT_DB_PASSWORD,
        LOG_DB_PASSWORD,
        BACKUP_ENCRYPTION_KEY_HEX,
        OBJECT_STORE_ACCESS_KEY,
        OBJECT_STORE_SECRET_KEY,
    ]
}

/// The projection of a topology as a `KEY=value` file (parity with `renderEnvFile`).
#[must_use]
pub fn render_deploy_env_file(env: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for (key, value) in env {
        out.push_str(key);
        out.push('=');
        out.push_str(value);
        out.push('\n');
    }
    out
}

/// Hash of the redacted projection, for the report.
#[must_use]
pub fn deploy_env_hash(env: &BTreeMap<String, String>) -> String {
    match serde_json::to_value(env) {
        Ok(value) => hash_value(&value),
        Err(_) => String::new(),
    }
}

/// Convenience: the projection of a plan topology (used by the report and tests).
#[must_use]
pub fn plan_env<'a>(plan: &'a LabPlan, topology_id: &str) -> Option<&'a BTreeMap<String, String>> {
    plan.deploy_env.get(topology_id)
}

/// Confirm a value never appears in a plan projection (defence in depth for tests).
#[must_use]
pub fn env_contains_secret(env: &BTreeMap<String, String>, secret: &str) -> bool {
    !secret.is_empty() && env.values().any(|value| value.contains(secret))
}

/// Render a topology as the human block `pgctl lab plan` prints.
#[must_use]
pub fn describe_topology(_doc: &LabDocument, topology: &DerivedTopology) -> String {
    let nodes = |refs: &[NodeRef]| -> String {
        refs.iter()
            .map(|node| format!("{}@{}:{}", node.node_id, node.machine_id, node.port))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut lines = vec![
        format!(
            "{} [{}] — {}",
            topology.id,
            topology.family.as_str(),
            topology.name
        ),
        format!("  core: {}", nodes(&topology.nodes.core)),
        format!(
            "  admin: {} · merchant: {}",
            nodes(&topology.nodes.admin),
            nodes(&topology.nodes.merchant)
        ),
        format!(
            "  checkout: {} · fake-rails: {}",
            nodes(&topology.nodes.checkout),
            nodes(std::slice::from_ref(&topology.fake_rails))
        ),
        format!(
            "  pg: primary {}; replicas {}",
            nodes(std::slice::from_ref(&topology.pg_primary)),
            nodes(&topology.pg_replicas)
        ),
        format!(
            "  redis: {} · audit: {} · log: {}",
            nodes(&topology.redis),
            nodes(std::slice::from_ref(&topology.audit_db)),
            nodes(std::slice::from_ref(&topology.log_db))
        ),
        format!(
            "  backup: {} on {} · object storage: {} · shards {} · {}",
            topology.backup_mode.as_str(),
            nodes(std::slice::from_ref(&topology.backup)),
            nodes(std::slice::from_ref(&topology.object_storage)),
            topology.shard_count,
            topology.deploy_mode.as_str()
        ),
    ];
    if !topology.aliases.is_empty() {
        lines.push(format!("  aliases: {}", topology.aliases.join(",")));
    }
    if !topology.features.dmz_machines.is_empty() {
        lines.push(format!(
            "  dmz edge: {}",
            topology.features.dmz_machines.join(", ")
        ));
    }
    if !topology.features.scalable_node_ids.is_empty() {
        lines.push(format!(
            "  scalable: {}",
            topology.features.scalable_node_ids.join(", ")
        ));
    }
    if let Some(vault) = &topology.vault {
        lines.push(format!("  vault: {}:{}", vault.machine_id, vault.path));
    }
    lines.join("\n")
}

/// The `Value` form of a projection (for JSON output).
#[must_use]
pub fn env_value(env: &BTreeMap<String, String>) -> Value {
    serde_json::to_value(env).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::model::parse_lab_document;

    const SINGLE: &str = r#"
    {
      "version": 1,
      "lab": { "name": "single-lab" },
      "ssh": { "user": "lab", "keyPath": "~/.ssh/lab" },
      "machines": [
        { "id": "vm1", "address": "10.0.0.11",
          "roles": ["controller", "core", "edge", "storage", "cache", "logs", "backup", "object", "fake-rails"],
          "capacity": { "maxNodesPerTier": 2 } }
      ],
      "services": { "objectStore": { "machine": "vm1" } }
    }
    "#;

    const TWO: &str = r#"
    {
      "version": 1,
      "lab": { "name": "two-lab", "lanCidrs": ["10.0.0.0/24"] },
      "ssh": { "user": "lab", "keyPath": "~/.ssh/lab" },
      "machines": [
        { "id": "a", "address": "10.0.0.21",
          "roles": ["controller", "core", "edge", "storage", "cache", "logs", "backup", "fake-rails"] },
        { "id": "b", "address": "10.0.0.22",
          "roles": ["core", "edge", "storage", "cache", "logs", "backup", "object", "vault", "fake-rails"] }
      ],
      "services": { "objectStore": { "machine": "b" }, "vault": { "machine": "b" } }
    }
    "#;

    fn doc(text: &str) -> LabDocument {
        parse_lab_document(text, "test", false).expect("document")
    }

    #[test]
    fn a_single_machine_derives_one_topology_with_unique_ports() {
        let document = doc(SINGLE);
        let derivation = derive_topologies(&document).expect("derive");
        assert!(derivation
            .topologies
            .iter()
            .any(|topology| topology.family == TopologyFamily::SingleHost));
        let single = derivation
            .topologies
            .iter()
            .find(|topology| topology.family == TopologyFamily::SingleHost)
            .expect("single");
        assert_eq!(single.id, "single-host@vm1");
        assert_eq!(single.slug, "single-host-vm1");
        assert_eq!(single.nodes.core.len(), 2);
        assert_eq!(single.nodes.core[0].port, 4000);
        assert_eq!(single.nodes.core[1].port, 4001);
        assert_eq!(single.nodes.admin[0].port, 4101);
        assert_eq!(single.nodes.checkout[0].port, 4103);
        assert_eq!(single.nodes.checkout[1].port, 4113);
        assert_eq!(single.fake_rails.port, 4400);
        assert_eq!(single.backup.port, 4090);
        assert_eq!(single.pg_primary.port, 5432);
        assert_eq!(single.redis[0].port, 6379);
        assert_eq!(single.object_storage.port, 4095);
        assert_eq!(single.shard_count, 16);
        assert_eq!(single.machines_used, vec!["vm1".to_owned()]);
    }

    #[test]
    fn two_machines_keep_the_legacy_aliases() {
        let document = doc(TWO);
        let derivation = derive_topologies(&document).expect("derive");
        let aliases: BTreeMap<String, Vec<String>> = derivation
            .topologies
            .iter()
            .map(|topology| (topology.id.clone(), topology.aliases.clone()))
            .collect();
        assert!(aliases
            .get("single-host@a")
            .is_some_and(|list| list.contains(&"T1".to_owned())));
        assert!(aliases
            .get("split@a/b")
            .is_some_and(|list| list.contains(&"T2".to_owned())));
        assert!(aliases
            .get("dmz@b")
            .is_some_and(|list| list.contains(&"T5".to_owned())));
        assert!(aliases
            .get("mesh")
            .is_some_and(|list| list.contains(&"T6".to_owned())));
        assert!(aliases
            .get("scale")
            .is_some_and(|list| list.contains(&"T7".to_owned())));
        assert!(aliases
            .get("chaos")
            .is_some_and(|list| list.contains(&"T8".to_owned())));
    }

    #[test]
    fn topology_selection_accepts_ids_and_aliases_and_rejects_typos() {
        let document = doc(TWO);
        let selected = select_topologies(&document, &["T1".to_owned()]).expect("T1");
        assert_eq!(selected.topologies.len(), 1);
        assert_eq!(selected.topologies[0].id, "single-host@a");
        let error = select_topologies(&document, &["T99".to_owned()]).expect_err("typo");
        assert!(error.to_string().contains("T99"));
        assert!(error.to_string().contains("single-host@a"));
    }

    #[test]
    fn the_split_family_requires_a_different_storage_machine() {
        let document = doc(TWO);
        let derivation = derive_topologies(&document).expect("derive");
        let split = derivation
            .topologies
            .iter()
            .find(|topology| topology.family == TopologyFamily::Split)
            .expect("split");
        assert_eq!(split.pg_primary.machine_id, "b");
        assert_eq!(split.nodes.core[0].machine_id, "a");
        assert_eq!(split.redis[0].machine_id, "b");
        assert_eq!(split.audit_db.machine_id, "b");
        assert!(split.vault.is_some());
        assert_eq!(split.backup_mode, BackupMode::PgNative);
    }

    #[test]
    fn the_replicated_dmz_and_mesh_families_come_from_roles() {
        let document = doc(TWO);
        let derivation = derive_topologies(&document).expect("derive");
        let families: BTreeSet<TopologyFamily> = derivation
            .topologies
            .iter()
            .map(|topology| topology.family)
            .collect();
        assert!(families.contains(&TopologyFamily::Replicated));
        assert!(families.contains(&TopologyFamily::Dmz));
        assert!(families.contains(&TopologyFamily::Mesh));
        let dmz = derivation
            .topologies
            .iter()
            .find(|topology| topology.id == "dmz@b")
            .expect("dmz");
        assert_eq!(dmz.features.dmz_machines, vec!["b".to_owned()]);
        assert!(dmz.pg_primary.machine_id == "a");
    }

    #[test]
    fn intensity_presets_resolve_and_track_overrides() {
        let smoke = resolve_intensity(IntensityPreset::Smoke, &IntensityOverrides::default())
            .expect("smoke");
        assert_eq!(smoke.duration_sec, 10);
        assert_eq!(smoke.target_tps, 20);
        assert_eq!(smoke.seed_profile(), "COMPACT");
        assert!(smoke.overridden.is_empty());
        let overrides = IntensityOverrides {
            duration_sec: Some(90),
            attempts: Some(3),
            ..IntensityOverrides::default()
        };
        let standard = resolve_intensity(IntensityPreset::Standard, &overrides).expect("overrides");
        assert_eq!(standard.duration_sec, 90);
        assert_eq!(standard.attempts, 3);
        assert_eq!(
            standard.overridden,
            vec!["attempts".to_owned(), "durationSec".to_owned()]
        );
        let error = resolve_intensity(
            IntensityPreset::Smoke,
            &IntensityOverrides {
                attempts: Some(9),
                ..IntensityOverrides::default()
            },
        )
        .expect_err("attempts");
        assert_eq!(error.code(), "LAB_INVALID");
    }

    #[test]
    fn the_plan_is_deterministic_and_never_carries_a_secret() {
        let document = doc(TWO);
        let first = build_plan(&document, &[]).expect("plan");
        let second = build_plan(&document, &[]).expect("plan");
        assert_eq!(first.document_hash, second.document_hash);
        assert_eq!(first.intensity_hash, second.intensity_hash);
        assert_eq!(first.steps, second.steps);
        assert_eq!(first.deploy_env_hashes, second.deploy_env_hashes);
        assert_eq!(first.document_hash.len(), 64);
        assert!(!first.steps.is_empty());
        let env = first.deploy_env.get("split@a/b").expect("env");
        assert_eq!(env.get("DEPLOY_MODE").map(String::as_str), Some("fresh"));
        assert_eq!(
            env.get("LAN_ALLOWED_CIDRS").map(String::as_str),
            Some("10.0.0.0/24,127.0.0.0/8")
        );
        assert_eq!(env.get("PG_DB_PASSWORD").map(String::as_str), Some("***"));
        assert_eq!(
            env.get("KMS_MASTER_KEY_HEX").map(String::as_str),
            Some("***")
        );
        assert_eq!(env.get("KMS_MASTER_KEY").map(String::as_str), Some("***"));
        assert!(env
            .get("FAKE_RAILS_NODE")
            .is_some_and(|value| value.starts_with("fakerails-1@10.0.0.21:22:10.0.0.21:4400")));
        assert!(env
            .get("PG_PRIMARY_NODE")
            .is_some_and(|value| value.contains("@10.0.0.22:22:10.0.0.22:5432")));
        assert!(env
            .get("REDIS_PASSWORD")
            .is_some_and(|value| value == "***"));
    }

    #[test]
    fn node_specs_follow_the_deploy_grammar() {
        let document = doc(TWO);
        let derivation = derive_topologies(&document).expect("derive");
        let core = &derivation.topologies[0].nodes.core[0];
        let spec = node_spec(&document, core);
        let parts: Vec<&str> = spec.split(':').collect();
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[0], "core-1@10.0.0.21");
        assert_eq!(parts[1], "22");
        assert_eq!(parts[2], "10.0.0.21");
        assert!(!env_contains_secret(&BTreeMap::new(), "abc"));
    }

    #[test]
    fn a_blocking_validation_error_stops_the_plan() {
        let mut document = doc(TWO);
        document.machines[1]
            .roles
            .retain(|role| *role != LabRole::Object);
        let error = build_plan(&document, &[]).expect_err("invalid");
        assert!(error.to_string().contains("object"));
    }

    #[test]
    fn scenarios_run_in_the_safe_order() {
        let mut document = doc(TWO);
        document.scenarios = vec![
            ScenarioKind::HostLoss,
            ScenarioKind::Pin,
            ScenarioKind::Deploy,
        ];
        let ordered = ordered_scenarios(&document);
        assert_eq!(
            ordered,
            vec![
                ScenarioKind::Pin,
                ScenarioKind::Deploy,
                ScenarioKind::HostLoss
            ]
        );
    }

    #[test]
    fn the_projection_file_is_stable() {
        let document = doc(TWO);
        let plan = build_plan(&document, &[]).expect("plan");
        let env = plan.deploy_env.get("single-host@a").expect("env");
        let file = render_deploy_env_file(env);
        assert!(file.contains("KMS_MASTER_KEY_HEX=***\n"));
        assert!(file.ends_with('\n'));
        assert_eq!(deploy_env_hash(env).len(), 64);
        assert_eq!(deploy_env_secret_keys().len(), 12);
        assert!(env_value(env).is_object());
        assert!(plan_env(&plan, "single-host@a").is_some());
        assert!(describe_topology(&document, &plan.topologies[0]).contains("core:"));
    }
}
