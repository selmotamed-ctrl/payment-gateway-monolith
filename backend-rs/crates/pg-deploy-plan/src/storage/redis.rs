//! Redis / Valkey provisioner plan (D5-T03, S-SEC-06).
//!
//! Port of `provisionRedis` (`deploy/provisioners/redisProvisioner.ts`) plus the target rules:
//! TLS-only listener (`port 0` + `tls-port`), `tls-auth-clients yes`, ACL users `core`, `worker`
//! and `backup`, AOF `everysec`, `volatile-ttl` eviction (a revoked session must not be evicted
//! like a cache entry) and optional three-instance Sentinel.
//!
//! Differences from the TS engine, noted in historical compatibility notes: one pgctl-owned configuration
//! path (`/etc/pg-redis/redis.conf`) replaces the three distro paths and the unit drop-in points
//! the packaged unit at it, so Redis and Valkey converge identically.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use pg_deploy_config::{PgctlConfig, Role};

use super::model::{
    codes, ProvisionFinding, ProvisionHost, ProvisionMode, ProvisionPlan, ProvisionStep,
    ProvisionTarget, RestartPolicy, StepKind, UnitAction, VerifyExpect,
};
use super::render::{
    redis_acl, redis_apply_script, redis_conf, redis_dropin, redis_firewall_script, secret_name,
    sentinel_conf, sentinel_unit,
};
use super::settings::{
    validate_storage, HostRef, RedisSettings, SentinelMode, StorageSettings, Topology,
};
use super::steps::{file_step, packages_step, script_step, systemd_step, verify_step};
use super::{fingerprint_of, GENERATOR};

/// Redis TLS directory.
pub const REDIS_TLS_DIR: &str = "/etc/pg-redis/tls";
/// Redis configuration directory.
pub const REDIS_CONFIG_DIR: &str = "/etc/pg-redis";
/// Sentinel monitor name.
pub const SENTINEL_MONITOR: &str = "pg-redis";

/// Build the Redis/Valkey plan.
#[must_use]
pub fn plan_redis(
    config: &PgctlConfig,
    settings: &StorageSettings,
    topology: &Topology,
    mode: ProvisionMode,
) -> ProvisionPlan {
    let mut plan = ProvisionPlan {
        environment: config.deployment.environment.as_str().to_owned(),
        target: ProvisionTarget::Redis,
        mode,
        generator: GENERATOR,
        ..ProvisionPlan::default()
    };
    plan.findings = validate_storage(settings, topology, config);
    if !settings.redis.enabled {
        plan.notes.push(
            "redis.enabled = false: the cache/velocity tier is not part of this deployment"
                .to_owned(),
        );
        plan.fingerprint = fingerprint_of(&plan);
        return plan;
    }
    if topology.redis.is_empty() {
        plan.findings.push(ProvisionFinding::error(
            codes::REDIS_HOST,
            "redis.host",
            "redis is enabled but no host carries the redis role",
        ));
        plan.fingerprint = fingerprint_of(&plan);
        return plan;
    }
    if !settings.redis.tls {
        plan.notes.push(
            "TLS is disabled for Redis: the TS engine used plaintext, but production requires tls = true (S-SEC-06)"
                .to_owned(),
        );
    }
    if settings.redis.acl {
        plan.notes.push(
            "ACL users core/worker/backup replace requirepass; passwords are rendered as {{secret:<name>}} and resolved at apply time"
                .to_owned(),
        );
    }
    let sources = source_addresses(topology, config, &mut plan.findings);
    for host in &topology.redis {
        plan.hosts.push(ProvisionHost {
            id: host.id.clone(),
            address: host.address.clone(),
            role: "redis".to_owned(),
            service: "pg-redis".to_owned(),
            port: host.port,
            cluster: None,
            steps: redis_steps(settings, host, &sources),
        });
    }
    if settings.redis.ha == SentinelMode::Sentinel {
        let sentinels = sentinel_targets(&settings.redis, topology, config);
        for (index, target) in sentinels.iter().enumerate() {
            if target.host.is_none() {
                // The plan can still describe an operator-managed Sentinel, but apply cannot SSH
                // to it: no `redis-client` leaf and no unit are delivered there. Warn instead of
                // silently planning a host the executor must reject.
                plan.findings.push(ProvisionFinding::warning(
                    codes::REDIS_SENTINEL,
                    "storage.redis.sentinel_hosts",
                    format!(
                        "Sentinel '{}' is not a hosts[] node: add it to pgctl.toml so \
                         `pgctl provision apply --target redis` can deliver the redis-client \
                         leaf and the Sentinel unit (SSH address {})",
                        target.bind_ip, target.address
                    ),
                ));
            }
            plan.hosts.push(ProvisionHost {
                id: target.id.clone(),
                address: target.address.clone(),
                role: format!("sentinel:{}", index + 1),
                service: format!("pg-redis-sentinel-{}", index + 1),
                port: target.port,
                cluster: None,
                steps: sentinel_steps(
                    settings,
                    &topology.redis[0],
                    &target.bind_ip,
                    u8::try_from(index + 1).unwrap_or(1),
                    target.port,
                ),
            });
        }
    }
    plan.fingerprint = fingerprint_of(&plan);
    plan
}

fn source_addresses(
    topology: &Topology,
    config: &PgctlConfig,
    findings: &mut Vec<ProvisionFinding>,
) -> Vec<String> {
    let mut addresses = BTreeSet::new();
    let mut add = |address: &str| {
        if super::settings::parse_address(address).is_some() {
            addresses.insert(address.to_owned());
        } else {
            findings.push(ProvisionFinding::error(
                codes::INVALID_ADDRESS,
                "hosts[].private_ip",
                format!("'{address}' is not an IPv4/IPv6 literal for the Redis firewall allowlist"),
            ));
        }
    };
    for host in topology.core.iter().chain(topology.backup.iter()) {
        add(&host.private_ip);
    }
    for host in &config.hosts {
        if host.has_role(Role::Admin)
            || host.has_role(Role::Merchant)
            || host.has_role(Role::Checkout)
        {
            add(&host.private_ip);
        }
    }
    addresses.into_iter().collect()
}

/// One Sentinel instance the Redis target converges.
///
/// Sentinel hosts are selected from `storage.redis.sentinel_hosts` (`host`, `host:port`,
/// `[v6]:port`), matched to a `[[hosts]]` node by name, SSH address, private or public IP. An entry
/// that matches no node keeps the raw address so the plan stays readable, but `pgctl provision`
/// cannot deliver TLS material or a unit to it (the plan records a warning; the executor fails
/// closed). With no explicit hosts, three instances run beside the Redis data host, as before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentinelTarget {
    /// Plan host id (`sentinel-1`). It is also the convergence-marker key and the credential
    /// binding key, so it must be unique per instance even when several run on one machine.
    pub id: String,
    /// SSH address the executor connects to.
    pub address: String,
    /// Address Sentinel binds to (the host's peer address) and the monitor address.
    pub bind_ip: String,
    /// Sentinel listener.
    pub port: u16,
    /// Matching `[[hosts]]` node name, when the entry resolved to one.
    pub host: Option<String>,
}

/// `(host, optional port)` from a `host`, `host:port` or `[v6]:port` entry. A bare IPv6 literal
/// stays whole; it must be bracketed to carry a port.
#[must_use]
pub fn split_host_port(entry: &str) -> (String, Option<u16>) {
    let entry = entry.trim();
    if let Some(rest) = entry.strip_prefix('[') {
        if let Some((host, tail)) = rest.split_once(']') {
            let port = tail.strip_prefix(':').and_then(|port| port.parse().ok());
            return (host.to_owned(), port);
        }
    }
    if entry.matches(':').count() == 1 {
        if let Some((host, port)) = entry.rsplit_once(':') {
            if let Ok(port) = port.parse::<u16>() {
                return (host.to_owned(), Some(port));
            }
        }
    }
    (entry.to_owned(), None)
}

fn sentinel_host<'a>(config: &'a PgctlConfig, value: &str) -> Option<&'a pg_deploy_config::Host> {
    config.hosts.iter().find(|host| {
        host.name == value
            || host.address == value
            || host.private_ip == value
            || host.public_ip == value
    })
}

/// Every Sentinel instance, resolved against the configured hosts.
///
/// Selection order: explicit `storage.redis.sentinel_hosts` first (one instance per entry, the
/// port defaulting to `sentinel_port + index`); otherwise three instances on the Redis data host.
#[must_use]
pub fn sentinel_targets(
    settings: &RedisSettings,
    topology: &Topology,
    config: &PgctlConfig,
) -> Vec<SentinelTarget> {
    if settings.sentinel_hosts.is_empty() {
        let Some(host) = topology.redis.first() else {
            return Vec::new();
        };
        return (0..3)
            .map(|index| SentinelTarget {
                id: format!("sentinel-{}", index + 1),
                address: host.address.clone(),
                bind_ip: host.private_ip.clone(),
                port: settings.sentinel_port + u16::try_from(index).unwrap_or(0),
                host: Some(host.id.clone()),
            })
            .collect();
    }
    settings
        .sentinel_hosts
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let (value, port) = split_host_port(entry);
            let port = port.unwrap_or(settings.sentinel_port + u16::try_from(index).unwrap_or(0));
            match sentinel_host(config, &value) {
                Some(host) => SentinelTarget {
                    id: format!("sentinel-{}", index + 1),
                    address: host.address.clone(),
                    bind_ip: host.peer_address().to_owned(),
                    port,
                    host: Some(host.name.clone()),
                },
                None => SentinelTarget {
                    id: format!("sentinel-{}", index + 1),
                    address: value.clone(),
                    bind_ip: value,
                    port,
                    host: None,
                },
            }
        })
        .collect()
}

fn redis_steps(
    settings: &StorageSettings,
    host: &HostRef,
    sources: &[String],
) -> Vec<ProvisionStep> {
    let redis = &settings.redis;
    let (debian, arch) = redis.engine.packages();
    let mut steps = vec![packages_step(
        "install-redis",
        format!("install the {} package", redis.engine.as_str()),
        debian,
        arch,
    )];
    if redis.tls {
        steps.push(script_step(
            "verify-tls-material",
            format!("verify the internal-CA material under {REDIS_TLS_DIR}"),
            StepKind::TlsMaterial,
            true,
            redis_tls_script(),
            RestartPolicy::Reload,
            Vec::new(),
        ));
    }
    steps.push(file_step(
        "redis-conf",
        format!("write {REDIS_CONFIG_DIR}/redis.conf"),
        StepKind::ConfigFile,
        format!("{REDIS_CONFIG_DIR}/redis.conf"),
        0o640,
        "root",
        "root",
        redis_conf(
            redis,
            &host.private_ip,
            REDIS_TLS_DIR,
            &format!("{REDIS_CONFIG_DIR}/users.acl"),
        ),
        RestartPolicy::RestartIfChanged,
        if redis.acl {
            Vec::new()
        } else {
            secret_name(&redis.password).into_iter().collect()
        },
    ));
    if redis.acl {
        let (acl, secrets) = redis_acl(redis);
        steps.push(file_step(
            "redis-acl",
            format!("write {REDIS_CONFIG_DIR}/users.acl (core, worker, backup)"),
            StepKind::ConfigFile,
            format!("{REDIS_CONFIG_DIR}/users.acl"),
            0o600,
            "root",
            "root",
            acl,
            RestartPolicy::RestartIfChanged,
            secrets,
        ));
    }
    for unit in redis.engine.unit_candidates() {
        steps.push(file_step(
            &format!("redis-dropin-{unit}"),
            format!("point {unit}.service at the pgctl configuration"),
            StepKind::Unit,
            format!("/etc/systemd/system/{unit}.service.d/zz-pgctl.conf"),
            0o644,
            "root",
            "root",
            redis_dropin(redis.engine),
            RestartPolicy::RestartIfChanged,
            Vec::new(),
        ));
    }
    steps.push(systemd_step(
        "redis-daemon-reload",
        "systemctl daemon-reload after the drop-ins",
        "redis-server",
        UnitAction::DaemonReload,
    ));
    steps.push(script_step(
        "redis-ownership",
        "create the state directory and give the unit user ownership of config, ACL and TLS",
        StepKind::Service,
        true,
        redis_ownership_script(&redis.data_dir),
        RestartPolicy::None,
        Vec::new(),
    ));
    steps.push(script_step(
        "redis-firewall",
        "allow the Redis port from the core and backup hosts only",
        StepKind::Firewall,
        true,
        redis_firewall_script(sources, redis.port),
        RestartPolicy::None,
        Vec::new(),
    ));
    let ping_secret = if redis.acl {
        secret_name(&redis.core_password).unwrap_or_else(|| "redis_core_password".to_owned())
    } else {
        secret_name(&redis.password).unwrap_or_else(|| "redis_password".to_owned())
    };
    steps.push(script_step(
        "apply-redis",
        format!(
            "start or restart Redis only when the configuration changed and wait for PING on :{}",
            redis.port
        ),
        StepKind::Service,
        true,
        // The PING probe authenticates with REDISCLI_AUTH; the executor resolves the placeholder
        // and runs secret-bearing scripts from a root-only file, never from argv.
        format!(
            "export REDISCLI_AUTH='{{{{secret:{ping_secret}}}}}'\n{}",
            redis_apply_script(
                "",
                redis.port,
                redis.tls,
                redis.acl,
                "core",
                REDIS_TLS_DIR,
                true,
                false,
            )
        ),
        RestartPolicy::RestartIfChanged,
        vec![ping_secret.clone()],
    ));
    let (ping_script, ping_secrets) = redis_checked_script(redis, "core", "PING", "grep -qx PONG");
    steps.push(script_step(
        "verify-ping",
        "the TLS listener answers PING with the core ACL user",
        StepKind::Verify,
        // The mTLS client key is 0600 and owned by the Redis unit user; a privileged read-only
        // probe can present it without exposing the key to the deploy account.
        true,
        ping_script,
        RestartPolicy::None,
        ping_secrets,
    ));
    if redis.tls {
        steps.push(verify_step(
            "verify-tls-only",
            "the plaintext port is closed (port 0)",
            format!(
                "if redis-cli -p {} PING >/dev/null 2>&1; then echo 'plaintext Redis answered: TLS-only is not enforced' >&2; exit 1; fi",
                redis.port
            ),
            VerifyExpect::ExitZero,
        ));
        // `ACL LIST` is an admin command and every service user deliberately lacks `@admin`.
        // Verify the provisioned ACL file instead: it is root-managed and the only source the
        // running server loads.
        let acl_script =
            format!("set -eu\ngrep -q '^user default off' {REDIS_CONFIG_DIR}/users.acl");
        steps.push(script_step(
            "verify-acl",
            "the default user is disabled",
            StepKind::Verify,
            true,
            acl_script,
            RestartPolicy::None,
            Vec::new(),
        ));
    }
    steps
}

fn sentinel_steps(
    settings: &StorageSettings,
    redis_host: &HostRef,
    bind_ip: &str,
    instance: u8,
    sentinel_port: u16,
) -> Vec<ProvisionStep> {
    let mut redis = settings.redis.clone();
    redis.port = redis_host.port;
    let redis = &redis;
    let unit = format!("pg-redis-sentinel-{instance}");
    let conf_path = format!("{REDIS_CONFIG_DIR}/sentinel-{instance}.conf");
    let (config, secrets) = (
        sentinel_conf(
            redis,
            bind_ip,
            &redis_host.private_ip,
            REDIS_TLS_DIR,
            sentinel_port,
            SENTINEL_MONITOR,
        ),
        if redis.acl {
            vec![secret_name(&redis.core_password)
                .unwrap_or_else(|| "redis_core_password".to_owned())]
        } else {
            vec![secret_name(&redis.password).unwrap_or_else(|| "redis_password".to_owned())]
        },
    );
    vec![
        packages_step(
            "install-sentinel",
            "the Sentinel instances use the same Redis/Valkey package",
            redis.engine.packages().0,
            redis.engine.packages().1,
        ),
        script_step(
            "verify-tls-material",
            format!("verify the internal-CA material under {REDIS_TLS_DIR}"),
            StepKind::TlsMaterial,
            true,
            redis_tls_script(),
            RestartPolicy::Reload,
            Vec::new(),
        ),
        file_step(
            "sentinel-conf",
            format!("write {conf_path}"),
            StepKind::Sentinel,
            &conf_path,
            0o640,
            "root",
            "root",
            config,
            RestartPolicy::RestartIfChanged,
            secrets,
        ),
        file_step(
            "sentinel-unit",
            format!("write the {unit} unit"),
            StepKind::Unit,
            format!("/etc/systemd/system/{unit}.service"),
            0o644,
            "root",
            "root",
            sentinel_unit(redis.engine, instance),
            RestartPolicy::RestartIfChanged,
            Vec::new(),
        ),
        systemd_step(
            "sentinel-daemon-reload",
            "systemctl daemon-reload",
            &unit,
            UnitAction::DaemonReload,
        ),
        script_step(
            "apply-sentinel",
            format!("start or restart {unit} and wait for the monitor"),
            StepKind::Service,
            true,
            sentinel_apply_script(&unit, &conf_path, sentinel_port, redis.tls),
            RestartPolicy::RestartIfChanged,
            Vec::new(),
        ),
        script_step(
            "verify-monitor",
            format!("{unit} knows the master address"),
            StepKind::Verify,
            // mTLS Sentinel probes read the 0600 client key; run them privileged and read-only.
            true,
            format!(
                "set -eu\nredis-cli {} -p {sentinel_port} SENTINEL get-master-addr-by-name {SENTINEL_MONITOR} | grep -Fq -- {}",
                if redis.tls {
                    format!(
                        "--tls --cacert {REDIS_TLS_DIR}/ca.crt --cert {REDIS_TLS_DIR}/client.crt --key {REDIS_TLS_DIR}/client.key"
                    )
                } else {
                    String::new()
                },
                redis_host.private_ip
            ),
            RestartPolicy::None,
            Vec::new(),
        ),
    ]
}

/// A `redis-cli` check that needs the ACL password. The `{{secret:}}` placeholder is resolved by
/// the executor, which runs secret-bearing scripts from a root-only file (never `bash -c` argv).
fn redis_checked_script(
    redis: &RedisSettings,
    user: &str,
    arguments: &str,
    filter: &str,
) -> (String, Vec<String>) {
    let tls = if redis.tls {
        // `tls-auth-clients yes` requires a client certificate; the core check uses the
        // redis-client leaf uploaded beside the server material.
        format!(
            "--tls --cacert {REDIS_TLS_DIR}/ca.crt --cert {REDIS_TLS_DIR}/client.crt --key {REDIS_TLS_DIR}/client.key"
        )
    } else {
        String::new()
    };
    let user_argument = if redis.acl {
        format!("--user {user}")
    } else {
        String::new()
    };
    let secret = if redis.acl {
        secret_name(&redis.core_password).unwrap_or_else(|| "redis_core_password".to_owned())
    } else {
        secret_name(&redis.password).unwrap_or_else(|| "redis_password".to_owned())
    };
    (
        format!(
            "set -eu\nexport REDISCLI_AUTH='{{{{secret:{secret}}}}}'\nredis-cli {tls} {user_argument} -p {} {arguments} | {filter}",
            redis.port
        ),
        vec![secret],
    )
}

/// Internal-CA material for Redis (D4-T02). The `redis-client` leaf is required because
/// `tls-auth-clients yes` rejects the provisioner's own PING/ACL probes without it.
#[must_use]
pub fn redis_tls_script() -> String {
    format!(
        "{}\nfor f in client.crt client.key; do if [ ! -s {REDIS_TLS_DIR}/$f ]; then echo \"missing {REDIS_TLS_DIR}/$f: issue the redis-client leaf with 'pgctl pki'\" >&2; exit 1; fi; done",
        super::postgres::tls_material_script(REDIS_TLS_DIR, "root", "root", false)
    )
}

/// Resolve the installed unit user and converge ownership.
#[must_use]
pub fn redis_ownership_script(data_dir: &str) -> String {
    format!(
        "set -eu
unit=''
for u in redis-server redis valkey; do for d in /etc/systemd/system /usr/lib/systemd/system /lib/systemd/system; do if [ -f \"$d/$u.service\" ] && [ ! -L \"$d/$u.service\" ]; then unit=\"$u\"; break 2; fi; done; done
[ -n \"$unit\" ] || unit=redis-server
owner=\"$(systemctl show -p User --value \"$unit\" 2>/dev/null || true)\"
[ -n \"$owner\" ] || owner=redis
id \"$owner\" >/dev/null 2>&1 || owner=valkey
id \"$owner\" >/dev/null 2>&1 || owner=root
install -d -m 0750 {dir}
install -d -m 0750 {tls}
install -d -m 0750 -o \"$owner\" -g \"$owner\" {data}
chown -R \"$owner:\" {dir}
chmod 0640 {dir}/redis.conf
chmod 0600 {dir}/users.acl 2>/dev/null || true
if [ -s {tls}/server.key ]; then chmod 0600 {tls}/server.key; fi
if [ -s {tls}/server.crt ]; then chmod 0644 {tls}/server.crt; fi
if [ -s {tls}/client.key ]; then chmod 0600 {tls}/client.key; fi
if [ -s {tls}/client.crt ]; then chmod 0644 {tls}/client.crt; fi
if [ -s {tls}/ca.crt ]; then chmod 0644 {tls}/ca.crt; fi
if [ -s {tls}/crl.pem ]; then chmod 0644 {tls}/crl.pem; fi",
        dir = REDIS_CONFIG_DIR,
        tls = REDIS_TLS_DIR,
        data = data_dir,
    )
}

/// Sentinel convergence: start if down, restart when the file changed.
#[must_use]
pub fn sentinel_apply_script(unit: &str, conf_path: &str, port: u16, tls: bool) -> String {
    let tls_args = if tls {
        format!(
            "--tls --cacert {REDIS_TLS_DIR}/ca.crt --cert {REDIS_TLS_DIR}/client.crt --key {REDIS_TLS_DIR}/client.key"
        )
    } else {
        String::new()
    };
    format!(
        "set -u
install -d -m 0750 /var/lib/pg-redis
marker=/var/lib/pg-redis/.{unit}.applied
desired=$(sha256sum {conf_path} | cut -d' ' -f1)
if ! systemctl is-active --quiet {unit}; then
  systemctl enable {unit} >/dev/null 2>&1 || true
  systemctl start {unit}
  echo __PG_APPLY__=started
elif [ -f \"$marker\" ] && [ \"$(cat \"$marker\")\" = \"$desired\" ]; then
  echo __PG_APPLY__=unchanged
  exit 0
else
  systemctl restart {unit}
  echo __PG_APPLY__=restarted
fi
printf '%s\\n' \"$desired\" > \"$marker\"
for i in $(seq 1 30); do redis-cli {tls_args} -p {port} SENTINEL get-master-addr-by-name {SENTINEL_MONITOR} >/dev/null 2>&1 && exit 0; sleep 1; done
echo 'Sentinel did not answer within 30s' >&2; exit 1"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::model::StepApply;
    use crate::storage::settings::StorageSettings;
    use pg_deploy_config::{Environment, Host, PgctlConfig, Role};

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Test);
        config.redis.enabled = true;
        config.redis.tls = true;
        config.redis.password = Some("secret:redis_password".to_owned());
        config.hosts = vec![
            Host {
                name: "redis-1".to_owned(),
                address: "10.0.0.40".to_owned(),
                private_ip: "10.0.0.40".to_owned(),
                roles: vec![Role::Redis],
                ..Host::default()
            },
            Host {
                name: "core-1".to_owned(),
                address: "10.0.0.11".to_owned(),
                private_ip: "10.0.0.11".to_owned(),
                roles: vec![Role::Core],
                ..Host::default()
            },
            Host {
                name: "backup-1".to_owned(),
                address: "10.0.0.50".to_owned(),
                private_ip: "10.0.0.50".to_owned(),
                roles: vec![Role::Backup],
                ..Host::default()
            },
        ];
        config
    }

    #[test]
    fn redis_plan_is_tls_only_with_acl_and_aof() {
        let config = config();
        let settings = StorageSettings::from_config(&config);
        let topology = Topology::from_config(&config);
        let plan = plan_redis(&config, &settings, &topology, ProvisionMode::Fresh);
        assert_eq!(plan.hosts.len(), 1);
        let text = serde_json::to_string(&plan).unwrap_or_default();
        assert!(text.contains("tls-port 6379"));
        assert!(text.contains("port 0"));
        assert!(text.contains("tls-auth-clients yes"));
        assert!(text.contains("appendonly yes"));
        assert!(text.contains("volatile-ttl"));
        assert!(text.contains("users.acl"));
        assert!(text.contains("verify-tls-only"));
        assert!(!text.contains("ufw allow"));
        assert!(text.contains("pgctl firewall"));
        assert!(!text.contains("[ true = 1 ]"));
        assert!(!text.contains("[ false = 1 ]"));
        // tls-auth-clients yes rejects a client with no certificate: every PING/ACL probe
        // must present the redis-client leaf uploaded next to the server material.
        assert!(text.contains("client.crt"));
        assert!(text.contains("client.key"));
        assert!(text.contains("missing /etc/pg-redis/tls/$f"));
    }

    #[test]
    fn sentinel_plan_has_three_instances_only_when_requested() {
        let config = config();
        let mut settings = StorageSettings::from_config(&config);
        settings.redis.ha = SentinelMode::Sentinel;
        let topology = Topology::from_config(&config);
        let plan = plan_redis(&config, &settings, &topology, ProvisionMode::Update);
        let sentinels: Vec<&ProvisionHost> = plan
            .hosts
            .iter()
            .filter(|host| host.role.starts_with("sentinel"))
            .collect();
        assert_eq!(sentinels.len(), 3);
        assert!(plan.notes.iter().all(|note| !note.contains("not part")));
        let mut two = settings.clone();
        two.redis.sentinel_hosts = vec!["10.0.0.41".to_owned(), "10.0.0.42".to_owned()];
        let plan = plan_redis(&config, &two, &topology, ProvisionMode::Update);
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::REDIS_SENTINEL));
    }

    fn separate_sentinel_config() -> PgctlConfig {
        let mut config = config();
        config.hosts.extend([
            Host {
                name: "sentinel-a".to_owned(),
                address: "10.0.0.61".to_owned(),
                private_ip: "10.0.0.61".to_owned(),
                ..Host::default()
            },
            Host {
                name: "sentinel-b".to_owned(),
                address: "10.0.0.62".to_owned(),
                private_ip: "10.0.0.62".to_owned(),
                ..Host::default()
            },
            Host {
                name: "sentinel-c".to_owned(),
                address: "10.0.0.63".to_owned(),
                private_ip: "10.1.0.63".to_owned(),
                ..Host::default()
            },
        ]);
        config
    }

    fn script_of(host: &ProvisionHost, step_id: &str) -> String {
        host.steps
            .iter()
            .find(|step| step.id == step_id)
            .and_then(|step| match &step.apply {
                StepApply::RunScript(spec) => Some(spec.script.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{step_id} is not a script step on {}", host.id))
    }

    fn file_of(host: &ProvisionHost, step_id: &str) -> String {
        host.steps
            .iter()
            .find(|step| step.id == step_id)
            .and_then(|step| match &step.apply {
                StepApply::WriteFile(spec) => Some(spec.content.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{step_id} is not a file step on {}", host.id))
    }

    #[test]
    fn separate_sentinel_hosts_present_the_redis_client_leaf() {
        let config = separate_sentinel_config();
        let mut settings = StorageSettings::from_config(&config);
        settings.redis.ha = SentinelMode::Sentinel;
        settings.redis.sentinel_hosts = vec![
            "sentinel-a:26380".to_owned(),
            "10.0.0.62".to_owned(),
            "sentinel-c".to_owned(),
        ];
        let topology = Topology::from_config(&config);
        let plan = plan_redis(&config, &settings, &topology, ProvisionMode::Update);
        let sentinels: Vec<&ProvisionHost> = plan
            .hosts
            .iter()
            .filter(|host| host.role.starts_with("sentinel"))
            .collect();
        assert_eq!(sentinels.len(), 3);
        // Selection: explicit entries win, the port falls back to sentinel_port + index and the
        // bind address is the host's peer address (not necessarily its SSH address).
        assert_eq!(sentinels[0].address, "10.0.0.61");
        assert_eq!(sentinels[0].port, 26380);
        assert_eq!(sentinels[1].address, "10.0.0.62");
        assert_eq!(sentinels[1].port, 26380);
        assert_eq!(sentinels[2].address, "10.0.0.63");
        assert_eq!(sentinels[2].port, 26381);

        for sentinel in &sentinels {
            // `tls-auth-clients yes` on the Sentinel listener rejects a certificate-less client:
            // the apply and monitor probes must present the redis-client leaf.
            let apply = script_of(sentinel, "apply-sentinel");
            assert!(
                apply.contains("--cacert /etc/pg-redis/tls/ca.crt"),
                "{apply}"
            );
            assert!(
                apply.contains("--cert /etc/pg-redis/tls/client.crt"),
                "{apply}"
            );
            assert!(
                apply.contains("--key /etc/pg-redis/tls/client.key"),
                "{apply}"
            );
            let monitor = script_of(sentinel, "verify-monitor");
            assert!(
                monitor.contains("--cert /etc/pg-redis/tls/client.crt"),
                "{monitor}"
            );
            assert!(
                monitor.contains("--key /etc/pg-redis/tls/client.key"),
                "{monitor}"
            );
            let conf = file_of(sentinel, "sentinel-conf");
            assert!(
                conf.contains("tls-auth-clients yes"),
                "the Sentinel listener must require client certificates: {conf}"
            );
            assert!(
                conf.contains("tls-cert-file /etc/pg-redis/tls/server.crt"),
                "the Sentinel listener reuses the Redis server leaf: {conf}"
            );
            assert!(
                conf.contains("tls-client-cert-file /etc/pg-redis/tls/client.crt"),
                "Sentinel presents the redis-client leaf to Redis: {conf}"
            );
            assert!(
                conf.contains("tls-client-key-file /etc/pg-redis/tls/client.key"),
                "Sentinel presents the redis-client key to Redis: {conf}"
            );
            // A missing leaf fails closed before the daemon is started: the TLS-material step
            // names client.crt/client.key and exits non-zero.
            let tls = script_of(sentinel, "verify-tls-material");
            assert!(tls.contains("client.crt"), "{tls}");
            assert!(tls.contains("client.key"), "{tls}");
            assert!(tls.contains("exit 1"), "{tls}");
            assert!(
                !plan
                    .findings
                    .iter()
                    .any(|finding| finding.code == codes::REDIS_SENTINEL),
                "resolved hosts must not warn: {:?}",
                plan.findings
            );
        }
        // The third Sentinel is on a host whose advertised (bind) address differs from SSH.
        assert!(file_of(sentinels[2], "sentinel-conf").contains("bind 10.1.0.63 127.0.0.1"));
    }

    #[test]
    fn an_unresolved_sentinel_host_warns_and_keeps_its_address() {
        let config = config();
        let mut settings = StorageSettings::from_config(&config);
        settings.redis.ha = SentinelMode::Sentinel;
        settings.redis.sentinel_hosts = vec![
            "10.0.0.91".to_owned(),
            "10.0.0.92".to_owned(),
            "10.0.0.93".to_owned(),
        ];
        let topology = Topology::from_config(&config);
        let plan = plan_redis(&config, &settings, &topology, ProvisionMode::Update);
        let warning = plan
            .findings
            .iter()
            .find(|finding| finding.code == codes::REDIS_SENTINEL)
            .expect("unresolved sentinel warning");
        assert!(warning.message.contains("hosts[]"), "{warning}");
        let sentinels: Vec<&ProvisionHost> = plan
            .hosts
            .iter()
            .filter(|host| host.role.starts_with("sentinel"))
            .collect();
        assert_eq!(sentinels[0].address, "10.0.0.91");
        assert_eq!(sentinels[2].address, "10.0.0.93");
    }

    #[test]
    fn sentinel_host_entries_accept_ports_and_ipv6() {
        assert_eq!(
            split_host_port("sentinel-a:26380"),
            ("sentinel-a".to_owned(), Some(26380))
        );
        assert_eq!(
            split_host_port("[fd00::1]:26379"),
            ("fd00::1".to_owned(), Some(26379))
        );
        assert_eq!(
            split_host_port("fd00::1"),
            ("fd00::1".to_owned(), None),
            "a bare IPv6 literal must not lose its tail to the port parser"
        );
        assert_eq!(split_host_port("10.0.0.61"), ("10.0.0.61".to_owned(), None));
    }

    #[test]
    fn disabled_redis_is_a_no_op() {
        let mut config = config();
        config.redis.enabled = false;
        let settings = StorageSettings::from_config(&config);
        let topology = Topology::from_config(&config);
        let plan = plan_redis(&config, &settings, &topology, ProvisionMode::Update);
        assert!(plan.hosts.is_empty());
        assert!(plan.notes.iter().any(|note| note.contains("not part")));
    }
}
