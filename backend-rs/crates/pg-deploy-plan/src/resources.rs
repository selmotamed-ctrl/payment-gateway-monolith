//! Co-location-aware hardware resource allocator, optimizer, and systemd cgroup/sysctl budget
//! planner (Phase V3-2).
//!
//! Computes exact PostgreSQL 18 memory/I/O tuning, PgBouncer pool budgets (S-DB-11), Redis
//! `maxmemory`, Rust service worker threads / SQLx connection pools, systemd cgroup v2 quotas, and
//! kernel sysctl values from actual per-host hardware telemetry and co-located roles.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use pg_deploy_config::{ClamavMode, Host, PgctlConfig, ResourceProfile, Role};
use serde::{Deserialize, Serialize};

use crate::storage::{IoMethod, StorageSettings};
use crate::telemetry::HostTelemetry;

/// Cgroup v2 quota & weight rendered into a systemd service unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceQuota {
    pub unit_name: String,
    pub memory_high_mb: u64,
    pub memory_max_mb: u64,
    pub cpu_weight: u16,
}

/// Optimal PostgreSQL 18 tuning derived from its co-located memory budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostgresBudget {
    pub ram_share_gb: u32,
    pub shared_buffers_mb: u64,
    pub effective_cache_size_mb: u64,
    pub maintenance_work_mem_mb: u64,
    pub work_mem_mb: u32,
    pub max_connections: u16,
    pub io_method: IoMethod,
}

/// Optimal PgBouncer & SQLx runtime concurrency & pooling parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolAndWorkerBudget {
    pub core_workers: u16,
    pub edge_workers: u16,
    pub core_db_pool_max: u16,
    pub worker_db_pool_max: u16,
    pub pgbouncer_default_pool_size: u32,
    pub pgbouncer_reserve_pool_size: u32,
    pub pgbouncer_max_client_conn: u32,
}

/// Complete resource plan for a single physical/virtual host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostResourceBudget {
    pub host: String,
    pub total_ram_mb: u64,
    pub os_reserve_mb: u64,
    pub cpu_cores: u16,
    pub profile: ResourceProfile,
    pub postgres: Option<PostgresBudget>,
    pub redis_maxmemory_mb: Option<u64>,
    pub clamav_max_threads: Option<u32>,
    pub service_quotas: Vec<ServiceQuota>,
    pub sysctl: BTreeMap<String, String>,
}

/// Fleet-wide hardware resource optimization plan (`resource-plan.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourcePlan {
    pub hosts: BTreeMap<String, HostResourceBudget>,
    pub pool_and_workers: PoolAndWorkerBudget,
}

impl ResourcePlan {
    /// Derive optimal hardware resource budgets across the whole fleet using probed telemetry
    /// (or safe reference defaults for unprobed hosts).
    #[must_use]
    pub fn compute(config: &PgctlConfig, telemetry: &BTreeMap<String, HostTelemetry>) -> Self {
        let mut hosts = BTreeMap::new();
        let mut min_core_cores: u16 = u16::MAX;
        let core_hosts_count = config.hosts_with_role(Role::Core).len().max(1);

        for host in &config.hosts {
            let tel = telemetry.get(&host.name);
            let budget = allocate_host(config, host, tel);
            if host.has_role(Role::Core) {
                min_core_cores = min_core_cores.min(budget.cpu_cores);
            }
            hosts.insert(host.name.clone(), budget);
        }
        if min_core_cores == u16::MAX {
            min_core_cores = 2;
        }

        // Compute fleet-wide SQLx & PgBouncer concurrency budget so core never overflows PG.
        let pg_max_connections = hosts
            .values()
            .filter_map(|h| h.postgres.as_ref().map(|p| p.max_connections))
            .max()
            .unwrap_or(200);

        let core_workers = config
            .resources
            .core_workers
            .unwrap_or_else(|| min_core_cores.clamp(1, 8));
        let edge_workers = config
            .resources
            .edge_workers
            .unwrap_or_else(|| (min_core_cores / 2).clamp(1, 4));

        // Reserve 30 connections on PG for admin/migrations/replication/exporter/monitoring.
        let usable_pg_conns = pg_max_connections.saturating_sub(30).max(20);
        let core_db_pool_max = config.resources.core_db_pool_max.unwrap_or_else(|| {
            let per_host_budget =
                usable_pg_conns / u16::try_from(core_hosts_count * 2).unwrap_or(2);
            per_host_budget.clamp(8, 40)
        });
        let worker_db_pool_max = config
            .resources
            .worker_db_pool_max
            .unwrap_or_else(|| (core_db_pool_max / 3).max(4));

        let requested_app_pool = u32::try_from(core_hosts_count).unwrap_or(1)
            * u32::from(core_db_pool_max)
            + u32::from(worker_db_pool_max);
        let pgbouncer_default_pool_size =
            requested_app_pool.min(u32::from(usable_pg_conns)).max(20);
        let pgbouncer_reserve_pool_size = (pgbouncer_default_pool_size / 5).clamp(5, 25);
        let pgbouncer_max_client_conn = (pgbouncer_default_pool_size * 12).clamp(500, 10_000);

        Self {
            hosts,
            pool_and_workers: PoolAndWorkerBudget {
                core_workers,
                edge_workers,
                core_db_pool_max,
                worker_db_pool_max,
                pgbouncer_default_pool_size,
                pgbouncer_reserve_pool_size,
                pgbouncer_max_client_conn,
            },
        }
    }
}

fn effective_profile(
    requested: ResourceProfile,
    total_ram_mb: u64,
    is_prod: bool,
) -> ResourceProfile {
    match requested {
        ResourceProfile::Auto => {
            if !is_prod && total_ram_mb <= 4_608 {
                ResourceProfile::Compact
            } else if is_prod && total_ram_mb >= 15_360 {
                ResourceProfile::Performance
            } else {
                ResourceProfile::Balanced
            }
        }
        explicit => explicit,
    }
}

fn role_weight(role: Role, clamav_managed: bool) -> Option<(&'static str, u64, u16)> {
    // (unit_name, memory_weight, cpu_weight)
    match role {
        Role::PgPrimary | Role::PgReplica | Role::Db => Some(("postgresql", 400, 200)),
        Role::Core => Some(("pg-core-back", 250, 150)),
        Role::Redis => Some(("redis", 120, 100)),
        Role::AuditDb => Some(("postgresql@audit", 60, 80)),
        Role::LogDb => Some(("postgresql@log", 60, 80)),
        Role::ObjectStorage => Some(("pg-object-storage-daemon", 60, 80)),
        Role::Backup => Some(("pg-backup-daemon", 50, 60)),
        Role::Admin => Some(("pg-admin-back", 40, 80)),
        Role::Merchant => Some(("pg-merchant-back", 40, 100)),
        Role::Checkout => Some(("pg-checkout-back", 40, 120)),
        Role::FakeRails => Some(("pg-fake-rails", 30, 50)),
        Role::Pgbouncer => Some(("pgbouncer", 20, 100)),
    }
    .map(|(u, mut w, c)| {
        if role == Role::Core && clamav_managed {
            w += 80;
        }
        (u, w, c)
    })
}

fn allocate_host(
    config: &PgctlConfig,
    host: &Host,
    telemetry: Option<&HostTelemetry>,
) -> HostResourceBudget {
    let default_ram_mb: u64 = if let Some(gb) = config.database.pg_ram_gb {
        u64::from(gb) * 1024
    } else if config.is_production() {
        16_384
    } else {
        4_096
    };
    let total_ram_mb = telemetry
        .map(|t| t.ram_total_mb)
        .filter(|&m| m > 0)
        .unwrap_or(default_ram_mb);
    let cpu_cores = telemetry
        .map(|t| t.cpu_cores)
        .filter(|&c| c > 0)
        .unwrap_or(4);
    let profile = effective_profile(
        config.resources.profile,
        total_ram_mb,
        config.is_production(),
    );

    let os_reserve_mb = (total_ram_mb / 10).clamp(512, 2_048);
    let headroom_num: u64 = match profile {
        ResourceProfile::Compact => 75,
        ResourceProfile::Balanced => 85,
        ResourceProfile::Performance | ResourceProfile::Auto => 92,
    };
    let allocatable_mb = total_ram_mb.saturating_sub(os_reserve_mb) * headroom_num / 100;

    let clamav_managed = matches!(config.storage.clamav.mode, Some(ClamavMode::Managed));
    let mut entries = Vec::new();
    let mut total_weight = 0u64;
    for role in &host.roles {
        if let Some((unit, w, cpu_w)) = role_weight(*role, clamav_managed) {
            total_weight += w;
            entries.push((*role, unit.to_owned(), w, cpu_w));
        }
    }
    if config.observability.enabled
        && config
            .observability
            .host
            .as_deref()
            .is_some_and(|h| h == host.name || h == host.address || h == host.private_ip)
    {
        total_weight += 100;
    }
    if total_weight == 0 {
        total_weight = 100;
    }

    let mut quotas = Vec::new();
    let mut pg_budget = None;
    let mut redis_maxmemory_mb = None;
    let mut clamav_max_threads = None;

    for (role, unit, w, cpu_w) in entries {
        let share_mb = (allocatable_mb * w / total_weight).max(128);
        let mem_max_mb = (share_mb * 115 / 100).min(total_ram_mb.saturating_sub(256));
        quotas.push(ServiceQuota {
            unit_name: unit,
            memory_high_mb: share_mb,
            memory_max_mb: mem_max_mb.max(share_mb),
            cpu_weight: cpu_w,
        });

        match role {
            Role::PgPrimary | Role::PgReplica | Role::Db => {
                let ram_share_gb = u32::try_from((share_mb / 1024).max(1)).unwrap_or(1);
                let shared_buffers_mb = (share_mb / 4).clamp(128, (total_ram_mb / 4).max(128));
                let effective_cache_size_mb = (share_mb * 3 / 4).max(256);
                let maintenance_work_mem_mb = (share_mb / 16).clamp(64, 2_048);
                let max_connections =
                    config
                        .storage
                        .postgres
                        .max_connections
                        .unwrap_or(match profile {
                            ResourceProfile::Compact => 150,
                            ResourceProfile::Balanced => 300,
                            ResourceProfile::Performance | ResourceProfile::Auto => 500,
                        });
                let work_mem_mb = config.storage.postgres.work_mem_mb.unwrap_or_else(|| {
                    u32::try_from((share_mb / 4 / u64::from(max_connections.max(1))).clamp(4, 64))
                        .unwrap_or(16)
                });
                let requested_io = config.storage.postgres.io_method.unwrap_or(IoMethod::Auto);
                let io_method = telemetry
                    .map(|t| t.resolved_pg_io_method(requested_io))
                    .unwrap_or_else(|| {
                        if requested_io == IoMethod::Auto {
                            IoMethod::Worker
                        } else {
                            requested_io
                        }
                    });
                pg_budget = Some(PostgresBudget {
                    ram_share_gb,
                    shared_buffers_mb,
                    effective_cache_size_mb,
                    maintenance_work_mem_mb,
                    work_mem_mb,
                    max_connections,
                    io_method,
                });
            }
            Role::Redis => {
                let usable = (share_mb * 75 / 100).max(128);
                redis_maxmemory_mb = Some(usable);
            }
            Role::Core if clamav_managed => {
                clamav_max_threads = Some(u32::from(cpu_cores.clamp(1, 4)));
            }
            _ => {}
        }
    }

    let mut sysctl = BTreeMap::new();
    sysctl.insert("vm.swappiness".to_owned(), "1".to_owned());
    sysctl.insert("vm.overcommit_memory".to_owned(), "1".to_owned());
    sysctl.insert("net.core.somaxconn".to_owned(), "4096".to_owned());
    sysctl.insert("net.ipv4.tcp_max_syn_backlog".to_owned(), "4096".to_owned());
    sysctl.insert(
        "fs.inotify.max_user_watches".to_owned(),
        "524288".to_owned(),
    );

    HostResourceBudget {
        host: host.name.clone(),
        total_ram_mb,
        os_reserve_mb,
        cpu_cores,
        profile,
        postgres: pg_budget,
        redis_maxmemory_mb,
        clamav_max_threads,
        service_quotas: quotas,
        sysctl,
    }
}

/// Combine [`StorageSettings::from_config`] with hardware [`ResourcePlan`] budgets.
#[must_use]
pub fn resolve_storage_with_resources(
    config: &PgctlConfig,
    overrides: &pg_deploy_config::StorageOverrides,
    telemetry: &BTreeMap<String, HostTelemetry>,
) -> (StorageSettings, ResourcePlan) {
    let mut settings = StorageSettings::resolve(config, overrides);
    let resource_plan = ResourcePlan::compute(config, telemetry);

    let primary_host_name = config
        .first_host_with_role(Role::PgPrimary)
        .or_else(|| config.first_host_with_role(Role::Db))
        .map(|h| h.name.as_str());

    if let Some(pg_host) = primary_host_name {
        if let Some(pg_budget) = resource_plan
            .hosts
            .get(pg_host)
            .and_then(|h| h.postgres.as_ref())
        {
            if config.storage.postgres.io_method.is_none() && overrides.postgres.io_method.is_none()
            {
                settings.postgres.io_method = pg_budget.io_method;
            }
            if config.storage.postgres.ram_gb.is_none() && overrides.postgres.ram_gb.is_none() {
                // `PG_RAM_GB` is the operator's PostgreSQL sizing budget (25% shared buffers /
                // 75% effective cache). Without it, use the co-location-aware share derived from
                // telemetry. Leaving `ram_gb` at `None` would silently fall back to the 32 GB
                // reference profile (8 GiB shared buffers) on a small host.
                settings.postgres.ram_gb = config
                    .database
                    .pg_ram_gb
                    .map(u32::from)
                    .or(Some(pg_budget.ram_share_gb));
            }
            if config.storage.postgres.max_connections.is_none()
                && overrides.postgres.max_connections.is_none()
            {
                settings.postgres.max_connections = pg_budget.max_connections;
            }
            if config.storage.postgres.work_mem_mb.is_none()
                && overrides.postgres.work_mem_mb.is_none()
            {
                settings.postgres.work_mem_mb = pg_budget.work_mem_mb;
            }
        }
    }

    if config.storage.pgbouncer.default_pool_size.is_none()
        && overrides.pgbouncer.default_pool_size.is_none()
    {
        settings.pgbouncer.default_pool_size =
            resource_plan.pool_and_workers.pgbouncer_default_pool_size;
    }
    if config.storage.pgbouncer.reserve_pool_size.is_none()
        && overrides.pgbouncer.reserve_pool_size.is_none()
    {
        settings.pgbouncer.reserve_pool_size =
            resource_plan.pool_and_workers.pgbouncer_reserve_pool_size;
    }
    if config.storage.pgbouncer.max_client_conn.is_none()
        && overrides.pgbouncer.max_client_conn.is_none()
    {
        settings.pgbouncer.max_client_conn =
            resource_plan.pool_and_workers.pgbouncer_max_client_conn;
    }

    if config.storage.redis.maxmemory.is_none()
        && overrides.redis.maxmemory.is_none()
        && config.redis.maxmemory == "4gb"
    {
        if let Some(redis_host) = config.first_host_with_role(Role::Redis) {
            if let Some(maxmem_mb) = resource_plan
                .hosts
                .get(&redis_host.name)
                .and_then(|h| h.redis_maxmemory_mb)
            {
                settings.redis.maxmemory = format!("{maxmem_mb}mb");
            }
        }
    }

    (settings, resource_plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::DiskType;

    #[test]
    fn co_located_host_splits_ram_safely_and_prevents_oversubscription() {
        let cfg = PgctlConfig {
            hosts: vec![Host {
                name: "box-1".to_owned(),
                address: "127.0.0.1".to_owned(),
                roles: vec![
                    Role::PgPrimary,
                    Role::Pgbouncer,
                    Role::Redis,
                    Role::Core,
                    Role::Admin,
                    Role::Merchant,
                    Role::Checkout,
                ],
                private_ip: "127.0.0.1".to_owned(),
                ..Host::default()
            }],
            ..PgctlConfig::default()
        };
        let mut tel = BTreeMap::new();
        tel.insert(
            "box-1".to_owned(),
            HostTelemetry {
                host: "box-1".to_owned(),
                cpu_cores: 4,
                ram_total_mb: 8192,
                kernel_major: 6,
                kernel_minor: 8,
                liburing_present: true,
                disk_type: DiskType::Nvme,
                ..HostTelemetry::default()
            },
        );
        let plan = ResourcePlan::compute(&cfg, &tel);
        let box_budget = &plan.hosts["box-1"];
        let sum_high: u64 = box_budget
            .service_quotas
            .iter()
            .map(|q| q.memory_high_mb)
            .sum();
        assert!(sum_high <= box_budget.total_ram_mb);
        let pg = box_budget.postgres.as_ref().expect("pg budget");
        assert_eq!(pg.io_method, IoMethod::IoUring);
        assert!(
            pg.shared_buffers_mb < 2048,
            "co-located 8GB box shouldn't grab 2GB+ for PG"
        );
        assert!(plan.pool_and_workers.pgbouncer_default_pool_size <= u32::from(pg.max_connections));
    }

    #[test]
    fn pg_ram_gb_sizes_postgresql_instead_of_the_32gb_reference_profile() {
        let mut cfg = PgctlConfig {
            hosts: vec![Host {
                name: "box-1".to_owned(),
                address: "127.0.0.1".to_owned(),
                roles: vec![Role::PgPrimary, Role::Core],
                private_ip: "127.0.0.1".to_owned(),
                ..Host::default()
            }],
            ..PgctlConfig::default()
        };
        cfg.database.pg_ram_gb = Some(4);
        let mut tel = BTreeMap::new();
        tel.insert(
            "box-1".to_owned(),
            HostTelemetry {
                host: "box-1".to_owned(),
                cpu_cores: 4,
                ram_total_mb: 4096,
                kernel_major: 6,
                kernel_minor: 8,
                liburing_present: true,
                disk_type: DiskType::Ssd,
                ..HostTelemetry::default()
            },
        );
        let (settings, plan) = resolve_storage_with_resources(
            &cfg,
            &pg_deploy_config::StorageOverrides::default(),
            &tel,
        );
        assert_eq!(settings.postgres.ram_gb, Some(4));
        let memory = settings.postgres.memory();
        assert_eq!(memory.shared_buffers, "1GB");
        assert_eq!(memory.effective_cache_size, "3GB");
        let pg = plan.hosts["box-1"].postgres.as_ref().expect("pg budget");
        assert!(
            pg.shared_buffers_mb < 1024,
            "the cgroup share stays below the operator-sized shared buffers"
        );
    }
}
