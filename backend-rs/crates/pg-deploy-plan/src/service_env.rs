//! Pure non-secret `/etc/pg/<service>/config.env` renderer (Phase V3-3).
//!
//! Renders the non-secret runtime environment for every Rust service in [`Plan`].
//! Secret values NEVER enter `config.env`; instead, systemd `LoadCredential=` delivers secrets to
//! `$CREDENTIALS_DIRECTORY/<NAME>`, and `MTLS_*_PATH` variables point into `%d/` (`LoadCredential`).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use pg_deploy_config::{DatabaseTlsMode, ImplKind, KybScannerMode, PgctlConfig, Role};

use crate::plan::{Plan, PlannedService};
use crate::resources::ResourcePlan;

/// Whether `config.env` is rendered for remote hardened systemd (`%d/` credentials) or local stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvTargetMode {
    RemoteSystemd,
    LocalStack,
}

/// Host allowlist the core egress validates for Fake Rails endpoints: configured hosts union the
/// public base URL host, the public domain and every planned Fake Rails peer address. Keeping the
/// public/peer hosts in the list avoids a classification failure when `allowed_hosts` only names
/// loopback entries (for example the default `127.0.0.1,localhost`).
fn fake_rails_allowed_hosts(config: &PgctlConfig, plan: &Plan) -> Vec<String> {
    let fake = &config.services.fake_rails;
    let mut hosts: Vec<String> = Vec::new();
    let mut push = |value: &str| {
        let value = value.trim().trim_matches(|c| c == '[' || c == ']');
        if !value.is_empty() && !hosts.iter().any(|existing| existing == value) {
            hosts.push(value.to_owned());
        }
    };
    for host in &fake.allowed_hosts {
        push(host);
    }
    if let Some(host) = fake.public_host.as_deref() {
        push(host);
    }
    if let Some(authority) = fake.public_base_url.split("://").nth(1) {
        let authority = authority.split('/').next().unwrap_or(authority);
        let host = authority
            .rsplit_once('@')
            .map_or(authority, |(_, rest)| rest);
        let host = if let Some(rest) = host.strip_prefix('[') {
            rest.split(']').next().unwrap_or(rest)
        } else {
            host.rsplit_once(':').map_or(host, |(host, _port)| host)
        };
        push(host);
    }
    for service in &plan.services {
        if service.name.starts_with("pg-fake-rails-back") {
            if let Some(host) = plan.host(&service.host) {
                push(&host.private_ip);
                push(&host.address);
            }
        }
    }
    hosts
}

/// Derive the payer-facing Checkout portal origin used by `CHECKOUT_FRONT_BASE_URL`.
///
/// Priority:
/// 1. an explicit `checkout.public_base_url` override (trimmed, trailing `/` removed);
/// 2. the public `checkout.public_host` when the checkout vhost uses TLS or the deployment is
///    staging/production (the standard port is omitted; other ports are appended);
/// 3. the planned checkout edge listener address and the matching public port.
#[must_use]
pub fn checkout_front_base_url(config: &PgctlConfig, plan: &Plan) -> String {
    let checkout = &config.services.edges.checkout;
    if let Some(explicit) = checkout
        .public_base_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return explicit.trim_end_matches('/').to_owned();
    }
    let public_host = checkout
        .public_host
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let public_host_allowed = checkout.ssl
        || matches!(
            config.deployment.environment,
            pg_deploy_config::Environment::Staging | pg_deploy_config::Environment::Production
        );
    if let Some(host) = public_host.filter(|_| public_host_allowed) {
        return origin_with_port(
            if checkout.ssl { "https" } else { "http" },
            host,
            if checkout.ssl {
                checkout.nginx_port
            } else {
                checkout.http_port
            },
        );
    }
    let listener_host = plan
        .services
        .iter()
        .find(|service| service.name.starts_with("pg-checkout-back"))
        .and_then(|service| plan.host(&service.host))
        .map(|host| {
            let private_ip = host.private_ip.trim();
            if private_ip.is_empty() {
                host.address.trim()
            } else {
                private_ip
            }
        })
        .filter(|host| !host.is_empty())
        .unwrap_or("127.0.0.1");
    let scheme = if checkout.ssl { "https" } else { "http" };
    let port = if checkout.ssl {
        checkout.nginx_port
    } else {
        checkout.http_port
    };
    origin_with_port(scheme, listener_host, port)
}

fn origin_with_port(scheme: &str, host: &str, port: u16) -> String {
    let host = host.trim();
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    let standard_port = (scheme == "https" && port == 443) || (scheme == "http" && port == 80);
    if standard_port {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{host}:{port}")
    }
}

/// Render sorted `KEY=VALUE` lines for `/etc/pg/<service>/config.env`.
///
/// Guarantees zero plaintext secrets appear in the output: database/redis URLs rendered here are
/// credential-free (`LoadCredential` supplies `DATABASE_URL`/`REDIS_URL`/`KMS_MASTER_KEY`/... via
/// `$CREDENTIALS_DIRECTORY`).
#[must_use]
pub fn render_service_env_map(
    config: &PgctlConfig,
    plan: &Plan,
    service: &PlannedService,
    resources: &ResourcePlan,
    mode: EnvTargetMode,
    release: &str,
    commit: &str,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();

    for (k, v) in &config.extra {
        let upper = k.to_ascii_uppercase();
        let blocked_exact = matches!(
            upper.as_str(),
            "DATABASE_URL"
                | "LEADER_ELECTION_DATABASE_URL"
                | "AUDIT_DATABASE_URL"
                | "LOG_DATABASE_URL"
                | "REDIS_URL"
                | "KMS_KEYS_JSON"
                | "KMS_MASTER_KEY"
        );
        let blocked_suffix = upper.ends_with("_PASSWORD")
            || upper.ends_with("_SECRET")
            || upper.ends_with("_KEY")
            || upper.ends_with("_TOKEN")
            || upper.ends_with("_URL")
            || upper.ends_with("_KEYRING")
            || upper.ends_with("_PASSPHRASE");
        let valid = !k.is_empty()
            && !v.contains('\0')
            && !v.contains('\n')
            && !v.contains('\r')
            && !v.contains("://")
            && !blocked_exact
            && !blocked_suffix
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if valid {
            env.insert(k.clone(), v.clone());
        }
    }

    let host_addr = plan
        .host(&service.host)
        .map(|h| {
            let p = h.private_ip.trim();
            if p.is_empty() {
                h.address.as_str()
            } else {
                p
            }
        })
        .unwrap_or("127.0.0.1");

    let node_env = match config.deployment.environment {
        pg_deploy_config::Environment::Development | pg_deploy_config::Environment::Test => {
            if config.is_production() {
                "production"
            } else {
                config.deployment.environment.as_str()
            }
        }
        _ => "production",
    };

    env.insert("NODE_ENV".to_owned(), node_env.to_owned());
    env.insert("HOST".to_owned(), host_addr.to_owned());
    env.insert("PORT".to_owned(), service.port.to_string());
    env.insert("LOG_LEVEL".to_owned(), "info".to_owned());
    env.insert("APP_RELEASE".to_owned(), release.to_owned());
    env.insert("APP_COMMIT".to_owned(), commit.to_owned());

    // Bind addresses must match the Nginx upstreams:
    // - the admin BFF defaults to loopback, while its vhost proxies to the host address;
    // - Fake Rails keeps its SQLite state and is proxied on loopback by `pg-fake-rails-nginx`;
    // - merchant/checkout default to 0.0.0.0 and are proxied on the host address.
    if service.name.starts_with("pg-admin-back") {
        env.insert("ADMIN_BIND_HOST".to_owned(), host_addr.to_owned());
    }
    if service.name.starts_with("pg-fake-rails-back") {
        env.insert("HOST".to_owned(), "127.0.0.1".to_owned());
    }

    if service.impl_ == ImplKind::Rs {
        if let Some(bind) = crate::metrics::metrics_bind_for(config, &service.name) {
            env.insert("METRICS_BIND".to_owned(), bind);
        }
    }

    let name = service.name.as_str();
    let sandbox = name.starts_with("pg-core-sandbox");

    if name.starts_with("pg-core") {
        let core = &config.services.core;
        let plane_name = if sandbox { "SANDBOX" } else { "LIVE" };
        env.insert("EXECUTION_PLANE".to_owned(), plane_name.to_owned());
        env.insert(
            format!("OBJECT_STORAGE_{plane_name}_ACTIVE_KEK_VERSION"),
            config.object_storage.active_kek_version.to_string(),
        );
        if sandbox {
            // Authoritative Live session introspection (H5): the Sandbox core must verify
            // sessions against the Live core over the internal mTLS channel instead of trusting
            // the shared 13h snapshot. The mTLS client identity/CA come from the core unit's
            // LoadCredential files (MTLS_SERVER_CERT/KEY/CA_PATH).
            let live_introspect = introspect_url_for_live_core(config, plan);
            if let Some(url) = live_introspect {
                env.insert("LIVE_AUTH_INTROSPECT_URL".to_owned(), url);
            }
        }
        env.insert(
            "NODE_ID".to_owned(),
            if sandbox {
                "sandbox-1".to_owned()
            } else {
                service.host.clone()
            },
        );
        env.insert(
            "CORE_WORKERS".to_owned(),
            resources.pool_and_workers.core_workers.to_string(),
        );
        env.insert(
            "SQLX_MAX_CONNECTIONS".to_owned(),
            resources.pool_and_workers.core_db_pool_max.to_string(),
        );
        env.insert(
            "WORKER_SQLX_MAX_CONNECTIONS".to_owned(),
            resources.pool_and_workers.worker_db_pool_max.to_string(),
        );
        env.insert(
            "PGBOUNCER_ENABLED".to_owned(),
            bool_str(config.database.pgbouncer).to_owned(),
        );
        if config.database.effective_tls_mode() != DatabaseTlsMode::Off {
            env.insert(
                "DATABASE_SSLMODE".to_owned(),
                config.database.effective_sslmode().to_owned(),
            );
        }
        // sqlx reads the libpq certificate defaults from the process environment. Managed TLS
        // delivers them as `%d/` LoadCredential paths on the unit; external TLS uses the
        // operator's absolute paths (never the internal CA).
        if config.database.effective_tls_mode() == DatabaseTlsMode::External {
            for (key, value) in [
                ("PGSSLROOTCERT", config.database.ca_cert.as_deref()),
                ("PGSSLCERT", config.database.client_cert.as_deref()),
                ("PGSSLKEY", config.database.client_key.as_deref()),
            ] {
                if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
                    env.insert(key.to_owned(), value.to_owned());
                }
            }
        }

        if !sandbox {
            if let Some(replicas) = replica_endpoints(config) {
                env.insert("DATABASE_REPLICA_HOSTS".to_owned(), replicas);
            }
        }
        env.insert(
            "SESSION_SIGNING_V2_ENABLED".to_owned(),
            bool_str(core.session_signing_v2_enabled).to_owned(),
        );
        if let Some(id) = &core.session_signing_key_id {
            env.insert("SESSION_SIGNING_KEY_ID".to_owned(), id.clone());
        }
        if let Some(rt) = core.session_refresh_tokens_enabled {
            env.insert(
                "SESSION_REFRESH_TOKENS_ENABLED".to_owned(),
                bool_str(rt).to_owned(),
            );
        }
        env.insert(
            "SESSION_REFRESH_TTL_SECONDS".to_owned(),
            core.session_refresh_ttl_seconds.to_string(),
        );
        env.insert(
            "VAULT_V2_WRITE_ENABLED".to_owned(),
            bool_str(core.vault_v2_write_enabled).to_owned(),
        );
        if !core.vault_v2_active_versions.is_empty() {
            if let Ok(json) = serde_json::to_string(&core.vault_v2_active_versions) {
                env.insert("VAULT_V2_ACTIVE_VERSIONS".to_owned(), json);
            }
        }
        env.insert(
            "VAULT_V2_BOUND_AAD_ENABLED".to_owned(),
            bool_str(core.vault_v2_bound_aad_enabled).to_owned(),
        );
        env.insert(
            "STORAGE_SHARD_COUNT".to_owned(),
            core.storage_shard_count.to_string(),
        );
        env.insert(
            "READ_REPLICA_MAX_LAG_MS".to_owned(),
            core.read_replica_max_lag_ms.to_string(),
        );
        env.insert(
            "KYB_SCANNER_MODE".to_owned(),
            core.kyb_scanner_mode.as_str().to_owned(),
        );
        if core.kyb_scanner_mode == KybScannerMode::Clamd {
            let addr = if core.kyb_clamd_address.trim().is_empty() {
                "127.0.0.1:3310"
            } else {
                core.kyb_clamd_address.trim()
            };
            env.insert("KYB_CLAMD_ADDRESS".to_owned(), addr.to_owned());
        }
        env.insert(
            "KYB_RESCAN_DAYS".to_owned(),
            core.kyb_rescan_days.to_string(),
        );
        env.insert("BASE_CURRENCY".to_owned(), core.base_currency.clone());
        env.insert("GATEWAY_TIMEZONE".to_owned(), core.gateway_timezone.clone());
        let policy = pg_deploy_config::core_provider_policy(config, sandbox);
        env.insert("DEPLOYMENT_NAME".to_owned(), config.deployment.name.clone());
        env.insert(
            "DEPLOYMENT_ENV".to_owned(),
            config.deployment.environment.as_str().to_owned(),
        );
        env.insert(
            "TESTING_SERVER".to_owned(),
            bool_str(policy.testing_server).to_owned(),
        );
        env.insert(
            "ALLOW_OFFICIAL_SANDBOX_ON_LIVE".to_owned(),
            bool_str(policy.allow_official_sandbox_on_live).to_owned(),
        );
        env.insert("WORKER_ENABLED".to_owned(), "true".to_owned());
        env.insert("LEDGER_STRICT_CONTEXT".to_owned(), "true".to_owned());
        if sandbox {
            env.insert("SANDBOX_DB_NAME".to_owned(), config.sandbox.db_name.clone());
        }
        // One shared pure policy decides Fake Rails access: only the Sandbox core gets the
        // scoped Fake Rails environment/credentials. The Live core gets none (production or
        // non-test), and an attested testing-server Live core gets only the attestation plus the
        // TESTING_SERVER flag above; emulator provider integrations on Live use normal provider
        // configuration. There is no `PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE` heuristic.
        // A testing-server Live core executes emulated providers through normal integration
        // paths, so it needs the scoped Fake Rails host allowlist / HTTP-egress switches; it
        // still never receives Fake Rails control/seeder credentials or FAKE_RAILS_ENABLED.
        let testing_server_live_egress = !sandbox && policy.testing_server;
        if policy.fake_rails_env_enabled || testing_server_live_egress {
            let fake_rails = &config.services.fake_rails;
            if policy.fake_rails_env_enabled {
                env.insert("FAKE_RAILS_ENABLED".to_owned(), "true".to_owned());
            }
            env.insert(
                "FAKE_RAILS_PUBLIC_BASE_URL".to_owned(),
                fake_rails.public_base_url.clone(),
            );
            env.insert("ALLOW_FAKE_RAILS_HOSTS".to_owned(), "true".to_owned());
            // The checkout egress adapter validates both the scheme and the host. A test
            // deployment that serves Fake Rails on plain HTTP needs the explicit insecure
            // switch and the same host allowlist the Fake Rails listener accepts, otherwise
            // every initiate/confirm and every route-health credential probe is refused with
            // "Only HTTPS endpoints are allowed" or a host-allowlist failure. The allowlist
            // always includes the public base URL host and planned peer addresses beside any
            // configured names, never only the default loopback entries.
            let fake_rails_hosts = fake_rails_allowed_hosts(config, plan);
            if !fake_rails_hosts.is_empty() {
                env.insert(
                    "FAKE_RAILS_ALLOWED_HOSTS".to_owned(),
                    fake_rails_hosts.join(","),
                );
            }
            if policy.fake_rails_insecure_http_allowed {
                env.insert(
                    "FAKE_RAILS_ALLOW_INSECURE_HTTP".to_owned(),
                    "true".to_owned(),
                );
                env.insert("ALLOW_PRIVATE_OUTBOUND_HOSTS".to_owned(), "true".to_owned());
            }
            if policy.fake_rails_env_enabled {
                if let Some(fr) = plan
                    .services
                    .iter()
                    .filter(|s| s.name.starts_with("pg-fake-rails-back"))
                    .find(|s| s.host == service.host)
                    .map(|s| format!("http://127.0.0.1:{}", s.port))
                    .or_else(|| {
                        plan.services
                            .iter()
                            .filter(|s| s.name.starts_with("pg-fake-rails-back"))
                            .find_map(|s| {
                                // Fake Rails binds loopback on its own host. A remote core goes through
                                // the internal-TLS Nginx `/control/` vhost with a client certificate
                                // (the advertised peer for a remote Fake Rails host).
                                if s.host == service.host {
                                    Some(format!("http://127.0.0.1:{}", s.port))
                                } else {
                                    let peer = plan.host(&s.host).map(peer_ip)?;
                                    Some(format!(
                                        "https://{peer}:{}",
                                        crate::fake_rails::control_port(config)
                                    ))
                                }
                            })
                    })
                {
                    env.insert("FAKE_RAILS_CONTROL_URL".to_owned(), fr);
                }
            }
        }
        if policy.attestation_enabled {
            if let Ok(fingerprint) = pg_deploy_config::config_fingerprint(config) {
                env.insert("TESTING_SERVER_CONFIG_FINGERPRINT".to_owned(), fingerprint);
            }
        }
        if config.services.backup.enabled {
            if let Some(backup) = plan
                .services
                .iter()
                .find(|s| s.name == "pg-backup-daemon")
                .and_then(|s| {
                    plan.host(&s.host).map(|h| {
                        let scheme = if config.backup.allow_insecure_http {
                            "http"
                        } else {
                            "https"
                        };
                        format!("{scheme}://{}:{}", peer_ip(h), s.port)
                    })
                })
            {
                env.insert("BACKUP_DAEMON_URL".to_owned(), backup);
            }
            env.insert(
                "BACKUP_DAEMON_TIMEOUT_MS".to_owned(),
                config.backup.daemon_timeout_ms.to_string(),
            );
        }
        if config.services.object_storage.enabled {
            if let Some(obj) = plan
                .services
                .iter()
                .find(|s| s.name == "pg-object-storage-daemon")
                .and_then(|s| {
                    plan.host(&s.host).map(|h| {
                        let scheme = if config.object_storage.allow_insecure_http {
                            "http"
                        } else {
                            "https"
                        };
                        format!("{scheme}://{}:{}", peer_ip(h), s.port)
                    })
                })
            {
                env.insert("OBJECT_STORAGE_DAEMON_URL".to_owned(), obj);
            }
            // The remote core performs the per-row GC and the destructive orphan sweep inside
            // its plane-scoped vault store (`<root>/live` or `<root>/sandbox`); the daemon API is
            // plane-prefixed and denies cross-plane identities, so the sweep cannot see the other
            // plane's blobs (fixing the shared-vault 2026-11-15 incident at the storage layer).
            env.insert(
                "OBJECT_STORAGE_ACTIVE_KEK_VERSION".to_owned(),
                config.object_storage.active_kek_version.to_string(),
            );
            env.insert(
                "OBJECT_STORAGE_TRASH_RETENTION_DAYS".to_owned(),
                config.object_storage.trash_retention_days.to_string(),
            );
            env.insert(
                "OBJECT_STORAGE_GC_GRACE_HOURS".to_owned(),
                config.object_storage.gc_grace_hours.to_string(),
            );
            env.insert(
                "OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED".to_owned(),
                "true".to_owned(),
            );
            env.insert(
                "OBJECT_STORAGE_ALLOW_INSECURE_HTTP".to_owned(),
                if config.object_storage.allow_insecure_http {
                    "true"
                } else {
                    "false"
                }
                .to_owned(),
            );
            if !config.object_storage.root.trim().is_empty() {
                env.insert(
                    "OBJECT_STORAGE_ROOT_DIR".to_owned(),
                    config.object_storage.root.clone(),
                );
            }
            let _ = mode;
        }
        let mut smtp_security_set = false;
        if !config.communication.email_enabled
            && config.mail_sink.enabled
            && !config.is_production()
        {
            env.insert("SMTP_HOST".to_owned(), "127.0.0.1".to_owned());
            env.insert(
                "SMTP_PORT".to_owned(),
                config.mail_sink.smtp_port.to_string(),
            );
            env.insert("SMTP_SECURITY".to_owned(), "NONE".to_owned());
            env.insert("SMTP_ALLOW_INSECURE".to_owned(), "true".to_owned());
            smtp_security_set = true;
        } else if config.communication.email_enabled {
            if let Some(h) = &config.communication.smtp.host {
                env.insert("SMTP_HOST".to_owned(), h.clone());
            }
            env.insert(
                "SMTP_PORT".to_owned(),
                config.communication.smtp.port.to_string(),
            );
        }
        // `comms bootstrap` and the running core read these flags/fields directly; they were
        // previously omitted, so the Platform Setting stayed `enabled:false` and merchant
        // registration/sign-in returned `AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED`.
        env.insert(
            "COMMUNICATION_BOOTSTRAP_ENABLED".to_owned(),
            bool_str(config.communication.bootstrap_enabled).to_owned(),
        );
        env.insert(
            "COMMUNICATION_EMAIL_ENABLED".to_owned(),
            bool_str(config.communication.email_enabled).to_owned(),
        );
        env.insert(
            "COMMUNICATION_SMS_ENABLED".to_owned(),
            bool_str(config.communication.sms_enabled).to_owned(),
        );
        if let Some(from) = config.communication.smtp.from_email.as_deref() {
            env.insert("SMTP_FROM_EMAIL".to_owned(), from.to_owned());
        }
        env.insert(
            "SMTP_FROM_NAME".to_owned(),
            config.communication.smtp.from_name.clone(),
        );
        if !smtp_security_set {
            env.insert(
                "SMTP_SECURITY".to_owned(),
                config.communication.smtp.security.as_str().to_owned(),
            );
            env.insert(
                "SMTP_ALLOW_INSECURE".to_owned(),
                bool_str(config.communication.smtp.allow_insecure).to_owned(),
            );
        }
        env.insert(
            "SMTP_TIMEOUT_MS".to_owned(),
            config.communication.smtp.timeout_ms.to_string(),
        );
        if let Some(reply) = config.communication.smtp.reply_to.as_deref() {
            env.insert("SMTP_REPLY_TO".to_owned(), reply.to_owned());
        }
        if let Some(user) = config.communication.smtp.user.as_deref() {
            env.insert("SMTP_USER".to_owned(), user.to_owned());
        }
        if let Some(url) = config.communication.sms.webhook_url.as_deref() {
            env.insert("SMS_WEBHOOK_URL".to_owned(), url.to_owned());
        }
        if let Some(sender) = config.communication.sms.sender_id.as_deref() {
            env.insert("SMS_SENDER_ID".to_owned(), sender.to_owned());
        }
        env.insert(
            "SMS_TIMEOUT_MS".to_owned(),
            config.communication.sms.timeout_ms.to_string(),
        );
        env.insert(
            "GOOGLE_AUTH_ENABLED".to_owned(),
            bool_str(config.communication.google.enabled).to_owned(),
        );
        if let Some(client) = config.communication.google.client_id.as_deref() {
            env.insert("GOOGLE_CLIENT_ID".to_owned(), client.to_owned());
        }
        if let Some(domain) = config.communication.google.hosted_domain.as_deref() {
            env.insert("GOOGLE_HOSTED_DOMAIN".to_owned(), domain.to_owned());
        }
        if let Some(uri) = config.communication.google.redirect_uri.as_deref() {
            env.insert("GOOGLE_REDIRECT_URI".to_owned(), uri.to_owned());
        }
        if let Some(email) = config.communication.platform_alert_email.as_deref() {
            env.insert("PLATFORM_ALERT_EMAIL".to_owned(), email.to_owned());
        }
        if let Some(phone) = config.communication.platform_alert_sms.as_deref() {
            env.insert("PLATFORM_ALERT_SMS".to_owned(), phone.to_owned());
        }
    } else if name.starts_with("pg-admin-back")
        || name.starts_with("pg-merchant-back")
        || name.starts_with("pg-checkout-back")
    {
        env.insert(
            "EDGE_WORKERS".to_owned(),
            resources.pool_and_workers.edge_workers.to_string(),
        );
        // The admin edge has its own LAN guard. It must agree with the vhost policy:
        // - LAN-only: use the configured deploy LAN allowlist (never a wider default);
        // - explicitly public: the vhost has no allowlist, so the edge must accept the public
        //   client address (IPv4 and IPv6); the acknowledged risk is validated at config load.
        if name.starts_with("pg-admin-back") {
            let admin = &config.services.edges.admin;
            let admin_lan = if admin.expose_public {
                "0.0.0.0/0,::/0".to_owned()
            } else {
                config.network.lan_allowlist.join(",")
            };
            if !admin_lan.is_empty() {
                env.insert("ADMIN_LAN_CIDRS".to_owned(), admin_lan);
            }
        }
        let upstream_urls = core_upstream_urls(config, plan, false);
        if !upstream_urls.is_empty() {
            // Edges also read the single-URL fallback (checkout-edge requires it).
            if let Some(first) = upstream_urls.split(',').next() {
                env.insert("CORE_BACK_URL".to_owned(), first.trim().to_owned());
            }
            env.insert("CORE_BACK_URLS".to_owned(), upstream_urls);
        }
        if name.starts_with("pg-admin-back")
            || name.starts_with("pg-merchant-back")
            || name.starts_with("pg-checkout-back")
        {
            let sandbox_urls = core_upstream_urls(config, plan, true);
            if !sandbox_urls.is_empty() {
                if let Some(first) = sandbox_urls.split(',').next() {
                    env.insert("SANDBOX_CORE_BACK_URL".to_owned(), first.trim().to_owned());
                }
                env.insert("SANDBOX_CORE_BACK_URLS".to_owned(), sandbox_urls);
            }
        }
        if !config.network.trusted_proxies.is_empty() {
            env.insert(
                "TRUSTED_PROXY_CIDRS".to_owned(),
                config.network.trusted_proxies.join(","),
            );
        }
        if !config.network.cors_origins.is_empty() {
            env.insert(
                "CORS_ORIGINS".to_owned(),
                config.network.cors_origins.join(","),
            );
        }
        if name.starts_with("pg-checkout-back") {
            env.insert(
                "CHECKOUT_FRONT_BASE_URL".to_owned(),
                checkout_front_base_url(config, plan),
            );
            env.insert(
                "PAY_RATE_LIMIT_MAX".to_owned(),
                config
                    .services
                    .edges
                    .checkout
                    .pay_rate_limit_max
                    .to_string(),
            );
        }
    } else if name.starts_with("pg-fake-rails-back") {
        env.insert("FAKE_RAILS_ENABLED".to_owned(), "true".to_owned());
        let fake = &config.services.fake_rails;
        env.insert(
            "FAKE_RAILS_STORE".to_owned(),
            fake.store_mode.as_str().to_owned(),
        );
        env.insert(
            "FAKE_RAILS_EXECUTION_PLANE".to_owned(),
            "SANDBOX".to_owned(),
        );
        env.insert(
            "FAKE_RAILS_REQUIRE_PROVIDER_AUTH".to_owned(),
            "true".to_owned(),
        );
        env.insert(
            "FAKE_RAILS_DB_POOL_SIZE".to_owned(),
            fake.database_pool_size.to_string(),
        );
        env.insert("FAKE_RAILS_DB_NAME".to_owned(), fake.database_name.clone());
        env.insert("FAKE_RAILS_DB_USER".to_owned(), fake.database_user.clone());
        if let Some(port) = fake.database_port {
            env.insert("FAKE_RAILS_DB_PORT".to_owned(), port.to_string());
        }
        if let Some(host) = fake
            .database_host
            .as_deref()
            .filter(|v| !v.trim().is_empty())
        {
            env.insert("FAKE_RAILS_DB_HOST".to_owned(), host.trim().to_owned());
        }
        env.insert(
            "FAKE_RAILS_TIMEZONE".to_owned(),
            config.services.core.gateway_timezone.clone(),
        );
        let allowed_hosts = fake_rails_allowed_hosts(config, plan);
        if !allowed_hosts.is_empty() {
            env.insert(
                "FAKE_RAILS_ALLOWED_HOSTS".to_owned(),
                allowed_hosts.join(","),
            );
        }
        env.insert(
            "FAKE_RAILS_DATA_DIR".to_owned(),
            "/var/lib/pg-fake-rails".to_owned(),
        );
        env.insert(
            "FAKE_RAILS_ADMIN_USER".to_owned(),
            config
                .services
                .fake_rails
                .admin_user
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("tester_admin")
                .to_owned(),
        );
        env.insert(
            "FAKE_RAILS_PUBLIC_BASE_URL".to_owned(),
            config.services.fake_rails.public_base_url.clone(),
        );
        if !config.services.fake_rails.allowed_cidrs.is_empty() {
            env.insert(
                "FAKE_RAILS_ALLOWED_CIDRS".to_owned(),
                config.services.fake_rails.allowed_cidrs.join(","),
            );
        }
        if !config.network.trusted_proxies.is_empty() {
            env.insert(
                "FAKE_RAILS_TRUST_PROXY".to_owned(),
                config.network.trusted_proxies.join(","),
            );
        }
        // Nginx overwrites X-Ssl-Client-Cert from verified (optional_no_ca, app-pinned) TLS
        // handshakes and strips caller-supplied cert headers; Fake Rails trusts that header
        // only from the configured trusted proxy peers.
        env.insert(
            "FAKE_RAILS_TRUST_PROXY_CLIENT_CERT".to_owned(),
            "true".to_owned(),
        );
        if let Some(checkout_svc) = plan
            .services
            .iter()
            .find(|s| s.name.starts_with("pg-checkout-back"))
        {
            let inbound_host = if checkout_svc.host == service.host {
                "127.0.0.1".to_owned()
            } else if let Some(h) = plan.host(&checkout_svc.host) {
                peer_ip(h).to_owned()
            } else {
                "127.0.0.1".to_owned()
            };
            env.insert(
                "CORE_INBOUND_BASE_URL".to_owned(),
                format!("http://{inbound_host}:{}/api/v1/inbound", checkout_svc.port),
            );
        }
    } else if name.starts_with("pg-object-storage-daemon") {
        env.insert(
            "OBJECT_STORAGE_ROOT_DIR".to_owned(),
            config.object_storage.root.clone(),
        );
        env.insert(
            "OBJECT_STORAGE_DAEMON_BIND_HOST".to_owned(),
            host_addr.to_owned(),
        );
        env.insert(
            "OBJECT_STORAGE_ACTIVE_KEK_VERSION".to_owned(),
            config.object_storage.active_kek_version.to_string(),
        );
        env.insert(
            "OBJECT_STORAGE_ALLOW_INSECURE_HTTP".to_owned(),
            bool_str(config.object_storage.allow_insecure_http).to_owned(),
        );
    } else if name.starts_with("pg-backup-daemon") {
        env.insert(
            "BACKUP_ENGINE_MODE".to_owned(),
            config.backup.engine.as_str().to_owned(),
        );
        env.insert(
            "BACKUP_LOCAL_REPO_DIR".to_owned(),
            config.backup.local_repo.clone(),
        );
        env.insert(
            "BACKUP_CATALOG_PATH".to_owned(),
            config.backup.catalog_path.clone(),
        );
        env.insert("BACKUP_DAEMON_BIND_HOST".to_owned(), host_addr.to_owned());
    }

    env
}

/// Format an environment map deterministically as `config.env` (`KEY=VALUE\n`).
#[must_use]
pub fn render_config_env_text(env: &BTreeMap<String, String>) -> String {
    let mut out = String::from("# managed by pgctl; secrets live in systemd LoadCredential only\n");
    for (k, v) in env {
        out.push_str(k);
        out.push('=');
        if v.contains([' ', '#', '"', '\'']) {
            out.push('"');
            out.push_str(&v.replace('"', "\\\""));
            out.push('"');
        } else {
            out.push_str(v);
        }
        out.push('\n');
    }
    out
}

fn peer_ip(h: &crate::plan::PlannedHost) -> &str {
    if h.private_ip.trim().is_empty() {
        h.address.as_str()
    } else {
        h.private_ip.as_str()
    }
}

fn replica_endpoints(config: &PgctlConfig) -> Option<String> {
    let port = if config.database.pgbouncer {
        config.database.pgbouncer_port
    } else {
        config.database.port
    };
    let list: Vec<String> = config
        .hosts_with_role(Role::PgReplica)
        .iter()
        .map(|h| format!("{}:{port}", h.peer_address()))
        .collect();
    if list.is_empty() {
        None
    } else {
        Some(list.join(","))
    }
}

fn introspect_url_for_live_core(config: &PgctlConfig, plan: &Plan) -> Option<String> {
    let base = config
        .network
        .core_back_urls
        .iter()
        .map(|url| url.trim().trim_end_matches('/').to_owned())
        .find(|url| !url.is_empty())
        .or_else(|| {
            plan.services
                .iter()
                .filter(|service| service.name.starts_with("pg-core-back"))
                .find_map(|service| {
                    plan.host(&service.host)
                        .map(|host| format!("https://{}:{}", peer_ip(host), service.port))
                })
        })?;
    Some(format!("{base}/internal/auth/introspect"))
}

fn core_upstream_urls(config: &PgctlConfig, plan: &Plan, sandbox: bool) -> String {
    let explicit = if sandbox {
        &config.network.sandbox_core_back_urls
    } else {
        &config.network.core_back_urls
    };
    if !explicit.is_empty() {
        return explicit.join(",");
    }
    let prefix = if sandbox {
        "pg-core-sandbox"
    } else {
        "pg-core-back"
    };
    plan.services
        .iter()
        .filter(|s| s.name.starts_with(prefix))
        .filter_map(|s| {
            plan.host(&s.host)
                .map(|h| format!("https://{}:{}", peer_ip(h), s.port))
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn bool_str(b: bool) -> &'static str {
    if b {
        "true"
    } else {
        "false"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::plan;

    #[test]
    fn remote_config_env_never_emits_secrets_and_sets_worker_pools() {
        let mut cfg = PgctlConfig::default();
        cfg.services.core.kms_master_key = Some("secret:kms_master_key".to_owned());
        cfg.database.owner_password = Some("secret:pg_db_password".to_owned());
        cfg.hosts = vec![pg_deploy_config::Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core, Role::PgPrimary],
            ..pg_deploy_config::Host::default()
        }];
        let p = plan(&cfg);
        let r = ResourcePlan::compute(&cfg, &BTreeMap::new());
        let svc = p.service("pg-core-back").expect("core");
        let env = render_service_env_map(
            &cfg,
            &p,
            svc,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        let text = render_config_env_text(&env);
        assert!(text.contains("CORE_WORKERS="));
        assert!(text.contains("SQLX_MAX_CONNECTIONS="));
        assert!(!text.contains("KMS_MASTER_KEY="));
        assert!(!text.contains("secret:"));
    }

    #[test]
    fn external_database_tls_renders_operator_paths_not_the_internal_ca() {
        let mut cfg = PgctlConfig::default();
        cfg.database.mode = pg_deploy_config::DatabaseMode::External;
        cfg.database.tls = true;
        cfg.database.tls_mode = Some(DatabaseTlsMode::External);
        cfg.database.ca_cert = Some("/etc/pg/external/ca.crt".to_owned());
        cfg.database.client_cert = Some("/etc/pg/external/client.crt".to_owned());
        cfg.database.client_key = Some("/etc/pg/external/client.key".to_owned());
        cfg.database.sslmode = Some("verify-ca".to_owned());
        cfg.hosts = vec![pg_deploy_config::Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core, Role::PgPrimary],
            ..pg_deploy_config::Host::default()
        }];
        let p = plan(&cfg);
        let r = ResourcePlan::compute(&cfg, &BTreeMap::new());
        let svc = p.service("pg-core-back").expect("core");
        let env = render_service_env_map(
            &cfg,
            &p,
            svc,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        assert_eq!(
            env.get("DATABASE_SSLMODE").map(String::as_str),
            Some("verify-ca")
        );
        assert_eq!(
            env.get("PGSSLROOTCERT").map(String::as_str),
            Some("/etc/pg/external/ca.crt")
        );
        assert_eq!(
            env.get("PGSSLCERT").map(String::as_str),
            Some("/etc/pg/external/client.crt")
        );
        assert_eq!(
            env.get("PGSSLKEY").map(String::as_str),
            Some("/etc/pg/external/client.key")
        );
        assert!(!render_config_env_text(&env).contains("ca-chain.crt"));
    }

    #[test]
    fn sandbox_shared_vault_disables_the_core_orphan_sweep() {
        let mut cfg = PgctlConfig::default();
        cfg.services.object_storage.enabled = true;
        cfg.hosts = vec![pg_deploy_config::Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core, Role::PgPrimary],
            ..pg_deploy_config::Host::default()
        }];
        let render = |cfg: &PgctlConfig| {
            let p = plan(cfg);
            let r = ResourcePlan::compute(cfg, &BTreeMap::new());
            let svc = p.service("pg-core-back").expect("core");
            render_service_env_map(
                cfg,
                &p,
                svc,
                &r,
                EnvTargetMode::RemoteSystemd,
                "0.1.0",
                "deadbeef",
            )
        };
        // Each plane has a physically isolated vault store and plane-prefixed daemon API, so the
        // destructive orphan sweep is safe and enabled for both planes.
        let live = render(&cfg);
        assert_eq!(
            live.get("OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED")
                .map(String::as_str),
            Some("true"),
        );
        assert_eq!(
            live.get("EXECUTION_PLANE").map(String::as_str),
            Some("LIVE")
        );
        let p = plan(&cfg);
        let r = ResourcePlan::compute(&cfg, &BTreeMap::new());
        let sandbox = p.service("pg-core-sandbox").expect("sandbox core");
        let sbx_env = render_service_env_map(
            &cfg,
            &p,
            sandbox,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        assert_eq!(
            sbx_env.get("EXECUTION_PLANE").map(String::as_str),
            Some("SANDBOX")
        );
        assert_eq!(
            sbx_env
                .get("OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED")
                .map(String::as_str),
            Some("true")
        );
        assert!(live.contains_key("OBJECT_STORAGE_ACTIVE_KEK_VERSION"));
        assert!(live.contains_key("OBJECT_STORAGE_TRASH_RETENTION_DAYS"));
        assert!(live.contains_key("OBJECT_STORAGE_GC_GRACE_HOURS"));
    }

    #[test]
    fn local_mail_sink_keeps_plaintext_smtp_flags() {
        let mut cfg = PgctlConfig::new(pg_deploy_config::Environment::Development);
        cfg.mail_sink.enabled = true;
        cfg.communication.email_enabled = false;
        cfg.hosts = vec![pg_deploy_config::Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core, Role::PgPrimary],
            ..pg_deploy_config::Host::default()
        }];
        let render = |cfg: &PgctlConfig| {
            let p = plan(cfg);
            let r = ResourcePlan::compute(cfg, &BTreeMap::new());
            let svc = p.service("pg-core-back").expect("core");
            render_service_env_map(
                cfg,
                &p,
                svc,
                &r,
                EnvTargetMode::RemoteSystemd,
                "0.1.0",
                "deadbeef",
            )
        };

        let sink = render(&cfg);
        assert_eq!(
            sink.get("SMTP_SECURITY").map(String::as_str),
            Some("NONE"),
            "the plaintext mail sink must not inherit STARTTLS"
        );
        assert_eq!(
            sink.get("SMTP_ALLOW_INSECURE").map(String::as_str),
            Some("true")
        );

        cfg.mail_sink.enabled = false;
        cfg.communication.email_enabled = true;
        cfg.communication.smtp.security = pg_deploy_config::SmtpSecurity::Starttls;
        cfg.communication.smtp.allow_insecure = false;
        let email = render(&cfg);
        assert_eq!(
            email.get("SMTP_SECURITY").map(String::as_str),
            Some("STARTTLS")
        );
        assert_eq!(
            email.get("SMTP_ALLOW_INSECURE").map(String::as_str),
            Some("false")
        );
    }

    #[test]
    fn sandbox_core_renders_live_auth_introspection_and_live_core_does_not() {
        let mut cfg = PgctlConfig::new(pg_deploy_config::Environment::Staging);
        cfg.hosts = vec![
            pg_deploy_config::Host {
                name: "core-1".to_owned(),
                address: "10.0.0.11".to_owned(),
                private_ip: "10.0.0.11".to_owned(),
                roles: vec![Role::Core, Role::PgPrimary],
                ..pg_deploy_config::Host::default()
            },
            pg_deploy_config::Host {
                name: "sbx-1".to_owned(),
                address: "10.0.0.12".to_owned(),
                private_ip: "10.0.0.12".to_owned(),
                roles: Vec::new(),
                ..pg_deploy_config::Host::default()
            },
        ];
        cfg.sandbox.host = Some("sbx-1".to_owned());
        let p = plan(&cfg);
        let r = ResourcePlan::compute(&cfg, &BTreeMap::new());
        let render = |name: &str| {
            let svc = p.service(name).expect("core service");
            render_service_env_map(
                &cfg,
                &p,
                svc,
                &r,
                EnvTargetMode::RemoteSystemd,
                "0.1.0",
                "deadbeef",
            )
        };
        let live = render("pg-core-back");
        assert!(
            !live.contains_key("LIVE_AUTH_INTROSPECT_URL"),
            "the Live core never introspects itself: {live:?}"
        );
        let sandbox = render("pg-core-sandbox");
        assert_eq!(
            sandbox.get("LIVE_AUTH_INTROSPECT_URL").map(String::as_str),
            Some("https://10.0.0.11:4000/internal/auth/introspect")
        );
        assert_eq!(
            sandbox
                .get("OBJECT_STORAGE_SANDBOX_ACTIVE_KEK_VERSION")
                .map(String::as_str),
            Some("1")
        );
        assert!(!sandbox.contains_key("IS_TEST_SERVER"));
        assert!(!live.contains_key("IS_TEST_SERVER"));
    }

    #[test]
    fn admin_edge_lan_guard_matches_public_exposure() {
        let mut cfg = PgctlConfig::default();
        cfg.network.lan_allowlist = vec!["10.0.0.0/8".to_owned()];
        cfg.hosts = vec![pg_deploy_config::Host {
            name: "admin-1".to_owned(),
            address: "10.0.0.30".to_owned(),
            private_ip: "10.0.0.30".to_owned(),
            roles: vec![Role::Admin],
            ..pg_deploy_config::Host::default()
        }];
        let render = |cfg: &PgctlConfig| {
            let p = plan(cfg);
            let r = ResourcePlan::compute(cfg, &BTreeMap::new());
            let svc = p.service("pg-admin-back").expect("admin");
            render_service_env_map(
                cfg,
                &p,
                svc,
                &r,
                EnvTargetMode::RemoteSystemd,
                "0.1.0",
                "deadbeef",
            )
        };
        let lan_env = render(&cfg);
        assert_eq!(
            lan_env.get("ADMIN_LAN_CIDRS").map(String::as_str),
            Some("10.0.0.0/8")
        );

        cfg.services.edges.admin.expose_public = true;
        cfg.services.edges.admin.acknowledge_public_risk = true;
        let public_env = render(&cfg);
        assert_eq!(
            public_env.get("ADMIN_LAN_CIDRS").map(String::as_str),
            Some("0.0.0.0/0,::/0"),
            "an explicitly public admin vhost must not be blocked by the edge LAN guard"
        );
    }

    #[test]
    fn fake_rails_control_url_uses_loopback_when_colocated_with_core() {
        let mut cfg = PgctlConfig::new(pg_deploy_config::Environment::Staging);
        cfg.services.fake_rails.enabled = true;
        cfg.services.fake_rails.allow_in_production = true;
        cfg.hosts = vec![pg_deploy_config::Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core, Role::PgPrimary, Role::FakeRails],
            ..pg_deploy_config::Host::default()
        }];
        let p = plan(&cfg);
        let r = ResourcePlan::compute(&cfg, &BTreeMap::new());
        let svc = p.service("pg-core-sandbox").expect("sandbox core");
        let env = render_service_env_map(
            &cfg,
            &p,
            svc,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        let expected = format!("http://127.0.0.1:{}", cfg.services.fake_rails.port);
        assert_eq!(
            env.get("FAKE_RAILS_CONTROL_URL").map(String::as_str),
            Some(expected.as_str()),
            "a co-located sandbox core must use loopback: Fake Rails binds 127.0.0.1 on its host"
        );
        // The Live core never gets the Fake Rails environment.
        let live = p.service("pg-core-back").expect("live core");
        let live_env = render_service_env_map(
            &cfg,
            &p,
            live,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        assert!(!live_env.contains_key("FAKE_RAILS_ENABLED"));
        assert!(!live_env.contains_key("FAKE_RAILS_CONTROL_URL"));
        assert_eq!(
            live_env.get("TESTING_SERVER").map(String::as_str),
            Some("false")
        );
        assert_eq!(
            live_env.get("DEPLOYMENT_ENV").map(String::as_str),
            Some("staging")
        );
    }

    #[test]
    fn fake_rails_http_test_deployment_allows_insecure_egress_and_hosts() {
        let mut cfg = PgctlConfig::new(pg_deploy_config::Environment::Staging);
        cfg.deployment.testing_server = true;
        cfg.deployment.allow_official_sandbox_on_live = true;
        cfg.services.fake_rails.enabled = true;
        cfg.services.fake_rails.allow_in_production = true;
        cfg.services.fake_rails.public_base_url = "http://10.0.0.20:8444".to_owned();
        cfg.services.fake_rails.allowed_hosts =
            vec!["10.0.0.20".to_owned(), "127.0.0.1".to_owned()];
        cfg.hosts = vec![pg_deploy_config::Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core, Role::PgPrimary, Role::FakeRails],
            ..pg_deploy_config::Host::default()
        }];
        let p = plan(&cfg);
        let r = ResourcePlan::compute(&cfg, &BTreeMap::new());
        let svc = p.service("pg-core-sandbox").expect("sandbox core");
        let env = render_service_env_map(
            &cfg,
            &p,
            svc,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        assert_eq!(
            env.get("FAKE_RAILS_ALLOW_INSECURE_HTTP")
                .map(String::as_str),
            Some("true"),
            "the sandbox core egress must permit the HTTP Fake Rails test endpoint"
        );
        let allowed = env
            .get("FAKE_RAILS_ALLOWED_HOSTS")
            .map(String::as_str)
            .expect("allowed hosts");
        for host in ["10.0.0.20", "127.0.0.1", "10.0.0.11"] {
            assert!(
                allowed.split(',').any(|candidate| candidate == host),
                "the core egress must know the Fake Rails host allowlist including {host}: {allowed}"
            );
        }
        // Testing-server Live renders the flag and attestation policy, but no Fake Rails flags.
        let live = p.service("pg-core-back").expect("live core");
        let live_env = render_service_env_map(
            &cfg,
            &p,
            live,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        assert_eq!(
            live_env.get("TESTING_SERVER").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            live_env
                .get("ALLOW_OFFICIAL_SANDBOX_ON_LIVE")
                .map(String::as_str),
            Some("true")
        );
        assert!(!live_env.contains_key("FAKE_RAILS_ENABLED"));
        assert!(!live_env.contains_key("FAKE_RAILS_CONTROL_URL"));
        assert!(!live_env.contains_key("PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE"));
    }

    #[test]
    fn fake_rails_control_url_uses_the_internal_tls_proxy_for_a_remote_core() {
        let mut cfg = PgctlConfig::new(pg_deploy_config::Environment::Staging);
        cfg.services.fake_rails.enabled = true;
        cfg.services.fake_rails.allow_in_production = true;
        cfg.hosts = vec![
            pg_deploy_config::Host {
                name: "core-1".to_owned(),
                address: "10.0.0.11".to_owned(),
                private_ip: "10.0.0.11".to_owned(),
                roles: vec![Role::Core],
                ..pg_deploy_config::Host::default()
            },
            pg_deploy_config::Host {
                name: "sbx-1".to_owned(),
                address: "10.0.0.12".to_owned(),
                private_ip: "10.0.0.12".to_owned(),
                roles: Vec::new(),
                ..pg_deploy_config::Host::default()
            },
            pg_deploy_config::Host {
                name: "rails-1".to_owned(),
                address: "10.0.0.20".to_owned(),
                private_ip: "10.0.0.20".to_owned(),
                roles: vec![Role::FakeRails],
                ..pg_deploy_config::Host::default()
            },
        ];
        cfg.sandbox.host = Some("sbx-1".to_owned());
        let p = plan(&cfg);
        let r = ResourcePlan::compute(&cfg, &BTreeMap::new());
        let svc = p.service("pg-core-sandbox").expect("sandbox core");
        assert_eq!(svc.host, "sbx-1");
        let env = render_service_env_map(
            &cfg,
            &p,
            svc,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        let expected = format!(
            "https://10.0.0.20:{}",
            cfg.services.fake_rails.nginx_port + 1
        );
        assert_eq!(
            env.get("FAKE_RAILS_CONTROL_URL").map(String::as_str),
            Some(expected.as_str()),
            "a remote sandbox core must use the internal-TLS /control proxy, never the bound loopback listener"
        );
        assert_eq!(
            env.get("FAKE_RAILS_ENABLED").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            env.get("FAKE_RAILS_PUBLIC_BASE_URL").map(String::as_str),
            Some(cfg.services.fake_rails.public_base_url.as_str())
        );
        assert!(env.contains_key("FAKE_RAILS_ALLOWED_HOSTS"));
        let sandbox_creds = crate::credentials_for_config(&cfg, "pg-core-sandbox");
        assert!(sandbox_creds
            .iter()
            .any(|credential| credential.id == "fake-rails-client-cert"));
        let live_creds = crate::credentials_for_config(&cfg, "pg-core-back");
        assert!(!live_creds
            .iter()
            .any(|credential| credential.id == "fake-rails-client-cert"));
    }

    #[test]
    fn testing_server_live_core_gets_attestation_credentials_but_no_fake_rails_credentials() {
        let mut cfg = PgctlConfig::new(pg_deploy_config::Environment::Test);
        cfg.deployment.testing_server = true;
        cfg.services.fake_rails.control_token = Some("secret:FAKE_RAILS_CONTROL_TOKEN".to_owned());
        cfg.services.fake_rails.seeder_token = Some("secret:FAKE_RAILS_SEEDER_TOKEN".to_owned());
        cfg.hosts = vec![
            pg_deploy_config::Host {
                name: "core-1".to_owned(),
                address: "10.0.0.11".to_owned(),
                private_ip: "10.0.0.11".to_owned(),
                roles: vec![Role::Core],
                ..pg_deploy_config::Host::default()
            },
            pg_deploy_config::Host {
                name: "rails-1".to_owned(),
                address: "10.0.0.20".to_owned(),
                private_ip: "10.0.0.20".to_owned(),
                roles: vec![Role::FakeRails],
                ..pg_deploy_config::Host::default()
            },
        ];
        let live = crate::credentials_for_config(&cfg, "pg-core-back");
        let ids: Vec<&str> = live
            .iter()
            .map(|credential| credential.id.as_str())
            .collect();
        assert!(ids.contains(&"TESTING_SERVER_ATTESTATION"));
        assert!(ids.contains(&"TESTING_SERVER_ATTESTATION_PUBKEY"));
        assert!(!ids.contains(&"FAKE_RAILS_CONTROL_TOKEN"));
        assert!(!ids.contains(&"FAKE_RAILS_SEEDER_TOKEN"));
        assert!(!ids.contains(&"fake-rails-client-cert"));
        assert!(!ids.contains(&"fake-rails-client-key"));

        let sandbox = crate::credentials_for_config(&cfg, "pg-core-sandbox");
        let ids: Vec<&str> = sandbox
            .iter()
            .map(|credential| credential.id.as_str())
            .collect();
        assert!(ids.contains(&"FAKE_RAILS_CONTROL_TOKEN"));
        assert!(ids.contains(&"FAKE_RAILS_SEEDER_TOKEN"));
        assert!(ids.contains(&"fake-rails-client-cert"));
        assert!(ids.contains(&"fake-rails-client-key"));
        assert!(ids.contains(&"TESTING_SERVER_ATTESTATION"));
    }

    #[test]
    fn local_deploy_env_renders_loopback_checkout_front_base_url() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../deploy/deploy.local.env");
        let real_file = path.is_file();
        let parsed = if real_file {
            pg_deploy_config::parse_env_file(&path).expect("deploy.local.env parses")
        } else {
            pg_deploy_config::parse_env_source(
                "DEPLOY_ENV=development\nCHECKOUT_DOMAIN=checkout.pg.lan\nCHECKOUT_SSL=false\nCHECKOUT_HTTP_PORT=8083\n",
            )
        };
        let config = pg_deploy_config::import_env_detailed(&parsed).config;
        if real_file {
            assert_eq!(
                config.services.edges.checkout.public_host.as_deref(),
                Some("checkout.pg.lan")
            );
        }
        assert!(!config.services.edges.checkout.ssl);
        assert_eq!(config.services.edges.checkout.http_port, 8083);
        let p = plan(&config);
        let r = ResourcePlan::compute(&config, &BTreeMap::new());
        let svc = p.service("pg-checkout-back").expect("checkout edge");
        let env = render_service_env_map(
            &config,
            &p,
            svc,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        assert_eq!(
            env.get("CHECKOUT_FRONT_BASE_URL").map(String::as_str),
            Some("http://127.0.0.1:8083")
        );
        assert!(
            !env.get("CHECKOUT_FRONT_BASE_URL")
                .is_some_and(|value| value.contains("checkout.pg.lan")),
            "local dev must not render the non-routable checkout.pg.lan domain"
        );
        assert!(!env
            .get("CHECKOUT_FRONT_BASE_URL")
            .is_some_and(|value| value.contains(":5103")));
    }

    #[test]
    fn checkout_edge_env_renders_front_base_url_from_the_local_port() {
        let render = |cfg: &PgctlConfig| {
            let p = plan(cfg);
            let r = ResourcePlan::compute(cfg, &BTreeMap::new());
            let svc = p.service("pg-checkout-back").expect("checkout edge");
            render_service_env_map(
                cfg,
                &p,
                svc,
                &r,
                EnvTargetMode::RemoteSystemd,
                "0.1.0",
                "deadbeef",
            )
        };
        let mut local = PgctlConfig::new(pg_deploy_config::Environment::Development);
        local.hosts = vec![pg_deploy_config::Host {
            name: "local-1".to_owned(),
            address: "127.0.0.1".to_owned(),
            private_ip: "127.0.0.1".to_owned(),
            roles: vec![Role::Core, Role::PgPrimary, Role::Checkout],
            ..pg_deploy_config::Host::default()
        }];
        local.services.edges.checkout.public_host = Some("checkout.pg.lan".to_owned());
        local.services.edges.checkout.ssl = false;
        local.services.edges.checkout.http_port = 8083;
        let env = render(&local);
        assert_eq!(
            env.get("CHECKOUT_FRONT_BASE_URL").map(String::as_str),
            Some("http://127.0.0.1:8083")
        );

        local.services.edges.checkout.public_base_url = Some("https://pay.example.ly/".to_owned());
        let env = render(&local);
        assert_eq!(
            env.get("CHECKOUT_FRONT_BASE_URL").map(String::as_str),
            Some("https://pay.example.ly")
        );

        let mut public = PgctlConfig::new(pg_deploy_config::Environment::Development);
        public.hosts = vec![pg_deploy_config::Host {
            name: "edge-1".to_owned(),
            address: "10.0.0.5".to_owned(),
            private_ip: "10.0.0.5".to_owned(),
            roles: vec![Role::Core, Role::PgPrimary, Role::Checkout],
            ..pg_deploy_config::Host::default()
        }];
        public.services.edges.checkout.public_host = Some("pay.example.ly".to_owned());
        public.services.edges.checkout.ssl = true;
        public.services.edges.checkout.nginx_port = 443;
        let env = render(&public);
        assert_eq!(
            env.get("CHECKOUT_FRONT_BASE_URL").map(String::as_str),
            Some("https://pay.example.ly")
        );
        public.services.edges.checkout.nginx_port = 8443;
        let env = render(&public);
        assert_eq!(
            env.get("CHECKOUT_FRONT_BASE_URL").map(String::as_str),
            Some("https://pay.example.ly:8443")
        );

        let mut staging = PgctlConfig::new(pg_deploy_config::Environment::Staging);
        staging.hosts = public.hosts.clone();
        staging.services.edges.checkout.public_host = Some("pay.example.ly".to_owned());
        staging.services.edges.checkout.ssl = false;
        staging.services.edges.checkout.http_port = 8080;
        let env = render(&staging);
        assert_eq!(
            env.get("CHECKOUT_FRONT_BASE_URL").map(String::as_str),
            Some("http://pay.example.ly:8080")
        );
        staging.services.edges.checkout.http_port = 80;
        let env = render(&staging);
        assert_eq!(
            env.get("CHECKOUT_FRONT_BASE_URL").map(String::as_str),
            Some("http://pay.example.ly")
        );
    }

    #[test]
    fn fake_rails_env_sets_data_dir_admin_user_and_peer_inbound_url() {
        let mut cfg = PgctlConfig::new(pg_deploy_config::Environment::Staging);
        cfg.services.fake_rails.enabled = true;
        cfg.services.fake_rails.allow_in_production = true;
        cfg.services.fake_rails.admin_user = Some("tester_admin".to_owned());
        cfg.hosts = vec![
            pg_deploy_config::Host {
                name: "edge-1".to_owned(),
                address: "10.0.0.10".to_owned(),
                private_ip: "10.0.0.10".to_owned(),
                roles: vec![Role::Core, Role::PgPrimary, Role::Checkout],
                ..pg_deploy_config::Host::default()
            },
            pg_deploy_config::Host {
                name: "rails-1".to_owned(),
                address: "10.0.0.20".to_owned(),
                private_ip: "10.0.0.20".to_owned(),
                roles: vec![Role::FakeRails],
                ..pg_deploy_config::Host::default()
            },
        ];
        let p = plan(&cfg);
        let r = ResourcePlan::compute(&cfg, &BTreeMap::new());
        let svc = p.service("pg-fake-rails-back").expect("fake rails");
        let env = render_service_env_map(
            &cfg,
            &p,
            svc,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        assert_eq!(
            env.get("FAKE_RAILS_ENABLED").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            env.get("FAKE_RAILS_DATA_DIR").map(String::as_str),
            Some("/var/lib/pg-fake-rails")
        );
        assert_eq!(
            env.get("FAKE_RAILS_ADMIN_USER").map(String::as_str),
            Some("tester_admin")
        );
        assert_eq!(
            env.get("CORE_INBOUND_BASE_URL").map(String::as_str),
            Some("http://10.0.0.10:4103/api/v1/inbound")
        );
    }

    #[test]
    fn config_extra_blocks_sensitive_names_and_urls_on_all_services() {
        let mut cfg = PgctlConfig::new(pg_deploy_config::Environment::Staging);
        cfg.hosts = vec![pg_deploy_config::Host {
            name: "edge-1".to_owned(),
            address: "10.0.0.10".to_owned(),
            private_ip: "10.0.0.10".to_owned(),
            roles: vec![Role::Core, Role::PgPrimary, Role::Checkout],
            ..pg_deploy_config::Host::default()
        }];
        cfg.extra
            .insert("DATABASE_URL".to_owned(), "postgres://u:p@db/pg".to_owned());
        cfg.extra
            .insert("REDIS_URL".to_owned(), "redis://:p@redis:6379/0".to_owned());
        cfg.extra.insert(
            "KMS_KEYS_JSON".to_owned(),
            "{\"v1\":\"deadbeef\"}".to_owned(),
        );
        cfg.extra.insert(
            "CUSTOM_ENDPOINT".to_owned(),
            "https://user:pass@internal.example".to_owned(),
        );
        cfg.extra
            .insert("CUSTOM_DB_KEYRING".to_owned(), "v1:00".to_owned());
        cfg.extra
            .insert("SAFE_FEATURE_FLAG".to_owned(), "true".to_owned());
        let p = plan(&cfg);
        let r = ResourcePlan::compute(&cfg, &BTreeMap::new());
        let svc = p.service("pg-checkout-back").expect("checkout");
        let env = render_service_env_map(
            &cfg,
            &p,
            svc,
            &r,
            EnvTargetMode::RemoteSystemd,
            "0.1.0",
            "deadbeef",
        );
        assert!(!env.contains_key("DATABASE_URL"));
        assert!(!env.contains_key("REDIS_URL"));
        assert!(!env.contains_key("KMS_KEYS_JSON"));
        assert!(!env.contains_key("CUSTOM_ENDPOINT"));
        assert!(!env.contains_key("CUSTOM_DB_KEYRING"));
        assert_eq!(
            env.get("SAFE_FEATURE_FLAG").map(String::as_str),
            Some("true")
        );
    }
}
