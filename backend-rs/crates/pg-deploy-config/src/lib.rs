//! `pgctl.toml`: the declarative desired state of a payment-gateway deployment.
//!
//! Ports: `deploy/lib/configSchema.ts` (validation and the `deploy.env` importer),
//! `deploy/lib/hostPlanner.ts` (ports and role names), `deploy/deploy.env.example` (the key set)
//! and chapter 7 §7 / D0-T01 / D0-T02.
//!
//! Three capabilities live here:
//!
//! 1. [`model`] — a `serde`/`schemars` document that rejects unknown keys at every level and never
//!    carries a secret value (only `secret:<name>` references);
//! 2. [`validate`] — the cross-field rules of the TypeScript engine (production guard, PAN guard,
//!    `pg_*` role names, port collisions, shared-storage guard, TLS, CIDRs, certificate SANs) plus
//!    the new rules of chapter 7 §7, each with a stable [`problem::codes`] code;
//! 3. [`import_env`] — a lossless importer from `deploy/deploy.env`: mapped keys land in their
//!    field, secrets are reported by name and never copied, and every other key is kept in
//!    [`model::PgctlConfig::extra`] with an `UNMAPPED` warning.
//!
//! ```no_run
//! use pg_deploy_config::{load_toml_file, validate};
//!
//! let Ok(config) = load_toml_file(std::path::Path::new("pgctl.toml")) else {
//!     return;
//! };
//! for problem in validate(&config) {
//!     eprintln!("{problem}");
//! }
//! ```

#![forbid(unsafe_code)]

pub mod fake_rails_key;
pub mod import_env;
pub mod model;
pub mod policy;
pub mod ports;
pub mod problem;
pub mod schema;
pub mod secrets_registry;
pub mod storage_model;
pub mod uat;
pub mod validate;

pub use fake_rails_key::{
    decode_fake_rails_webhook_rsa_key, encode_fake_rails_webhook_rsa_key,
    generate_fake_rails_webhook_rsa_key_pem, validate_fake_rails_webhook_rsa_key_pem,
    FAKE_RAILS_WEBHOOK_RSA_KEY_FILE, FAKE_RAILS_WEBHOOK_RSA_KEY_PATH_ENV,
    FAKE_RAILS_WEBHOOK_RSA_KEY_REF_STEM, FAKE_RAILS_WEBHOOK_RSA_KEY_SECRET,
};
pub use import_env::{
    compile_env, generate_env_template, import_env, import_env_detailed, parse_env_file,
    parse_env_source, parse_node_list, CompiledEnv, EnvPreset, ImportOutcome, ParsedNode,
    ENV_KEY_MAP,
};
pub use model::{
    AdminEdge, AlertRuleConfig, AlertSeverity, Alertmanager, AuditDatabase, Backup,
    BackupCompression, BackupEngine, BackupRetention, BackupSchedule, BackupService, Communication,
    CoreService, Database, DatabaseMode, DatabaseTlsMode, DeployMode, Deployment, Edges,
    Environment, FakeRailsService, FakeRailsStoreMode, GdriveAuthMode, GdriveBackupConfig,
    GoogleAuth, Grafana, Host, ImplKind, KybScannerMode, LogDatabase, Minio, Network, NodeExporter,
    ObjectStorage, ObjectStorageService, Observability, PgIoMethod, PgctlConfig, PostgresExporter,
    Prometheus, PublicEdge, Redis, RedisExporter, Role, S3Mode, Sandbox, Secrets, Seed,
    SeedProfile, Services, Sms, Smtp, SmtpSecurity, StateBackupConfig, Tls, TlsMode, Watch,
    ALERTMANAGER_PORT, CONFIG_VERSION, CORE_METRICS_PORT, GRAFANA_PORT, NODE_EXPORTER_PORT,
    POSTGRES_EXPORTER_PORT, PROMETHEUS_PORT, REDIS_EXPORTER_PORT,
};
pub use policy::{
    allowed_provider_classes_for, config_fingerprint, core_provider_policy, policy_context,
    provider_environment, validate_provider_policy, validate_testing_server_flag,
    CoreProviderPolicy,
};
pub use ports::*;
pub use problem::{codes, has_errors, ConfigProblem, Severity};
pub use schema::{json_schema, json_schema_pretty};
pub use secrets_registry::{lookup_secret, SecretId};
pub use storage_model::{
    AdminBootstrapConfig, BuildStrategyMode, CertbotConfig, ClamavMode, ClamavOverrides,
    ClientCertMode, HaMode, IoMethod, KnownHostsPolicy, MailSinkConfig, PatroniOverrides, PgRoles,
    PgSource, PgbouncerOverrides, PostgresOverrides, RedisEngine, RedisOverrides,
    ResourcePolicyConfig, ResourceProfile, SentinelMode, StorageOverrides, SyncCommit,
    TierOverrides, TlsVerify, UatStudioConfig, CLAMD_PORT, ETCD_CLIENT_PORT, ETCD_PEER_PORT,
    PATRONI_RESTAPI_PORT, POSTGRES_MAJOR, SENTINEL_PORT,
};
pub use uat::{uat_password_reference, UAT_PASSWORD_INPUT_REQUIRED};
pub use validate::{
    audit_topology, is_cidr, is_cron_like, is_fqdn, is_http_origin, is_http_url, is_https_url,
    is_identifier, is_pan_key, is_safe_abs_path, is_secret_reference, is_unix_user,
    looks_like_card_pan, luhn_valid, pan_rail_guard, validate, validate_secrets,
    weak_secret_reason, SECRET_FIELDS,
};

use std::path::Path;

/// Errors from reading, writing or parsing `pgctl.toml`.
#[derive(Debug)]
pub enum ConfigError {
    /// The file could not be read.
    Io {
        path: String,
        source: std::io::Error,
    },
    /// TOML syntax or an unknown key.
    Toml { message: String },
    /// The document could not be serialised (a bug, not an operator error).
    Serialize { message: String },
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "cannot read {path}: {source}"),
            Self::Toml { message } => write!(f, "invalid pgctl.toml: {message}"),
            Self::Serialize { message } => write!(f, "cannot serialise pgctl.toml: {message}"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Parse TOML text. Unknown keys fail here, before any host is contacted.
pub fn load_toml_str(source: &str) -> Result<PgctlConfig, ConfigError> {
    toml::from_str::<PgctlConfig>(source).map_err(|error| ConfigError::Toml {
        message: error.to_string(),
    })
}

/// Read and parse `pgctl.toml`.
pub fn load_toml_file(path: &Path) -> Result<PgctlConfig, ConfigError> {
    let source = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
        path: path.display().to_string(),
        source,
    })?;
    load_toml_str(&source)
}

/// Serialise a document as TOML. [`PgctlConfig::extra`] is written last as `[extra]`, so imported
/// keys without a typed home survive a round trip (they carry no secret values).
pub fn to_toml_pretty(config: &PgctlConfig) -> Result<String, ConfigError> {
    toml::to_string_pretty(config).map_err(|error| ConfigError::Serialize {
        message: error.to_string(),
    })
}

/// Write `pgctl.toml` atomically with mode 0600 (it can name secret references and hosts).
pub fn save_toml_file(path: &Path, config: &PgctlConfig) -> Result<(), ConfigError> {
    let text = to_toml_pretty(config)?;
    let tmp = path.with_extension("toml.pgctl-tmp");
    std::fs::write(&tmp, text.as_bytes()).map_err(|source| ConfigError::Io {
        path: tmp.display().to_string(),
        source,
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(&tmp, permissions).map_err(|source| ConfigError::Io {
            path: tmp.display().to_string(),
            source,
        })?;
    }
    std::fs::rename(&tmp, path).map_err(|source| ConfigError::Io {
        path: path.display().to_string(),
        source,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::Environment;

    #[test]
    fn a_minimal_document_parses() {
        let config = load_toml_str(
            r#"
version = 1
[deployment]
name = "pg-prod"
environment = "staging"
[services.core]
impl = "rs"
port = 4010
[[hosts]]
name = "core-1"
address = "10.0.0.11"
roles = ["core"]
private_ip = "10.0.0.11"
"#,
        )
        .expect("valid document");
        assert_eq!(config.deployment.name, "pg-prod");
        assert_eq!(config.deployment.environment, Environment::Staging);
        assert_eq!(config.services.core.implementation, ImplKind::Rs);
        assert_eq!(config.hosts[0].roles, vec![Role::Core]);
    }

    #[test]
    fn unknown_keys_and_syntax_errors_are_reported() {
        let error = load_toml_str("version = 1\nwtf = true\n").expect_err("unknown key");
        assert!(error.to_string().contains("wtf"), "{error}");
        let error = load_toml_str("[deployment\n").expect_err("bad syntax");
        assert!(error.to_string().contains("invalid pgctl.toml"));
    }

    #[test]
    fn save_and_load_round_trip() {
        let mut config = PgctlConfig::new(Environment::Development);
        config.deployment.name = "round-trip".to_owned();
        config.hosts.push(Host {
            name: "core-1".to_owned(),
            address: "127.0.0.1".to_owned(),
            roles: vec![Role::Core],
            private_ip: "127.0.0.1".to_owned(),
            ..Host::default()
        });
        let unique = format!(
            "pgctl-config-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        );
        let path = std::env::temp_dir().join(format!("{unique}.toml"));
        save_toml_file(&path, &config).expect("saved");
        let loaded = load_toml_file(&path).expect("loaded");
        assert_eq!(loaded, config);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path)
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn saving_writes_extra_losslessly_but_never_a_secret_value() {
        let mut config = PgctlConfig::default();
        config
            .extra
            .insert("FUTURE_ADMIN_FLAG".to_owned(), "true".to_owned());
        config.database.owner_password = Some("secret:pg_db_password".to_owned());
        let text = to_toml_pretty(&config).expect("serialisable");
        // Imported keys with no typed home survive the write (lossless import), while the secret
        // is only ever a reference.
        assert!(text.contains("FUTURE_ADMIN_FLAG"));
        assert!(text.contains("secret:pg_db_password"));
        let reloaded = load_toml_str(&text).expect("reload");
        assert_eq!(reloaded, config);
    }

    #[test]
    fn public_helpers_are_reachable() {
        assert!(luhn_valid("4111111111111111"));
        assert!(is_cidr("10.0.0.0/8"));
        assert!(is_secret_reference("secret:db"));
        assert!(!has_errors(&[]));
        assert_eq!(CONFIG_VERSION, 1);
        assert!(!ports::VERIFIED_PORTS.is_empty());
        assert!(!ENV_KEY_MAP.is_empty());
    }
}
