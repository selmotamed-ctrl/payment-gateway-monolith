//! Automatic per-host & fleet deployment mode detection (`fresh` / `update` / `scale-out` / `repair`) (Phase V3-2).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use pg_deploy_config::{DeployMode, Host, PgctlConfig, Role};
use serde::{Deserialize, Serialize};

use crate::telemetry::{HostTelemetry, ServiceRuntimeState};

/// Effective deployment action computed for a host or the fleet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResolvedDeployMode {
    /// Clean host with no existing installation / PG data.
    Fresh,
    /// Existing healthy installation being upgraded.
    Update,
    /// Adding new compute/replica host(s) into an already initialized fleet.
    ScaleOut,
    /// Existing host has failed systemd unit(s) or degraded state requiring repair convergence.
    Repair,
}

impl ResolvedDeployMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Update => "update",
            Self::ScaleOut => "scale-out",
            Self::Repair => "repair",
        }
    }

    /// Map to storage provisioner mode (`fresh` vs `update`).
    #[must_use]
    pub const fn provision_mode(self) -> crate::storage::ProvisionMode {
        match self {
            Self::Fresh => crate::storage::ProvisionMode::Fresh,
            Self::Update | Self::ScaleOut | Self::Repair => crate::storage::ProvisionMode::Update,
        }
    }
}

/// Per-host mode resolution + human-readable explanation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostModeDecision {
    pub host: String,
    pub mode: ResolvedDeployMode,
    pub probed: bool,
    pub reason: String,
}

/// Fleet-wide and per-host mode resolution plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModePlan {
    pub requested: String,
    pub fleet_mode: ResolvedDeployMode,
    pub hosts: BTreeMap<String, HostModeDecision>,
}

/// Resolve deployment modes from requested [`DeployMode`] and probed [`HostTelemetry`].
#[must_use]
pub fn resolve_modes(
    config: &PgctlConfig,
    telemetry: &BTreeMap<String, HostTelemetry>,
) -> ModePlan {
    let requested = match config.deployment.mode {
        DeployMode::Auto => "auto",
        DeployMode::Fresh => "fresh",
        DeployMode::Update => "update",
        DeployMode::RollingUpdate => "rolling_update",
    }
    .to_owned();

    match config.deployment.mode {
        DeployMode::Fresh => {
            let hosts = config
                .hosts
                .iter()
                .map(|h| {
                    (
                        h.name.clone(),
                        HostModeDecision {
                            host: h.name.clone(),
                            mode: ResolvedDeployMode::Fresh,
                            probed: telemetry.contains_key(&h.name),
                            reason: "explicit DEPLOY_MODE=fresh".to_owned(),
                        },
                    )
                })
                .collect();
            return ModePlan {
                requested,
                fleet_mode: ResolvedDeployMode::Fresh,
                hosts,
            };
        }
        DeployMode::Update | DeployMode::RollingUpdate => {
            let hosts = config
                .hosts
                .iter()
                .map(|h| {
                    (
                        h.name.clone(),
                        HostModeDecision {
                            host: h.name.clone(),
                            mode: ResolvedDeployMode::Update,
                            probed: telemetry.contains_key(&h.name),
                            reason: format!("explicit DEPLOY_MODE={requested}"),
                        },
                    )
                })
                .collect();
            return ModePlan {
                requested,
                fleet_mode: ResolvedDeployMode::Update,
                hosts,
            };
        }
        DeployMode::Auto => {}
    }

    // Check if the database primary (or any existing node) already has initialized state.
    let cluster_initialized = config.hosts.iter().any(|h| {
        telemetry
            .get(&h.name)
            .is_some_and(|t| t.has_existing_pg_state() || t.pgctl_current_release.is_some())
    });

    let mut hosts = BTreeMap::new();
    let mut has_fresh = false;
    let mut has_update = false;
    let mut has_repair = false;
    let mut has_scale_out = false;

    for host in &config.hosts {
        let decision = classify_auto_host(host, telemetry.get(&host.name), cluster_initialized);
        match decision.mode {
            ResolvedDeployMode::Fresh => has_fresh = true,
            ResolvedDeployMode::Update => has_update = true,
            ResolvedDeployMode::Repair => has_repair = true,
            ResolvedDeployMode::ScaleOut => has_scale_out = true,
        }
        hosts.insert(host.name.clone(), decision);
    }

    let fleet_mode = if has_repair {
        ResolvedDeployMode::Repair
    } else if has_scale_out || (has_fresh && has_update) {
        ResolvedDeployMode::ScaleOut
    } else if has_update {
        ResolvedDeployMode::Update
    } else {
        ResolvedDeployMode::Fresh
    };

    ModePlan {
        requested,
        fleet_mode,
        hosts,
    }
}

fn classify_auto_host(
    host: &Host,
    tel: Option<&HostTelemetry>,
    cluster_initialized: bool,
) -> HostModeDecision {
    let Some(t) = tel else {
        return HostModeDecision {
            host: host.name.clone(),
            mode: ResolvedDeployMode::Fresh,
            probed: false,
            reason: "auto (unprobed offline plan; live probe resolves actual host state)"
                .to_owned(),
        };
    };

    let any_failed = t.pg_service_state == ServiceRuntimeState::Failed
        || (host.has_role(Role::Redis) && t.redis_service_state == ServiceRuntimeState::Failed);
    if any_failed {
        return HostModeDecision {
            host: host.name.clone(),
            mode: ResolvedDeployMode::Repair,
            probed: true,
            reason: "auto detected failed systemd unit on existing host -> repair".to_owned(),
        };
    }

    let is_pg_host =
        host.has_role(Role::PgPrimary) || host.has_role(Role::PgReplica) || host.has_role(Role::Db);
    let host_has_state = (is_pg_host && t.has_existing_pg_state())
        || t.pgctl_current_release.is_some()
        || (host.has_role(Role::Redis) && t.redis_service_state == ServiceRuntimeState::Active);

    if host_has_state {
        HostModeDecision {
            host: host.name.clone(),
            mode: ResolvedDeployMode::Update,
            probed: true,
            reason: if let Some(rel) = &t.pgctl_current_release {
                format!("auto detected active release '{rel}' -> update")
            } else {
                "auto detected existing PostgreSQL/Redis installation -> update".to_owned()
            },
        }
    } else if cluster_initialized {
        HostModeDecision {
            host: host.name.clone(),
            mode: ResolvedDeployMode::ScaleOut,
            probed: true,
            reason: "new host joining an already initialized fleet -> scale-out".to_owned(),
        }
    } else {
        HostModeDecision {
            host: host.name.clone(),
            mode: ResolvedDeployMode::Fresh,
            probed: true,
            reason: "clean host with no existing PG data or release -> fresh".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(name: &str, roles: Vec<Role>) -> Host {
        Host {
            name: name.to_owned(),
            address: "10.0.0.10".to_owned(),
            roles,
            private_ip: "10.0.0.10".to_owned(),
            ..Host::default()
        }
    }

    #[test]
    fn auto_detects_fresh_update_scale_out_and_repair() {
        let cfg = PgctlConfig {
            hosts: vec![
                host("pg-1", vec![Role::PgPrimary, Role::Core]),
                host("core-2", vec![Role::Core]),
            ],
            ..PgctlConfig::default()
        };

        // 1) All clean -> Fresh
        let mut tel = BTreeMap::new();
        tel.insert("pg-1".to_owned(), HostTelemetry::default());
        tel.insert("core-2".to_owned(), HostTelemetry::default());
        let plan = resolve_modes(&cfg, &tel);
        assert_eq!(plan.fleet_mode, ResolvedDeployMode::Fresh);
        assert_eq!(plan.hosts["core-2"].mode, ResolvedDeployMode::Fresh);

        // 2) pg-1 has data/release, core-2 is clean -> pg-1 Update, core-2 ScaleOut, fleet ScaleOut
        tel.get_mut("pg-1").unwrap().pg_data_exists = true;
        let plan = resolve_modes(&cfg, &tel);
        assert_eq!(plan.hosts["pg-1"].mode, ResolvedDeployMode::Update);
        assert_eq!(plan.hosts["core-2"].mode, ResolvedDeployMode::ScaleOut);
        assert_eq!(plan.fleet_mode, ResolvedDeployMode::ScaleOut);

        // 3) Both have active state -> Update
        tel.get_mut("core-2").unwrap().pgctl_current_release = Some("0.1.0-abc".to_owned());
        let plan = resolve_modes(&cfg, &tel);
        assert_eq!(plan.fleet_mode, ResolvedDeployMode::Update);

        // 4) Failed unit -> Repair
        tel.get_mut("pg-1").unwrap().pg_service_state = ServiceRuntimeState::Failed;
        let plan = resolve_modes(&cfg, &tel);
        assert_eq!(plan.fleet_mode, ResolvedDeployMode::Repair);
    }
}
