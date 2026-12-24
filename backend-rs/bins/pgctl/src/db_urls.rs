//! Connection strings for the Rust services and for migrations/seeding, composed on the control
//! host from `pgctl.toml` and the secret store.
//!
//! * Runtime (`pg-core-back`, `pg-core-sandbox`): the application login through PgBouncer's
//!   transaction alias (`DATABASE_URL`) and session alias (`LEADER_ELECTION_DATABASE_URL`), the
//!   audit/log writers and Redis. They are delivered as systemd `LoadCredential=` files (never in
//!   `config.env`), and the TLS client material is exported as `PGSSLROOTCERT`/`PGSSLCERT`/
//!   `PGSSLKEY` pointing into `%d/` (sqlx reads these as connection defaults).
//! * Migrations and seeding: the owner role straight to PostgreSQL. The environment is streamed to
//!   the remote shell over stdin, so the password never appears in argv or on disk.
//!
//! Every URL uses `sslmode=verify-full` when `[database].tls` is set: the storage certificates carry
//! `127.0.0.1`, the private address and the host name as SANs.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use pg_deploy_config::{DatabaseTlsMode, PgctlConfig, Role};

/// Remote directory holding the root-only per-role client leaves (shared with provisioning).
pub const DB_ROLE_CLIENT_DIR: &str = "/etc/pg/credentials/pg-client";

/// Secret value lookup (`secret:<name>` reference → value).
pub trait SecretLookup {
    fn value(&self, reference: &str) -> Option<String>;
}

impl SecretLookup for BTreeMap<String, String> {
    fn value(&self, reference: &str) -> Option<String> {
        let name = reference
            .trim()
            .strip_prefix("secret:")
            .unwrap_or(reference.trim());
        let direct = |key: &str| {
            self.get(&key.to_ascii_uppercase())
                .or_else(|| self.get(key))
                .or_else(|| self.get(&key.to_ascii_lowercase()))
                .cloned()
        };
        direct(name).or_else(|| {
            pg_deploy_config::secrets_registry::aliases_for(name)
                .iter()
                .find_map(|alias| direct(alias))
        })
    }
}

/// RFC 3986 userinfo encoding (everything but unreserved characters is percent-encoded).
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// libpq query string for the configured database TLS posture.
///
/// Managed clusters keep `?sslmode=verify-full` and the internal `PGSSLROOTCERT`/`PGSSLCERT`/
/// `PGSSLKEY` credentials. External TLS appends the operator's CA/certificate/key paths to the URL
/// so sqlx applies them per connection, and uses the configured `sslmode` (defaulting to
/// `verify-full` with a CA, else `require`). `off` keeps the historical `prefer`.
fn ssl_query(config: &PgctlConfig) -> String {
    let database = &config.database;
    let mut query = format!("?sslmode={}", database.effective_sslmode());
    if database.effective_tls_mode() == DatabaseTlsMode::External {
        for (key, value) in [
            ("sslrootcert", database.ca_cert.as_deref()),
            ("sslcert", database.client_cert.as_deref()),
            ("sslkey", database.client_key.as_deref()),
        ] {
            if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
                query.push('&');
                query.push_str(key);
                query.push('=');
                query.push_str(&encode(value));
            }
        }
    }
    query
}

/// True when `host_name` carries a PostgreSQL role (the service then talks to loopback, which the
/// generated `pg_hba.conf` always admits with a CA-issued client certificate).
fn colocated_db(config: &PgctlConfig, host_name: &str) -> bool {
    config.hosts.iter().any(|host| {
        host.name == host_name
            && (host.has_role(Role::PgPrimary)
                || host.has_role(Role::AuditDb)
                || host.has_role(Role::LogDb))
    })
}

fn format_host(raw: String) -> String {
    if raw.contains(':') && !raw.starts_with('[') {
        format!("[{raw}]")
    } else {
        raw
    }
}

fn db_host(config: &PgctlConfig, host_name: &str) -> String {
    if colocated_db(config, host_name) {
        return "127.0.0.1".to_owned();
    }
    let host = config
        .first_host_with_role(Role::PgPrimary)
        .map(|h| h.peer_address().to_owned())
        .or_else(|| config.database.host.clone())
        .unwrap_or_default();
    format_host(host)
}

/// Address a service uses for the PgBouncer endpoint.
///
/// When the service host carries the pooler role, the pooler is local; on a dedicated PgBouncer
/// host the service must use that host rather than the primary's address (the pooler's own
/// `[databases]` section points back at the primary).
fn pgbouncer_host(config: &PgctlConfig, host_name: &str) -> String {
    if config
        .hosts
        .iter()
        .any(|host| host.name == host_name && host.has_role(Role::Pgbouncer))
    {
        return "127.0.0.1".to_owned();
    }
    if let Some(host) = config.first_host_with_role(Role::Pgbouncer) {
        return format_host(host.peer_address().to_owned());
    }
    db_host(config, host_name)
}

fn tier_host(config: &PgctlConfig, host_name: &str, role: Role) -> String {
    if config
        .hosts
        .iter()
        .any(|host| host.name == host_name && host.has_role(role))
    {
        return "127.0.0.1".to_owned();
    }
    if let Some(host) = config.first_host_with_role(role) {
        return format_host(host.peer_address().to_owned());
    }
    db_host(config, host_name)
}

fn url(user: &str, password: &str, host: &str, port: u16, database: &str, query: &str) -> String {
    format!(
        "postgres://{}:{}@{host}:{port}/{}{query}",
        encode(user),
        encode(password),
        encode(database)
    )
}

fn required(
    secrets: &dyn SecretLookup,
    reference: Option<&String>,
    what: &str,
) -> Result<String, String> {
    let reference = reference
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("{what} has no secret reference in pgctl.toml"))?;
    secrets
        .value(reference)
        .ok_or_else(|| format!("{what}: secret {reference} is not in the store"))
}

/// Runtime connection credentials for one core service (`pg-core-back` / `pg-core-sandbox`).
///
/// Keys are the environment names the service reads through `$CREDENTIALS_DIRECTORY`.
pub fn runtime_credentials(
    config: &PgctlConfig,
    service: &str,
    host_name: &str,
    secrets: &dyn SecretLookup,
) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    if service.starts_with("pg-fake-rails-back") {
        let fr = &config.services.fake_rails;
        if fr.store_mode != pg_deploy_config::FakeRailsStoreMode::Postgres {
            return Ok(out);
        }
        if let Some(external) = fr
            .database_url
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            let value = secrets.value(external).ok_or_else(|| {
                format!("services.fake_rails.database_url: secret {external} is not in the store")
            })?;
            out.insert("FAKE_RAILS_DATABASE_URL".to_owned(), value);
            return Ok(out);
        }
        let password = required(
            secrets,
            fr.database_password.as_ref(),
            "services.fake_rails.database_password",
        )?;
        let host = fr
            .database_host
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| db_host(config, host_name));
        let port = fr.database_port.unwrap_or(config.database.port);
        let query = ssl_query(config);
        out.insert(
            "FAKE_RAILS_DATABASE_URL".to_owned(),
            url(
                &fr.database_user,
                &password,
                &host,
                port,
                &fr.database_name,
                &query,
            ),
        );
        return Ok(out);
    }
    let is_edge = service.starts_with("pg-admin-back")
        || service.starts_with("pg-merchant-back")
        || service.starts_with("pg-checkout-back");
    if !service.starts_with("pg-core") && !is_edge {
        return Ok(out);
    }
    let sandbox = service.starts_with("pg-core-sandbox");
    if service.starts_with("pg-core") {
        let database = &config.database;
        if let Some(external) = database
            .url
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            // An external database supplies its own DSN reference.
            let value = secrets
                .value(external)
                .ok_or_else(|| format!("database.url: secret {external} is not in the store"))?;
            out.insert("DATABASE_URL".to_owned(), value);
        } else {
            let password = required(
                secrets,
                database.app_password.as_ref(),
                "database.app_password",
            )?;
            let host = if database.pgbouncer {
                pgbouncer_host(config, host_name)
            } else {
                db_host(config, host_name)
            };
            let query = ssl_query(config);
            let (port, transaction_db, session_db) = if database.pgbouncer {
                if sandbox {
                    (
                        database.pgbouncer_port,
                        "pgw_sandbox".to_owned(),
                        "pgw_sandbox_session".to_owned(),
                    )
                } else {
                    let settings = pg_deploy_plan::storage::StorageSettings::from_config(config);
                    (
                        database.pgbouncer_port,
                        database.name.clone(),
                        settings.pgbouncer.session_alias,
                    )
                }
            } else {
                let name = if sandbox {
                    config.sandbox.db_name.clone()
                } else {
                    database.name.clone()
                };
                (database.port, name.clone(), name)
            };
            out.insert(
                "DATABASE_URL".to_owned(),
                url(
                    &database.app_role,
                    &password,
                    &host,
                    port,
                    &transaction_db,
                    &query,
                ),
            );
            if let Some(leader) = database
                .leader_election_url
                .as_deref()
                .filter(|value| !value.trim().is_empty())
            {
                if let Some(value) = secrets.value(leader) {
                    out.insert("LEADER_ELECTION_DATABASE_URL".to_owned(), value);
                }
            } else {
                out.insert(
                    "LEADER_ELECTION_DATABASE_URL".to_owned(),
                    url(
                        &database.app_role,
                        &password,
                        &host,
                        port,
                        &session_db,
                        &query,
                    ),
                );
            }
        }

        // Audit and operational-log writers talk to their own databases directly (no pooler alias).
        let query = ssl_query(config);
        if !sandbox {
            let audit = &config.audit_database;
            if !audit.name.trim().is_empty() {
                if let Some(password) = audit.password.as_ref().and_then(|r| secrets.value(r)) {
                    let audit_host = tier_host(config, host_name, Role::AuditDb);
                    out.insert(
                        "AUDIT_DATABASE_URL".to_owned(),
                        url(
                            &audit.user,
                            &password,
                            &audit_host,
                            database.port,
                            &audit.name,
                            &query,
                        ),
                    );
                }
            }
            let log = &config.log_database;
            if !log.name.trim().is_empty() {
                if let Some(password) = log.password.as_ref().and_then(|r| secrets.value(r)) {
                    let log_host = tier_host(config, host_name, Role::LogDb);
                    out.insert(
                        "LOG_DATABASE_URL".to_owned(),
                        url(
                            &log.user,
                            &password,
                            &log_host,
                            database.port,
                            &log.name,
                            &query,
                        ),
                    );
                }
            }
        }
    }
    let redis = &config.redis;
    if redis.enabled {
        let colocated = config
            .hosts
            .iter()
            .any(|host| host.name == host_name && host.has_role(Role::Redis));
        let redis_host = if colocated {
            "127.0.0.1".to_owned()
        } else {
            redis.host.clone().unwrap_or_default()
        };
        let scheme = if redis.tls { "rediss" } else { "redis" };
        // With ACLs (the provisioner default) the `default` user is off and the core service
        // authenticates as `core`; its password falls back to the shared Redis password.
        let settings = pg_deploy_plan::storage::StorageSettings::from_config(config);
        let (user, reference) = if settings.redis.acl {
            (
                "core",
                settings
                    .redis
                    .core_password
                    .clone()
                    .unwrap_or_else(|| "secret:redis_core_password".to_owned()),
            )
        } else {
            ("", redis.password.clone().unwrap_or_default())
        };
        let password = secrets
            .value(&reference)
            .or_else(|| redis.password.as_ref().and_then(|r| secrets.value(r)));
        let auth = match password {
            Some(password) => format!("{}:{}@", encode(user), encode(&password)),
            None if settings.redis.acl => {
                return Err(format!(
                    "redis ACL password secret {reference} is not in the store"
                ))
            }
            None => String::new(),
        };
        // The sandbox plane gets its own logical database so caches and velocity counters never mix.
        let db = if sandbox {
            redis.db.saturating_add(1)
        } else {
            redis.db
        };
        out.insert(
            "REDIS_URL".to_owned(),
            format!("{scheme}://{auth}{redis_host}:{}/{db}", redis.port),
        );
    }
    Ok(out)
}

/// Least-privilege UAT runner roles (Sandbox-only DML role, Live read-only sync role, scratch
/// live-shadow role). The role password reuses the existing application login secret so no new
/// secret value is invented; privilege separation is enforced by per-database grants.
pub const UAT_SANDBOX_ROLE: &str = "pgw_uat_lab";
pub const UAT_LIVE_READONLY_ROLE: &str = "pgw_uat_live_ro";
pub const UAT_SHADOW_ROLE: &str = "pgw_uat_shadow";

/// Connection material for the deployed UAT Studio server-side runner.
///
/// `Debug` is not derived: the URLs embed a password. Callers write them only to root-owned
/// `0400` systemd credential files on the UAT host or pass them over SSH stdin.
pub struct UatRunnerUrls {
    pub sandbox_database_url: String,
    pub live_readonly_database_url: String,
    pub shadow_admin_url: String,
    pub role_password: String,
}

/// Compose the UAT runner connection strings from `[database]` and the existing app password.
///
/// The URLs target the same database host/port/TLS posture as the runtime services. The roles are
/// created and granted by the UAT deploy stage; the password is never logged.
pub fn uat_runner_urls(
    config: &PgctlConfig,
    uat_host_name: &str,
    secrets: &dyn SecretLookup,
) -> Result<UatRunnerUrls, String> {
    let database = &config.database;
    let password = required(
        secrets,
        database.app_password.as_ref(),
        "database.app_password",
    )?;
    let host = db_host(config, uat_host_name);
    let query = ssl_query(config);
    Ok(UatRunnerUrls {
        sandbox_database_url: url(
            UAT_SANDBOX_ROLE,
            &password,
            &host,
            database.port,
            &config.sandbox.db_name,
            &query,
        ),
        live_readonly_database_url: url(
            UAT_LIVE_READONLY_ROLE,
            &password,
            &host,
            database.port,
            &database.name,
            &query,
        ),
        shadow_admin_url: url(
            UAT_SHADOW_ROLE,
            &password,
            &host,
            database.port,
            "postgres",
            &query,
        ),
        role_password: password,
    })
}

/// Owner-role environment for `core-rs migrate …` / `core-rs seed …` on the database host.
///
/// `sandbox = true` targets the SANDBOX database. TLS uses the owner's root-only role leaf that
/// storage provisioning installed under [`DB_ROLE_CLIENT_DIR`].
pub fn migration_env(
    config: &PgctlConfig,
    host_name: &str,
    sandbox: bool,
    secrets: &dyn SecretLookup,
) -> Result<Vec<(String, String)>, String> {
    let database = &config.database;
    let password = required(
        secrets,
        database.owner_password.as_ref(),
        "database.owner_password",
    )?;
    let host = db_host(config, host_name);
    let base_query = ssl_query(config);
    let query_buf;
    let query = if sandbox {
        query_buf = format!("{base_query}&options=-c%20app.execution_plane%3DSANDBOX");
        query_buf.as_str()
    } else {
        base_query.as_str()
    };
    let name = if sandbox {
        config.sandbox.db_name.clone()
    } else {
        database.name.clone()
    };
    let owner_url = url(
        &database.owner_role,
        &password,
        &host,
        database.port,
        &name,
        query,
    );
    let mut env = vec![
        ("DATABASE_URL".to_owned(), owner_url.clone()),
        ("LEADER_ELECTION_DATABASE_URL".to_owned(), owner_url),
        // Migrations and seeds talk to PostgreSQL directly (session semantics), never through
        // the transaction pooler; this overrides the service's `PGBOUNCER_ENABLED=true`.
        ("PGBOUNCER_ENABLED".to_owned(), "false".to_owned()),
        // One-shot CLI jobs (migrate/seed/admin) never serve the internal mTLS listener, and the
        // unit's `%d/` credential paths do not exist outside systemd; the services keep
        // `MTLS_REQUIRED=true` through their own unit environment.
        ("MTLS_REQUIRED".to_owned(), "false".to_owned()),
    ];
    match database.effective_tls_mode() {
        // Managed clusters use the pgctl-issued CA and the role leaf installed by storage
        // provisioning (CN = role). External TLS uses the operator's material, never the internal
        // CA; `off` exports nothing.
        DatabaseTlsMode::Managed => {
            env.push((
                "PGSSLROOTCERT".to_owned(),
                format!("{DB_ROLE_CLIENT_DIR}/ca-chain.crt"),
            ));
            env.push((
                "PGSSLCERT".to_owned(),
                format!("{DB_ROLE_CLIENT_DIR}/{}.crt", database.owner_role),
            ));
            env.push((
                "PGSSLKEY".to_owned(),
                format!("{DB_ROLE_CLIENT_DIR}/{}.key", database.owner_role),
            ));
        }
        DatabaseTlsMode::External => {
            for (key, value) in [
                ("PGSSLROOTCERT", database.ca_cert.as_deref()),
                ("PGSSLCERT", database.client_cert.as_deref()),
                ("PGSSLKEY", database.client_key.as_deref()),
            ] {
                if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
                    env.push((key.to_owned(), value.to_owned()));
                }
            }
        }
        DatabaseTlsMode::Off => {}
    }
    if !sandbox {
        // The audit/log schemas are migrated by their tier owner (`pgw_owner`), which the storage
        // provisioner creates with the owner password; the writer roles only get DML.
        let settings = pg_deploy_plan::storage::StorageSettings::from_config(config);
        for (key, configured, tier, role) in [
            (
                "AUDIT_DATABASE_URL",
                &config.audit_database.name,
                &settings.audit,
                Role::AuditDb,
            ),
            (
                "LOG_DATABASE_URL",
                &config.log_database.name,
                &settings.log,
                Role::LogDb,
            ),
        ] {
            if configured.trim().is_empty() {
                continue;
            }
            let tier_db_host = tier_host(config, host_name, role);
            let owner_password = tier
                .owner_password
                .as_ref()
                .and_then(|reference| secrets.value(reference))
                .unwrap_or_else(|| password.clone());
            env.push((
                key.to_owned(),
                url(
                    &tier.owner_role,
                    &owner_password,
                    &tier_db_host,
                    database.port,
                    &tier.database,
                    &base_query,
                ),
            ));
        }
    }
    Ok(env)
}

/// Render `KEY=value` lines for `read`-based stdin delivery (values are single-line).
pub fn stdin_env_block(env: &[(String, String)]) -> Result<Vec<u8>, String> {
    let mut out = String::new();
    for (key, value) in env {
        if value.contains('\n') || value.contains('\r') {
            return Err(format!("{key} contains a newline"));
        }
        out.push_str(key);
        out.push('=');
        out.push_str(value);
        out.push('\n');
    }
    Ok(out.into_bytes())
}

/// Shell prelude that reads [`stdin_env_block`] lines and exports them (values never touch argv).
pub const STDIN_ENV_PRELUDE: &str = "while IFS= read -r __pgctl_line && [ -n \"$__pgctl_line\" ]; do export \"${__pgctl_line%%=*}=${__pgctl_line#*=}\"; done\n";

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{DatabaseMode, DatabaseTlsMode, Environment, Host};

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Staging);
        config.hosts.push(Host {
            name: "main".to_owned(),
            address: "10.0.0.5".to_owned(),
            private_ip: "10.0.0.5".to_owned(),
            roles: vec![
                Role::PgPrimary,
                Role::Core,
                Role::Redis,
                Role::AuditDb,
                Role::LogDb,
            ],
            ..Host::default()
        });
        config.database.host = Some("10.0.0.5".to_owned());
        config.database.tls = true;
        config.database.pgbouncer = true;
        config.database.app_password = Some("secret:pg_app_password".to_owned());
        config.database.owner_password = Some("secret:pg_db_password".to_owned());
        config.audit_database.name = "pg_audit_db".to_owned();
        config.audit_database.user = "gw_audit_user".to_owned();
        config.audit_database.password = Some("secret:audit_db_password".to_owned());
        config.redis.enabled = true;
        config.redis.password = Some("secret:redis_password".to_owned());
        config
    }

    fn secrets() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("PG_APP_PASSWORD".to_owned(), "app/p@ss".to_owned()),
            ("PG_DB_PASSWORD".to_owned(), "owner".to_owned()),
            ("AUDIT_DB_PASSWORD".to_owned(), "audit".to_owned()),
            ("REDIS_PASSWORD".to_owned(), "redis".to_owned()),
        ])
    }

    #[test]
    fn runtime_urls_use_loopback_pooler_and_encode_passwords() {
        let urls =
            runtime_credentials(&config(), "pg-core-back", "main", &secrets()).expect("urls");
        assert_eq!(
            urls["DATABASE_URL"],
            format!(
                "postgres://{}:app%2Fp%40ss@127.0.0.1:6432/{}?sslmode=verify-full",
                config().database.app_role,
                config().database.name
            )
        );
        assert!(urls["LEADER_ELECTION_DATABASE_URL"].contains("/pgw_session?"));
        assert!(
            urls["AUDIT_DATABASE_URL"].contains("gw_audit_user:audit@127.0.0.1:5432/pg_audit_db")
        );
        assert_eq!(urls["REDIS_URL"], "redis://core:redis@127.0.0.1:6379/0");
        let edge =
            runtime_credentials(&config(), "pg-admin-back", "main", &secrets()).expect("edge");
        assert_eq!(edge.len(), 1);
        assert_eq!(edge["REDIS_URL"], "redis://core:redis@127.0.0.1:6379/0");
        let sandbox =
            runtime_credentials(&config(), "pg-core-sandbox", "main", &secrets()).expect("urls");
        assert!(sandbox["DATABASE_URL"].contains("/pgw_sandbox?"));
        assert!(!sandbox["DATABASE_URL"].contains("options="));
        assert!(!sandbox.contains_key("AUDIT_DATABASE_URL"));
        assert_eq!(sandbox["REDIS_URL"], "redis://core:redis@127.0.0.1:6379/1");
    }

    #[test]
    fn external_tls_uses_operator_ssl_material_not_the_internal_ca() {
        let mut config = config();
        config.database.mode = DatabaseMode::External;
        config.database.tls = true;
        config.database.tls_mode = Some(DatabaseTlsMode::External);
        config.database.ca_cert = Some("/etc/pg/external/ca.crt".to_owned());
        config.database.client_cert = Some("/etc/pg/external/client.crt".to_owned());
        config.database.client_key = Some("/etc/pg/external/client.key".to_owned());
        config.database.sslmode = Some("verify-ca".to_owned());

        let urls = runtime_credentials(&config, "pg-core-back", "main", &secrets()).expect("urls");
        let url = &urls["DATABASE_URL"];
        assert!(url.contains("sslmode=verify-ca"), "{url}");
        assert!(
            url.contains("sslrootcert=%2Fetc%2Fpg%2Fexternal%2Fca.crt"),
            "{url}"
        );
        assert!(
            url.contains("sslcert=%2Fetc%2Fpg%2Fexternal%2Fclient.crt"),
            "{url}"
        );
        assert!(
            url.contains("sslkey=%2Fetc%2Fpg%2Fexternal%2Fclient.key"),
            "{url}"
        );

        let env = migration_env(&config, "main", false, &secrets()).expect("env");
        let map: BTreeMap<_, _> = env.into_iter().collect();
        assert_eq!(map["PGSSLROOTCERT"], "/etc/pg/external/ca.crt");
        assert_eq!(map["PGSSLCERT"], "/etc/pg/external/client.crt");
        assert_eq!(map["PGSSLKEY"], "/etc/pg/external/client.key");
        assert!(!map["PGSSLROOTCERT"].contains("pg-client"));

        // verify-full without an operator CA uses the host root store and never the internal CA.
        config.database.ca_cert = None;
        config.database.client_cert = None;
        config.database.client_key = None;
        config.database.sslmode = Some("verify-full".to_owned());
        let urls = runtime_credentials(&config, "pg-core-back", "main", &secrets()).expect("urls");
        assert_eq!(
            urls["DATABASE_URL"].split('?').nth(1),
            Some("sslmode=verify-full")
        );
        let env = migration_env(&config, "main", false, &secrets()).expect("env");
        assert!(!env.iter().any(|(key, _)| key == "PGSSLROOTCERT"));
    }

    #[test]
    fn disabled_tls_keeps_opportunistic_sslmode_and_no_certificate_paths() {
        let mut config = config();
        config.database.tls = false;
        config.database.tls_mode = Some(DatabaseTlsMode::Off);

        let urls = runtime_credentials(&config, "pg-core-back", "main", &secrets()).expect("urls");
        assert!(
            urls["DATABASE_URL"].ends_with("?sslmode=prefer"),
            "{}",
            urls["DATABASE_URL"]
        );
        let env = migration_env(&config, "main", false, &secrets()).expect("env");
        assert!(!env.iter().any(|(key, _)| key.starts_with("PGSSL")));
    }

    #[test]
    fn migration_env_uses_the_owner_directly_with_role_leaf() {
        let env = migration_env(&config(), "main", false, &secrets()).expect("env");
        let map: BTreeMap<_, _> = env.into_iter().collect();
        assert!(map["DATABASE_URL"].starts_with(&format!(
            "postgres://{}:owner@127.0.0.1:5432/",
            config().database.owner_role
        )));
        assert_eq!(map["MTLS_REQUIRED"], "false");
        assert_eq!(map["PGBOUNCER_ENABLED"], "false");
        assert!(map["PGSSLCERT"].ends_with(&format!("{}.crt", config().database.owner_role)));
        assert!(!map["DATABASE_URL"].contains("app.execution_plane"));

        let sb = migration_env(&config(), "main", true, &secrets()).expect("sandbox env");
        let sb_map: BTreeMap<_, _> = sb.into_iter().collect();
        assert!(sb_map["DATABASE_URL"].contains("options=-c%20app.execution_plane%3DSANDBOX"));
        let block = String::from_utf8(
            stdin_env_block(&map.into_iter().collect::<Vec<_>>()).expect("block"),
        )
        .expect("utf8");
        assert!(block.lines().all(|line| line.contains('=')));
    }

    #[test]
    fn missing_secret_fails_closed() {
        let empty = BTreeMap::new();
        assert!(runtime_credentials(&config(), "pg-core-back", "main", &empty).is_err());
        assert!(runtime_credentials(&config(), "pg-admin-back", "main", &empty).is_err());
        let mut disabled = config();
        disabled.redis.enabled = false;
        assert!(
            runtime_credentials(&disabled, "pg-admin-back", "main", &empty)
                .expect("edge without redis")
                .is_empty()
        );
    }
}
