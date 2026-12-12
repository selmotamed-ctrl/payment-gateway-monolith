//! Patroni + etcd high-availability plan (D5-T06).
//!
//! `storage.postgres.ha = "patroni"` turns the PostgreSQL tier into a Patroni cluster with one
//! etcd member per database node. The plan is pure: it renders the etcd configuration, one
//! `patroni.yml` per node, the two systemd units, the one-shot bootstrap script and the
//! convergence script. Nothing here opens an SSH connection or reads a secret.
//!
//! Design references:
//! - chapter 7 §9: "Patroni + etcd (3 members, may be co-located on core/db nodes), synchronous
//!   mode, PgBouncer targets the leader via Patroni REST health through HAProxy or a VIP";
//! - chapter 4 §6: `pgctl db switchover|failover` wrap `patronictl`.
//!
//! Deviations recorded in `DEVIATIONS.md`: etcd/Patroni use the internal CA instead of a
//! self-signed certificate, and the role/database bootstrap runs once through
//! `bootstrap.post_bootstrap` (Patroni owns `postgresql.conf` and `pg_hba.conf`, so the plain
//! PostgreSQL plan's direct files are not rendered in this mode).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use pg_deploy_config::PgctlConfig;

use super::fingerprint_of;
use super::model::{
    codes, ProvisionFinding, ProvisionHost, ProvisionMode, ProvisionPlan, ProvisionStep,
    RestartPolicy, StepKind, VerifyExpect,
};
use super::render::{managed_header, pg_hba, secret_name, secret_placeholder, shell_quote};
use super::settings::{
    ClientCertMode, HostRef, IoMethod, PgSource, PostgresSettings, StorageSettings, Topology,
    POSTGRES_MAJOR,
};
use super::steps::{file_step, packages_step, probe_step, script_step, verify_step};

/// Patroni lifecycle actions wrapped by `pgctl db`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatroniAction {
    /// Planned leader change with a healthy cluster.
    Switchover,
    /// Leader change after a failure (the current leader may be gone).
    Failover,
}

impl PatroniAction {
    /// The CLI spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Switchover => "switchover",
            Self::Failover => "failover",
        }
    }

    /// The `patronictl` subcommand.
    #[must_use]
    pub fn patronictl(self) -> &'static str {
        self.as_str()
    }
}

/// The database nodes of the plan: the primary first, then the replicas.
#[must_use]
pub fn db_nodes(topology: &Topology) -> Vec<&HostRef> {
    let mut nodes = Vec::new();
    if let Some(primary) = &topology.primary {
        nodes.push(primary);
    }
    nodes.extend(topology.replicas.iter());
    nodes
}

/// Patroni member name: DNS-safe, lowercase, at most 63 bytes.
#[must_use]
pub fn member_name(host_id: &str) -> String {
    let mut name: String = host_id
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    name = name.trim_start_matches(['-', '_']).to_owned();
    name.truncate(63);
    if name.is_empty() {
        "member".to_owned()
    } else {
        name
    }
}

fn scope_token(scope: &str) -> String {
    let mut token: String = scope
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    token = token.trim_matches('-').to_owned();
    if token.is_empty() {
        "patroni".to_owned()
    } else {
        token
    }
}

/// True when the plan runs Patroni/etcd with TLS.
///
/// The plain PostgreSQL plan always renders `ssl = on`; for etcd/Patroni "TLS on" means the
/// storage tier verifies peers or requires client certificates. A deliberate coexistence setting
/// (`tls = "require"` with `client_cert = "off"`) renders plain HTTP and a warning.
#[must_use]
pub fn tls_enabled(settings: &StorageSettings) -> bool {
    settings.postgres.tls.verifies() || settings.postgres.client_cert != ClientCertMode::Off
}

/// Validate the Patroni topology before a plan is rendered.
///
/// Findings are precise and never panic: a two-node cluster, an even etcd membership, missing TLS
/// material, a PgBouncer that cannot follow the leader and port collisions all block the plan.
pub fn validate_patroni(
    settings: &StorageSettings,
    topology: &Topology,
    config: &PgctlConfig,
    findings: &mut Vec<ProvisionFinding>,
) {
    let patroni = &settings.patroni;
    let nodes = db_nodes(topology);
    if !config.database.is_managed() {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_CONFIG,
            "database.mode",
            "Patroni requires database.mode = \"managed\"; an external database is never provisioned",
        ));
    }
    if config
        .hosts_with_role(pg_deploy_config::Role::PgPrimary)
        .is_empty()
    {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_NODES,
            "hosts",
            "Patroni needs a host with the pg-primary role; database.host alone is not an SSH target",
        ));
    }
    let mut member_names = BTreeSet::new();
    for node in &nodes {
        let member = member_name(&node.id);
        if !member_names.insert(member.clone()) {
            findings.push(ProvisionFinding::error(
                codes::PATRONI_CONFIG,
                "hosts[].name",
                format!(
                    "two database nodes map to the same Patroni member '{member}'; give them distinct names"
                ),
            ));
        }
    }
    if nodes.len() < 3 {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_NODES,
            "storage.postgres.ha",
            format!(
                "Patroni needs at least three database nodes (pg-primary plus two pg-replica); this plan has {}",
                nodes.len()
            ),
        ));
    } else if nodes.len().is_multiple_of(2) {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_ETCD_QUORUM,
            "storage.postgres.ha",
            format!(
                "one etcd member runs per database node, so {} nodes give an even quorum; add or remove one database node",
                nodes.len()
            ),
        ));
    }
    if tls_enabled(settings) && config.tls.pki_dir.trim().is_empty() {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_TLS,
            "tls.pki_dir",
            "Patroni and etcd TLS are enabled but [tls].pki_dir is empty; issue the leaves with `pgctl pki` and set the directory",
        ));
    }
    if !tls_enabled(settings) {
        findings.push(ProvisionFinding::warning(
            codes::TLS_DOWNGRADE,
            "storage.patroni",
            "Patroni and etcd run without TLS because storage.postgres.tls = \"require\" and client_cert = \"off\"; production needs verify-ca/verify-full",
        ));
    }
    if settings.postgres.app_password.is_none() {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_SECRET,
            "database.app_password",
            "the Patroni bootstrap creates the runtime login; add a secret:<name> reference",
        ));
    }
    for (field, reference, what) in [
        (
            "storage.patroni.superuser_password",
            &patroni.superuser_password,
            "Patroni's superuser",
        ),
        (
            "storage.patroni.restapi_password",
            &patroni.restapi_password,
            "the Patroni REST API",
        ),
    ] {
        if reference.is_none() {
            findings.push(ProvisionFinding::error(
                codes::PATRONI_SECRET,
                field,
                format!("{what} needs a secret:<name> reference"),
            ));
        }
    }
    if patroni.scope.trim().is_empty() {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_CONFIG,
            "storage.patroni.scope",
            "the DCS scope cannot be empty",
        ));
    }
    if patroni.superuser.trim().is_empty() {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_CONFIG,
            "storage.patroni.superuser",
            "the bootstrap superuser cannot be empty",
        ));
    }
    if patroni.ttl == 0 || patroni.loop_wait == 0 || patroni.retry_timeout == 0 {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_CONFIG,
            "storage.patroni.ttl",
            "ttl, loop_wait and retry_timeout must all be greater than zero",
        ));
    } else if patroni.retry_timeout >= patroni.ttl {
        findings.push(ProvisionFinding::warning(
            codes::PATRONI_CONFIG,
            "storage.patroni.retry_timeout",
            "Patroni expects retry_timeout to be lower than ttl, otherwise a DCS retry can outlive the leader lock",
        ));
    }
    for (field, value) in [
        ("storage.patroni.data_dir", &patroni.data_dir),
        (
            "storage.patroni.patroni_config_dir",
            &patroni.patroni_config_dir,
        ),
        ("storage.patroni.etcd_data_dir", &patroni.etcd_data_dir),
        ("storage.patroni.etcd_config_dir", &patroni.etcd_config_dir),
    ] {
        if value.trim().is_empty() {
            findings.push(ProvisionFinding::error(
                codes::PATRONI_CONFIG,
                field,
                "Patroni needs a non-empty directory",
            ));
        } else if !value.starts_with('/') || value.trim() == "/" {
            findings.push(ProvisionFinding::error(
                codes::PATRONI_CONFIG,
                field,
                format!("'{value}' must be an absolute path below / (never the root itself)"),
            ));
        } else if value.split('/').any(|part| part == "..") {
            findings.push(ProvisionFinding::error(
                codes::PATRONI_CONFIG,
                field,
                format!("'{value}' must not contain a '..' component"),
            ));
        } else if value.chars().any(char::is_whitespace) {
            findings.push(ProvisionFinding::error(
                codes::PATRONI_CONFIG,
                field,
                format!("'{value}' must not contain whitespace"),
            ));
        }
    }
    if patroni.bin_dir.trim().is_empty() {
        findings.push(ProvisionFinding::warning(
            codes::PATRONI_CONFIG,
            "storage.patroni.bin_dir",
            "bin_dir is empty: Patroni must find initdb/pg_ctl on PATH (Arch); Debian/Ubuntu installs them under /usr/lib/postgresql/18/bin",
        ));
    } else if !patroni.bin_dir.starts_with('/') || patroni.bin_dir.chars().any(char::is_whitespace)
    {
        findings.push(ProvisionFinding::error(
            codes::PATRONI_CONFIG,
            "storage.patroni.bin_dir",
            "bin_dir must be an absolute path without whitespace (or empty to use PATH)",
        ));
    }

    let pg_port = topology
        .primary
        .as_ref()
        .map_or(pg_deploy_config::POSTGRES_PORT, |host| host.port);
    let ports = [
        ("storage.patroni.restapi_port", patroni.restapi_port),
        ("storage.patroni.etcd_client_port", patroni.etcd_client_port),
        ("storage.patroni.etcd_peer_port", patroni.etcd_peer_port),
    ];
    for (index, (field, port)) in ports.iter().enumerate() {
        if *port == 0 {
            findings.push(ProvisionFinding::error(
                codes::PORT_RANGE,
                *field,
                "a Patroni/etcd listener cannot be port 0",
            ));
            continue;
        }
        if *port == pg_port {
            findings.push(ProvisionFinding::error(
                codes::PORT_COLLISION,
                *field,
                format!("the Patroni/etcd listener collides with PostgreSQL on :{pg_port}"),
            ));
        }
        if settings.pgbouncer.enabled && *port == settings.pgbouncer.port {
            findings.push(ProvisionFinding::error(
                codes::PORT_COLLISION,
                *field,
                format!(
                    "the Patroni/etcd listener collides with PgBouncer on :{}",
                    settings.pgbouncer.port
                ),
            ));
        }
        for (other_field, other_port) in ports.iter().skip(index + 1) {
            if port == other_port {
                findings.push(ProvisionFinding::error(
                    codes::PORT_COLLISION,
                    *field,
                    format!("{field} and {other_field} cannot both use :{port}"),
                ));
            }
        }
    }
    if settings.redis.enabled {
        let redis_on_db = topology.redis.iter().any(|redis| {
            nodes
                .iter()
                .any(|node| node.id == redis.id || node.private_ip == redis.private_ip)
        });
        if redis_on_db && ports.iter().any(|(_, port)| *port == settings.redis.port) {
            findings.push(ProvisionFinding::error(
                codes::PORT_COLLISION,
                "storage.redis.port",
                "Redis/Valkey shares a database node and collides with a Patroni/etcd listener",
            ));
        }
    }
    if settings.pgbouncer.enabled {
        if settings.pgbouncer.session_alias.trim().is_empty() {
            findings.push(ProvisionFinding::error(
                codes::PATRONI_PGBOUNCER,
                "storage.pgbouncer.session_alias",
                "leader election and migrations need a non-empty session-pooled alias",
            ));
        }
        let colocated = topology
            .pgbouncer
            .iter()
            .filter(|pooler| {
                nodes
                    .iter()
                    .any(|node| node.id == pooler.id || node.private_ip == pooler.private_ip)
            })
            .count();
        if colocated < nodes.len() && settings.pgbouncer.listen_addr.trim().is_empty() {
            findings.push(ProvisionFinding::error(
                codes::PATRONI_PGBOUNCER,
                "storage.pgbouncer.listen_addr",
                format!(
                    "PgBouncer pools 127.0.0.1 on {colocated} of {} database nodes; after a switchover the leader may be elsewhere. Run PgBouncer on every database node or set listen_addr to the VIP/HAProxy address",
                    nodes.len()
                ),
            ));
        }
    }
}

/// Build the PostgreSQL plan in Patroni mode.
///
/// The caller (`plan_postgres`) already put the environment, target, mode and validation findings
/// into `plan`; this function appends the Patroni notes, one host per database node and the
/// fingerprint.
#[must_use]
pub fn plan_patroni_postgres(
    _config: &PgctlConfig,
    settings: &StorageSettings,
    topology: &Topology,
    mode: ProvisionMode,
    mut plan: ProvisionPlan,
) -> ProvisionPlan {
    let nodes = db_nodes(topology);
    let members: Vec<(String, String)> = nodes
        .iter()
        .map(|node| (member_name(&node.id), node.private_ip.clone()))
        .collect();
    let (app_sources, mut findings) = sources(topology, false);
    plan.findings.append(&mut findings);
    let (replication_sources, mut findings) = sources(topology, true);
    plan.findings.append(&mut findings);

    plan.notes.push(format!(
        "Patroni + etcd: {} database node(s), one etcd member each (odd membership for quorum)",
        nodes.len()
    ));
    plan.notes.push(
        "Patroni owns postgresql.conf and pg_hba.conf; the tuning parameters and HBA rules are rendered in patroni.yml"
            .to_owned(),
    );
    plan.notes.push(
        "bootstrap.post_bootstrap creates the owner, runtime and replication roles and the databases once on the initial leader; later password rotations use `pgctl secrets rotate`"
            .to_owned(),
    );
    plan.notes.push(
        "bootstrap.post_bootstrap carries {{secret:<name>}} placeholders; the executor resolves them into a 0700 postgres-owned script (the generated store values are alphanumeric)"
            .to_owned(),
    );
    plan.notes.push(
        "Patroni uses its own data directory by default; to adopt an existing cluster set storage.patroni.data_dir to the old data directory, stop postgresql@18-main first and apply with --mode update"
            .to_owned(),
    );
    plan.notes.push(
        "adopting an existing cluster: the postgres superuser password must match storage.patroni.superuser_password, because Patroni uses it for local and pg_rewind connections"
            .to_owned(),
    );
    plan.notes.push(
        "changing storage.patroni.scope or the database-node set changes the etcd cluster identity; this plan does not perform etcd membership changes, so treat it as a new cluster"
            .to_owned(),
    );
    plan.notes.push(
        "bin_dir defaults to the Debian path /usr/lib/postgresql/18/bin; on Arch set storage.patroni.bin_dir = \"\" so Patroni uses PATH"
            .to_owned(),
    );
    plan.notes.push(
        "the PgBouncer plan still points [databases] at 127.0.0.1; Patroni mode expects PgBouncer on every database node, or an HAProxy/VIP upstream that the pooler targets (the PgBouncer plan does not rewrite it)"
            .to_owned(),
    );
    plan.notes.push(
        "WAL archiving with Patroni: the backup provisioner must inject archive_command through patroni.yml postgresql.parameters (or ALTER SYSTEM), because Patroni owns postgresql.conf"
            .to_owned(),
    );
    plan.notes.push(
        "the firewall plan must allow etcd 2379/2380 between database nodes and Patroni REST 8008 from PgBouncer/HAProxy only"
            .to_owned(),
    );
    plan.notes.push(
        "the journal partition cron is omitted in Patroni mode: a cron on a standby would fail, and the core JournalPartitionWorker owns partition maintenance"
            .to_owned(),
    );
    plan.notes.push(
        "Patroni adds two secret references: storage.patroni.superuser_password (default secret:pg_superuser_password) and storage.patroni.restapi_password (default secret:patroni_restapi_password); add them with `pgctl secrets set` before apply"
            .to_owned(),
    );
    plan.notes.push(
        "issue the Patroni and etcd leaves with both serverAuth and clientAuth (`pgctl pki issue --kind server-client`): etcd authenticates peers and clients with the same internal-CA certificate"
            .to_owned(),
    );
    plan.notes.push(
        "PgBouncer must follow the leader: run it on every database node or point it at a VIP/HAProxy with Patroni REST health checks (chapter 7 §9)"
            .to_owned(),
    );
    plan.notes.push(
        "`pgctl db switchover|failover` wraps patronictl; it is dry-run by default and never prints a password"
            .to_owned(),
    );
    plan.notes.push(
        "applying a changed patroni.yml restarts Patroni on each node in order; on a live cluster this triggers a failover, so apply during a window or switch over first"
            .to_owned(),
    );

    for (index, node) in nodes.iter().enumerate() {
        let Some((member, _)) = members.get(index) else {
            continue;
        };
        let is_last = index + 1 == nodes.len();
        let steps = node_steps(
            settings,
            node,
            member,
            &members,
            &app_sources,
            &replication_sources,
            mode,
            is_last,
        );
        plan.hosts.push(ProvisionHost {
            id: node.id.clone(),
            address: node.address.clone(),
            role: "patroni".to_owned(),
            service: format!("pg-patroni-{}", node.id),
            port: node.port,
            cluster: Some("patroni".to_owned()),
            steps,
        });
    }
    plan.fingerprint = fingerprint_of(&plan);
    plan
}

#[allow(clippy::too_many_arguments)]
fn node_steps(
    settings: &StorageSettings,
    node: &HostRef,
    member: &str,
    members: &[(String, String)],
    app_sources: &[String],
    replication_sources: &[String],
    mode: ProvisionMode,
    is_last: bool,
) -> Vec<ProvisionStep> {
    let tls = tls_enabled(settings);
    let mut steps = vec![
        probe_step(
            "probe-memory",
            "read the host RAM so the apply phase can size shared_buffers when ram_gb is unset",
            "awk '/^MemTotal:/ { printf \"%d\\n\", $2 / 1048576 }' /proc/meminfo",
        ),
        probe_step(
            "probe-pg-bin",
            "detect the PostgreSQL 18 bin directory (Debian/Ubuntu and Arch differ)",
            "pg_config --bindir 2>/dev/null || true",
        ),
        probe_step(
            "probe-io-uring",
            "detect io_uring support (kernel >= 5.6 and liburing present)",
            "test -e /proc/sys/kernel/io_uring_disabled && printf 'worker\\n' || (ldconfig -p 2>/dev/null | grep -q liburing && printf 'io_uring\\n' || printf 'worker\\n')",
        ),
    ];
    if settings.postgres.io_method == IoMethod::IoUring {
        steps.push(verify_step(
            "verify-io-uring-available",
            "the kernel exposes io_uring before Patroni starts PostgreSQL",
            "test -e /proc/sys/kernel/io_uring_disabled && exit 1 || ldconfig -p | grep -q liburing",
            VerifyExpect::ExitZero,
        ));
    }
    if mode == ProvisionMode::Fresh && settings.postgres.source == PgSource::Pgdg {
        steps.push(script_step(
            "pgdg-repository",
            "configure the PGDG apt repository (pinned PostgreSQL 18)",
            StepKind::Repository,
            true,
            super::postgres::pgdg_repository_script(),
            RestartPolicy::None,
            Vec::new(),
        ));
    }
    let (common_debian, common_arch) = super::postgres::postgres_common_packages();
    steps.push(packages_step(
        "install-postgresql-common",
        "install postgresql-common so the implicit main cluster can be disabled",
        common_debian,
        common_arch,
    ));
    steps.push(script_step(
        "disable-main-cluster",
        "disable Debian's initdb-without-checksums main cluster (Patroni owns the data directory)",
        StepKind::Cluster,
        true,
        super::postgres::disable_main_cluster_script(),
        RestartPolicy::None,
        Vec::new(),
    ));
    steps.push(packages_step(
        "install-postgresql-patroni-etcd",
        "install PostgreSQL 18, Patroni and etcd (python3-psycopg2 is Patroni's driver)",
        &[
            "postgresql-18",
            "postgresql-client-18",
            "postgresql-contrib-18",
            "patroni",
            "etcd-server",
            "etcd-client",
            "python3-psycopg2",
            "liburing2",
        ],
        &[
            "postgresql",
            "patroni",
            "etcd",
            "python-psycopg2",
            "liburing",
        ],
    ));
    if tls {
        steps.push(script_step(
            "verify-tls-material",
            format!(
                "verify the internal-CA material under {} and {}",
                settings.patroni.tls_dir(),
                settings.patroni.etcd_tls_dir()
            ),
            StepKind::TlsMaterial,
            true,
            tls_material_script(settings),
            RestartPolicy::Reload,
            Vec::new(),
        ));
    }
    steps.push(script_step(
        "create-directories",
        "create the Patroni data, etcd and log directories",
        StepKind::Cluster,
        true,
        create_directories_script(settings),
        RestartPolicy::None,
        Vec::new(),
    ));

    let etcd = etcd_conf(settings, node, member, members, mode);
    steps.push(file_step(
        "etcd-config",
        format!("write {}", settings.patroni.etcd_yml()),
        StepKind::ConfigFile,
        settings.patroni.etcd_yml(),
        0o640,
        "root",
        "etcd",
        etcd.clone(),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));
    let etcd_unit = etcd_unit(
        &settings.patroni.etcd_data_dir,
        &settings.patroni.etcd_yml(),
    );
    steps.push(file_step(
        "etcd-unit",
        "write the pg-etcd systemd unit",
        StepKind::Unit,
        "/etc/systemd/system/pg-etcd.service",
        0o644,
        "root",
        "root",
        etcd_unit.clone(),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));

    let (bootstrap, bootstrap_secrets) = post_bootstrap_script(&settings.postgres, node.port);
    steps.push(file_step(
        "post-bootstrap",
        format!(
            "write {} (roles and databases, run once by Patroni)",
            settings.patroni.post_bootstrap_script()
        ),
        StepKind::ConfigFile,
        settings.patroni.post_bootstrap_script(),
        0o700,
        "postgres",
        "postgres",
        bootstrap,
        RestartPolicy::None,
        bootstrap_secrets,
    ));

    let patroni = patroni_yml(
        settings,
        node,
        member,
        members,
        app_sources,
        replication_sources,
    );
    let patroni_unit = patroni_unit(&settings.patroni.data_dir, &settings.patroni.patroni_yml());
    steps.push(file_step(
        "patroni-config",
        format!("write {}", settings.patroni.patroni_yml()),
        StepKind::ConfigFile,
        settings.patroni.patroni_yml(),
        0o640,
        "postgres",
        "postgres",
        patroni.clone(),
        RestartPolicy::RestartIfChanged,
        patroni_secrets(settings),
    ));
    steps.push(file_step(
        "patroni-unit",
        "write the patroni systemd unit",
        StepKind::Unit,
        "/etc/systemd/system/patroni.service",
        0o644,
        "root",
        "root",
        patroni_unit.clone(),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));
    steps.push(script_step(
        "apply-etcd",
        "converge etcd and verify the unit is active",
        StepKind::Service,
        true,
        apply_etcd_script(&etcd, &etcd_unit),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));
    steps.push(script_step(
        "apply-patroni",
        if is_last {
            "converge Patroni on every node, then wait for the leader"
        } else {
            "converge Patroni and verify the unit is active"
        },
        StepKind::Service,
        true,
        apply_patroni_script(settings, is_last, &patroni, &patroni_unit),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));

    if is_last {
        steps.push(verify_step(
            "verify-etcd-health",
            "every etcd member reports healthy",
            etcd_health_command(settings),
            VerifyExpect::ExitZero,
        ));
        steps.push(verify_step(
            "verify-patroni-leader",
            "Patroni reports exactly one leader",
            patronictl_leader_count_command(settings),
            VerifyExpect::Equals {
                value: "1".to_owned(),
            },
        ));
        steps.push(verify_step(
            "verify-pg-isready",
            format!("PostgreSQL on :{} accepts connections", node.port),
            format!("pg_isready -h 127.0.0.1 -p {}", node.port),
            VerifyExpect::ExitZero,
        ));
    } else {
        steps.push(verify_step(
            "verify-services",
            "etcd and Patroni are active",
            "systemctl is-active --quiet pg-etcd && systemctl is-active --quiet patroni",
            VerifyExpect::ExitZero,
        ));
    }
    steps
}

fn sources(topology: &Topology, replication: bool) -> (Vec<String>, Vec<ProvisionFinding>) {
    let mut addresses = BTreeSet::new();
    let mut findings = Vec::new();
    let mut refs: Vec<&HostRef> = Vec::new();
    if replication {
        refs.extend(topology.replicas.iter());
        refs.extend(topology.backup.iter());
    } else {
        if let Some(primary) = &topology.primary {
            refs.push(primary);
        }
        refs.extend(topology.replicas.iter());
        refs.extend(topology.core.iter());
        refs.extend(topology.pgbouncer.iter());
        refs.extend(topology.backup.iter());
        if let Some(audit) = &topology.audit {
            refs.push(audit);
        }
        if let Some(log) = &topology.log {
            refs.push(log);
        }
    }
    for host in refs {
        if super::settings::parse_address(&host.private_ip).is_some() {
            addresses.insert(host.private_ip.clone());
        } else {
            findings.push(ProvisionFinding::error(
                codes::INVALID_ADDRESS,
                "hosts[].private_ip",
                format!(
                    "'{}' is not an IPv4/IPv6 literal required by the patroni.yml pg_hba rules",
                    host.private_ip
                ),
            ));
        }
    }
    (addresses.into_iter().collect(), findings)
}

fn yaml_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `host:port`, bracketing an IPv6 literal (`[::1]:5432`).
fn host_port(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn patroni_secrets(settings: &StorageSettings) -> Vec<String> {
    let mut names = Vec::new();
    for (reference, fallback) in [
        (
            &settings.patroni.superuser_password,
            "pg_superuser_password",
        ),
        (
            &settings.postgres.replication_password,
            "pg_replication_password",
        ),
        (
            &settings.patroni.restapi_password,
            "patroni_restapi_password",
        ),
    ] {
        let name = secret_name(reference).unwrap_or_else(|| fallback.to_owned());
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// `etcd.conf.yml` for one member.
#[must_use]
pub fn etcd_conf(
    settings: &StorageSettings,
    node: &HostRef,
    member: &str,
    members: &[(String, String)],
    mode: ProvisionMode,
) -> String {
    let patroni = &settings.patroni;
    let tls = tls_enabled(settings);
    let scheme = if tls { "https" } else { "http" };
    let ip = &node.private_ip;
    let client = format!("{scheme}://{}", host_port(ip, patroni.etcd_client_port));
    let loopback = format!(
        "{scheme}://{}",
        host_port("127.0.0.1", patroni.etcd_client_port)
    );
    let client_urls = if ip == "127.0.0.1" || ip == "::1" {
        loopback
    } else {
        format!("{loopback},{client}")
    };
    let peer = format!("{scheme}://{}", host_port(ip, patroni.etcd_peer_port));
    let initial = members
        .iter()
        .map(|(name, address)| {
            format!(
                "{name}={scheme}://{}",
                host_port(address, patroni.etcd_peer_port)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let mut text = managed_header("etcd");
    text.push_str(&format!(
        "name: {}\ndata-dir: {}\n",
        yaml_string(member),
        yaml_string(&patroni.etcd_data_dir)
    ));
    text.push_str(&format!(
        "listen-client-urls: {}\nadvertise-client-urls: {}\n",
        yaml_string(&client_urls),
        yaml_string(&client)
    ));
    text.push_str(&format!(
        "listen-peer-urls: {}\ninitial-advertise-peer-urls: {}\n",
        yaml_string(&peer),
        yaml_string(&peer)
    ));
    text.push_str(&format!("initial-cluster: {}\n", yaml_string(&initial)));
    text.push_str(&format!(
        "initial-cluster-token: {}\n",
        yaml_string(&format!("{}-etcd", scope_token(&patroni.scope)))
    ));
    text.push_str(&format!(
        "initial-cluster-state: {}\n",
        yaml_string(match mode {
            ProvisionMode::Fresh => "new",
            ProvisionMode::Update => "existing",
        })
    ));
    if tls {
        let tls_dir = patroni.etcd_tls_dir();
        for section in ["client-transport-security", "peer-transport-security"] {
            text.push_str(&format!(
                "{section}:\n  cert-file: {}\n  key-file: {}\n  trusted-ca-file: {}\n  client-cert-auth: true\n",
                yaml_string(&format!("{tls_dir}/server.crt")),
                yaml_string(&format!("{tls_dir}/server.key")),
                yaml_string(&format!("{tls_dir}/ca.crt"))
            ));
        }
    }
    text.push_str("logger: \"zap\"\nlog-level: \"info\"\n");
    text
}

/// `patroni.yml` for one member.
#[must_use]
pub fn patroni_yml(
    settings: &StorageSettings,
    node: &HostRef,
    member: &str,
    members: &[(String, String)],
    app_sources: &[String],
    replication_sources: &[String],
) -> String {
    let postgres = &settings.postgres;
    let patroni = &settings.patroni;
    let tls = tls_enabled(settings);
    let ip = &node.private_ip;
    let port = node.port;
    let tls_dir = patroni.tls_dir();
    let superuser_secret = secret_name(&patroni.superuser_password)
        .unwrap_or_else(|| "pg_superuser_password".to_owned());
    let replication_secret = secret_name(&postgres.replication_password)
        .unwrap_or_else(|| "pg_replication_password".to_owned());
    let restapi_secret = secret_name(&patroni.restapi_password)
        .unwrap_or_else(|| "patroni_restapi_password".to_owned());

    let mut text = managed_header("patroni");
    text.push_str(&format!(
        "scope: {}\nnamespace: {}\nname: {}\n\n",
        yaml_string(&patroni.scope),
        yaml_string(&patroni.namespace),
        yaml_string(member)
    ));
    text.push_str("restapi:\n");
    text.push_str(&format!(
        "  listen: {}\n  connect_address: {}\n",
        yaml_string(&host_port(ip, patroni.restapi_port)),
        yaml_string(&host_port(ip, patroni.restapi_port))
    ));
    if tls {
        text.push_str(&format!(
            "  protocol: https\n  certfile: {}\n  keyfile: {}\n  cacert: {}\n  verify_client: optional\n",
            yaml_string(&format!("{tls_dir}/server.crt")),
            yaml_string(&format!("{tls_dir}/server.key")),
            yaml_string(&format!("{tls_dir}/ca.crt"))
        ));
    } else {
        text.push_str("  protocol: http\n");
    }
    text.push_str(&format!(
        "  authentication:\n    username: patroni\n    password: {}\n\n",
        secret_placeholder(&restapi_secret)
    ));

    text.push_str("etcd3:\n");
    let hosts = members
        .iter()
        .map(|(_, address)| host_port(address, patroni.etcd_client_port))
        .collect::<Vec<_>>()
        .join(",");
    text.push_str(&format!("  hosts: {}\n", yaml_string(&hosts)));
    if tls {
        text.push_str(&format!(
            "  protocol: https\n  cacert: {}\n  certfile: {}\n  keyfile: {}\n",
            yaml_string(&format!("{tls_dir}/ca.crt")),
            yaml_string(&format!("{tls_dir}/server.crt")),
            yaml_string(&format!("{tls_dir}/server.key"))
        ));
    } else {
        text.push_str("  protocol: http\n");
    }
    text.push('\n');

    text.push_str("bootstrap:\n  dcs:\n");
    text.push_str(&format!(
        "    ttl: {}\n    loop_wait: {}\n    retry_timeout: {}\n    maximum_lag_on_failover: {}\n",
        patroni.ttl, patroni.loop_wait, patroni.retry_timeout, patroni.maximum_lag_on_failover
    ));
    text.push_str(&format!(
        "    synchronous_mode: {}\n    synchronous_mode_strict: false\n",
        patroni.synchronous_mode(postgres)
    ));
    text.push_str("    postgresql:\n");
    text.push_str(&format!(
        "      use_pg_rewind: {}\n      use_slots: true\n",
        patroni.use_pg_rewind
    ));
    text.push_str("  initdb:\n    - encoding: UTF8\n    - data-checksums\n");
    text.push_str(&format!(
        "  post_bootstrap: {}\n\n",
        yaml_string(&patroni.post_bootstrap_script())
    ));

    text.push_str("postgresql:\n");
    text.push_str(&format!(
        "  listen: {}\n  connect_address: {}\n",
        yaml_string(&host_port(ip, port)),
        yaml_string(&host_port(ip, port))
    ));
    text.push_str(&format!("  data_dir: {}\n", yaml_string(&patroni.data_dir)));
    if !patroni.bin_dir.trim().is_empty() {
        text.push_str(&format!("  bin_dir: {}\n", yaml_string(&patroni.bin_dir)));
    }
    text.push_str("  pgpass: \"/var/lib/postgresql/.pgpass\"\n");
    text.push_str("  authentication:\n    superuser:\n");
    text.push_str(&format!(
        "      username: {}\n      password: {}\n",
        yaml_string(&patroni.superuser),
        secret_placeholder(&superuser_secret)
    ));
    text.push_str("    replication:\n");
    text.push_str(&format!(
        "      username: {}\n      password: {}\n",
        yaml_string(&postgres.roles.replication),
        secret_placeholder(&replication_secret)
    ));
    text.push_str("  parameters:\n");
    for (key, value) in patroni_parameters(settings) {
        text.push_str(&format!("    {key}: {value}\n"));
    }
    text.push_str("  pg_hba:\n");
    let hba = pg_hba(
        postgres,
        app_sources,
        replication_sources,
        settings.pgbouncer.enabled,
    );
    for line in hba.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut entry = trimmed.to_owned();
        if !tls {
            // Coexistence mode (tls = "require", client_cert = "off"): no hostssl rules and no
            // client-certificate suffix, otherwise every remote connection would be rejected.
            entry = entry.replace("hostssl", "host");
            if let Some(position) = entry.find(" clientcert=") {
                entry.truncate(position);
            }
        }
        text.push_str(&format!("    - {}\n", yaml_string(&entry)));
    }
    text.push_str("  create_replica_methods:\n    - basebackup\n");
    text.push_str(
        "\ntags:\n  nofailover: false\n  noloadbalance: false\n  clonefrom: false\n  nosync: false\n",
    );
    text
}

fn patroni_parameters(settings: &StorageSettings) -> Vec<(&'static str, String)> {
    let postgres = &settings.postgres;
    let memory = postgres.memory();
    let mut values = vec![
        ("max_connections", postgres.max_connections.to_string()),
        ("shared_buffers", yaml_string(&memory.shared_buffers)),
        (
            "effective_cache_size",
            yaml_string(&memory.effective_cache_size),
        ),
        (
            "work_mem",
            yaml_string(&format!("{}MB", postgres.work_mem_mb)),
        ),
        (
            "maintenance_work_mem",
            yaml_string(&memory.maintenance_work_mem),
        ),
        ("io_method", yaml_string(postgres.io_method.rendered())),
        (
            "synchronous_commit",
            yaml_string(postgres.synchronous_commit.as_str()),
        ),
        ("wal_level", yaml_string("replica")),
        (
            "wal_compression",
            yaml_string(if postgres.wal_compression {
                "lz4"
            } else {
                "off"
            }),
        ),
        ("max_wal_senders", postgres.max_wal_senders.to_string()),
        (
            "max_replication_slots",
            postgres.max_replication_slots.to_string(),
        ),
        (
            "max_slot_wal_keep_size",
            yaml_string(&postgres.max_slot_wal_keep_size),
        ),
        ("max_wal_size", yaml_string(&postgres.max_wal_size())),
        ("min_wal_size", yaml_string(&postgres.min_wal_size())),
        (
            "checkpoint_timeout",
            yaml_string(postgres.checkpoint_timeout()),
        ),
        (
            "multixact_offset_buffers",
            postgres.multixact_offset_buffers().to_string(),
        ),
        (
            "multixact_member_buffers",
            postgres.multixact_member_buffers().to_string(),
        ),
        ("checkpoint_completion_target", "0.9".to_owned()),
        ("random_page_cost", "1.1".to_owned()),
        ("track_io_timing", yaml_string("on")),
        ("track_activity_query_size", "4096".to_owned()),
        ("idle_in_transaction_session_timeout", yaml_string("60s")),
        (
            "log_min_duration_statement",
            postgres.log_min_duration_ms.to_string(),
        ),
        ("log_lock_waits", yaml_string("on")),
        ("timezone", yaml_string("UTC")),
        ("log_timezone", yaml_string("UTC")),
        ("unix_socket_directories", yaml_string("/run/postgresql")),
        ("password_encryption", yaml_string("scram-sha-256")),
    ];
    if settings.patroni.use_pg_rewind {
        values.push(("wal_log_hints", yaml_string("on")));
    }
    if postgres.pg_stat_statements {
        values.push((
            "shared_preload_libraries",
            yaml_string("pg_stat_statements"),
        ));
    }
    if postgres.hot_standby_feedback {
        values.push(("hot_standby_feedback", yaml_string("on")));
    }
    if tls_enabled(settings) {
        let tls_dir = settings.patroni.tls_dir();
        values.push(("ssl", yaml_string("on")));
        values.push((
            "ssl_cert_file",
            yaml_string(&format!("{tls_dir}/server.crt")),
        ));
        values.push((
            "ssl_key_file",
            yaml_string(&format!("{tls_dir}/server.key")),
        ));
        values.push(("ssl_ca_file", yaml_string(&format!("{tls_dir}/ca.crt"))));
        values.push(("ssl_crl_file", yaml_string(&format!("{tls_dir}/crl.pem"))));
        values.push(("ssl_min_protocol_version", yaml_string("TLSv1.2")));
    }
    values
}

/// The `pg-etcd` unit (systemd sandboxing matches the other pgctl units).
#[must_use]
pub fn etcd_unit(etcd_data_dir: &str, config_path: &str) -> String {
    format!(
        "{}[Unit]\nDescription=etcd for Patroni (pgctl-managed)\nDocumentation=https://etcd.io/docs/\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nType=simple\nUser=etcd\nGroup=etcd\nExecStart=/usr/bin/etcd --config-file {config_path}\nRestart=on-failure\nRestartSec=2\nLimitNOFILE=65536\nNoNewPrivileges=true\nPrivateTmp=true\nProtectSystem=strict\nProtectHome=true\nReadWritePaths={etcd_data_dir}\n\n[Install]\nWantedBy=multi-user.target\n",
        managed_header("etcd")
    )
}

/// The `patroni` unit (systemd sandboxing matches the other pgctl units).
#[must_use]
pub fn patroni_unit(data_dir: &str, config_path: &str) -> String {
    let mut paths = vec![
        "/var/lib/postgresql".to_owned(),
        data_dir.to_owned(),
        "/var/run/postgresql".to_owned(),
        "/var/log/patroni".to_owned(),
    ];
    paths.sort();
    paths.dedup();
    let read_write = paths.join(" ");
    format!(
        "{}[Unit]\nDescription=Patroni PostgreSQL HA (pgctl-managed)\nDocumentation=https://patroni.readthedocs.io/\nAfter=network-online.target pg-etcd.service\nWants=network-online.target\n\n[Service]\nType=simple\nUser=postgres\nGroup=postgres\nExecStart=/usr/bin/patroni {config_path}\nExecReload=/bin/kill -HUP $MAINPID\nKillSignal=SIGINT\nTimeoutStopSec=60s\nRestart=on-failure\nRestartSec=5\nLimitNOFILE=65536\nNoNewPrivileges=true\nPrivateTmp=true\nProtectSystem=strict\nProtectHome=true\nReadWritePaths={read_write}\nRuntimeDirectory=postgresql\nRuntimeDirectoryMode=2775\n\n[Install]\nWantedBy=multi-user.target\n",
        managed_header("patroni")
    )
}

fn create_directories_script(settings: &StorageSettings) -> String {
    let patroni = &settings.patroni;
    format!(
        "set -eu
install -d -m 0755 /var/lib/postgresql
install -d -m 0755 /var/lib/postgresql/{POSTGRES_MAJOR}
install -d -m 0700 -o postgres -g postgres {data}
install -d -m 0750 -o postgres -g postgres {config}
install -d -m 0750 -o postgres -g postgres /var/log/patroni
install -d -m 0755 -o postgres -g postgres /run/postgresql
install -d -m 0750 -o etcd -g etcd {etcd_data}
install -d -m 0755 {etcd_config}",
        data = shell_quote(&patroni.data_dir),
        config = shell_quote(&patroni.patroni_config_dir),
        etcd_data = shell_quote(&patroni.etcd_data_dir),
        etcd_config = shell_quote(&patroni.etcd_config_dir)
    )
}

fn tls_material_script(settings: &StorageSettings) -> String {
    let patroni_dir = shell_quote(&settings.patroni.tls_dir());
    let etcd_dir = shell_quote(&settings.patroni.etcd_tls_dir());
    format!(
        "set -eu
install -d -m 0750 -o postgres -g postgres {patroni_dir}
install -d -m 0750 -o etcd -g etcd {etcd_dir}
for f in server.crt server.key ca.crt crl.pem; do
  for d in {patroni_dir} {etcd_dir}; do
    if [ ! -s \"$d/$f\" ]; then echo \"missing $d/$f: issue the Patroni/etcd leaves with 'pgctl pki' (D4-T02)\" >&2; exit 1; fi
  done
done
chown postgres:postgres {patroni_dir}/server.crt {patroni_dir}/server.key {patroni_dir}/ca.crt {patroni_dir}/crl.pem
chmod 0600 {patroni_dir}/server.key
chmod 0644 {patroni_dir}/server.crt {patroni_dir}/ca.crt {patroni_dir}/crl.pem
chown etcd:etcd {etcd_dir}/server.crt {etcd_dir}/server.key {etcd_dir}/ca.crt {etcd_dir}/crl.pem
chmod 0600 {etcd_dir}/server.key
chmod 0644 {etcd_dir}/server.crt {etcd_dir}/ca.crt {etcd_dir}/crl.pem"
    )
}

/// The one-shot `bootstrap.post_bootstrap` script.
///
/// Patroni runs it on the node that bootstraps the cluster, as the `postgres` user. The role and
/// database SQL is the same idempotent script the plain PostgreSQL plan runs; secrets stay
/// `{{secret:<name>}}` placeholders until the executor writes the file (0700, `postgres`).
#[must_use]
pub fn post_bootstrap_script(postgres: &PostgresSettings, port: u16) -> (String, Vec<String>) {
    let (sql, secrets) = super::render::postgres_bootstrap_sql(postgres, &[]);
    let mut text = String::from("#!/bin/bash\n");
    text.push_str(&managed_header("patroni-post-bootstrap"));
    text.push_str(&format!(
        "set -euo pipefail\npsql -X -h /run/postgresql -v ON_ERROR_STOP=1 -p {port} -d postgres <<'PGCTL_SQL'\n"
    ));
    for name in &secrets {
        text.push_str(&format!("\\set {name} '{}'\n", secret_placeholder(name)));
        // Login roles store the deterministic SCRAM verifier shared with the PgBouncer userlist.
        text.push_str(&format!("\\set {name}_scram '{{{{scram:{name}}}}}'\n"));
    }
    text.push_str(&sql);
    text.push_str("PGCTL_SQL\n");
    (text, secrets)
}

fn apply_etcd_script(etcd: &str, etcd_unit: &str) -> String {
    let mut script = String::from("set -eu\n");
    for (label, content) in [("etcd.conf.yml", etcd), ("pg-etcd.service", etcd_unit)] {
        script.push_str(&format!(
            "# {label} sha256: {}\n",
            super::steps::sha256_hex(content.as_bytes())
        ));
    }
    script.push_str(
        "systemctl daemon-reload
systemctl disable --now etcd.service >/dev/null 2>&1 || true
systemctl enable pg-etcd >/dev/null 2>&1 || true
if systemctl is-active --quiet pg-etcd; then systemctl restart pg-etcd; else systemctl start pg-etcd; fi
systemctl is-active --quiet pg-etcd
",
    );
    script
}

fn apply_patroni_script(
    settings: &StorageSettings,
    is_last: bool,
    patroni: &str,
    patroni_unit: &str,
) -> String {
    let cfg = shell_quote(&settings.patroni.patroni_yml());
    let mut script = String::from("set -eu\n");
    for (label, content) in [("patroni.yml", patroni), ("patroni.service", patroni_unit)] {
        script.push_str(&format!(
            "# {label} sha256: {}\n",
            super::steps::sha256_hex(content.as_bytes())
        ));
    }
    script.push_str(
        "systemctl daemon-reload
systemctl enable patroni >/dev/null 2>&1 || true
if systemctl is-active --quiet patroni; then systemctl restart patroni; else systemctl start patroni; fi
",
    );
    if is_last {
        const LEADER: &str = r#"runuser -u postgres -- patronictl -c __CFG__ list -f tsv 2>/dev/null | awk -F'\t' 'NR==1 {for (i=1;i<=NF;i++){gsub(/^[ \t]+|[ \t]+$/,"",$i); col[$i]=i}; if (col["Member"]!=""){next}; col["Member"]=2; col["Role"]=4; col["State"]=5} $col["Role"]=="Leader" {print $col["Member"]}'"#;
        let leader = LEADER.replace("__CFG__", &cfg);
        script.push_str("for i in $(seq 1 90); do\n");
        script.push_str(&format!("  leader=\"$({leader} || true)\"\n"));
        script.push_str("  if [ -n \"$leader\" ]; then echo \"leader: $leader\"; exit 0; fi\n");
        script.push_str("  sleep 2\n");
        script.push_str("done\n");
        script.push_str("echo 'Patroni did not elect a leader within 180s' >&2\nexit 1\n");
    } else {
        script.push_str("systemctl is-active --quiet patroni\n");
    }
    script
}

/// etcd health probe used by the plan and by `pgctl db`.
#[must_use]
pub fn etcd_health_command(settings: &StorageSettings) -> String {
    let patroni = &settings.patroni;
    let port = patroni.etcd_client_port;
    if tls_enabled(settings) {
        let tls_dir = patroni.etcd_tls_dir();
        format!(
            "ETCDCTL_API=3 etcdctl --endpoints=https://127.0.0.1:{port} --cacert={tls_dir}/ca.crt --cert={tls_dir}/server.crt --key={tls_dir}/server.key endpoint health --cluster"
        )
    } else {
        format!(
            "ETCDCTL_API=3 etcdctl --endpoints=http://127.0.0.1:{port} endpoint health --cluster"
        )
    }
}

fn patronictl_leader_count_command(settings: &StorageSettings) -> String {
    format!(
        "runuser -u postgres -- patronictl -c {} list | grep -c '| Leader'",
        shell_quote(&settings.patroni.patroni_yml())
    )
}

/// The argv (after the program name) `pgctl db` renders for a `patronictl` action.
///
/// A switchover names the leader explicitly (`<current>` is discovered from `patronictl list`
/// at execute time); a failover lets Patroni infer the failed leader from the DCS.
#[must_use]
pub fn patronictl_argv(action: PatroniAction, config_path: &str, candidate: &str) -> Vec<String> {
    let mut argv = vec![
        "-c".to_owned(),
        config_path.to_owned(),
        action.patronictl().to_owned(),
    ];
    if action == PatroniAction::Switchover {
        argv.push("--leader".to_owned());
        argv.push("<current>".to_owned());
    }
    argv.push("--candidate".to_owned());
    argv.push(candidate.to_owned());
    argv.push("--force".to_owned());
    argv
}

/// The exact command `pgctl db` prints in dry-run mode.
#[must_use]
pub fn patronictl_command(action: PatroniAction, config_path: &str, candidate: &str) -> String {
    if action == PatroniAction::Switchover {
        format!(
            "runuser -u postgres -- patronictl -c {} switchover --leader '<current>' --candidate {} --force",
            shell_quote(config_path),
            shell_quote(candidate)
        )
    } else {
        format!(
            "runuser -u postgres -- patronictl -c {} failover --candidate {} --force",
            shell_quote(config_path),
            shell_quote(candidate)
        )
    }
}

/// The remote script `pgctl db --execute` runs.
///
/// It verifies that the candidate is a running (or streaming) member. A switchover additionally
/// requires a leader, no stopped/down members and a candidate other than the current leader; a
/// failover tolerates a missing or failed leader because that is the condition it repairs. Only
/// then does it run `patronictl` and print the resulting leader. It contains no password:
/// authentication stays in `patroni.yml`.
#[must_use]
pub fn patronictl_script(action: PatroniAction, config_path: &str, candidate: &str) -> String {
    let mut script = String::from("set -euo pipefail\n");
    script.push_str(&format!("cfg={}\n", shell_quote(config_path)));
    script.push_str(&format!("candidate={}\n", shell_quote(candidate)));
    script.push_str(&format!("action={}\n", shell_quote(action.patronictl())));
    script.push_str(
        r#"list() { runuser -u postgres -- patronictl -c "$cfg" list -f tsv; }
members="$(list)"
leader="$(printf '%s\n' "$members" | awk -F'\t' 'NR==1 {for (i=1;i<=NF;i++){gsub(/^[ \t]+|[ \t]+$/,"",$i); col[$i]=i}; if (col["Member"]!=""){next}; col["Member"]=2; col["Role"]=4; col["State"]=5} $col["Role"]=="Leader" {print $col["Member"]}')"
candidate_state="$(printf '%s\n' "$members" | awk -F'\t' -v candidate="$candidate" 'NR==1 {for (i=1;i<=NF;i++){gsub(/^[ \t]+|[ \t]+$/,"",$i); col[$i]=i}; if (col["Member"]!=""){next}; col["Member"]=2; col["Role"]=4; col["State"]=5} $col["Member"]==candidate {print $col["State"]}')"
if [ -z "$candidate_state" ]; then
  echo "candidate '$candidate' is not a Patroni member" >&2
  exit 1
fi
case "$candidate_state" in
  running|streaming) ;;
  *)
    echo "candidate '$candidate' is '$candidate_state', not a running or streaming member" >&2
    exit 1
    ;;
esac
if [ -n "$leader" ] && [ "$leader" = "$candidate" ]; then
  echo "candidate '$candidate' is the current leader; choose another member" >&2
  exit 1
fi
if [ "$action" = "switchover" ]; then
  if [ -z "$leader" ]; then
    echo 'no Patroni leader: the cluster is not healthy' >&2
    exit 1
  fi
  if printf '%s\n' "$members" | awk -F'\t' 'NR==1 {for (i=1;i<=NF;i++){gsub(/^[ \t]+|[ \t]+$/,"",$i); col[$i]=i}; if (col["Member"]!=""){next}; col["Member"]=2; col["Role"]=4; col["State"]=5} $col["State"]=="stopped" || $col["State"]=="down" {bad=1} END {exit bad?1:0}'; then
    :
  else
    echo 'the Patroni cluster has stopped or down members' >&2
    exit 1
  fi
  runuser -u postgres -- patronictl -c "$cfg" switchover --leader "$leader" --candidate "$candidate" --force
else
  if [ -n "$leader" ]; then
    runuser -u postgres -- patronictl -c "$cfg" failover --leader "$leader" --candidate "$candidate" --force
  else
    runuser -u postgres -- patronictl -c "$cfg" failover --candidate "$candidate" --force
  fi
fi
after=""
new_leader=""
for i in $(seq 1 30); do
  after="$(list)"
  new_leader="$(printf '%s\n' "$after" | awk -F'\t' 'NR==1 {for (i=1;i<=NF;i++){gsub(/^[ \t]+|[ \t]+$/,"",$i); col[$i]=i}; if (col["Member"]!=""){next}; col["Member"]=2; col["Role"]=4; col["State"]=5} $col["Role"]=="Leader" {print $col["Member"]}')"
  if [ -n "$new_leader" ]; then break; fi
  sleep 1
done
if [ -z "$new_leader" ]; then
  echo 'the action finished but no leader is reported' >&2
  exit 1
fi
echo "leader: $new_leader"
printf '%s\n' "$after"
"#,
    );
    script
}

#[cfg(test)]
mod tests {
    use super::super::model::ProvisionTarget;
    use super::*;
    use pg_deploy_config::{DatabaseMode, Environment, Host, PgctlConfig, Role};

    fn host(name: &str, address: &str, roles: &[Role]) -> Host {
        Host {
            name: name.to_owned(),
            address: address.to_owned(),
            private_ip: address.to_owned(),
            roles: roles.to_vec(),
            ..Host::default()
        }
    }

    fn config(nodes: usize) -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Test);
        config.database.mode = DatabaseMode::Managed;
        config.database.host = Some("10.0.0.21".to_owned());
        config.database.name = "payment_gateway_prod".to_owned();
        config.database.owner_password = Some("secret:pg_db_password".to_owned());
        config.database.app_password = Some("secret:pg_app_password".to_owned());
        config.database.replication_password = Some("secret:pg_replication_password".to_owned());
        config.database.pgbouncer = true;
        config.database.tls = true;
        config.tls.pki_dir = "/etc/pg/pki".to_owned();
        config.hosts.push(host(
            "db-1",
            "10.0.0.21",
            &[Role::PgPrimary, Role::Pgbouncer],
        ));
        for index in 2..=nodes {
            config.hosts.push(host(
                &format!("db-{index}"),
                &format!("10.0.0.{}", 20 + index),
                &[Role::PgReplica],
            ));
        }
        config
            .hosts
            .push(host("core-1", "10.0.0.11", &[Role::Core]));
        config
            .hosts
            .push(host("backup-1", "10.0.0.50", &[Role::Backup]));
        config
    }

    fn overrides(ha: super::super::settings::HaMode) -> super::super::settings::StorageOverrides {
        let mut overrides = super::super::settings::StorageOverrides::default();
        overrides.postgres.ha = Some(ha);
        overrides.pgbouncer.listen_addr = Some("10.0.0.21".to_owned());
        overrides
    }

    fn plan_for(nodes: usize, ha: super::super::settings::HaMode) -> ProvisionPlan {
        let config = config(nodes);
        let storage_overrides = overrides(ha);
        super::super::plan_storage(
            &config,
            &storage_overrides,
            ProvisionTarget::Postgres,
            ProvisionMode::Update,
        )
    }

    fn file_content<'a>(plan: &'a ProvisionPlan, host: usize, id: &str) -> &'a str {
        plan.hosts
            .get(host)
            .and_then(|host| host.steps.iter().find(|step| step.id == id))
            .and_then(|step| match &step.apply {
                super::super::model::StepApply::WriteFile(file) => Some(file.content.as_str()),
                _ => None,
            })
            .unwrap_or_default()
    }

    #[test]
    fn a_three_node_patroni_plan_renders_the_golden_files() {
        let plan = plan_for(3, super::super::settings::HaMode::Patroni);
        assert_eq!(plan.error_count(), 0, "{:?}", plan.findings);
        assert_eq!(plan.hosts.len(), 3);
        assert_eq!(plan.hosts[0].role, "patroni");
        assert_eq!(plan.hosts[0].cluster.as_deref(), Some("patroni"));
        let ids: Vec<&str> = plan.hosts[0]
            .steps
            .iter()
            .map(|step| step.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "probe-memory",
                "probe-pg-bin",
                "probe-io-uring",
                "install-postgresql-common",
                "disable-main-cluster",
                "install-postgresql-patroni-etcd",
                "verify-tls-material",
                "create-directories",
                "etcd-config",
                "etcd-unit",
                "post-bootstrap",
                "patroni-config",
                "patroni-unit",
                "apply-etcd",
                "apply-patroni",
                "verify-services"
            ]
        );
        let last: Vec<&str> = plan.hosts[2]
            .steps
            .iter()
            .map(|step| step.id.as_str())
            .collect();
        assert!(last.contains(&"verify-etcd-health"));
        assert!(last.contains(&"verify-patroni-leader"));
        assert!(last.contains(&"verify-pg-isready"));
        assert!(!last.contains(&"verify-services"));

        let etcd = file_content(&plan, 0, "etcd-config");
        let body: Vec<&str> = etcd.lines().skip(2).collect();
        assert_eq!(body.join("\n"), GOLDEN_ETCD_DB1);
        let patroni = file_content(&plan, 0, "patroni-config");
        let body: Vec<&str> = patroni.lines().skip(2).collect();
        assert_eq!(body.join("\n"), GOLDEN_PATRONI_DB1);
        assert!(
            !ids.contains(&"pgdg-repository"),
            "update plans do not re-add the repository"
        );
        let unit = file_content(&plan, 0, "patroni-unit");
        assert!(unit.contains("ExecStart=/usr/bin/patroni /etc/patroni/patroni.yml"));
        assert!(unit.contains("ProtectSystem=strict"));
        assert!(unit.contains("RuntimeDirectory=postgresql"));
        let etcd_unit = file_content(&plan, 0, "etcd-unit");
        assert!(etcd_unit.contains("ExecStart=/usr/bin/etcd --config-file /etc/etcd/etcd.conf.yml"));
        assert!(etcd_unit.contains("ReadWritePaths=/var/lib/pg-etcd"));
    }

    #[test]
    fn the_second_and_third_members_are_rendered_in_the_initial_cluster() {
        let plan = plan_for(3, super::super::settings::HaMode::Patroni);
        let etcd = file_content(&plan, 1, "etcd-config");
        assert!(etcd.contains("name: \"db-2\""));
        assert!(etcd.contains(
            "initial-cluster: \"db-1=https://10.0.0.21:2380,db-2=https://10.0.0.22:2380,db-3=https://10.0.0.23:2380\""
        ));
        assert!(etcd.contains("initial-cluster-state: \"existing\""));
        let fresh = super::super::plan_storage(
            &config(3),
            &overrides(super::super::settings::HaMode::Patroni),
            ProvisionTarget::Postgres,
            ProvisionMode::Fresh,
        );
        assert!(file_content(&fresh, 1, "etcd-config").contains("initial-cluster-state: \"new\""));
        assert!(fresh.hosts[0]
            .steps
            .iter()
            .any(|step| step.id == "pgdg-repository"));
    }

    #[test]
    fn validation_rejects_small_and_even_clusters() {
        let small = plan_for(2, super::super::settings::HaMode::Patroni);
        assert!(small
            .findings
            .iter()
            .any(|finding| finding.code == codes::PATRONI_NODES));
        let even = plan_for(4, super::super::settings::HaMode::Patroni);
        assert!(even
            .findings
            .iter()
            .any(|finding| finding.code == codes::PATRONI_ETCD_QUORUM));
        let odd = plan_for(3, super::super::settings::HaMode::Patroni);
        assert!(!odd
            .findings
            .iter()
            .any(|finding| finding.code == codes::PATRONI_NODES
                || finding.code == codes::PATRONI_ETCD_QUORUM));
    }

    #[test]
    fn validation_requires_tls_material_and_patroni_secrets() {
        let mut config = config(3);
        config.tls.pki_dir = String::new();
        let mut overrides = self::overrides(super::super::settings::HaMode::Patroni);
        overrides.patroni.restapi_password = Some(String::new());
        let plan = super::super::plan_storage(
            &config,
            &overrides,
            ProvisionTarget::Postgres,
            ProvisionMode::Update,
        );
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::PATRONI_TLS));
        assert!(plan.findings.iter().any(|finding| {
            finding.code == codes::POSTGRES_SECRET_MISSING
                && finding.path == "storage.patroni.restapi_password"
        }));
    }

    #[test]
    fn validation_rejects_port_and_pgbouncer_conflicts() {
        let mut overrides = self::overrides(super::super::settings::HaMode::Patroni);
        overrides.patroni.restapi_port = Some(6432);
        overrides.pgbouncer.port = Some(6432);
        let plan = super::super::plan_storage(
            &config(3),
            &overrides,
            ProvisionTarget::Postgres,
            ProvisionMode::Update,
        );
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::PORT_COLLISION));

        let mut overrides = self::overrides(super::super::settings::HaMode::Patroni);
        overrides.pgbouncer.listen_addr = Some(String::new());
        let plan = super::super::plan_storage(
            &config(3),
            &overrides,
            ProvisionTarget::Postgres,
            ProvisionMode::Update,
        );
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::PATRONI_PGBOUNCER));
    }

    #[test]
    fn validation_rejects_unsafe_directories_and_duplicate_members() {
        let mut config = config(3);
        config.hosts[1].name = "db.1".to_owned();
        let mut overrides = self::overrides(super::super::settings::HaMode::Patroni);
        overrides.patroni.data_dir = Some("/".to_owned());
        let plan = super::super::plan_storage(
            &config,
            &overrides,
            ProvisionTarget::Postgres,
            ProvisionMode::Update,
        );
        assert!(plan.findings.iter().any(|finding| {
            finding.code == codes::PATRONI_CONFIG && finding.path == "storage.patroni.data_dir"
        }));
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.message.contains("same Patroni member")));
    }

    #[test]
    fn coexistence_tls_off_renders_host_rules_and_http() {
        use super::super::settings::{ClientCertMode, TlsVerify};

        let mut overrides = self::overrides(super::super::settings::HaMode::Patroni);
        overrides.postgres.tls = Some(TlsVerify::Require);
        overrides.postgres.client_cert = Some(ClientCertMode::Off);
        let plan = super::super::plan_storage(
            &config(3),
            &overrides,
            ProvisionTarget::Postgres,
            ProvisionMode::Update,
        );
        let yaml = file_content(&plan, 0, "patroni-config");
        assert!(yaml.contains("  protocol: http"));
        assert!(yaml.contains("\"host all"));
        assert!(!yaml.contains("hostssl"));
        assert!(!yaml.contains("ssl_cert_file"));
        let etcd = file_content(&plan, 0, "etcd-config");
        assert!(etcd.contains("http://"));
        assert!(!etcd.contains("transport-security"));
    }

    #[test]
    fn none_and_manual_standby_are_unchanged() {
        for ha in [
            super::super::settings::HaMode::None,
            super::super::settings::HaMode::ManualStandby,
        ] {
            let plan = plan_for(3, ha);
            assert!(plan.hosts.iter().all(|host| host.role != "patroni"));
            assert!(!plan
                .findings
                .iter()
                .any(|finding| finding.code.starts_with("PROVISION_PATRONI_")));
        }
    }

    #[test]
    fn the_switchover_script_checks_health_and_never_carries_a_password() {
        let script = patronictl_script(
            PatroniAction::Switchover,
            "/etc/patroni/patroni.yml",
            "db-2",
        );
        assert!(script.contains(
            "patronictl -c \"$cfg\" switchover --leader \"$leader\" --candidate \"$candidate\" --force"
        ));
        assert!(
            script.contains("patronictl -c \"$cfg\" failover --candidate \"$candidate\" --force")
        );
        assert!(script.contains("no Patroni leader"));
        assert!(script.contains("is not a Patroni member"));
        assert!(script.contains("stopped or down members"));
        assert!(script.contains("leader: $new_leader"));
        assert!(!script.contains("password"));
        assert!(!script.contains("secret:"));
        assert_eq!(
            patronictl_argv(PatroniAction::Failover, "/etc/patroni/patroni.yml", "db-3"),
            vec![
                "-c".to_owned(),
                "/etc/patroni/patroni.yml".to_owned(),
                "failover".to_owned(),
                "--candidate".to_owned(),
                "db-3".to_owned(),
                "--force".to_owned(),
            ]
        );
        assert_eq!(
            patronictl_argv(
                PatroniAction::Switchover,
                "/etc/patroni/patroni.yml",
                "db-2"
            ),
            vec![
                "-c".to_owned(),
                "/etc/patroni/patroni.yml".to_owned(),
                "switchover".to_owned(),
                "--leader".to_owned(),
                "<current>".to_owned(),
                "--candidate".to_owned(),
                "db-2".to_owned(),
                "--force".to_owned(),
            ]
        );
        assert!(patronictl_command(
            PatroniAction::Switchover,
            "/etc/patroni/patroni.yml",
            "db-2"
        )
        .contains("switchover --leader '<current>' --candidate 'db-2' --force"));
    }

    const GOLDEN_ETCD_DB1: &str = r#"name: "db-1"
data-dir: "/var/lib/pg-etcd"
listen-client-urls: "https://127.0.0.1:2379,https://10.0.0.21:2379"
advertise-client-urls: "https://10.0.0.21:2379"
listen-peer-urls: "https://10.0.0.21:2380"
initial-advertise-peer-urls: "https://10.0.0.21:2380"
initial-cluster: "db-1=https://10.0.0.21:2380,db-2=https://10.0.0.22:2380,db-3=https://10.0.0.23:2380"
initial-cluster-token: "payment-gateway-etcd"
initial-cluster-state: "existing"
client-transport-security:
  cert-file: "/etc/etcd/tls/server.crt"
  key-file: "/etc/etcd/tls/server.key"
  trusted-ca-file: "/etc/etcd/tls/ca.crt"
  client-cert-auth: true
peer-transport-security:
  cert-file: "/etc/etcd/tls/server.crt"
  key-file: "/etc/etcd/tls/server.key"
  trusted-ca-file: "/etc/etcd/tls/ca.crt"
  client-cert-auth: true
logger: "zap"
log-level: "info""#;

    const GOLDEN_PATRONI_DB1: &str = r#"scope: "payment-gateway"
namespace: "/service/"
name: "db-1"

restapi:
  listen: "10.0.0.21:8008"
  connect_address: "10.0.0.21:8008"
  protocol: https
  certfile: "/etc/patroni/tls/server.crt"
  keyfile: "/etc/patroni/tls/server.key"
  cacert: "/etc/patroni/tls/ca.crt"
  verify_client: optional
  authentication:
    username: patroni
    password: {{secret:patroni_restapi_password}}

etcd3:
  hosts: "10.0.0.21:2379,10.0.0.22:2379,10.0.0.23:2379"
  protocol: https
  cacert: "/etc/patroni/tls/ca.crt"
  certfile: "/etc/patroni/tls/server.crt"
  keyfile: "/etc/patroni/tls/server.key"

bootstrap:
  dcs:
    ttl: 30
    loop_wait: 10
    retry_timeout: 10
    maximum_lag_on_failover: 1048576
    synchronous_mode: false
    synchronous_mode_strict: false
    postgresql:
      use_pg_rewind: true
      use_slots: true
  initdb:
    - encoding: UTF8
    - data-checksums
  post_bootstrap: "/etc/patroni/post_bootstrap.sh"

postgresql:
  listen: "10.0.0.21:5432"
  connect_address: "10.0.0.21:5432"
  data_dir: "/var/lib/postgresql/18/patroni"
  bin_dir: "/usr/lib/postgresql/18/bin"
  pgpass: "/var/lib/postgresql/.pgpass"
  authentication:
    superuser:
      username: "postgres"
      password: {{secret:pg_superuser_password}}
    replication:
      username: "gw_replicator"
      password: {{secret:pg_replication_password}}
  parameters:
    max_connections: 300
    shared_buffers: "8GB"
    effective_cache_size: "24GB"
    work_mem: "32MB"
    maintenance_work_mem: "1GB"
    io_method: "worker"
    synchronous_commit: "on"
    wal_level: "replica"
    wal_compression: "lz4"
    max_wal_senders: 16
    max_replication_slots: 16
    max_slot_wal_keep_size: "64GB"
    max_wal_size: "16GB"
    min_wal_size: "2GB"
    checkpoint_timeout: "15min"
    multixact_offset_buffers: 128
    multixact_member_buffers: 512
    checkpoint_completion_target: 0.9
    random_page_cost: 1.1
    track_io_timing: "on"
    track_activity_query_size: 4096
    idle_in_transaction_session_timeout: "60s"
    log_min_duration_statement: 500
    log_lock_waits: "on"
    timezone: "UTC"
    log_timezone: "UTC"
    unix_socket_directories: "/run/postgresql"
    password_encryption: "scram-sha-256"
    wal_log_hints: "on"
    shared_preload_libraries: "pg_stat_statements"
    hot_standby_feedback: "on"
    ssl: "on"
    ssl_cert_file: "/etc/patroni/tls/server.crt"
    ssl_key_file: "/etc/patroni/tls/server.key"
    ssl_ca_file: "/etc/patroni/tls/ca.crt"
    ssl_crl_file: "/etc/patroni/tls/crl.pem"
    ssl_min_protocol_version: "TLSv1.2"
  pg_hba:
    - "local   all             all                                     peer"
    - "hostssl all             all             127.0.0.1/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             all             ::1/128            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             gw_core_user    10.0.0.11/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             pgw_app_login   10.0.0.11/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             gw_core_user    10.0.0.21/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             pgw_app_login   10.0.0.21/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             gw_core_user    10.0.0.22/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             pgw_app_login   10.0.0.22/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             gw_core_user    10.0.0.23/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             pgw_app_login   10.0.0.23/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             gw_core_user    10.0.0.50/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl all             pgw_app_login   10.0.0.50/32            scram-sha-256 clientcert=verify-ca"
    - "hostssl replication     gw_replicator   127.0.0.1/32            scram-sha-256"
    - "hostssl replication     gw_replicator   ::1/128            scram-sha-256"
    - "hostssl replication     gw_replicator   10.0.0.22/32            scram-sha-256"
    - "hostssl replication     gw_replicator   10.0.0.23/32            scram-sha-256"
    - "hostssl replication     gw_replicator   10.0.0.50/32            scram-sha-256"
  create_replica_methods:
    - basebackup

tags:
  nofailover: false
  noloadbalance: false
  clonefrom: false
  nosync: false"#;
}
