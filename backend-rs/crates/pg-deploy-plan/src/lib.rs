//! Desired-state planner, systemd renderer and verification list for `pgctl`.
//!
//! Ports: `deploy/lib/hostPlanner.ts` (`planHosts`, role grouping, service names and ports),
//! `deploy/deploy.ts` (step order and restart decisions) and chapter 7 §10/§13.
//!
//! `pg-deploy-plan` is pure: it reads a [`pg_deploy_config::PgctlConfig`] and returns data. No SSH,
//! no filesystem, no clock, so `pgctl plan --json` is deterministic and golden-comparable with the
//! TypeScript planner (D0-T03).
//!
//! ```no_run
//! use pg_deploy_config::load_toml_file;
//! use pg_deploy_plan::plan;
//!
//! let Ok(config) = load_toml_file(std::path::Path::new("pgctl.toml")) else {
//!     return;
//! };
//! let desired = plan(&config);
//! for service in &desired.services {
//!     println!("{} on {}:{}", service.name, service.host, service.port);
//! }
//! ```

#![forbid(unsafe_code)]

pub mod backup_daemon;
pub mod bootstrap;
pub mod diff;
pub mod fake_rails;
pub mod firewall;
pub mod metrics;
pub mod minio;
pub mod mode;
pub mod nginx;
pub mod object_storage;
pub mod observability;
pub mod plan;
pub mod portal;
pub mod resources;
pub mod route;
pub mod service_env;
pub mod storage;
pub mod systemd;
pub mod telemetry;
pub mod verify;

pub use backup_daemon::{plan_backup_daemon, BackupDaemonPlan};
pub use diff::{plan_diff, ChangeKind, PlanDiff, RestartPlan, ServiceDiff, ServiceView};
pub use fake_rails::{
    control_port as fake_rails_control_port, remote_control_for_host,
    remote_topology as fake_rails_remote_topology,
};
pub use firewall::{
    parse_rule_ports, plan_firewall, render_ruleset, FirewallPlan, FirewallRule, Proto,
    FIREWALL_TABLE, MANAGED_MARKER,
};
pub use metrics::{
    metrics_bind, metrics_bind_for, metrics_env_line, metrics_offset, metrics_port,
    prometheus_enabled, service_implements_metrics, METRICS_BIND_ENV, METRICS_HOST,
};
pub use minio::{plan_minio, MinioPlan};
pub use nginx::{plan_nginx, NginxPlan};
pub use observability::{
    baseline_alert_rules, plan_observability, render_alert_rules, render_alertmanager_config,
    render_grafana_dashboard, render_grafana_datasource, render_grafana_provider,
    render_prometheus_config, render_units, AlertRule, AlertmanagerSettings, ConfigFile,
    CredentialFile, CredentialSource, GrafanaSettings, HostRef, NodeExporterSettings,
    ObservabilityPlan, ObservabilityService, ObservabilitySettings, PlanNote, PortRule,
    PostgresExporterSettings, PrometheusSettings, RedisExporterSettings, ScrapeJob, ScrapeTarget,
    UnitFile, OBSERVABILITY_PLAN_SCHEMA,
};
pub use plan::{
    check_kind_for, is_nginx_service, plan, plan_codes, role_order, slug, CorePool, Plan,
    PlanWarning, Plane, PlannedHost, PlannedService,
};
pub use route::{
    route_table, route_table_json, workers_document, workers_json, CoreRoutes, EdgeRoutes,
    RouteTable, WorkerEntry, WorkerTarget, WorkersDocument, GENERATOR, ROUTE_TABLE_SCHEMA,
    WORKERS_SCHEMA,
};
pub use storage::{
    plan_all_storage, plan_storage, ProvisionFinding, ProvisionHost, ProvisionMode, ProvisionPlan,
    ProvisionStep, ProvisionTarget, ProvisionTargetKind, StorageConfigFile, StorageOverrides,
    StorageSettings,
};
pub use systemd::{
    credentials_for, is_provisioner_managed, render_systemd_unit,
    render_systemd_unit_with_credentials, render_systemd_unit_with_options, service_user,
    writable_path, Credential, UnitOptions,
};
pub use verify::{verification_checks, CheckKind, VerificationCheck};

/// Credentials a service needs, resolved against the document.
///
/// Most services have a static list ([`credentials_for`]). Two lists are document-dependent and
/// callers that install a unit must use this function instead of [`credentials_for`]:
///
/// - the backup daemon's S3 key pair, which exists whenever an endpoint and a bucket are
///   configured (the default `pg-native` engine included), and
/// - the core nodes' optional explicit key ring (`services.core.kms_keys_json`), delivered beside
///   `KMS_MASTER_KEY` as `LoadCredential=KMS_KEYS_JSON:...`.
///
/// Without this, systemd would refuse to start a unit whose `LoadCredential=` file was never
/// placed.
#[must_use]
pub fn credentials_for_config(
    config: &pg_deploy_config::PgctlConfig,
    service_name: &str,
) -> Vec<Credential> {
    if service_name.starts_with("pg-backup-daemon") {
        return backup_daemon::credentials(config, service_name);
    }
    let mut credentials = systemd::credentials_for(service_name);
    if service_name.starts_with("pg-core") {
        // Connection strings (composed by pgctl from the secret store) and the database client
        // TLS material: CA chain plus the application role's leaf (CN = role).
        let sandbox = service_name.starts_with("pg-core-sandbox");
        // Only when the document can compose them (an app-role password or an external DSN):
        // a document without database credentials keeps the operator-supplied environment.
        let composable = config.database.app_password.is_some()
            || config
                .database
                .url
                .as_deref()
                .is_some_and(|url| !url.trim().is_empty());
        let mut connection = if composable {
            vec![
                ("DATABASE_URL", "database_url"),
                (
                    "LEADER_ELECTION_DATABASE_URL",
                    "leader_election_database_url",
                ),
            ]
        } else {
            Vec::new()
        };
        if composable
            && !sandbox
            && !config.audit_database.name.trim().is_empty()
            && config.audit_database.password.is_some()
        {
            connection.push(("AUDIT_DATABASE_URL", "audit_database_url"));
        }
        if composable
            && !sandbox
            && !config.log_database.name.trim().is_empty()
            && config.log_database.password.is_some()
        {
            connection.push(("LOG_DATABASE_URL", "log_database_url"));
        }
        if composable && config.redis.enabled {
            connection.push(("REDIS_URL", "redis_url"));
        }
        for (id, file) in connection {
            credentials.push(Credential::new(id, service_name, file));
        }
        // The managed Redis listener is mTLS (`tls-auth-clients yes`); the CA alone is not
        // enough, so deliver the redis-client leaf to every core host that uses the cache.
        if config.redis.enabled && config.redis.tls {
            credentials.push(Credential::new(
                "redis-client-cert",
                service_name,
                "redis-client.crt",
            ));
            credentials.push(Credential::new(
                "redis-client-key",
                service_name,
                "redis-client.key",
            ));
        }
        if composable
            && config.database.effective_tls_mode() == pg_deploy_config::DatabaseTlsMode::Managed
            && config.database.is_managed()
        {
            let role = config
                .database
                .app_role
                .trim()
                .to_ascii_lowercase()
                .replace('_', "-");
            credentials.push(Credential::new("db-ca", service_name, "ca-chain.crt"));
            credentials.push(Credential::new(
                "db-client-cert",
                service_name,
                &format!("db-role-{role}.crt"),
            ));
            credentials.push(Credential::new(
                "db-client-key",
                service_name,
                &format!("db-role-{role}.key"),
            ));
        }
        if config.services.object_storage.enabled && !config.object_storage.allow_insecure_http {
            credentials.push(Credential::new(
                "obj-client-cert",
                service_name,
                "object-storage-client.crt",
            ));
            credentials.push(Credential::new(
                "obj-client-key",
                service_name,
                "object-storage-client.key",
            ));
        }
        if config.services.object_storage.enabled {
            // The core reads/writes encrypted blobs directly and therefore needs the same KEK as
            // the object-storage daemon. It is delivered as a LoadCredential and hydrated into
            // `OBJECT_STORAGE_KEK_KEYRING` at startup (never written to `config.env`).
            credentials.push(Credential::new(
                "object_storage_kek_keyring",
                service_name,
                "object_storage_kek_keyring",
            ));
        }
        if config.services.backup.enabled {
            // The core's backup monitor and admin routes call the daemon control plane over mTLS
            // with the dedicated `backup-client` leaf (the daemon allows that CN and rejects
            // `pg-client`).
            credentials.push(Credential::new(
                "backup-client-cert",
                service_name,
                "backup-client.crt",
            ));
            credentials.push(Credential::new(
                "backup-client-key",
                service_name,
                "backup-client.key",
            ));
        }
        // One shared policy: only the Sandbox core receives Fake Rails control/seeder
        // credentials and, for a remote Fake Rails host, the internal-TLS client leaf. The Live
        // core never receives Fake Rails credentials (production/non-testing and testing-server
        // alike; testing-server Live gets only the signed attestation below).
        let policy = pg_deploy_config::core_provider_policy(config, sandbox);
        if policy.fake_rails_credentials_enabled {
            if config
                .services
                .fake_rails
                .control_token
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                // The sandbox control routes call the Fake Rails control API from the core process.
                credentials.push(Credential::new(
                    "FAKE_RAILS_CONTROL_TOKEN",
                    service_name,
                    "fake_rails_control_token",
                ));
            }
            if config
                .services
                .fake_rails
                .seeder_token
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                credentials.push(Credential::new(
                    "FAKE_RAILS_SEEDER_TOKEN",
                    service_name,
                    "fake_rails_seeder_token",
                ));
            }
        }
        if policy.fake_rails_credentials_enabled && fake_rails::remote_topology(config) {
            // A remote Fake Rails host exposes /control only through the internal-TLS Nginx
            // vhost with `ssl_verify_client on`. The co-located path is loopback plain HTTP and
            // deliberately receives no extra material.
            credentials.push(Credential::new(
                "fake-rails-client-cert",
                service_name,
                "fake-rails-client.crt",
            ));
            credentials.push(Credential::new(
                "fake-rails-client-key",
                service_name,
                "fake-rails-client.key",
            ));
        }
        if policy.attestation_enabled {
            // Non-production testing server: the deploy control host signs an Ed25519
            // attestation bound to deployment name/environment/config fingerprint/expiry. The
            // token and public key are delivered only through LoadCredential.
            credentials.push(Credential::new(
                "TESTING_SERVER_ATTESTATION",
                service_name,
                "testing_server_attestation",
            ));
            credentials.push(Credential::new(
                "TESTING_SERVER_ATTESTATION_PUBKEY",
                service_name,
                "testing_server_attestation_pubkey",
            ));
        }
        // Communication bootstrap secrets are read from the process environment on first run.
        // Deliver them through LoadCredential so an authenticated SMTP/SMS/Google setup does not
        // depend on an operator re-entering the secrets after the deploy.
        for (reference, id, file) in [
            (
                config.communication.smtp.password.as_deref(),
                "SMTP_PASSWORD",
                "smtp_password",
            ),
            (
                config.communication.sms.webhook_secret.as_deref(),
                "SMS_WEBHOOK_SECRET",
                "sms_webhook_secret",
            ),
            (
                config.communication.google.client_secret.as_deref(),
                "GOOGLE_CLIENT_SECRET",
                "google_client_secret",
            ),
        ] {
            if reference.is_some_and(|value| !value.trim().is_empty()) {
                credentials.push(Credential::new(id, service_name, file));
            }
        }
        if config
            .services
            .core
            .kms_keys_json
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        {
            credentials.push(Credential::new(
                "KMS_KEYS_JSON",
                service_name,
                "kms_keys_json",
            ));
        }
        if config
            .services
            .core
            .session_signing_ed25519_seed
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        {
            credentials.push(Credential::new(
                "SESSION_SIGNING_ED25519_SEED",
                service_name,
                "session_signing_ed25519_seed",
            ));
        }
    }
    if service_name.starts_with("pg-fake-rails-back")
        && config
            .services
            .fake_rails
            .control_token
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
    {
        credentials.push(Credential::new(
            "FAKE_RAILS_CONTROL_TOKEN",
            service_name,
            "fake_rails_control_token",
        ));
    }
    credentials
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Environment, Host, PgctlConfig, Role, Severity};

    fn example() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            Host {
                name: "db-1".to_owned(),
                address: "10.0.0.21".to_owned(),
                roles: vec![Role::PgPrimary],
                private_ip: "10.0.0.21".to_owned(),
                ..Host::default()
            },
            Host {
                name: "core-1".to_owned(),
                address: "10.0.0.11".to_owned(),
                roles: vec![Role::Core],
                private_ip: "10.0.0.11".to_owned(),
                ..Host::default()
            },
            Host {
                name: "admin-1".to_owned(),
                address: "10.0.0.30".to_owned(),
                roles: vec![Role::Admin],
                private_ip: "10.0.0.30".to_owned(),
                ..Host::default()
            },
        ];
        config.database.mode = pg_deploy_config::DatabaseMode::Managed;
        config.database.host = Some("10.0.0.21".to_owned());
        config.database.tls = true;
        config
    }

    #[test]
    fn remote_fake_rails_adds_the_client_leaf_and_environment_to_the_sandbox_core() {
        let mut config = example();
        config.services.fake_rails.enabled = true;
        config.hosts.push(Host {
            name: "rails-1".to_owned(),
            address: "10.0.0.40".to_owned(),
            private_ip: "10.0.0.40".to_owned(),
            roles: vec![Role::FakeRails],
            ..Host::default()
        });
        let credentials = credentials_for_config(&config, "pg-core-sandbox");
        assert!(credentials
            .iter()
            .any(|credential| credential.id == "fake-rails-client-cert"));
        assert!(credentials
            .iter()
            .any(|credential| credential.id == "fake-rails-client-key"));

        let desired = plan(&config);
        let service = desired.service("pg-core-sandbox").expect("sandbox service");
        let unit = render_systemd_unit_with_options(
            service,
            &UnitOptions {
                credentials: Some(credentials.as_slice()),
                ..UnitOptions::default()
            },
        );
        assert!(
            unit.contains("Environment=FAKE_RAILS_CONTROL_CA_PATH=%d/tls-ca"),
            "{unit}"
        );
        assert!(
            unit.contains(
                "Environment=FAKE_RAILS_CONTROL_CLIENT_CERT_PATH=%d/fake-rails-client-cert"
            ),
            "{unit}"
        );

        // The Live core never gets the Fake Rails client leaf or control environment.
        let live_credentials = credentials_for_config(&config, "pg-core-back");
        assert!(!live_credentials
            .iter()
            .any(|credential| credential.id == "fake-rails-client-cert"));
        let live = desired.service("pg-core-back").expect("live core service");
        let live_unit = render_systemd_unit_with_options(
            live,
            &UnitOptions {
                credentials: Some(live_credentials.as_slice()),
                ..UnitOptions::default()
            },
        );
        assert!(
            !live_unit.contains("FAKE_RAILS_CONTROL_CA_PATH"),
            "{live_unit}"
        );
    }

    #[test]
    fn a_colocated_only_fake_rails_adds_no_control_credentials() {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![Host {
            name: "app-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core, Role::FakeRails],
            ..Host::default()
        }];
        config.database.mode = pg_deploy_config::DatabaseMode::Managed;
        config.database.host = Some("10.0.0.21".to_owned());
        config.database.tls = true;
        config.services.fake_rails.enabled = true;
        let credentials = credentials_for_config(&config, "pg-core-sandbox");
        assert!(!credentials
            .iter()
            .any(|credential| credential.id == "fake-rails-client-cert"));
    }

    #[test]
    fn configured_kms_keyring_adds_a_second_core_credential() {
        let mut config = example();
        let plain = credentials_for_config(&config, "pg-core-back");
        assert!(plain
            .iter()
            .any(|credential| credential.id == "KMS_MASTER_KEY"));
        assert!(!plain
            .iter()
            .any(|credential| credential.id == "KMS_KEYS_JSON"));

        config.services.core.kms_keys_json = Some("secret:KMS_KEYS_JSON".to_owned());
        config.services.core.session_signing_ed25519_seed =
            Some("secret:SESSION_SIGNING_ED25519_SEED".to_owned());
        let credentials = credentials_for_config(&config, "pg-core-back");
        let master = credentials
            .iter()
            .find(|credential| credential.id == "KMS_MASTER_KEY")
            .expect("KMS_MASTER_KEY credential");
        let keyring = credentials
            .iter()
            .find(|credential| credential.id == "KMS_KEYS_JSON")
            .expect("KMS_KEYS_JSON credential");
        let seed = credentials
            .iter()
            .find(|credential| credential.id == "SESSION_SIGNING_ED25519_SEED")
            .expect("session seed credential");
        assert!(master.path.ends_with("/kms_master_key"), "{master:?}");
        assert!(keyring.path.ends_with("/kms_keys_json"), "{keyring:?}");
        assert!(
            seed.path.ends_with("/session_signing_ed25519_seed"),
            "{seed:?}"
        );

        let desired = plan(&config);
        let service = desired.service("pg-core-back").expect("core service");
        let unit = render_systemd_unit_with_options(
            service,
            &UnitOptions {
                credentials: Some(credentials.as_slice()),
                ..UnitOptions::default()
            },
        );
        assert!(unit.contains("LoadCredential=KMS_MASTER_KEY:"), "{unit}");
        assert!(unit.contains("LoadCredential=KMS_KEYS_JSON:"), "{unit}");
        assert!(
            unit.contains("LoadCredential=SESSION_SIGNING_ED25519_SEED:"),
            "{unit}"
        );
        assert!(
            !credentials_for_config(&config, "pg-admin-back")
                .iter()
                .any(|credential| matches!(
                    credential.id.as_str(),
                    "KMS_KEYS_JSON" | "SESSION_SIGNING_ED25519_SEED"
                )),
            "edges never receive the core key ring or session seed"
        );
    }

    #[test]
    fn communication_secrets_are_delivered_when_configured() {
        let mut config = example();
        config.communication.smtp.password = Some("secret:SMTP_PASSWORD".to_owned());
        config.communication.sms.webhook_secret = Some("secret:SMS_WEBHOOK_SECRET".to_owned());
        config.communication.google.client_secret = Some("secret:GOOGLE_CLIENT_SECRET".to_owned());
        let credentials = credentials_for_config(&config, "pg-core-back");
        for id in [
            "SMTP_PASSWORD",
            "SMS_WEBHOOK_SECRET",
            "GOOGLE_CLIENT_SECRET",
        ] {
            assert!(
                credentials.iter().any(|credential| credential.id == id),
                "missing {id}"
            );
        }
        let desired = plan(&config);
        let service = desired.service("pg-core-back").expect("core service");
        let unit = render_systemd_unit_with_options(
            service,
            &UnitOptions {
                credentials: Some(credentials.as_slice()),
                ..UnitOptions::default()
            },
        );
        assert!(unit.contains("LoadCredential=SMTP_PASSWORD:"), "{unit}");
        assert!(
            unit.contains("Environment=SMTP_PASSWORD_PATH=%d/smtp_password"),
            "{unit}"
        );

        let plain = credentials_for_config(&example(), "pg-core-back");
        assert!(!plain.iter().any(|credential| matches!(
            credential.id.as_str(),
            "SMTP_PASSWORD" | "SMS_WEBHOOK_SECRET" | "GOOGLE_CLIENT_SECRET"
        )));
    }

    #[test]
    fn core_gets_redis_client_material_when_redis_tls_is_enabled() {
        let mut config = example();
        config.database.app_password = Some("secret:pg_app_password".to_owned());
        config.redis.enabled = true;
        config.redis.tls = true;
        let credentials = credentials_for_config(&config, "pg-core-back");
        let cert = credentials
            .iter()
            .find(|credential| credential.id == "redis-client-cert")
            .expect("redis-client cert");
        let key = credentials
            .iter()
            .find(|credential| credential.id == "redis-client-key")
            .expect("redis-client key");
        assert!(cert.path.ends_with("/redis-client.crt"), "{cert:?}");
        assert!(key.path.ends_with("/redis-client.key"), "{key:?}");

        config.redis.tls = false;
        let credentials = credentials_for_config(&config, "pg-core-back");
        assert!(!credentials
            .iter()
            .any(|credential| credential.id.starts_with("redis-client")));
    }

    #[test]
    fn the_public_api_composes() {
        let mut config = example();
        config.state_backup.enabled = false;
        let desired = plan(&config);
        assert!(!desired.services.is_empty());
        let units: Vec<String> = desired.services.iter().map(render_systemd_unit).collect();
        assert!(units.iter().any(|unit| unit.contains("core-rs")));
        let checks = verification_checks(&desired);
        assert!(!checks.is_empty());
        let diff = plan_diff(&desired, &desired);
        assert!(diff.is_empty());
        assert!(desired
            .warnings
            .iter()
            .all(|warning| warning.severity == Severity::Warning));
        assert_eq!(role_order(Role::Core), 2);
        assert_eq!(slug("Core 1"), "core-1");
        assert_eq!(check_kind_for("pg-core-back"), CheckKind::MtlsHealth);
        assert!(is_provisioner_managed("pg-postgres-primary"));
        assert_eq!(plan_codes::NO_HOSTS, "NO_HOSTS");
    }
}
