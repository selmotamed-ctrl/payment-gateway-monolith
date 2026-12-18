//! Storage TLS plan (D4-T02 / S-SEC-06).
//!
//! The TypeScript engine settles for a self-signed PostgreSQL certificate (`sslmode=no-verify`),
//! an unverified PgBouncer server leg and plaintext Redis. `pgctl` signs the storage servers with
//! the internal intermediate instead and gives clients the `pg-client` / `redis-client`
//! certificates, so every link can run `verify-full`.
//!
//! This module is the **documented plan section**: `pgctl pki storage` prints it, and
//! `pgctl plan --json` embeds it under `pki`. Every path and SAN the D5 provisioners need is here,
//! so the storage provisioners do not have to re-derive identities. `pgctl` never touches the
//! TypeScript deploy engine.

use std::collections::BTreeMap;
use std::path::Path;

use pg_deploy_config::{DatabaseTlsMode, PgctlConfig, Role};
use pg_deploy_plan::storage::redis::{sentinel_targets, REDIS_TLS_DIR};
use pg_deploy_plan::storage::{SentinelMode, StorageSettings, Topology};
use serde::Serialize;

use crate::util::{expand_tilde, sanitize_component};

use super::catalog::{topology_specs, CertificateSpec};
use super::issue::PkiPaths;

/// Section key used by `pgctl plan --json`.
pub const PLAN_SECTION: &str = "storage-tls";

/// One storage server endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StorageEndpoint {
    /// Host name (node id, external host, or the plan id of a Sentinel instance).
    pub host: String,
    /// Listener port.
    pub port: u16,
    /// Certificate name (`postgres-db-1`).
    pub certificate: String,
    /// Whether `pgctl` provisions this server (false for an external database host or a Sentinel
    /// entry that matches no `[[hosts]]` node).
    pub managed: bool,
    /// Local certificate path (operator host / PKI directory).
    pub server_cert: String,
    /// Local private key path.
    pub server_key: String,
    /// Local CA trust anchor.
    pub ca_file: String,
    /// Local root + intermediate bundle (`ssl_ca_file` / `sslrootcert`).
    pub ca_chain_file: String,
    /// Local signed CRL (`ssl_crl_file`).
    pub crl_file: String,
    /// Local client certificate for this storage link.
    pub client_cert: String,
    /// Local client key.
    pub client_key: String,
    /// DNS and IP SANs the certificate carries.
    pub sans: Vec<String>,
    /// Where each file is installed on the server.
    pub install: BTreeMap<String, String>,
    /// Connection settings a client must use (`sslmode=verify-full&...`).
    pub client_settings: String,
}

/// A client certificate referenced by the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StorageClient {
    /// File stem / CN.
    pub name: String,
    /// Local certificate path.
    pub cert: String,
    /// Local key path.
    pub key: String,
    /// Who uses it.
    pub used_by: Vec<String>,
}

/// The complete storage TLS section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StorageTlsPlan {
    /// `storage-tls` (stable section key).
    pub section: String,
    /// PKI directory.
    pub dir: String,
    /// Root CA path.
    pub ca_file: String,
    /// Root + intermediate bundle.
    pub ca_chain_file: String,
    /// Signed CRL.
    pub crl_file: String,
    /// PostgreSQL servers (primary, replicas, audit and log clusters).
    pub postgres: Vec<StorageEndpoint>,
    /// PgBouncer listeners.
    pub pgbouncer: Vec<StorageEndpoint>,
    /// Redis / Valkey listeners.
    pub redis: Vec<StorageEndpoint>,
    /// Sentinel listeners when `storage.redis.ha = "sentinel"`. Each Sentinel host must receive
    /// the same CA, server leaf and `redis-client` leaf as the Redis data host.
    pub sentinels: Vec<StorageEndpoint>,
    /// Patroni REST/listener endpoints when `storage.postgres.ha = "patroni"` and TLS is on.
    pub patroni: Vec<StorageEndpoint>,
    /// etcd client/peer listeners when `storage.postgres.ha = "patroni"` and TLS is on.
    pub etcd: Vec<StorageEndpoint>,
    /// Client certificates used by storage links.
    pub clients: Vec<StorageClient>,
    /// Operational guidance for the D5 provisioners and client configuration.
    pub guidance: Vec<String>,
}

impl StorageTlsPlan {
    /// Number of server endpoints in the section.
    #[must_use]
    pub fn endpoint_count(&self) -> usize {
        self.postgres.len()
            + self.pgbouncer.len()
            + self.redis.len()
            + self.sentinels.len()
            + self.patroni.len()
            + self.etcd.len()
    }

    /// Whether there is anything to report.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.endpoint_count() == 0
    }
}

fn path_text(path: &Path) -> String {
    path.display().to_string()
}

fn sans_for(spec: &CertificateSpec) -> Vec<String> {
    spec.san_strings()
}

struct EndpointRequest<'a> {
    host: &'a str,
    port: u16,
    managed: bool,
    install: BTreeMap<String, String>,
    client_name: &'a str,
    client_settings: String,
}

fn endpoint(
    paths: &PkiPaths,
    spec: &CertificateSpec,
    request: EndpointRequest<'_>,
) -> StorageEndpoint {
    StorageEndpoint {
        host: request.host.to_owned(),
        port: request.port,
        certificate: spec.name.clone(),
        managed: request.managed,
        server_cert: path_text(&paths.cert_path(&spec.name)),
        server_key: path_text(&paths.key_path(&spec.name)),
        ca_file: path_text(&paths.root_cert()),
        ca_chain_file: path_text(&paths.chain()),
        crl_file: path_text(&paths.crl()),
        client_cert: path_text(&paths.cert_path(request.client_name)),
        client_key: path_text(&paths.key_path(request.client_name)),
        sans: sans_for(spec),
        install: request.install,
        client_settings: request.client_settings,
    }
}

fn postgres_install(host: &str) -> BTreeMap<String, String> {
    let cluster = sanitize_component(host);
    let directory = format!("/etc/postgresql/18/{cluster}/tls");
    BTreeMap::from([
        ("directory".to_owned(), directory.clone()),
        ("server_cert".to_owned(), format!("{directory}/server.crt")),
        ("server_key".to_owned(), format!("{directory}/server.key")),
        ("ca_file".to_owned(), format!("{directory}/ca.crt")),
        // The guidance sets `ssl_ca_file = ca-chain.crt`; the bundle must actually be installed
        // or a client chain that relies on the intermediate cannot be built.
        (
            "ca_chain_file".to_owned(),
            format!("{directory}/ca-chain.crt"),
        ),
        ("crl_file".to_owned(), format!("{directory}/crl.pem")),
    ])
}

fn pgbouncer_install() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("directory".to_owned(), "/etc/pgbouncer/tls".to_owned()),
        (
            "server_cert".to_owned(),
            "/etc/pgbouncer/tls/server.crt".to_owned(),
        ),
        (
            "server_key".to_owned(),
            "/etc/pgbouncer/tls/server.key".to_owned(),
        ),
        ("ca_file".to_owned(), "/etc/pgbouncer/tls/ca.crt".to_owned()),
        (
            "ca_chain_file".to_owned(),
            "/etc/pgbouncer/tls/ca-chain.crt".to_owned(),
        ),
        (
            "crl_file".to_owned(),
            "/etc/pgbouncer/tls/crl.pem".to_owned(),
        ),
    ])
}

fn patroni_install(tls_dir: &str) -> BTreeMap<String, String> {
    tls_install(tls_dir)
}

fn etcd_install(tls_dir: &str) -> BTreeMap<String, String> {
    tls_install(tls_dir)
}

fn tls_install(tls_dir: &str) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("server_cert".to_owned(), format!("{tls_dir}/server.crt")),
        ("server_key".to_owned(), format!("{tls_dir}/server.key")),
        ("ca_file".to_owned(), format!("{tls_dir}/ca.crt")),
        ("crl_file".to_owned(), format!("{tls_dir}/crl.pem")),
    ])
}

fn redis_install() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("directory".to_owned(), REDIS_TLS_DIR.to_owned()),
        (
            "server_cert".to_owned(),
            format!("{REDIS_TLS_DIR}/server.crt"),
        ),
        (
            "server_key".to_owned(),
            format!("{REDIS_TLS_DIR}/server.key"),
        ),
        ("ca_file".to_owned(), format!("{REDIS_TLS_DIR}/ca.crt")),
        (
            "ca_chain_file".to_owned(),
            format!("{REDIS_TLS_DIR}/ca-chain.crt"),
        ),
        ("crl_file".to_owned(), format!("{REDIS_TLS_DIR}/crl.pem")),
        // Every Redis and Sentinel host presents this leaf to `tls-auth-clients yes` listeners
        // (the provisioner's own probes do too); it is never the CA alone.
        (
            "client_cert".to_owned(),
            format!("{REDIS_TLS_DIR}/client.crt"),
        ),
        (
            "client_key".to_owned(),
            format!("{REDIS_TLS_DIR}/client.key"),
        ),
    ])
}

/// The client-side `verify-full` settings. The CA is the bundle every client host receives from
/// the PKI directory (not the storage server's installed copy), and the client certificate is the
/// least-privilege leaf for that link.
fn verify_full(client_name: &str, pki_dir: &str) -> String {
    format!(
        "sslmode=verify-full&sslrootcert={pki_dir}/ca-chain.crt&sslcert={pki_dir}/{client_name}.crt&sslkey={pki_dir}/{client_name}.key"
    )
}

fn host_roles(config: &PgctlConfig, role: Role) -> Vec<&pg_deploy_config::Host> {
    config
        .hosts
        .iter()
        .filter(|host| host.has_role(role))
        .collect()
}

/// Build the storage TLS plan from the desired state.
///
/// `dir_override` replaces `[tls].pki_dir` (used by `pgctl pki storage --dir` and tests).
#[must_use]
pub fn plan_for_config(config: &PgctlConfig, dir_override: Option<&Path>) -> StorageTlsPlan {
    // `tls.pki_dir` accepts `~/...` in the CLI paths, so the storage plan must expand it too or
    // libpq/Redis get literal `~` paths in `sslrootcert`/`ca-chain.crt`.
    let dir = dir_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| expand_tilde(Path::new(&config.tls.pki_dir)));
    let paths = PkiPaths::new(dir);
    let pki_dir = path_text(paths.dir());
    let specs = topology_specs(config, config.tls.leaf_days.max(1));
    let spec_for = |prefix: &str, host: &str| -> Option<&CertificateSpec> {
        let wanted = format!("{prefix}-{}", sanitize_component(host));
        specs.iter().find(|spec| spec.name == wanted)
    };

    let mut postgres = Vec::new();
    let mut pgbouncer = Vec::new();
    let mut redis = Vec::new();
    let mut sentinels = Vec::new();

    let mut pg_hosts: Vec<&pg_deploy_config::Host> = config
        .hosts
        .iter()
        .filter(|host| {
            host.has_role(Role::PgPrimary)
                || host.has_role(Role::PgReplica)
                || host.has_role(Role::AuditDb)
                || host.has_role(Role::LogDb)
        })
        .collect();
    pg_hosts.sort_by(|left, right| left.name.cmp(&right.name));
    if pg_hosts.is_empty() {
        if let Some(host) = config.database.host.as_deref() {
            if config.database.is_managed() {
                if let Some(spec) = spec_for("postgres", host) {
                    let install = postgres_install(host);
                    let settings = verify_full("pg-client", &pki_dir);
                    postgres.push(endpoint(
                        &paths,
                        spec,
                        EndpointRequest {
                            host,
                            port: config.database.port,
                            managed: false,
                            install,
                            client_name: "pg-client",
                            client_settings: settings,
                        },
                    ));
                }
            }
        }
    } else {
        for host in pg_hosts {
            let Some(spec) = spec_for("postgres", &host.name) else {
                continue;
            };
            let install = postgres_install(&host.name);
            let settings = verify_full("pg-client", &pki_dir);
            postgres.push(endpoint(
                &paths,
                spec,
                EndpointRequest {
                    host: &host.name,
                    port: config.database.port,
                    managed: true,
                    install,
                    client_name: "pg-client",
                    client_settings: settings,
                },
            ));
        }
    }

    let mut pgbouncer_hosts: Vec<&pg_deploy_config::Host> = host_roles(config, Role::Pgbouncer);
    pgbouncer_hosts.sort_by(|left, right| left.name.cmp(&right.name));
    if pgbouncer_hosts.is_empty() {
        if config.database.pgbouncer {
            if let Some(host) = config.database.host.as_deref() {
                if let Some(spec) = spec_for("pgbouncer", host) {
                    let install = pgbouncer_install();
                    let settings = verify_full("pg-client", &pki_dir);
                    pgbouncer.push(endpoint(
                        &paths,
                        spec,
                        EndpointRequest {
                            host,
                            port: config.database.pgbouncer_port,
                            managed: false,
                            install,
                            client_name: "pg-client",
                            client_settings: settings,
                        },
                    ));
                }
            }
        }
    } else {
        for host in pgbouncer_hosts {
            let Some(spec) = spec_for("pgbouncer", &host.name) else {
                continue;
            };
            let install = pgbouncer_install();
            let settings = verify_full("pg-client", &pki_dir);
            pgbouncer.push(endpoint(
                &paths,
                spec,
                EndpointRequest {
                    host: &host.name,
                    port: config.database.pgbouncer_port,
                    managed: true,
                    install,
                    client_name: "pg-client",
                    client_settings: settings,
                },
            ));
        }
    }

    let mut redis_hosts: Vec<&pg_deploy_config::Host> = host_roles(config, Role::Redis);
    redis_hosts.sort_by(|left, right| left.name.cmp(&right.name));
    if redis_hosts.is_empty() {
        if let Some(host) = config.redis.host.as_deref() {
            if let Some(spec) = spec_for("redis", host) {
                let install = redis_install();
                let settings = format!(
                    "rediss://<user>:<password>@{host}:{}/{} (TLS with ca-chain.crt, redis-client certificate)",
                    config.redis.port, config.redis.db
                );
                redis.push(endpoint(
                    &paths,
                    spec,
                    EndpointRequest {
                        host,
                        port: config.redis.port,
                        managed: false,
                        install,
                        client_name: "redis-client",
                        client_settings: settings,
                    },
                ));
            }
        }
    } else {
        for host in redis_hosts {
            let Some(spec) = spec_for("redis", &host.name) else {
                continue;
            };
            let install = redis_install();
            let settings = format!(
                "rediss://<user>:<password>@{}:{}/{} (TLS with ca-chain.crt, redis-client certificate)",
                host.peer_address(),
                config.redis.port,
                config.redis.db
            );
            redis.push(endpoint(
                &paths,
                spec,
                EndpointRequest {
                    host: &host.name,
                    port: config.redis.port,
                    managed: true,
                    install,
                    client_name: "redis-client",
                    client_settings: settings,
                },
            ));
        }
    }

    // Sentinel listeners reuse the Redis server leaf (its SANs cover the Redis data host, not the
    // Sentinel host) and present `redis-client` to the Redis listener; every probe that talks to
    // the Sentinel needs the same client leaf because the Sentinel listener also runs
    // `tls-auth-clients yes`. Deliver the material to every selected Sentinel host so a separate
    // machine does not fail at `verify-tls-material` with only the CA.
    let storage_settings = StorageSettings::from_config(config);
    let topology = Topology::from_config(config);
    if storage_settings.redis.enabled
        && storage_settings.redis.ha == SentinelMode::Sentinel
        && !topology.redis.is_empty()
    {
        for target in sentinel_targets(&storage_settings.redis, &topology, config) {
            let Some(host_name) = target.host.as_deref() else {
                // Raw address with no matching `[[hosts]]` node: the plan warning already says
                // the executor cannot deliver material there.
                continue;
            };
            let Some(spec) = spec_for("redis-sentinel", host_name) else {
                continue;
            };
            let install = redis_install();
            let settings = format!(
                "Sentinel {} at {}:{} (hosts[] node {host_name}); TLS with ca-chain.crt, the \
                 per-Sentinel server leaf for the listener and redis-client for the apply/monitor probes",
                target.id, target.bind_ip, target.port
            );
            sentinels.push(endpoint(
                &paths,
                spec,
                EndpointRequest {
                    host: &target.id,
                    port: target.port,
                    managed: true,
                    install,
                    client_name: "redis-client",
                    client_settings: settings,
                },
            ));
        }
    }

    // Patroni and etcd authenticate peers and clients with the same internal-CA leaf. Each
    // database node's leaf is installed as server.crt/server.key in both TLS directories; the
    // `verify-tls-material` step in the Patroni plan checks exactly these four files.
    let mut patroni = Vec::new();
    let mut etcd = Vec::new();
    if storage_settings.postgres.ha == pg_deploy_plan::storage::HaMode::Patroni
        && pg_deploy_plan::storage::patroni::tls_enabled(&storage_settings)
    {
        let mut db_hosts: Vec<&pg_deploy_config::Host> = config
            .hosts
            .iter()
            .filter(|host| host.has_role(Role::PgPrimary) || host.has_role(Role::PgReplica))
            .collect();
        db_hosts.sort_by(|left, right| left.name.cmp(&right.name));
        for host in db_hosts {
            if let Some(spec) = spec_for("patroni", &host.name) {
                let install = patroni_install(&storage_settings.patroni.tls_dir());
                let settings = format!(
                    "https://{}:{} (Patroni REST; TLS with ca.crt and server.crt/key from {})",
                    host.peer_address(),
                    storage_settings.patroni.restapi_port,
                    storage_settings.patroni.tls_dir()
                );
                patroni.push(endpoint(
                    &paths,
                    spec,
                    EndpointRequest {
                        host: &host.name,
                        port: storage_settings.patroni.restapi_port,
                        managed: true,
                        install,
                        client_name: &spec.name,
                        client_settings: settings,
                    },
                ));
            }
            if let Some(spec) = spec_for("etcd", &host.name) {
                let install = etcd_install(&storage_settings.patroni.etcd_tls_dir());
                let settings = format!(
                    "https://{}:{} (etcd client/peer; TLS with ca.crt and server.crt/key from {})",
                    host.peer_address(),
                    storage_settings.patroni.etcd_client_port,
                    storage_settings.patroni.etcd_tls_dir()
                );
                etcd.push(endpoint(
                    &paths,
                    spec,
                    EndpointRequest {
                        host: &host.name,
                        port: storage_settings.patroni.etcd_client_port,
                        managed: true,
                        install,
                        client_name: &spec.name,
                        client_settings: settings,
                    },
                ));
            }
        }
    }

    let mut clients = Vec::new();
    for (name, used_by) in [
        ("pg-client", vec!["core", "backup", "migrations"]),
        ("audit-db-client", vec!["core-audit-writer"]),
        ("log-db-client", vec!["core-log-writer"]),
        ("redis-client", vec!["core", "workers", "sentinel"]),
        ("wal-archive-client", vec!["postgres archive_command"]),
        ("backup-client", vec!["backup control"]),
        ("object-storage-live-client", vec!["core-live"]),
        ("object-storage-sandbox-client", vec!["core-sandbox"]),
        ("object-storage-client", vec!["backup", "operator"]),
    ] {
        clients.push(StorageClient {
            name: name.to_owned(),
            cert: path_text(&paths.cert_path(name)),
            key: path_text(&paths.key_path(name)),
            used_by: used_by.into_iter().map(str::to_owned).collect(),
        });
    }

    let mut guidance = vec![
        "PostgreSQL and PgBouncer clients use sslmode=verify-full with sslrootcert pointing at ca-chain.crt and the pg-client certificate; never sslmode=no-verify outside the local dev loop.".to_owned(),
        "PostgreSQL: ssl_ca_file = ca-chain.crt, ssl_crl_file = crl.pem, hostssl rows use clientcert=verify-full; the server certificate is signed by the internal intermediate, not self-signed.".to_owned(),
        "PgBouncer: server_tls_sslmode = verify-full and client_tls_sslmode = verify-full with ca.crt, server.crt/server.key and crl.pem installed under /etc/pgbouncer/tls.".to_owned(),
        "Redis/Valkey: tls-port with port 0, tls-auth-clients yes, tls-ca-cert-file ca-chain.crt, tls-cert-file/tls-key-file from /etc/pg-redis/tls; clients use rediss:// with the redis-client certificate.".to_owned(),
        "Redis Sentinel: every Sentinel host (storage.redis.sentinel_hosts, matched to a [[hosts]] node by name/address) receives ca.crt, its own redis-sentinel-<host> server leaf with the Sentinel host SANs and the redis-client leaf under /etc/pg-redis/tls. The apply and monitor probes present redis-client because the Sentinel listener runs tls-auth-clients yes; the listener uses the per-Sentinel server leaf.".to_owned(),
        "Patroni/etcd: each database node receives a patroni-<host> and etcd-<host> server-client leaf; --target postgres installs them as server.crt/server.key plus ca.crt/crl.pem under /etc/patroni/tls and /etc/etcd/tls. etcd peer and client auth both use the same leaf.".to_owned(),
        "Negative check: a connection with the root CA removed, or with a certificate issued by another CA, must fail the handshake (TLS verification, not just encryption).".to_owned(),
    ];
    if config.database.effective_tls_mode() == DatabaseTlsMode::Off {
        guidance.push(
            "database TLS is off: a managed PostgreSQL cluster is hostssl-only in this design; set [database].tls = true (tls_mode = \"managed\") or tls_mode = \"external\" with operator TLS before applying."
                .to_owned(),
        );
    }
    if config.redis.enabled && !config.redis.tls {
        guidance.push(
            "redis.tls is false: the cache/velocity tier would run plaintext; set [redis].tls = true and use the redis-client certificate."
                .to_owned(),
        );
    }
    if redis.is_empty() {
        guidance.push(
            "Redis is not deployed in this plan; when it is enabled, set [redis].tls = true (the TypeScript engine ran it plaintext)."
                .to_owned(),
        );
    }
    if postgres.is_empty() && pgbouncer.is_empty() {
        guidance.push(
            "No managed PostgreSQL/PgBouncer host is in the plan; the storage server certificates are issued once the roles exist."
                .to_owned(),
        );
    }

    StorageTlsPlan {
        section: PLAN_SECTION.to_owned(),
        dir: pki_dir,
        ca_file: path_text(&paths.root_cert()),
        ca_chain_file: path_text(&paths.chain()),
        crl_file: path_text(&paths.crl()),
        postgres,
        pgbouncer,
        redis,
        sentinels,
        patroni,
        etcd,
        clients,
        guidance,
    }
}

#[cfg(test)]
mod tests {
    use pg_deploy_config::{DatabaseMode, Environment, Host, Role};

    use super::*;

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.tls.pki_dir = "/etc/pg/pki".to_owned();
        config.hosts = vec![
            Host {
                name: "db-1".to_owned(),
                address: "10.0.0.21".to_owned(),
                private_ip: "10.0.0.21".to_owned(),
                roles: vec![Role::PgPrimary, Role::Pgbouncer],
                ..Host::default()
            },
            Host {
                name: "redis-1".to_owned(),
                address: "10.0.0.31".to_owned(),
                private_ip: "10.0.0.31".to_owned(),
                roles: vec![Role::Redis],
                ..Host::default()
            },
        ];
        config.database.mode = DatabaseMode::Managed;
        config.database.pgbouncer = true;
        config.database.tls = true;
        config.redis.enabled = true;
        config.redis.tls = true;
        config
    }

    fn patroni_config() -> PgctlConfig {
        let mut config = config();
        config.hosts = vec![
            Host {
                name: "db-1".to_owned(),
                address: "10.0.0.21".to_owned(),
                private_ip: "10.0.0.21".to_owned(),
                roles: vec![Role::PgPrimary],
                ..Host::default()
            },
            Host {
                name: "db-2".to_owned(),
                address: "10.0.0.22".to_owned(),
                private_ip: "10.0.0.22".to_owned(),
                roles: vec![Role::PgReplica],
                ..Host::default()
            },
            Host {
                name: "db-3".to_owned(),
                address: "10.0.0.23".to_owned(),
                private_ip: "10.0.0.23".to_owned(),
                roles: vec![Role::PgReplica],
                ..Host::default()
            },
        ];
        config.database.pgbouncer = false;
        config.redis.enabled = false;
        config.storage.postgres.ha = Some(pg_deploy_config::HaMode::Patroni);
        config
    }

    #[test]
    fn patroni_tls_plan_lists_the_rest_and_etcd_directories() {
        let plan = plan_for_config(&patroni_config(), None);
        assert_eq!(plan.postgres.len(), 3);
        assert_eq!(plan.patroni.len(), 3);
        assert_eq!(plan.etcd.len(), 3);
        assert_eq!(plan.endpoint_count(), 9);
        let patroni = plan
            .patroni
            .iter()
            .find(|endpoint| endpoint.host == "db-1")
            .expect("patroni db-1");
        assert_eq!(patroni.certificate, "patroni-db-1");
        assert_eq!(
            patroni.install.get("server_cert").map(String::as_str),
            Some("/etc/patroni/tls/server.crt")
        );
        assert_eq!(
            patroni.install.get("ca_file").map(String::as_str),
            Some("/etc/patroni/tls/ca.crt")
        );
        assert_eq!(
            patroni.install.get("crl_file").map(String::as_str),
            Some("/etc/patroni/tls/crl.pem")
        );
        let etcd = plan
            .etcd
            .iter()
            .find(|endpoint| endpoint.host == "db-1")
            .expect("etcd db-1");
        assert_eq!(etcd.certificate, "etcd-db-1");
        assert_eq!(
            etcd.install.get("server_cert").map(String::as_str),
            Some("/etc/etcd/tls/server.crt")
        );
        assert_eq!(
            etcd.install.get("server_key").map(String::as_str),
            Some("/etc/etcd/tls/server.key")
        );
    }

    fn sentinel_config() -> PgctlConfig {
        let mut config = config();
        for (name, address, private_ip) in [
            ("ha-a", "10.0.0.41", "10.0.0.41"),
            ("ha-b", "10.0.0.42", "10.0.0.42"),
            ("ha-c", "10.0.0.43", "10.1.0.43"),
        ] {
            config.hosts.push(Host {
                name: name.to_owned(),
                address: address.to_owned(),
                private_ip: private_ip.to_owned(),
                ..Host::default()
            });
        }
        config.storage.redis.ha = Some(SentinelMode::Sentinel);
        config.storage.redis.sentinel_hosts = Some(vec![
            "ha-a:26379".to_owned(),
            "10.0.0.42".to_owned(),
            "ha-c".to_owned(),
        ]);
        config
    }

    #[test]
    fn plan_lists_every_storage_endpoint_with_paths_and_sans() {
        let plan = plan_for_config(&config(), None);
        assert_eq!(plan.section, "storage-tls");
        assert_eq!(plan.postgres.len(), 1);
        assert_eq!(plan.pgbouncer.len(), 1);
        assert_eq!(plan.redis.len(), 1);
        assert_eq!(plan.endpoint_count(), 3);

        let postgres = &plan.postgres[0];
        assert_eq!(postgres.host, "db-1");
        assert_eq!(postgres.certificate, "postgres-db-1");
        assert_eq!(postgres.server_cert, "/etc/pg/pki/postgres-db-1.crt");
        assert_eq!(postgres.server_key, "/etc/pg/pki/postgres-db-1.key");
        assert!(postgres.sans.contains(&"IP:10.0.0.21".to_owned()));
        assert!(postgres.sans.contains(&"DNS:db-1".to_owned()));
        assert_eq!(
            postgres.install.get("server_cert").map(String::as_str),
            Some("/etc/postgresql/18/db-1/tls/server.crt")
        );
        assert_eq!(
            postgres.install.get("ca_chain_file").map(String::as_str),
            Some("/etc/postgresql/18/db-1/tls/ca-chain.crt"),
            "the provisioner must install the bundle the guidance names"
        );
        assert_eq!(
            plan.pgbouncer[0]
                .install
                .get("ca_chain_file")
                .map(String::as_str),
            Some("/etc/pgbouncer/tls/ca-chain.crt")
        );
        assert_eq!(
            plan.redis[0]
                .install
                .get("ca_chain_file")
                .map(String::as_str),
            Some("/etc/pg-redis/tls/ca-chain.crt")
        );
        assert_eq!(
            plan.redis[0].install.get("directory").map(String::as_str),
            Some(REDIS_TLS_DIR),
            "the PKI install directory must match the Redis provisioner"
        );
        assert_eq!(
            plan.redis[0].install.get("server_cert").map(String::as_str),
            Some("/etc/pg-redis/tls/server.crt"),
            "the PKI install path must match pg_deploy_plan::storage::redis::REDIS_TLS_DIR"
        );
        assert!(postgres.client_settings.contains("sslmode=verify-full"));
        assert!(postgres.client_settings.contains("sslrootcert="));
        assert!(postgres.client_settings.contains("pg-client.crt"));

        assert_eq!(plan.pgbouncer[0].host, "db-1");
        assert_eq!(plan.pgbouncer[0].port, config().database.pgbouncer_port);
        assert_eq!(plan.redis[0].host, "redis-1");
        assert!(plan.redis[0].client_settings.starts_with("rediss://"));
        assert!(plan
            .guidance
            .iter()
            .any(|line| line.contains("verify-full")));
        assert!(plan.clients.iter().any(|client| client.name == "pg-client"));
    }

    #[test]
    fn plan_is_deterministic() {
        let config = config();
        let first = plan_for_config(&config, None);
        let second = plan_for_config(&config, None);
        assert_eq!(first, second);
        let first_json = serde_json::to_string_pretty(&first).expect("json");
        let second_json = serde_json::to_string_pretty(&second).expect("json");
        assert_eq!(first_json, second_json);
    }

    #[test]
    fn external_storage_and_no_redis_are_reported() {
        let mut config = PgctlConfig::new(Environment::Development);
        config.tls.pki_dir = "/srv/pki".to_owned();
        config.database.mode = DatabaseMode::Managed;
        config.database.host = Some("db.external.test".to_owned());
        config.database.pgbouncer = true;
        let plan = plan_for_config(&config, None);
        assert_eq!(plan.postgres.len(), 1);
        assert_eq!(plan.postgres[0].host, "db.external.test");
        assert!(!plan.postgres[0].managed);
        assert!(plan.pgbouncer[0].client_settings.contains("verify-full"));
        assert!(plan.redis.is_empty());
        assert!(plan
            .guidance
            .iter()
            .any(|line| line.contains("Redis is not deployed")));
    }

    #[test]
    fn dir_override_changes_paths() {
        let plan = plan_for_config(&config(), Some(Path::new("/tmp/pki-test")));
        assert_eq!(plan.dir, "/tmp/pki-test");
        assert_eq!(
            plan.postgres[0].server_cert,
            "/tmp/pki-test/postgres-db-1.crt"
        );
        assert!(plan.postgres[0].client_cert.ends_with("/pg-client.crt"));
    }

    #[test]
    fn every_separate_sentinel_host_gets_the_redis_client_leaf() {
        let plan = plan_for_config(&sentinel_config(), None);
        assert_eq!(plan.redis.len(), 1);
        assert_eq!(plan.sentinels.len(), 3);
        assert_eq!(
            plan.endpoint_count(),
            6,
            "one PostgreSQL, one PgBouncer, one Redis and three Sentinel endpoints"
        );

        // The data host carries the leaf too, for the PING/ACL probes.
        let data = &plan.redis[0];
        assert_eq!(
            data.install.get("client_cert").map(String::as_str),
            Some("/etc/pg-redis/tls/client.crt")
        );
        assert_eq!(
            data.install.get("client_key").map(String::as_str),
            Some("/etc/pg-redis/tls/client.key")
        );

        for (index, sentinel) in plan.sentinels.iter().enumerate() {
            let node = format!("sentinel-{}", index + 1);
            let host = ["ha-a", "ha-b", "ha-c"][index];
            assert_eq!(sentinel.host, node);
            assert!(
                sentinel.managed,
                "{node} resolved to a hosts[] node, so apply can deliver material"
            );
            assert!(
                sentinel
                    .client_settings
                    .contains(&format!("hosts[] node {host}")),
                "{}",
                sentinel.client_settings
            );
            // The Sentinel listener runs tls-auth-clients yes and its probes use redis-client.
            assert_eq!(sentinel.client_cert, "/etc/pg/pki/redis-client.crt");
            assert_eq!(sentinel.client_key, "/etc/pg/pki/redis-client.key");
            assert_eq!(
                sentinel.certificate,
                format!("redis-sentinel-{host}"),
                "each Sentinel listener gets its own server leaf"
            );
            assert_eq!(
                sentinel.server_cert,
                format!("/etc/pg/pki/redis-sentinel-{host}.crt")
            );
            assert_eq!(
                sentinel.install.get("directory").map(String::as_str),
                Some(REDIS_TLS_DIR)
            );
            assert_eq!(
                sentinel.install.get("client_cert").map(String::as_str),
                Some("/etc/pg-redis/tls/client.crt"),
                "the provisioner installs the client leaf under the same Redis TLS path"
            );
            assert_eq!(
                sentinel.install.get("client_key").map(String::as_str),
                Some("/etc/pg-redis/tls/client.key")
            );
            assert_eq!(
                sentinel.install.get("server_cert").map(String::as_str),
                Some("/etc/pg-redis/tls/server.crt")
            );
        }
        assert!(plan.clients.iter().any(|client| {
            client.name == "redis-client" && client.used_by.iter().any(|user| user == "sentinel")
        }));
        assert!(plan
            .guidance
            .iter()
            .any(|line| line.contains("Redis Sentinel") && line.contains("redis-client")));
    }

    #[test]
    fn an_unresolved_sentinel_endpoint_is_not_issued() {
        let mut config = sentinel_config();
        config.storage.redis.sentinel_hosts = Some(vec![
            "10.9.9.1".to_owned(),
            "10.9.9.2".to_owned(),
            "10.9.9.3".to_owned(),
        ]);
        let plan = plan_for_config(&config, None);
        assert!(
            plan.sentinels.is_empty(),
            "an entry outside hosts[] has no per-Sentinel certificate to issue"
        );
    }

    #[test]
    fn a_missing_redis_client_leaf_fails_closed_before_apply() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = sentinel_config();
        config.tls.pki_dir = dir.path().display().to_string();
        for name in [
            "ca-chain.crt",
            "crl.pem",
            "redis-redis-1.crt",
            "redis-redis-1.key",
            "redis-sentinel-ha-a.crt",
            "redis-sentinel-ha-a.key",
            "redis-sentinel-ha-b.crt",
            "redis-sentinel-ha-b.key",
            "redis-sentinel-ha-c.crt",
            "redis-sentinel-ha-c.key",
            "redis-client.crt",
        ] {
            std::fs::write(dir.path().join(name), format!("fixture-{name}")).expect("write");
        }

        let error = crate::commands_provision::build_storage_tls_bindings(
            &config,
            None,
            pg_deploy_plan::storage::ProvisionTarget::Redis,
        )
        .expect_err("redis-client.key is missing");
        assert!(error.contains("redis-client.key"), "{error}");
        assert!(error.contains("pgctl pki issue"), "{error}");

        // With the leaf present every Sentinel host is bound, not only the data host.
        std::fs::write(dir.path().join("redis-client.key"), "fixture-key").expect("write");
        let bindings = crate::commands_provision::build_storage_tls_bindings(
            &config,
            None,
            pg_deploy_plan::storage::ProvisionTarget::Redis,
        )
        .expect("bindings");
        for index in 1..=3 {
            assert!(
                bindings.contains_key(&format!("sentinel-{index}")),
                "missing sentinel-{index} binding: {bindings:?}"
            );
        }
        let client_key = bindings["sentinel-1"]
            .iter()
            .flat_map(|binding| binding.credentials.iter())
            .find(|credential| credential.id == "redis-client-key")
            .expect("sentinel redis-client-key binding");
        assert_eq!(client_key.path, "/etc/pg-redis/tls/client.key");
        assert_eq!(client_key.mode, 0o600);
        assert_eq!(client_key.data, b"fixture-key".to_vec());
    }
}
