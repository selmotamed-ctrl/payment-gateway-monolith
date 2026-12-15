//! Plan diff for `update`, release and rolling decisions.
//!
//! Port of the "what changed" logic that the TypeScript engine spread across `deploy.ts`: which
//! service is new, which disappeared, which moved host or port, and whether the change can use the
//! single-node zero-downtime hand-off of chapter 7 §10 (SO_REUSEPORT, new process binds the same
//! port, health, drain, swap) or must roll in batches because the tier has several replicas.
//!
//! Two diffs exist because a deploy changes two different things:
//!
//! - [`plan_diff`] compares the configuration (`host`, `port`, `impl`, `replicas`).
//! - [`plan_diff_with_artifacts`] additionally takes the set of services whose release binary
//!   changed. A release update normally leaves the configuration identical, so without the
//!   artifact set every service would look `Unchanged` and the deploy would restart nothing.
//!
//! A `handoff` is only claimed for a single-instance **stateless Rust** service whose host and port
//! did not move. TypeScript services (PM2), provisioner-managed components and the stateful
//! daemons are a plain `restart`; multi-replica tiers are `rolling`. [`RestartPlan::Handoff`],
//! [`ServiceDiff::next_unit`] and [`PlanDiff::requires_handoff`] are the unit-test-visible plan
//! fields that distinguish the two strategies.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use pg_deploy_config::ImplKind;

use crate::plan::{Plan, PlannedService};
use crate::systemd::{instance_unit_name, is_provisioner_managed, supports_handoff, NEXT_INSTANCE};

/// What happened to one service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeKind {
    /// The service is not running yet.
    Added,
    /// The service is no longer desired.
    Removed,
    /// The service exists with at least one different configuration field.
    Changed,
    /// The configuration is identical but the release binary changed.
    Release,
    /// Identical.
    Unchanged,
}

/// How to apply the change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RestartPlan {
    /// Nothing to do.
    Nothing,
    /// Start a new service.
    Start,
    /// Stop a service that is no longer desired.
    Stop,
    /// Stop then start (PM2, a stateful daemon, or a host/port move).
    Restart,
    /// Single stateless Rust instance on the same host and port: start `@next`, verify, switch
    /// `/opt/pg/current`, drain the old instance, then start it from the new release.
    Handoff,
    /// Several replicas: apply in rolling batches.
    Rolling,
}

impl RestartPlan {
    /// Stable lowercase label used by the plans and reports.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nothing => "nothing",
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Handoff => "handoff",
            Self::Rolling => "rolling",
        }
    }

    /// True when the change uses the `@next` dual-instance handoff.
    #[must_use]
    pub fn is_handoff(self) -> bool {
        self == Self::Handoff
    }
}

/// The comparable fields of a service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServiceView {
    /// Service name.
    pub name: String,
    /// Host name.
    pub host: String,
    /// Listener port.
    pub port: u16,
    /// Implementation.
    #[serde(rename = "impl")]
    pub implementation: ImplKind,
    /// Instances.
    pub replicas: u16,
    /// systemd unit base name (`pg-core-back`).
    pub systemd_unit: String,
}

impl ServiceView {
    fn of(service: &PlannedService) -> Self {
        Self {
            name: service.name.clone(),
            host: service.host.clone(),
            port: service.port,
            implementation: service.impl_,
            replicas: service.replicas,
            systemd_unit: service.systemd_unit.clone(),
        }
    }
}

/// One service difference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServiceDiff {
    /// Service name.
    pub name: String,
    /// Added, removed, changed, release-only or unchanged.
    pub kind: ChangeKind,
    /// Changed configuration fields (`host`, `port`, `impl`, `replicas`), empty when not `Changed`.
    pub fields: Vec<&'static str>,
    /// Previous state.
    pub previous: Option<ServiceView>,
    /// Desired state.
    pub desired: Option<ServiceView>,
    /// How to apply it.
    pub restart: RestartPlan,
    /// Why that strategy was chosen (`single-instance-rust`, `multi-replica`, ...).
    pub restart_reason: &'static str,
    /// `@next` unit when the strategy is [`RestartPlan::Handoff`].
    pub next_unit: Option<String>,
}

/// The whole diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanDiff {
    /// Differences, including `Unchanged` entries, sorted by name.
    pub changes: Vec<ServiceDiff>,
    /// Names that did not change.
    pub unchanged: Vec<String>,
    /// True when at least one changed tier needs rolling batches.
    pub requires_rolling: bool,
    /// True when at least one service uses the `@next` handoff.
    pub requires_handoff: bool,
    /// True when anything at all must be started, stopped or restarted.
    pub requires_restart: bool,
    /// Services whose strategy is [`RestartPlan::Handoff`], sorted by name.
    pub handoff_services: Vec<String>,
}

impl PlanDiff {
    /// True when `current` and `desired` are identical (no configuration or artifact change).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.changes
            .iter()
            .all(|change| change.kind == ChangeKind::Unchanged)
    }

    /// Only the services that changed, were added, removed or got a new release artifact.
    #[must_use]
    pub fn actionable(&self) -> Vec<&ServiceDiff> {
        self.changes
            .iter()
            .filter(|change| change.kind != ChangeKind::Unchanged)
            .collect()
    }
}

/// Compare two plans by service name (configuration only).
#[must_use]
pub fn plan_diff(current: &Plan, desired: &Plan) -> PlanDiff {
    let current_by_name: BTreeMap<&str, &PlannedService> = current
        .services
        .iter()
        .map(|service| (service.name.as_str(), service))
        .collect();
    let desired_by_name: BTreeMap<&str, &PlannedService> = desired
        .services
        .iter()
        .map(|service| (service.name.as_str(), service))
        .collect();

    let mut names: Vec<&str> = current_by_name.keys().copied().collect();
    names.extend(desired_by_name.keys().copied());
    names.sort_unstable();
    names.dedup();

    let desired_shared = shared_ports(desired);
    let mut changes = Vec::new();
    let mut unchanged = Vec::new();
    for name in names {
        let previous = current_by_name.get(name).copied();
        let target = desired_by_name.get(name).copied();
        let diff = match (previous, target) {
            (None, Some(target)) => ServiceDiff {
                name: name.to_owned(),
                kind: ChangeKind::Added,
                fields: Vec::new(),
                previous: None,
                desired: Some(ServiceView::of(target)),
                restart: RestartPlan::Start,
                restart_reason: "added",
                next_unit: None,
            },
            (Some(previous), None) => ServiceDiff {
                name: name.to_owned(),
                kind: ChangeKind::Removed,
                fields: Vec::new(),
                previous: Some(ServiceView::of(previous)),
                desired: None,
                restart: RestartPlan::Stop,
                restart_reason: "removed",
                next_unit: None,
            },
            (Some(previous), Some(target)) => {
                let mut fields = Vec::new();
                if previous.host != target.host {
                    fields.push("host");
                }
                if previous.port != target.port {
                    fields.push("port");
                }
                if previous.impl_ != target.impl_ {
                    fields.push("impl");
                }
                if previous.replicas != target.replicas {
                    fields.push("replicas");
                }
                let previous_view = ServiceView::of(previous);
                let target_view = ServiceView::of(target);
                if fields.is_empty() {
                    unchanged.push(name.to_owned());
                    ServiceDiff {
                        name: name.to_owned(),
                        kind: ChangeKind::Unchanged,
                        fields,
                        previous: Some(previous_view),
                        desired: Some(target_view),
                        restart: RestartPlan::Nothing,
                        restart_reason: "unchanged",
                        next_unit: None,
                    }
                } else {
                    let (restart, restart_reason, next_unit) = classify_change(
                        &previous_view,
                        &target_view,
                        is_shared(&desired_shared, &target_view),
                    );
                    ServiceDiff {
                        name: name.to_owned(),
                        kind: ChangeKind::Changed,
                        fields,
                        previous: Some(previous_view),
                        desired: Some(target_view),
                        restart,
                        restart_reason,
                        next_unit,
                    }
                }
            }
            (None, None) => continue,
        };
        changes.push(diff);
    }

    summarize(changes, unchanged)
}

/// Compare two plans and additionally mark the services whose release artifact changed.
///
/// This is the diff `pgctl deploy` uses. A service whose configuration is identical but whose
/// binary hash changed becomes [`ChangeKind::Release`] and is classified with the same
/// handoff/restart/rolling rules. Pass `desired` as `current` when only the new release plan is
/// known (the artifact set still selects the changed services).
#[must_use]
pub fn plan_diff_with_artifacts(
    current: &Plan,
    desired: &Plan,
    artifact_services: &BTreeSet<String>,
) -> PlanDiff {
    let mut diff = plan_diff(current, desired);
    let desired_shared = shared_ports(desired);
    let mut upgraded = Vec::new();
    for change in &mut diff.changes {
        if change.kind != ChangeKind::Unchanged || !artifact_services.contains(&change.name) {
            continue;
        }
        let Some(desired_view) = change.desired.as_ref() else {
            continue;
        };
        let (restart, reason, next_unit) =
            classify_service(desired_view, is_shared(&desired_shared, desired_view));
        if restart == RestartPlan::Nothing {
            continue;
        }
        change.kind = ChangeKind::Release;
        change.restart = restart;
        change.restart_reason = reason;
        change.next_unit = next_unit;
        upgraded.push(change.name.clone());
    }
    if !upgraded.is_empty() {
        diff.unchanged.retain(|name| !upgraded.contains(name));
    }
    let (requires_rolling, requires_handoff, requires_restart, handoff_services) =
        summarize_flags(&diff.changes);
    diff.requires_rolling = requires_rolling;
    diff.requires_handoff = requires_handoff;
    diff.requires_restart = requires_restart;
    diff.handoff_services = handoff_services;
    diff
}

/// Count the services that listen on the same `(host, port)` in one plan.
///
/// A one-host multi-replica tier is several planned services on one listener; it rolls (a second
/// `@next` would need a second private readiness port on the same host).
fn shared_ports(plan: &Plan) -> BTreeMap<(String, u16), usize> {
    let mut counts = BTreeMap::new();
    for service in &plan.services {
        *counts
            .entry((service.host.clone(), service.port))
            .or_insert(0) += 1;
    }
    counts
}

fn is_shared(counts: &BTreeMap<(String, u16), usize>, service: &ServiceView) -> bool {
    counts
        .get(&(service.host.clone(), service.port))
        .is_some_and(|count| *count > 1)
}

/// Classify a service that has no configuration change.
fn classify_service(
    service: &ServiceView,
    shared_port: bool,
) -> (RestartPlan, &'static str, Option<String>) {
    if service.replicas > 1 {
        return (RestartPlan::Rolling, "multi-replica", None);
    }
    if service.implementation != ImplKind::Rs {
        return (RestartPlan::Restart, "typescript-pm2", None);
    }
    if is_provisioner_managed(&service.name) {
        return (RestartPlan::Restart, "provisioner-managed", None);
    }
    if !supports_handoff(&service.name) {
        return (RestartPlan::Restart, "stateful-service", None);
    }
    // Several planned services share one listener on this host: a second @next per service would
    // need a second private readiness port, so the tier rolls instead.
    if shared_port {
        return (RestartPlan::Rolling, "multi-replica", None);
    }
    (
        RestartPlan::Handoff,
        "single-instance-rust",
        Some(instance_unit_name(&service.systemd_unit, NEXT_INSTANCE)),
    )
}

/// Classify a configuration change.
fn classify_change(
    previous: &ServiceView,
    target: &ServiceView,
    shared_port: bool,
) -> (RestartPlan, &'static str, Option<String>) {
    // SO_REUSEPORT only helps while the old and the new process bind the same address and port.
    if previous.host != target.host || previous.port != target.port {
        return (RestartPlan::Restart, "host-or-port-move", None);
    }
    // A tier with more than one replica rolls, whatever the other field is.
    if previous.replicas > 1 || target.replicas > 1 {
        return (RestartPlan::Rolling, "multi-replica", None);
    }
    if previous.implementation != target.implementation {
        // The implementation marker is informational for provisioner-managed components
        // (PostgreSQL, PgBouncer, Redis, audit/log databases, the monitoring stack): the
        // provisioner decides convergence from its own plan, so flipping the marker from the
        // historical `ts` to `rs` must not ask an operator to restart a database.
        if is_provisioner_managed(&target.name) {
            return (RestartPlan::Nothing, "implementation-marker-only", None);
        }
        return (RestartPlan::Restart, "implementation-change", None);
    }
    if previous.replicas != target.replicas {
        return (RestartPlan::Restart, "replica-count-change", None);
    }
    classify_service(target, shared_port)
}

fn summarize(changes: Vec<ServiceDiff>, unchanged: Vec<String>) -> PlanDiff {
    let (requires_rolling, requires_handoff, requires_restart, handoff_services) =
        summarize_flags(&changes);
    PlanDiff {
        changes,
        unchanged,
        requires_rolling,
        requires_handoff,
        requires_restart,
        handoff_services,
    }
}

fn summarize_flags(changes: &[ServiceDiff]) -> (bool, bool, bool, Vec<String>) {
    let mut requires_rolling = false;
    let mut requires_handoff = false;
    let mut requires_restart = false;
    let mut handoff_services = Vec::new();
    for change in changes {
        match change.restart {
            RestartPlan::Nothing => {}
            RestartPlan::Rolling => {
                requires_rolling = true;
                requires_restart = true;
            }
            RestartPlan::Handoff => {
                requires_handoff = true;
                requires_restart = true;
                handoff_services.push(change.name.clone());
            }
            RestartPlan::Start | RestartPlan::Stop | RestartPlan::Restart => {
                requires_restart = true;
            }
        }
    }
    (
        requires_rolling,
        requires_handoff,
        requires_restart,
        handoff_services,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Plan, PlannedService};
    use pg_deploy_config::Severity;

    fn service(
        name: &str,
        host: &str,
        port: u16,
        implementation: ImplKind,
        replicas: u16,
    ) -> PlannedService {
        PlannedService {
            name: name.to_owned(),
            host: host.to_owned(),
            impl_: implementation,
            port,
            systemd_unit: name.to_owned(),
            depends_on: Vec::new(),
            replicas,
            upstreams: Vec::new(),
            sandbox_upstreams: Vec::new(),
            tls: false,
        }
    }

    fn plan_of(services: Vec<PlannedService>) -> Plan {
        Plan {
            hosts: Vec::new(),
            services,
            core_pools: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn artifacts(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn identical_plans_have_no_changes() {
        let plan = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Ts,
            1,
        )]);
        let diff = plan_diff(&plan, &plan);
        assert!(diff.is_empty());
        assert!(!diff.requires_restart);
        assert!(!diff.requires_rolling);
        assert!(!diff.requires_handoff);
        assert!(diff.handoff_services.is_empty());
        assert_eq!(diff.unchanged, vec!["pg-core-back".to_owned()]);
        assert_eq!(diff.changes[0].restart_reason, "unchanged");
    }

    #[test]
    fn a_provisioner_implementation_marker_change_does_not_restart_the_database() {
        let previous = plan_of(vec![service(
            "pg-postgres-primary",
            "db-1",
            5432,
            ImplKind::Ts,
            1,
        )]);
        let desired = plan_of(vec![service(
            "pg-postgres-primary",
            "db-1",
            5432,
            ImplKind::Rs,
            1,
        )]);
        let diff = plan_diff(&previous, &desired);
        let change = diff
            .changes
            .iter()
            .find(|change| change.name == "pg-postgres-primary")
            .expect("the marker change is reported");
        assert_eq!(change.restart, RestartPlan::Nothing);
        assert_eq!(change.fields, vec!["impl"]);
        assert_eq!(change.restart_reason, "implementation-marker-only");
        assert!(
            !diff.requires_restart,
            "the provisioner, not the release plan, converges a database"
        );
    }

    #[test]
    fn added_and_removed_services_are_classified() {
        let current = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Ts,
            1,
        )]);
        let desired = plan_of(vec![
            service("pg-core-back", "core-1", 4000, ImplKind::Ts, 1),
            service("pg-core-sandbox", "core-1", 4005, ImplKind::Ts, 1),
        ]);
        let diff = plan_diff(&current, &desired);
        let sandbox = diff
            .changes
            .iter()
            .find(|change| change.name == "pg-core-sandbox")
            .expect("sandbox diff");
        assert_eq!(sandbox.kind, ChangeKind::Added);
        assert_eq!(sandbox.restart, RestartPlan::Start);
        assert!(diff.requires_restart);

        let removed = plan_diff(&desired, &current);
        let sandbox = removed
            .changes
            .iter()
            .find(|change| change.name == "pg-core-sandbox")
            .expect("sandbox diff");
        assert_eq!(sandbox.kind, ChangeKind::Removed);
        assert_eq!(sandbox.restart, RestartPlan::Stop);
    }

    #[test]
    fn a_host_or_port_move_is_a_restart_not_a_handoff() {
        let current = plan_of(vec![service(
            "pg-admin-back",
            "admin-1",
            4101,
            ImplKind::Rs,
            1,
        )]);
        let desired = plan_of(vec![service(
            "pg-admin-back",
            "admin-2",
            4102,
            ImplKind::Rs,
            1,
        )]);
        let diff = plan_diff(&current, &desired);
        let change = &diff.changes[0];
        assert_eq!(change.kind, ChangeKind::Changed);
        assert_eq!(change.fields, vec!["host", "port"]);
        assert_eq!(change.restart, RestartPlan::Restart);
        assert_eq!(change.restart_reason, "host-or-port-move");
        assert!(change.next_unit.is_none());
        assert!(!diff.requires_handoff);
        assert!(!diff.requires_rolling);
        assert!(diff.requires_restart);
        assert_eq!(diff.actionable().len(), 1);
    }

    #[test]
    fn an_implementation_change_is_a_restart() {
        let current = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Ts,
            1,
        )]);
        let desired = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Rs,
            1,
        )]);
        let diff = plan_diff(&current, &desired);
        assert_eq!(diff.changes[0].fields, vec!["impl"]);
        assert_eq!(diff.changes[0].restart, RestartPlan::Restart);
        assert_eq!(diff.changes[0].restart_reason, "implementation-change");
    }

    #[test]
    fn multi_replica_changes_roll() {
        let current = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Ts,
            2,
        )]);
        let desired = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Rs,
            2,
        )]);
        let diff = plan_diff(&current, &desired);
        assert_eq!(diff.changes[0].fields, vec!["impl"]);
        assert_eq!(diff.changes[0].restart, RestartPlan::Rolling);
        assert!(diff.requires_rolling);
        assert!(!diff.requires_handoff);
    }

    #[test]
    fn replica_count_changes_are_reported() {
        let current = plan_of(vec![service(
            "pg-core-back-1",
            "core-1",
            4000,
            ImplKind::Ts,
            1,
        )]);
        let desired = plan_of(vec![service(
            "pg-core-back-1",
            "core-1",
            4000,
            ImplKind::Ts,
            3,
        )]);
        let diff = plan_diff(&current, &desired);
        assert_eq!(diff.changes[0].fields, vec!["replicas"]);
        assert_eq!(diff.changes[0].restart, RestartPlan::Rolling);
    }

    #[test]
    fn a_release_update_of_a_single_rust_instance_is_a_handoff() {
        let plan = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Rs,
            1,
        )]);
        let diff = plan_diff_with_artifacts(&plan, &plan, &artifacts(&["pg-core-back"]));
        assert_eq!(diff.changes[0].kind, ChangeKind::Release);
        assert_eq!(diff.changes[0].restart, RestartPlan::Handoff);
        assert_eq!(diff.changes[0].restart_reason, "single-instance-rust");
        assert_eq!(
            diff.changes[0].next_unit.as_deref(),
            Some("pg-core-back@next.service")
        );
        assert!(diff.requires_handoff);
        assert_eq!(diff.handoff_services, vec!["pg-core-back".to_owned()]);
        assert!(diff.requires_restart);
        assert!(!diff.requires_rolling);
        assert!(diff.unchanged.is_empty(), "{:?}", diff.unchanged);
    }

    #[test]
    fn a_release_update_of_a_typescript_service_is_a_restart() {
        let plan = plan_of(vec![service(
            "pg-admin-back",
            "admin-1",
            4101,
            ImplKind::Ts,
            1,
        )]);
        let diff = plan_diff_with_artifacts(&plan, &plan, &artifacts(&["pg-admin-back"]));
        assert_eq!(diff.changes[0].kind, ChangeKind::Release);
        assert_eq!(diff.changes[0].restart, RestartPlan::Restart);
        assert_eq!(diff.changes[0].restart_reason, "typescript-pm2");
        assert!(!diff.requires_handoff);
        assert!(diff.handoff_services.is_empty());
    }

    #[test]
    fn a_release_update_of_a_stateful_daemon_is_a_restart() {
        for name in [
            "pg-backup-daemon",
            "pg-object-storage-daemon",
            "pg-fake-rails-back",
        ] {
            let plan = plan_of(vec![service(name, "core-1", 4090, ImplKind::Rs, 1)]);
            let diff = plan_diff_with_artifacts(&plan, &plan, &artifacts(&[name]));
            assert_eq!(diff.changes[0].kind, ChangeKind::Release, "{name}");
            assert_eq!(diff.changes[0].restart, RestartPlan::Restart, "{name}");
            assert_eq!(diff.changes[0].restart_reason, "stateful-service", "{name}");
            assert!(!diff.requires_handoff, "{name}");
        }
    }

    #[test]
    fn a_release_update_of_a_multi_replica_tier_rolls() {
        let plan = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Rs,
            2,
        )]);
        let diff = plan_diff_with_artifacts(&plan, &plan, &artifacts(&["pg-core-back"]));
        assert_eq!(diff.changes[0].kind, ChangeKind::Release);
        assert_eq!(diff.changes[0].restart, RestartPlan::Rolling);
        assert!(diff.requires_rolling);
        assert!(!diff.requires_handoff);
    }

    #[test]
    fn one_host_replicas_roll_even_when_the_artifact_changed() {
        let plan = plan_of(vec![
            service("pg-core-back-1", "core-1", 4000, ImplKind::Rs, 1),
            service("pg-core-back-2", "core-1", 4000, ImplKind::Rs, 1),
        ]);
        let diff = plan_diff_with_artifacts(
            &plan,
            &plan,
            &artifacts(&["pg-core-back-1", "pg-core-back-2"]),
        );
        for change in &diff.changes {
            assert_eq!(change.restart, RestartPlan::Rolling, "{}", change.name);
            assert_eq!(change.restart_reason, "multi-replica", "{}", change.name);
        }
        assert!(diff.requires_rolling);
        assert!(!diff.requires_handoff);
        assert!(diff.handoff_services.is_empty());
    }

    #[test]
    fn an_artifact_change_for_an_unlisted_service_is_ignored() {
        let plan = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Rs,
            1,
        )]);
        let diff = plan_diff_with_artifacts(&plan, &plan, &BTreeSet::new());
        assert!(diff.is_empty());
        assert!(!diff.requires_handoff);
    }

    #[test]
    fn warnings_do_not_affect_the_diff() {
        let mut plan = plan_of(vec![service(
            "pg-core-back",
            "core-1",
            4000,
            ImplKind::Ts,
            1,
        )]);
        plan.warnings.push(crate::plan::PlanWarning {
            code: "X".to_owned(),
            path: "x".to_owned(),
            message: "x".to_owned(),
            severity: Severity::Warning,
        });
        assert!(plan_diff(&plan, &plan).is_empty());
        assert!(plan_diff_with_artifacts(&plan, &plan, &BTreeSet::new()).is_empty());
    }
}
