//! Environment configuration for the backup daemon. Port of
//! `deploy/backup-daemon/src/config.ts`.
//!
//! Everything that can be checked before the first subprocess is started is validated here: a
//! typo in a bucket URL or an odd-length encryption key must fail at boot, not during a restore
//! drill. Secrets are never included in `Display`/`Debug` output; [`Config::secret_values`] feeds
//! the response redactor and [`redact_text`] the error paths.

use std::fmt;

use pg_config::Env;
use serde_json::Value;

pub const ENGINE_MODES: [&str; 3] = ["pg-native", "wal-g", "barman"];
pub const COMPRESSION_METHODS: [&str; 5] = ["zstd", "lz4", "lzma", "brotli", "none"];
pub const SSLMODES: [&str; 6] = [
    "disable",
    "allow",
    "prefer",
    "require",
    "verify-ca",
    "verify-full",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub key: String,
    pub message: String,
}

impl ConfigError {
    fn new(key: &str, message: impl Into<String>) -> Self {
        Self {
            key: key.to_owned(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.key, self.message)
    }
}

/// All configuration errors, joined like the zod issue list the TS service prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigErrors(pub Vec<ConfigError>);

impl fmt::Display for ConfigErrors {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let joined = self
            .0
            .iter()
            .map(ConfigError::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        write!(formatter, "Invalid backup daemon configuration: {joined}")
    }
}

impl std::error::Error for ConfigErrors {}

#[derive(Clone)]
pub struct Config {
    pub engine_mode: String,
    pub compression: String,
    pub encryption_key_hex: String,

    pub primary_s3_endpoint: String,
    pub primary_s3_bucket: String,
    pub primary_s3_access_key: String,
    pub primary_s3_secret_key: String,
    /// SigV4 region. MinIO ignores it; AWS/R2 need the bucket's region.
    pub primary_s3_region: String,
    pub core_s3_prefix: String,
    pub audit_s3_prefix: String,
    pub secondary_ssh_target: Option<String>,
    pub local_repo_dir: String,

    pub wal_spool_dir: String,
    pub staging_dir: String,
    pub wal_client_cns: String,
    pub wal_push_max_bytes: u64,
    pub wal_streaming_enabled: bool,
    pub stream_alert_bytes: u64,
    pub secondary_mirror_delete: bool,

    pub full_cron: String,
    pub delta_cron: String,
    pub drill_cron: String,
    pub retention_full_count: u32,
    pub retention_wal_days: u32,
    pub alert_lag_seconds: u32,

    pub daemon_port: u16,
    pub bind_host: String,
    pub http_workers: usize,
    /// Optional loopback-only Prometheus listener (`METRICS_BIND`, S-OPS-02).
    pub metrics_bind: Option<String>,
    pub daemon_cert_path: Option<String>,
    pub daemon_key_path: Option<String>,
    pub daemon_ca_cert_path: Option<String>,
    pub allowed_client_cns: String,

    pub walg_env_file: Option<String>,
    pub walg_env_file_audit: Option<String>,

    pub pg_primary_host: String,
    pub pg_primary_port: u16,
    pub pg_primary_user: String,
    pub pg_primary_password: String,
    pub pg_primary_db_name: String,
    pub pg_audit_db_name: String,
    pub pg_audit_host: Option<String>,
    pub pg_audit_user: Option<String>,
    pub pg_audit_password: String,
    pub pg_audit_port: u16,
    pub pg_log_db_name: Option<String>,
    pub pg_replication_user: Option<String>,
    pub pg_replication_password: String,
    pub pg_replication_slot: String,
    pub pg_audit_replication_slot: String,
    pub pg_sslmode: String,
    pub pg_replica_nodes: String,
    pub pg_data_dir: String,
    pub pg_audit_data_dir: Option<String>,

    pub walg_bin: String,
    pub barman_bin: String,
    pub barman_cloud_bin: String,
    pub barman_server: Option<String>,
    pub barman_audit_server: String,
    pub pg_bin_dir: String,

    pub catalog_path: String,
    pub scratch_dir: String,
    pub scratch_port: u16,
    pub scratch_audit_dir: String,
    pub scratch_audit_port: u16,
    pub allow_insecure_http: bool,
    pub command_timeout_ms: u64,
    pub recovery_timeout_ms: u64,
    pub scheduler_enabled: bool,
    pub scheduler_tick_ms: u64,

    pub redis_url: Option<String>,
    pub redis_cli_bin: String,
    /// Deadline for a single `redis-cli` snapshot/transfer command (`REDIS_BACKUP_TIMEOUT_MS`).
    pub redis_timeout_ms: u64,
    /// A background save older than this is treated as stuck (`REDIS_BGSAVE_STUCK_SECONDS`).
    pub redis_bgsave_stuck_seconds: u64,

    pub object_storage_daemon_url: Option<String>,
    pub object_storage_allow_insecure_http: bool,
    pub object_storage_tls_ca_path: Option<String>,
    pub object_storage_tls_client_cert_path: Option<String>,
    pub object_storage_tls_client_key_path: Option<String>,
    pub object_storage_root_dir: Option<String>,
    pub object_storage_kek_keyring: String,
    pub object_storage_active_kek_version: u32,
    pub object_storage_verify_parity: bool,
    pub object_storage_drill_sample: u32,
    /// Planes whose objects are backed up, escrowed and drilled (`OBJECT_STORAGE_BACKUP_PLANES`,
    /// default `LIVE`; automatically `LIVE,SANDBOX` when Sandbox vault/DB env is present).
    pub object_storage_backup_planes: Vec<String>,
    /// Optional explicit SANDBOX vault overrides. When unset, the shared vault daemon/root and
    /// TLS material are reused with the `/v1/planes/SANDBOX/...` namespace and `<root>/sandbox`.
    pub object_storage_sandbox_daemon_url: Option<String>,
    pub object_storage_sandbox_allow_insecure_http: Option<bool>,
    pub object_storage_sandbox_tls_ca_path: Option<String>,
    pub object_storage_sandbox_tls_client_cert_path: Option<String>,
    pub object_storage_sandbox_tls_client_key_path: Option<String>,
    pub object_storage_sandbox_root_dir: Option<String>,
    pub object_storage_sandbox_kek_keyring: String,
    pub object_storage_sandbox_active_kek_version: u32,
    /// Sandbox control-plane PostgreSQL database (needed to manifest/verify SANDBOX objects).
    pub sandbox_pg_db_name: Option<String>,
    pub sandbox_pg_host: Option<String>,
    pub sandbox_pg_port: Option<u16>,
    pub sandbox_pg_user: Option<String>,
    pub sandbox_pg_password: String,
}

/// Resolved object-storage configuration for one execution plane.
#[derive(Clone)]
pub struct ObjectStoragePlaneConfig {
    pub plane: String,
    pub daemon_url: Option<String>,
    pub allow_insecure_http: bool,
    pub tls_ca_path: Option<String>,
    pub tls_client_cert_path: Option<String>,
    pub tls_client_key_path: Option<String>,
    pub root_dir: Option<String>,
    pub kek_keyring: String,
    pub active_kek_version: u32,
    pub pg_db_name: String,
    pub pg_endpoint: PgEndpoint,
}

impl fmt::Debug for ObjectStoragePlaneConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print KEK keyring material or the PostgreSQL password through Debug/logging.
        formatter
            .debug_struct("ObjectStoragePlaneConfig")
            .field("plane", &self.plane)
            .field("daemon_url", &self.daemon_url)
            .field("allow_insecure_http", &self.allow_insecure_http)
            .field("tls_ca_path", &self.tls_ca_path)
            .field("tls_client_cert_path", &self.tls_client_cert_path)
            .field("tls_client_key_path", &self.tls_client_key_path)
            .field("root_dir", &self.root_dir)
            .field(
                "kek_keyring",
                &if self.kek_keyring.is_empty() {
                    "<unset>"
                } else {
                    "<redacted>"
                },
            )
            .field("active_kek_version", &self.active_kek_version)
            .field("pg_db_name", &self.pg_db_name)
            .field("pg_host", &self.pg_endpoint.host)
            .field("pg_port", &self.pg_endpoint.port)
            .field("pg_user", &self.pg_endpoint.user)
            .field(
                "pg_password",
                &if self.pg_endpoint.password.is_empty() {
                    "<unset>"
                } else {
                    "<redacted>"
                },
            )
            .finish()
    }
}

impl fmt::Debug for Config {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Print the key names only: several values are credentials.
        formatter
            .debug_struct("Config")
            .field("engine_mode", &self.engine_mode)
            .field("catalog_path", &self.catalog_path)
            .field("s3_configured", &!self.primary_s3_endpoint.is_empty())
            .field("secrets", &"<redacted>")
            .finish()
    }
}

struct Reader<'a> {
    env: &'a Env,
}

impl Reader<'_> {
    fn raw(&self, key: &str) -> Option<String> {
        self.env.get(key)
    }

    fn non_empty(&self, key: &str, default: &str) -> String {
        self.env
            .get_non_empty(key)
            .unwrap_or_else(|| default.to_owned())
    }

    fn optional(&self, key: &str) -> Option<String> {
        self.env.get_non_empty(key)
    }

    fn string(&self, key: &str, default: &str) -> String {
        self.raw(key).unwrap_or_else(|| default.to_owned())
    }

    fn u64(&self, key: &str, default: u64, min: u64, max: u64) -> Result<u64, ConfigError> {
        match self.raw(key) {
            None => Ok(default),
            Some(raw) if raw.trim().is_empty() => Ok(default),
            Some(raw) => {
                let parsed: u64 = raw
                    .trim()
                    .parse()
                    .map_err(|_| ConfigError::new(key, "must be an unsigned integer"))?;
                if parsed < min || parsed > max {
                    return Err(ConfigError::new(
                        key,
                        format!("must be between {min} and {max}"),
                    ));
                }
                Ok(parsed)
            }
        }
    }

    fn u16(&self, key: &str, default: u16, min: u16, max: u16) -> Result<u16, ConfigError> {
        Ok(self.u64(key, u64::from(default), u64::from(min), u64::from(max))? as u16)
    }

    fn u32(&self, key: &str, default: u32, min: u32) -> Result<u32, ConfigError> {
        Ok(self.u64(key, u64::from(default), u64::from(min), u32::MAX as u64)? as u32)
    }

    fn boolean(&self, key: &str, default: bool) -> Result<bool, ConfigError> {
        match self.raw(key) {
            None => Ok(default),
            Some(raw) if raw.trim().is_empty() => Ok(default),
            Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => Ok(true),
                "false" | "0" | "no" | "off" => Ok(false),
                _ => Err(ConfigError::new(
                    key,
                    "must be one of true, 1, yes, on, false, 0, no, off",
                )),
            },
        }
    }
}

fn is_hex(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn looks_like_url(value: &str) -> bool {
    match value.split_once("://") {
        Some((scheme, rest)) => {
            !scheme.is_empty()
                && !rest.is_empty()
                && scheme
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
        }
        None => false,
    }
}

fn join_prefix(base: &str, suffix: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), suffix)
}

impl Config {
    pub fn from_env(env: &Env) -> Result<Self, ConfigErrors> {
        let reader = Reader { env };
        let mut errors = Vec::new();

        macro_rules! guarded {
            ($key:expr, $value:expr) => {
                match $value {
                    Ok(value) => value,
                    Err(error) => {
                        errors.push(error);
                        $key
                    }
                }
            };
        }

        let engine_mode = reader.non_empty("BACKUP_ENGINE_MODE", "");
        let compression = reader.non_empty("BACKUP_COMPRESSION", "zstd");
        let encryption_key_hex = reader.non_empty("BACKUP_ENCRYPTION_KEY_HEX", "");

        if !ENGINE_MODES.contains(&engine_mode.as_str()) {
            errors.push(ConfigError::new(
                "BACKUP_ENGINE_MODE",
                "must be one of pg-native, wal-g, barman",
            ));
        }
        if !COMPRESSION_METHODS.contains(&compression.as_str()) {
            errors.push(ConfigError::new(
                "BACKUP_COMPRESSION",
                "must be one of zstd, lz4, lzma, brotli, none",
            ));
        }
        if !is_hex(&encryption_key_hex)
            || encryption_key_hex.len() < 32
            || !encryption_key_hex.len().is_multiple_of(2)
        {
            errors.push(ConfigError::new(
                "BACKUP_ENCRYPTION_KEY_HEX",
                "must be an even-length hexadecimal string of at least 16 bytes",
            ));
        }

        let primary_s3_endpoint = reader.optional("BACKUP_PRIMARY_S3_ENDPOINT");
        let primary_s3_bucket = reader.optional("BACKUP_PRIMARY_S3_BUCKET");
        if let Some(endpoint) = &primary_s3_endpoint {
            if !looks_like_url(endpoint) {
                errors.push(ConfigError::new(
                    "BACKUP_PRIMARY_S3_ENDPOINT",
                    "must be a URL",
                ));
            }
        }
        if engine_mode != "pg-native" {
            if primary_s3_endpoint.is_none() {
                errors.push(ConfigError::new(
                    "BACKUP_PRIMARY_S3_ENDPOINT",
                    format!("is required when BACKUP_ENGINE_MODE={engine_mode}"),
                ));
            }
            if primary_s3_bucket.is_none() {
                errors.push(ConfigError::new(
                    "BACKUP_PRIMARY_S3_BUCKET",
                    format!("is required when BACKUP_ENGINE_MODE={engine_mode}"),
                ));
            }
        }
        if primary_s3_endpoint.is_some() != primary_s3_bucket.is_some() {
            errors.push(ConfigError::new(
                "BACKUP_PRIMARY_S3_ENDPOINT",
                "BACKUP_PRIMARY_S3_ENDPOINT and BACKUP_PRIMARY_S3_BUCKET must be provided together",
            ));
        }

        let primary_s3_access_key = reader.string("BACKUP_PRIMARY_S3_ACCESS_KEY", "");
        let primary_s3_secret_key = reader.string("BACKUP_PRIMARY_S3_SECRET_KEY", "");
        if primary_s3_access_key.is_empty() != primary_s3_secret_key.is_empty() {
            errors.push(ConfigError::new(
                "BACKUP_PRIMARY_S3_ACCESS_KEY",
                "BACKUP_PRIMARY_S3_ACCESS_KEY and BACKUP_PRIMARY_S3_SECRET_KEY must be provided together",
            ));
        }

        let daemon_cert_path = reader.optional("BACKUP_DAEMON_CERT_PATH");
        let daemon_key_path = reader.optional("BACKUP_DAEMON_KEY_PATH");
        let daemon_ca_cert_path = reader.optional("BACKUP_DAEMON_CA_CERT_PATH");
        if daemon_cert_path.is_some() != daemon_key_path.is_some() {
            errors.push(ConfigError::new(
                "BACKUP_DAEMON_CERT_PATH",
                "BACKUP_DAEMON_CERT_PATH and BACKUP_DAEMON_KEY_PATH must be provided together",
            ));
        }
        if daemon_ca_cert_path.is_some() && daemon_cert_path.is_none() {
            errors.push(ConfigError::new(
                "BACKUP_DAEMON_CA_CERT_PATH",
                "mTLS requires BACKUP_DAEMON_CERT_PATH and BACKUP_DAEMON_KEY_PATH as well as the CA",
            ));
        }

        let full_cron = reader.non_empty("BACKUP_FULL_CRON", "0 2 * * 0");
        let delta_cron = reader.non_empty("BACKUP_DELTA_CRON", "0 2 * * 1-6");
        let drill_cron = reader.non_empty("BACKUP_DRILL_CRON", "0 4 * * 0");
        for (key, expression) in [
            ("BACKUP_FULL_CRON", &full_cron),
            ("BACKUP_DELTA_CRON", &delta_cron),
            ("BACKUP_DRILL_CRON", &drill_cron),
        ] {
            if !crate::cron::is_valid_cron_expression(expression) {
                errors.push(ConfigError::new(
                    key,
                    "must be a five-field cron expression",
                ));
            }
        }

        let pg_sslmode = reader.non_empty("PG_SSLMODE", "prefer");
        if !SSLMODES.contains(&pg_sslmode.as_str()) {
            errors.push(ConfigError::new(
                "PG_SSLMODE",
                "must be one of disable, allow, prefer, require, verify-ca, verify-full",
            ));
        }

        let object_storage_daemon_url = reader
            .optional("OBJECT_STORAGE_LIVE_DAEMON_URL")
            .or_else(|| reader.optional("OBJECT_STORAGE_DAEMON_URL"));
        if let Some(url) = &object_storage_daemon_url {
            if !looks_like_url(url) {
                errors.push(ConfigError::new(
                    "OBJECT_STORAGE_LIVE_DAEMON_URL",
                    "must be a URL",
                ));
            }
        }
        let production_env = reader
            .optional("NODE_ENV")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("production"));
        let object_storage_live_kek_keyring = reader.optional("OBJECT_STORAGE_LIVE_KEK_KEYRING");
        let legacy_shared_kek_keyring = reader.string("OBJECT_STORAGE_KEK_KEYRING", "");
        let object_storage_kek_keyring = match object_storage_live_kek_keyring {
            Some(value) => value,
            // The legacy shared fallback is honoured only outside production; production must
            // supply the explicit per-plane keyring.
            None if production_env => String::new(),
            None => legacy_shared_kek_keyring,
        };
        if object_storage_daemon_url.is_some() && object_storage_kek_keyring.trim().is_empty() {
            errors.push(ConfigError::new(
                "OBJECT_STORAGE_LIVE_KEK_KEYRING",
                if production_env {
                    "is required in production when the LIVE vault daemon URL is set (restore drills decrypt sampled objects); the shared OBJECT_STORAGE_KEK_KEYRING fallback is disabled"
                } else {
                    "is required when the LIVE vault daemon URL is set (restore drills decrypt sampled objects)"
                },
            ));
        }
        let object_storage_tls_client_cert_path = reader
            .optional("OBJECT_STORAGE_LIVE_TLS_CLIENT_CERT_PATH")
            .or_else(|| reader.optional("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH"));
        let object_storage_tls_client_key_path = reader
            .optional("OBJECT_STORAGE_LIVE_TLS_CLIENT_KEY_PATH")
            .or_else(|| reader.optional("OBJECT_STORAGE_TLS_CLIENT_KEY_PATH"));
        if object_storage_tls_client_cert_path.is_some()
            != object_storage_tls_client_key_path.is_some()
        {
            errors.push(ConfigError::new(
                "OBJECT_STORAGE_TLS_CLIENT_CERT_PATH",
                "OBJECT_STORAGE_TLS_CLIENT_CERT_PATH and OBJECT_STORAGE_TLS_CLIENT_KEY_PATH must be provided together",
            ));
        }
        let mut object_storage_live_active_kek_version = 1_u32;
        if let Some(raw) = reader
            .optional("OBJECT_STORAGE_LIVE_ACTIVE_KEK_VERSION")
            .or_else(|| reader.optional("OBJECT_STORAGE_ACTIVE_KEK_VERSION"))
        {
            match raw.trim().parse::<u32>() {
                Ok(value) if value >= 1 => object_storage_live_active_kek_version = value,
                _ => errors.push(ConfigError::new(
                    "OBJECT_STORAGE_LIVE_ACTIVE_KEK_VERSION",
                    "must be a positive integer",
                )),
            }
        }
        let object_storage_live_allow_insecure_http = if reader
            .raw("OBJECT_STORAGE_LIVE_ALLOW_INSECURE_HTTP")
            .is_some()
        {
            guarded!(
                false,
                reader.boolean("OBJECT_STORAGE_LIVE_ALLOW_INSECURE_HTTP", false)
            )
        } else {
            guarded!(
                false,
                reader.boolean("OBJECT_STORAGE_ALLOW_INSECURE_HTTP", false)
            )
        };
        let object_storage_tls_ca_path = reader
            .optional("OBJECT_STORAGE_LIVE_TLS_CA_PATH")
            .or_else(|| reader.optional("OBJECT_STORAGE_TLS_CA_PATH"));
        let object_storage_root_dir = reader
            .optional("OBJECT_STORAGE_LIVE_ROOT_DIR")
            .or_else(|| reader.optional("OBJECT_STORAGE_ROOT_DIR"));
        let object_storage_sandbox_daemon_url =
            reader.optional("OBJECT_STORAGE_SANDBOX_DAEMON_URL");
        if let Some(url) = &object_storage_sandbox_daemon_url {
            if !looks_like_url(url) {
                errors.push(ConfigError::new(
                    "OBJECT_STORAGE_SANDBOX_DAEMON_URL",
                    "must be a URL",
                ));
            }
        }
        let object_storage_sandbox_tls_ca_path =
            reader.optional("OBJECT_STORAGE_SANDBOX_TLS_CA_PATH");
        let object_storage_sandbox_tls_client_cert_path =
            reader.optional("OBJECT_STORAGE_SANDBOX_TLS_CLIENT_CERT_PATH");
        let object_storage_sandbox_tls_client_key_path =
            reader.optional("OBJECT_STORAGE_SANDBOX_TLS_CLIENT_KEY_PATH");
        if object_storage_sandbox_tls_client_cert_path.is_some()
            != object_storage_sandbox_tls_client_key_path.is_some()
        {
            errors.push(ConfigError::new(
                "OBJECT_STORAGE_SANDBOX_TLS_CLIENT_CERT_PATH",
                "OBJECT_STORAGE_SANDBOX_TLS_CLIENT_CERT_PATH and OBJECT_STORAGE_SANDBOX_TLS_CLIENT_KEY_PATH must be provided together",
            ));
        }
        let object_storage_sandbox_root_dir = reader.optional("OBJECT_STORAGE_SANDBOX_ROOT_DIR");
        let object_storage_sandbox_allow_insecure_http = if reader
            .raw("OBJECT_STORAGE_SANDBOX_ALLOW_INSECURE_HTTP")
            .is_some()
        {
            Some(guarded!(
                false,
                reader.boolean("OBJECT_STORAGE_SANDBOX_ALLOW_INSECURE_HTTP", false)
            ))
        } else {
            None
        };
        let mut object_storage_sandbox_kek_keyring =
            reader.string("OBJECT_STORAGE_SANDBOX_KEK_KEYRING", "");
        let object_storage_sandbox_active_kek_version =
            match reader.optional("OBJECT_STORAGE_SANDBOX_ACTIVE_KEK_VERSION") {
                Some(raw) => match raw.trim().parse::<u32>() {
                    Ok(value) if value >= 1 => value,
                    _ => {
                        errors.push(ConfigError::new(
                            "OBJECT_STORAGE_SANDBOX_ACTIVE_KEK_VERSION",
                            "must be a positive integer",
                        ));
                        1
                    }
                },
                None => object_storage_live_active_kek_version,
            };
        let sandbox_vault_env_present = object_storage_sandbox_daemon_url.is_some()
            || reader.optional("OBJECT_STORAGE_SANDBOX_ROOT_DIR").is_some()
            || reader
                .optional("OBJECT_STORAGE_SANDBOX_KEK_KEYRING")
                .is_some()
            || reader.optional("SANDBOX_DB_NAME").is_some()
            || reader.optional("BACKUP_SANDBOX_PG_DB_NAME").is_some()
            || reader.optional("OBJECT_STORAGE_BACKUP_PLANES").is_some()
            || reader.optional("BACKUP_OBJECT_STORAGE_PLANES").is_some();
        let backup_planes_raw = reader
            .optional("OBJECT_STORAGE_BACKUP_PLANES")
            .or_else(|| reader.optional("BACKUP_OBJECT_STORAGE_PLANES"))
            .unwrap_or_else(|| {
                if sandbox_vault_env_present {
                    "LIVE,SANDBOX".to_owned()
                } else {
                    "LIVE".to_owned()
                }
            });
        let mut object_storage_backup_planes: Vec<String> = Vec::new();
        for entry in backup_planes_raw
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
        {
            let plane = entry.to_ascii_uppercase();
            if plane != "LIVE" && plane != "SANDBOX" {
                errors.push(ConfigError::new(
                    "OBJECT_STORAGE_BACKUP_PLANES",
                    "must be a comma-separated list of LIVE and/or SANDBOX",
                ));
            } else if !object_storage_backup_planes.contains(&plane) {
                object_storage_backup_planes.push(plane);
            }
        }
        if object_storage_backup_planes.is_empty() {
            errors.push(ConfigError::new(
                "OBJECT_STORAGE_BACKUP_PLANES",
                "must name at least one execution plane",
            ));
        }
        let sandbox_pg_db_name = reader
            .optional("BACKUP_SANDBOX_PG_DB_NAME")
            .or_else(|| reader.optional("SANDBOX_DB_NAME"));
        let sandbox_pg_host = reader.optional("BACKUP_SANDBOX_PG_HOST");
        let mut sandbox_pg_port: Option<u16> = None;
        if let Some(raw) = reader.optional("BACKUP_SANDBOX_PG_PORT") {
            match raw.trim().parse::<u16>() {
                Ok(port) if port > 0 => sandbox_pg_port = Some(port),
                _ => errors.push(ConfigError::new(
                    "BACKUP_SANDBOX_PG_PORT",
                    "must be an unsigned 16-bit port",
                )),
            }
        }
        if object_storage_backup_planes
            .iter()
            .any(|plane| plane == "SANDBOX")
        {
            if sandbox_pg_db_name.is_none() {
                errors.push(ConfigError::new(
                    "BACKUP_SANDBOX_PG_DB_NAME",
                    "is required when SANDBOX is in OBJECT_STORAGE_BACKUP_PLANES (or set SANDBOX_DB_NAME)",
                ));
            }
            if object_storage_sandbox_kek_keyring.trim().is_empty() {
                if production_env {
                    errors.push(ConfigError::new(
                        "OBJECT_STORAGE_SANDBOX_KEK_KEYRING",
                        "is required in production when SANDBOX object storage backup is enabled",
                    ));
                } else {
                    // Local/dev usability only: domain-separated HKDF from the shared keyring.
                    // Deployed configurations always deliver a distinct SANDBOX keyring file.
                    object_storage_sandbox_kek_keyring = object_storage_kek_keyring.clone();
                }
            } else if production_env
                && !object_storage_kek_keyring.trim().is_empty()
                && object_storage_sandbox_kek_keyring.trim() == object_storage_kek_keyring.trim()
            {
                errors.push(ConfigError::new(
                    "OBJECT_STORAGE_SANDBOX_KEK_KEYRING",
                    "must be distinct from OBJECT_STORAGE_LIVE_KEK_KEYRING in production; both execution planes must never share KEK material",
                ));
            }
        }
        let sandbox_pg_password = reader
            .string("BACKUP_SANDBOX_PG_PASSWORD", "")
            .trim()
            .to_owned();
        let sandbox_pg_user = reader.optional("BACKUP_SANDBOX_PG_USER");

        let primary_s3_bucket_value = primary_s3_bucket.clone().unwrap_or_default();
        let local_repo_default = if engine_mode == "pg-native" {
            "/var/lib/pg-backup/repo"
        } else {
            ""
        };

        let config = Self {
            compression,
            encryption_key_hex,
            primary_s3_endpoint: primary_s3_endpoint.clone().unwrap_or_default(),
            primary_s3_bucket: primary_s3_bucket_value.clone(),
            primary_s3_access_key,
            primary_s3_secret_key,
            primary_s3_region: reader.non_empty("BACKUP_PRIMARY_S3_REGION", "us-east-1"),
            core_s3_prefix: reader.optional("BACKUP_CORE_S3_PREFIX").unwrap_or_else(|| {
                if primary_s3_bucket_value.is_empty() {
                    String::new()
                } else {
                    join_prefix(&primary_s3_bucket_value, "postgres_core")
                }
            }),
            audit_s3_prefix: reader
                .optional("BACKUP_AUDIT_S3_PREFIX")
                .unwrap_or_else(|| {
                    if primary_s3_bucket_value.is_empty() {
                        String::new()
                    } else {
                        join_prefix(&primary_s3_bucket_value, "audit_db")
                    }
                }),
            secondary_ssh_target: reader.optional("BACKUP_SECONDARY_SSH_TARGET"),
            local_repo_dir: reader
                .optional("BACKUP_LOCAL_REPO_DIR")
                .unwrap_or_else(|| local_repo_default.to_owned()),
            wal_spool_dir: reader.non_empty("BACKUP_WAL_SPOOL_DIR", "/var/lib/pg-backup/wal_spool"),
            staging_dir: reader.non_empty("BACKUP_STAGING_DIR", "/var/lib/pg-backup/staging"),
            wal_client_cns: reader.non_empty("BACKUP_WAL_CLIENT_CNS", "wal-archive-client"),
            wal_push_max_bytes: guarded!(
                64 * 1024 * 1024,
                reader.u64("BACKUP_WAL_PUSH_MAX_BYTES", 64 * 1024 * 1024, 1, u64::MAX)
            ),
            wal_streaming_enabled: guarded!(
                true,
                reader.boolean("BACKUP_WAL_STREAMING_ENABLED", true)
            ),
            stream_alert_bytes: guarded!(
                256 * 1024 * 1024,
                reader.u64("BACKUP_STREAM_ALERT_BYTES", 256 * 1024 * 1024, 1, u64::MAX)
            ),
            secondary_mirror_delete: guarded!(
                false,
                reader.boolean("BACKUP_SECONDARY_MIRROR_DELETE", false)
            ),
            full_cron,
            delta_cron,
            drill_cron,
            retention_full_count: guarded!(8, reader.u32("BACKUP_RETENTION_FULL_COUNT", 8, 1)),
            retention_wal_days: guarded!(14, reader.u32("BACKUP_RETENTION_WAL_DAYS", 14, 1)),
            alert_lag_seconds: guarded!(300, reader.u32("BACKUP_ALERT_LAG_SECONDS", 300, 1)),
            daemon_port: guarded!(4090, reader.u16("BACKUP_DAEMON_PORT", 4090, 1, 65535)),
            bind_host: reader.non_empty("BACKUP_DAEMON_BIND_HOST", "127.0.0.1"),
            http_workers: match reader.optional("BACKUP_DAEMON_WORKERS") {
                Some(_) => guarded!(2, reader.u32("BACKUP_DAEMON_WORKERS", 2, 1)) as usize,
                None => guarded!(2, reader.u32("HTTP_WORKERS", 2, 1)) as usize,
            },
            metrics_bind: reader.optional(crate::metrics::METRICS_BIND_ENV),
            daemon_cert_path,
            daemon_key_path,
            daemon_ca_cert_path,
            allowed_client_cns: reader.non_empty("BACKUP_ALLOWED_CLIENT_CNS", "backup-client"),
            walg_env_file: reader.optional("WALG_ENV_FILE"),
            walg_env_file_audit: reader.optional("WALG_ENV_FILE_AUDIT"),
            pg_primary_host: reader.non_empty("PG_PRIMARY_HOST", "127.0.0.1"),
            pg_primary_port: guarded!(5432, reader.u16("PG_PRIMARY_PORT", 5432, 1, 65535)),
            pg_primary_user: reader.non_empty("PG_PRIMARY_USER", "postgres"),
            pg_primary_password: reader.string("PG_PRIMARY_PASSWORD", ""),
            pg_primary_db_name: reader.non_empty("PG_PRIMARY_DB_NAME", "payment_gateway_prod"),
            pg_audit_db_name: reader.non_empty("PG_AUDIT_DB_NAME", "pg_audit_db"),
            pg_audit_host: reader.optional("PG_AUDIT_HOST"),
            pg_audit_user: reader.optional("PG_AUDIT_USER"),
            pg_audit_password: reader.string("PG_AUDIT_PASSWORD", ""),
            pg_audit_port: guarded!(5434, reader.u16("PG_AUDIT_PORT", 5434, 1, 65535)),
            pg_log_db_name: reader.optional("PG_LOG_DB_NAME"),
            pg_replication_user: reader.optional("PG_REPLICATION_USER"),
            pg_replication_password: reader.string("PG_REPLICATION_PASSWORD", ""),
            pg_replication_slot: reader.non_empty("PG_REPLICATION_SLOT", "pg_backup_core"),
            pg_audit_replication_slot: reader
                .non_empty("PG_AUDIT_REPLICATION_SLOT", "pg_backup_audit"),
            pg_sslmode,
            pg_replica_nodes: reader.string("PG_REPLICA_NODES", ""),
            pg_data_dir: reader.non_empty("PG_DATA_DIR", "/var/lib/postgresql/18/main"),
            pg_audit_data_dir: reader.optional("PG_AUDIT_DATA_DIR"),
            walg_bin: reader.non_empty("WALG_BIN", "wal-g"),
            barman_bin: reader.non_empty("BARMAN_BIN", "barman"),
            barman_cloud_bin: reader.non_empty("BARMAN_CLOUD_BIN", "barman-cloud-backup"),
            barman_server: reader.optional("BARMAN_SERVER"),
            barman_audit_server: reader.optional("BARMAN_AUDIT_SERVER").unwrap_or_default(),
            pg_bin_dir: reader.non_empty("PG_BIN_DIR", "/usr/lib/postgresql/18/bin"),
            catalog_path: reader
                .non_empty("BACKUP_CATALOG_PATH", "/var/lib/pg-backup/catalog.json"),
            scratch_dir: reader.non_empty("BACKUP_SCRATCH_DIR", "/var/lib/pg-backup/scratch"),
            scratch_port: guarded!(55432, reader.u16("BACKUP_SCRATCH_PORT", 55432, 1, 65535)),
            scratch_audit_dir: String::new(),
            scratch_audit_port: guarded!(
                55433,
                reader.u16("BACKUP_SCRATCH_AUDIT_PORT", 55433, 1, 65535)
            ),
            allow_insecure_http: guarded!(
                false,
                reader.boolean("BACKUP_ALLOW_INSECURE_HTTP", false)
            ),
            command_timeout_ms: guarded!(
                30 * 60 * 1000,
                reader.u64("BACKUP_COMMAND_TIMEOUT_MS", 30 * 60 * 1000, 1, u64::MAX)
            ),
            recovery_timeout_ms: guarded!(
                10 * 60 * 1000,
                reader.u64("BACKUP_RECOVERY_TIMEOUT_MS", 10 * 60 * 1000, 1, u64::MAX)
            ),
            scheduler_enabled: guarded!(true, reader.boolean("SCHEDULER_ENABLED", true)),
            scheduler_tick_ms: guarded!(
                30_000,
                reader.u64("SCHEDULER_TICK_MS", 30_000, 1, u64::MAX)
            ),
            redis_url: reader.optional("REDIS_URL"),
            redis_cli_bin: reader.non_empty("REDIS_CLI_BIN", "redis-cli"),
            // A stuck BGSAVE made `redis-cli --rdb` block until the generic 30-minute command
            // deadline. Redis snapshots are small and must fail fast with an actionable message.
            redis_timeout_ms: guarded!(
                120_000,
                reader.u64("REDIS_BACKUP_TIMEOUT_MS", 120_000, 5_000, 3_600_000)
            ),
            redis_bgsave_stuck_seconds: guarded!(
                60,
                reader.u64("REDIS_BGSAVE_STUCK_SECONDS", 60, 5, 3_600)
            ),
            object_storage_daemon_url,
            object_storage_allow_insecure_http: object_storage_live_allow_insecure_http,
            object_storage_tls_ca_path,
            object_storage_tls_client_cert_path,
            object_storage_tls_client_key_path,
            object_storage_root_dir,
            object_storage_kek_keyring,
            object_storage_active_kek_version: object_storage_live_active_kek_version,
            object_storage_verify_parity: guarded!(
                true,
                reader.boolean("OBJECT_STORAGE_VERIFY_PARITY", true)
            ),
            object_storage_drill_sample: guarded!(
                10,
                reader.u32("OBJECT_STORAGE_DRILL_SAMPLE", 10, 0)
            ),
            object_storage_backup_planes,
            object_storage_sandbox_daemon_url,
            object_storage_sandbox_allow_insecure_http,
            object_storage_sandbox_tls_ca_path,
            object_storage_sandbox_tls_client_cert_path,
            object_storage_sandbox_tls_client_key_path,
            object_storage_sandbox_root_dir,
            object_storage_sandbox_kek_keyring,
            object_storage_sandbox_active_kek_version,
            sandbox_pg_db_name,
            sandbox_pg_host,
            sandbox_pg_port,
            sandbox_pg_user,
            sandbox_pg_password,
            engine_mode,
        };

        if !errors.is_empty() {
            return Err(ConfigErrors(errors));
        }

        let mut config = config;
        config.scratch_audit_dir = reader
            .optional("BACKUP_SCRATCH_AUDIT_DIR")
            .unwrap_or_else(|| join_prefix(&config.scratch_dir, "audit"));
        config.barman_audit_server = reader
            .optional("BARMAN_AUDIT_SERVER")
            .unwrap_or_else(|| config.pg_audit_db_name.clone());
        Ok(config)
    }

    pub fn load(env: &Env) -> Result<Self, ConfigErrors> {
        Self::from_env(env)
    }

    pub fn load_default() -> Result<Self, ConfigErrors> {
        let env = Env::load_default().map_err(|error| {
            ConfigErrors(vec![ConfigError::new("DOTENV_PATH", error.to_string())])
        })?;
        Self::from_env(&env)
    }

    /// Secret values that must never appear in an HTTP response or a log line.
    #[must_use]
    pub fn secret_values(&self) -> Vec<String> {
        let mut values: Vec<String> = [
            self.encryption_key_hex.as_str(),
            self.primary_s3_access_key.as_str(),
            self.primary_s3_secret_key.as_str(),
            self.pg_primary_password.as_str(),
            self.pg_audit_password.as_str(),
            self.pg_replication_password.as_str(),
            self.object_storage_kek_keyring.as_str(),
            self.object_storage_sandbox_kek_keyring.as_str(),
            self.sandbox_pg_password.as_str(),
        ]
        .into_iter()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect();
        if let Some(redis_url) = self.redis_url.as_deref() {
            if let Some(password) = extract_url_userinfo_password(redis_url) {
                let decoded = percent_decode_lossy(&password);
                let has_decoded = !decoded.is_empty() && decoded != password;
                values.push(password);
                if has_decoded {
                    values.push(decoded);
                }
            }
        }
        values
    }

    /// The configured backup execution planes as uppercase `LIVE` / `SANDBOX` values.
    #[must_use]
    pub fn backup_planes(&self) -> Vec<&'static str> {
        self.object_storage_backup_planes
            .iter()
            .filter_map(|plane| match plane.trim().to_ascii_uppercase().as_str() {
                "LIVE" => Some("LIVE"),
                "SANDBOX" => Some("SANDBOX"),
                _ => None,
            })
            .collect()
    }

    /// Resolve the vault/database configuration for one execution plane.
    pub fn object_storage_plane(&self, plane: &str) -> Result<ObjectStoragePlaneConfig, String> {
        match plane.trim().to_ascii_uppercase().as_str() {
            "LIVE" => Ok(ObjectStoragePlaneConfig {
                plane: "LIVE".to_owned(),
                daemon_url: self.object_storage_daemon_url.clone(),
                allow_insecure_http: self.object_storage_allow_insecure_http,
                tls_ca_path: self.object_storage_tls_ca_path.clone(),
                tls_client_cert_path: self.object_storage_tls_client_cert_path.clone(),
                tls_client_key_path: self.object_storage_tls_client_key_path.clone(),
                root_dir: self.object_storage_root_dir.clone(),
                kek_keyring: self.object_storage_kek_keyring.clone(),
                active_kek_version: self.object_storage_active_kek_version,
                pg_db_name: self.pg_primary_db_name.clone(),
                pg_endpoint: PgEndpoint {
                    host: self.pg_primary_host.clone(),
                    port: self.pg_primary_port,
                    user: self.pg_primary_user.clone(),
                    password: self.pg_primary_password.clone(),
                },
            }),
            "SANDBOX" => {
                let db_name = self.sandbox_pg_db_name.clone().ok_or_else(|| {
                    "BACKUP_SANDBOX_PG_DB_NAME (or SANDBOX_DB_NAME) is required for the SANDBOX plane"
                        .to_owned()
                })?;
                Ok(ObjectStoragePlaneConfig {
                    plane: "SANDBOX".to_owned(),
                    daemon_url: self
                        .object_storage_sandbox_daemon_url
                        .clone()
                        .or_else(|| self.object_storage_daemon_url.clone()),
                    allow_insecure_http: self
                        .object_storage_sandbox_allow_insecure_http
                        .unwrap_or(self.object_storage_allow_insecure_http),
                    tls_ca_path: self
                        .object_storage_sandbox_tls_ca_path
                        .clone()
                        .or_else(|| self.object_storage_tls_ca_path.clone()),
                    tls_client_cert_path: self
                        .object_storage_sandbox_tls_client_cert_path
                        .clone()
                        .or_else(|| self.object_storage_tls_client_cert_path.clone()),
                    tls_client_key_path: self
                        .object_storage_sandbox_tls_client_key_path
                        .clone()
                        .or_else(|| self.object_storage_tls_client_key_path.clone()),
                    root_dir: self
                        .object_storage_sandbox_root_dir
                        .clone()
                        .or_else(|| self.object_storage_root_dir.clone()),
                    kek_keyring: self.object_storage_sandbox_kek_keyring.clone(),
                    active_kek_version: self.object_storage_sandbox_active_kek_version,
                    pg_db_name: db_name,
                    pg_endpoint: PgEndpoint {
                        host: self
                            .sandbox_pg_host
                            .clone()
                            .unwrap_or_else(|| self.pg_primary_host.clone()),
                        port: self.sandbox_pg_port.unwrap_or(self.pg_primary_port),
                        user: self
                            .sandbox_pg_user
                            .clone()
                            .unwrap_or_else(|| self.pg_primary_user.clone()),
                        password: if self.sandbox_pg_password.is_empty() {
                            self.pg_primary_password.clone()
                        } else {
                            self.sandbox_pg_password.clone()
                        },
                    },
                })
            }
            other => Err(format!(
                "unknown execution plane '{other}'; expected LIVE or SANDBOX"
            )),
        }
    }

    #[must_use]
    pub fn allow_insecure_http(&self) -> bool {
        self.allow_insecure_http
    }

    /// TLS is used unless `BACKUP_ALLOW_INSECURE_HTTP=true` (development/tests only).
    pub fn tls_paths(&self) -> Result<Option<pg_mtls::ServerTlsPaths>, String> {
        if self.allow_insecure_http {
            return Ok(None);
        }
        let cert = self.daemon_cert_path.clone().ok_or_else(|| {
            "TLS requires BACKUP_DAEMON_CERT_PATH and BACKUP_DAEMON_KEY_PATH; \
             set BACKUP_ALLOW_INSECURE_HTTP=true only for local tests/development"
                .to_owned()
        })?;
        let key = self
            .daemon_key_path
            .clone()
            .ok_or_else(|| "TLS requires BACKUP_DAEMON_KEY_PATH".to_owned())?;
        let ca = self.daemon_ca_cert_path.clone().ok_or_else(|| {
            "mTLS requires BACKUP_DAEMON_CA_CERT_PATH; \
             set BACKUP_ALLOW_INSECURE_HTTP=true only for local tests/development"
                .to_owned()
        })?;
        Ok(Some(pg_mtls::ServerTlsPaths {
            ca_cert: ca.into(),
            server_cert: cert.into(),
            server_key: key.into(),
        }))
    }
}

/// A deliberately small five-field cron validator (no `@macros` or seconds).
#[must_use]
pub fn is_valid_cron(value: &str) -> bool {
    crate::cron::is_valid_cron_expression(value)
}

/// `parseCsv` — comma separated, trimmed, empty entries dropped.
#[must_use]
pub fn parse_csv(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}

/// True when the daemon is wired to at least one configured object-storage vault plane.
#[must_use]
pub fn object_storage_backup_configured(config: &Config) -> bool {
    config.backup_planes().into_iter().any(|plane| {
        config
            .object_storage_plane(plane)
            .is_ok_and(|plane_config| {
                plane_config.daemon_url.is_some() || plane_config.root_dir.is_some()
            })
    })
}

/// A dedicated audit cluster has its own data directory or its own host.
///
/// `PG_AUDIT_PORT` is deliberately not part of the decision: it defaults to 5434 and would make
/// every shared deployment look dedicated.
#[must_use]
pub fn is_audit_dedicated_cluster(config: &Config) -> bool {
    config.pg_audit_data_dir.is_some()
        || config
            .pg_audit_host
            .as_ref()
            .is_some_and(|host| host != &config.pg_primary_host)
}

#[must_use]
pub fn is_audit_configured(config: &Config) -> bool {
    !config.pg_audit_db_name.trim().is_empty()
}

#[must_use]
pub fn is_log_db_configured(config: &Config) -> bool {
    config
        .pg_log_db_name
        .as_ref()
        .is_some_and(|name| !name.trim().is_empty())
}

#[must_use]
pub fn cluster_topology(config: &Config) -> &'static str {
    if is_audit_dedicated_cluster(config) {
        "dedicated-audit"
    } else {
        "shared-audit"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PgEndpoint {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
}

/// Host/port/user/password of the cluster that holds the audit database.
#[must_use]
pub fn audit_endpoint(config: &Config) -> PgEndpoint {
    if is_audit_dedicated_cluster(config) {
        PgEndpoint {
            host: config
                .pg_audit_host
                .clone()
                .unwrap_or_else(|| config.pg_primary_host.clone()),
            port: config.pg_audit_port,
            user: config
                .pg_audit_user
                .clone()
                .unwrap_or_else(|| config.pg_primary_user.clone()),
            password: if config.pg_audit_password.is_empty() {
                config.pg_primary_password.clone()
            } else {
                config.pg_audit_password.clone()
            },
        }
    } else {
        PgEndpoint {
            host: config.pg_primary_host.clone(),
            port: config.pg_primary_port,
            user: config
                .pg_audit_user
                .clone()
                .unwrap_or_else(|| config.pg_primary_user.clone()),
            password: if config.pg_audit_password.is_empty() {
                config.pg_primary_password.clone()
            } else {
                config.pg_audit_password.clone()
            },
        }
    }
}

/// Replication credentials, falling back to the primary role.
#[must_use]
pub fn replication_credentials(config: &Config) -> (String, String) {
    (
        config
            .pg_replication_user
            .clone()
            .unwrap_or_else(|| config.pg_primary_user.clone()),
        if config.pg_replication_password.is_empty() {
            config.pg_primary_password.clone()
        } else {
            config.pg_replication_password.clone()
        },
    )
}

/// Replaces values that look like credentials, even when they are embedded in text.
#[must_use]
pub fn redact_text(text: &str, secret_values: &[String]) -> String {
    let mut secrets: Vec<&String> = secret_values
        .iter()
        .filter(|value| value.len() >= 4)
        .collect();
    secrets.sort_by_key(|value| std::cmp::Reverse(value.len()));
    let mut redacted = text.to_owned();
    for secret in secrets {
        redacted = redacted.replace(secret.as_str(), "[REDACTED]");
    }
    let redacted = redact_url_userinfo(&redacted);
    redact_credential_pairs(&redacted)
}

/// Mask the password in `scheme://[user]:password@host` URLs.
fn redact_url_userinfo(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(scheme) = rest.find("://") {
        let after = &rest[scheme + 3..];
        out.push_str(&rest[..scheme + 3]);
        let auth_end = after
            .find(|c: char| matches!(c, '/' | '?' | '#' | '\'' | '"') || c.is_whitespace())
            .unwrap_or(after.len());
        let authority = &after[..auth_end];
        if let Some(at) = authority.rfind('@') {
            let userinfo = &authority[..at];
            if let Some(colon) = userinfo.find(':') {
                out.push_str(&userinfo[..colon]);
                out.push_str(":[REDACTED]@");
                out.push_str(&authority[at + 1..]);
                rest = &after[auth_end..];
                continue;
            }
        }
        out.push_str(authority);
        rest = &after[auth_end..];
    }
    out.push_str(rest);
    out
}

fn extract_url_userinfo_password(url: &str) -> Option<String> {
    let after = url.split_once("://")?.1;
    let auth_end = after
        .find(|c: char| matches!(c, '/' | '?' | '#' | '\'' | '"') || c.is_whitespace())
        .unwrap_or(after.len());
    let authority = &after[..auth_end];
    let at = authority.rfind('@')?;
    let userinfo = &authority[..at];
    let password = userinfo.split_once(':')?.1;
    if password.is_empty() {
        None
    } else {
        Some(password.to_owned())
    }
}

fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `(password|passwd|secret|token|api[_-]?key|access[_-]?key|authorization)(\s*[=:]\s*)(value)`.
fn redact_credential_pairs(text: &str) -> String {
    const KEYS: [&str; 7] = [
        "password",
        "passwd",
        "secret",
        "token",
        "api_key",
        "access_key",
        "authorization",
    ];
    let mut output = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let mut matched: Option<(usize, usize)> = None;
        for key in KEYS {
            let len = key.len();
            if index + len < bytes.len()
                && text[index..index + len].eq_ignore_ascii_case(key)
                && !bytes[index + len].is_ascii_alphanumeric()
            {
                let mut cursor = index + len;
                while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
                if cursor < bytes.len() && (bytes[cursor] == b'=' || bytes[cursor] == b':') {
                    cursor += 1;
                    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                        cursor += 1;
                    }
                    let value_start = cursor;
                    if cursor < bytes.len() && (bytes[cursor] == b'"' || bytes[cursor] == b'\'') {
                        let quote = bytes[cursor];
                        cursor += 1;
                        while cursor < bytes.len() && bytes[cursor] != quote {
                            cursor += 1;
                        }
                        if cursor < bytes.len() {
                            cursor += 1;
                        }
                    } else {
                        while cursor < bytes.len()
                            && !bytes[cursor].is_ascii_whitespace()
                            && bytes[cursor] != b','
                            && bytes[cursor] != b';'
                        {
                            cursor += 1;
                        }
                    }
                    matched = Some((value_start, cursor));
                    break;
                }
            }
        }
        match matched {
            Some((value_start, value_end)) => {
                output.push_str(&text[index..value_start]);
                output.push_str("[REDACTED]");
                index = value_end;
            }
            None => {
                let character = text[index..].chars().next().unwrap_or(' ');
                output.push(character);
                index += character.len_utf8();
            }
        }
    }
    output
}

const SECRET_KEY_PATTERN: [&str; 10] = [
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "api-key",
    "access_key",
    "access-key",
    "encryption_key",
    "private_key",
];

#[must_use]
fn key_is_secret(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SECRET_KEY_PATTERN
        .iter()
        .any(|pattern| lower.contains(pattern) && !lower.contains("public_key"))
        || lower.contains("authorization")
}

/// Recursively removes credential-shaped keys/values from a JSON value before it is returned.
#[must_use]
pub fn redact_sensitive_data(value: &Value, secret_values: &[String]) -> Value {
    match value {
        Value::String(text) => Value::String(redact_text(text, secret_values)),
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .map(|entry| redact_sensitive_data(entry, secret_values))
                .collect(),
        ),
        Value::Object(map) => {
            let mut result = serde_json::Map::new();
            for (key, entry) in map {
                if key_is_secret(key) {
                    result.insert(key.clone(), Value::String("[REDACTED]".to_owned()));
                } else {
                    result.insert(key.clone(), redact_sensitive_data(entry, secret_values));
                }
            }
            Value::Object(result)
        }
        other => other.clone(),
    }
}

/// `redactSecrets`: redacts by key name only.
#[must_use]
pub fn redact_secrets(value: &Value) -> Value {
    redact_sensitive_data(value, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_env() -> Env {
        Env::default()
            .with_value("BACKUP_ENGINE_MODE", "pg-native")
            .with_value(
                "BACKUP_ENCRYPTION_KEY_HEX",
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            )
    }

    #[test]
    fn defaults_match_the_ts_daemon() {
        let config = Config::from_env(&base_env()).expect("config");
        assert_eq!(config.daemon_port, 4090);
        assert_eq!(config.bind_host, "127.0.0.1");
        assert_eq!(config.http_workers, 2);
        assert_eq!(config.full_cron, "0 2 * * 0");
        assert_eq!(config.local_repo_dir, "/var/lib/pg-backup/repo");
        assert_eq!(config.scratch_audit_dir, "/var/lib/pg-backup/scratch/audit");
        assert_eq!(config.barman_audit_server, config.pg_audit_db_name);
        assert!(!is_audit_dedicated_cluster(&config));
        assert_eq!(cluster_topology(&config), "shared-audit");
    }

    #[test]
    fn redis_snapshot_deadlines_are_bounded() {
        let config = Config::from_env(&base_env()).expect("config");
        assert_eq!(config.redis_timeout_ms, 120_000);
        assert_eq!(config.redis_bgsave_stuck_seconds, 60);

        let tuned = Config::from_env(
            &base_env()
                .with_value("REDIS_BACKUP_TIMEOUT_MS", "45000")
                .with_value("REDIS_BGSAVE_STUCK_SECONDS", "15"),
        )
        .expect("config");
        assert_eq!(tuned.redis_timeout_ms, 45_000);
        assert_eq!(tuned.redis_bgsave_stuck_seconds, 15);
    }

    #[test]
    fn http_workers_honors_backup_daemon_workers_and_http_workers() {
        let generic = base_env().with_value("HTTP_WORKERS", "4");
        assert_eq!(Config::from_env(&generic).expect("config").http_workers, 4);

        let specific = base_env()
            .with_value("HTTP_WORKERS", "4")
            .with_value("BACKUP_DAEMON_WORKERS", "6");
        assert_eq!(Config::from_env(&specific).expect("config").http_workers, 6);
    }

    #[test]
    fn rejects_unknown_engines_bad_keys_and_one_sided_credentials() {
        let mut env = base_env().with_value("BACKUP_ENGINE_MODE", "pg_basebackup");
        assert!(Config::from_env(&env).is_err());
        env = base_env().with_value("BACKUP_ENCRYPTION_KEY_HEX", "not-hex");
        assert!(Config::from_env(&env).is_err());
        env = base_env()
            .with_value("BACKUP_ENGINE_MODE", "wal-g")
            .with_value("BACKUP_PRIMARY_S3_ENDPOINT", "https://s3.example.com")
            .with_value("BACKUP_PRIMARY_S3_ACCESS_KEY", "key");
        assert!(Config::from_env(&env).is_err());
    }

    #[test]
    fn wal_g_and_barman_require_an_s3_endpoint() {
        for mode in ["wal-g", "barman"] {
            let env = base_env().with_value("BACKUP_ENGINE_MODE", mode);
            let error = Config::from_env(&env).expect_err("s3 required");
            assert!(error.to_string().contains("BACKUP_PRIMARY_S3_ENDPOINT"));
        }
    }

    #[test]
    fn audit_endpoint_uses_the_audit_password_for_dedicated_and_shared_clusters() {
        let dedicated = Config::from_env(
            &base_env()
                .with_value("PG_PRIMARY_HOST", "10.0.0.21")
                .with_value("PG_AUDIT_HOST", "10.0.0.22")
                .with_value("PG_AUDIT_USER", "gw_audit_user")
                .with_value("PG_AUDIT_PASSWORD", "audit-secret"),
        )
        .expect("dedicated config");
        assert!(is_audit_dedicated_cluster(&dedicated));
        let endpoint = audit_endpoint(&dedicated);
        assert_eq!(endpoint.user, "gw_audit_user");
        assert_eq!(endpoint.password, "audit-secret");
        assert_eq!(endpoint.port, 5434);

        let shared = Config::from_env(
            &base_env()
                .with_value("PG_PRIMARY_HOST", "10.0.0.21")
                .with_value("PG_AUDIT_HOST", "10.0.0.21")
                .with_value("PG_AUDIT_USER", "gw_audit_user")
                .with_value("PG_AUDIT_PASSWORD", "audit-secret"),
        )
        .expect("shared config");
        assert!(!is_audit_dedicated_cluster(&shared));
        let endpoint = audit_endpoint(&shared);
        assert_eq!(endpoint.password, "audit-secret");
        assert_eq!(endpoint.host, "10.0.0.21");
    }

    #[test]
    fn object_storage_backup_planes_default_validate_and_resolve_per_plane() {
        let config = Config::from_env(&base_env()).expect("config");
        assert_eq!(config.backup_planes(), vec!["LIVE"]);
        assert!(!object_storage_backup_configured(&config));
        assert_eq!(
            config
                .object_storage_plane("LIVE")
                .expect("live plane")
                .pg_db_name,
            "payment_gateway_prod"
        );
        assert!(config.object_storage_plane("NOPE").is_err());

        let live_env = base_env()
            .with_value("OBJECT_STORAGE_DAEMON_URL", "http://127.0.0.1:4095")
            .with_value(
                "OBJECT_STORAGE_KEK_KEYRING",
                format!("v1:{}", "11".repeat(32)),
            );
        let live = Config::from_env(&live_env).expect("live config");
        assert_eq!(live.backup_planes(), vec!["LIVE"]);
        assert!(object_storage_backup_configured(&live));
        assert_eq!(
            live.object_storage_plane("LIVE")
                .expect("live")
                .daemon_url
                .as_deref(),
            Some("http://127.0.0.1:4095")
        );

        // Sandbox vault/db env switches the default backup plane list to both planes.
        let both_env = live_env
            .clone()
            .with_value("OBJECT_STORAGE_SANDBOX_DAEMON_URL", "http://127.0.0.1:4095")
            .with_value(
                "OBJECT_STORAGE_SANDBOX_KEK_KEYRING",
                format!("v1:{}", "22".repeat(32)),
            )
            .with_value("BACKUP_SANDBOX_PG_DB_NAME", "payment_gateway_sandbox");
        let both = Config::from_env(&both_env).expect("both config");
        assert_eq!(both.backup_planes(), vec!["LIVE", "SANDBOX"]);
        let sandbox = both.object_storage_plane("SANDBOX").expect("sandbox plane");
        assert_eq!(sandbox.pg_db_name, "payment_gateway_sandbox");
        assert_eq!(sandbox.active_kek_version, 1);
        assert_ne!(
            sandbox.kek_keyring,
            both.object_storage_plane("LIVE").expect("live").kek_keyring
        );

        // An explicit list keeps single-plane behaviour even when Sandbox env is present.
        let live_only =
            Config::from_env(&both_env.with_value("OBJECT_STORAGE_BACKUP_PLANES", "LIVE"))
                .expect("live-only config");
        assert_eq!(live_only.backup_planes(), vec!["LIVE"]);

        // Naming SANDBOX requires the Sandbox DB name; invalid plane names fail validation.
        let missing_db = Config::from_env(
            &live_env
                .clone()
                .with_value("OBJECT_STORAGE_BACKUP_PLANES", "LIVE,SANDBOX")
                .with_value(
                    "OBJECT_STORAGE_SANDBOX_KEK_KEYRING",
                    format!("v1:{}", "22".repeat(32)),
                ),
        )
        .expect_err("sandbox db required");
        assert!(missing_db.to_string().contains("BACKUP_SANDBOX_PG_DB_NAME"));
        let invalid = Config::from_env(
            &live_env
                .clone()
                .with_value("OBJECT_STORAGE_BACKUP_PLANES", "LIVE,MARS"),
        )
        .expect_err("invalid plane");
        assert!(invalid.to_string().contains("OBJECT_STORAGE_BACKUP_PLANES"));

        // Production refuses a SANDBOX backup that would reuse the shared keyring.
        let production_missing = Config::from_env(
            &live_env
                .clone()
                .with_value("NODE_ENV", "production")
                .with_value("OBJECT_STORAGE_SANDBOX_DAEMON_URL", "http://127.0.0.1:4095")
                .with_value("BACKUP_SANDBOX_PG_DB_NAME", "payment_gateway_sandbox"),
        )
        .expect_err("sandbox keyring required in production");
        assert!(production_missing
            .to_string()
            .contains("OBJECT_STORAGE_SANDBOX_KEK_KEYRING"));
    }

    #[test]
    fn production_requires_explicit_plane_keyring_and_debug_redacts_secrets() {
        let shared = format!("v1:{}", "11".repeat(32));
        let err = Config::from_env(
            &base_env()
                .with_value("NODE_ENV", "production")
                .with_value("OBJECT_STORAGE_DAEMON_URL", "https://127.0.0.1:4095")
                .with_value("OBJECT_STORAGE_KEK_KEYRING", &shared),
        )
        .expect_err("production must refuse the legacy shared keyring");
        assert!(err.to_string().contains("OBJECT_STORAGE_LIVE_KEK_KEYRING"));

        let live = format!("v1:{}", "33".repeat(32));
        let sandbox = format!("v1:{}", "44".repeat(32));
        let cfg = Config::from_env(
            &base_env()
                .with_value("OBJECT_STORAGE_DAEMON_URL", "https://127.0.0.1:4095")
                .with_value("OBJECT_STORAGE_LIVE_KEK_KEYRING", &live)
                .with_value(
                    "OBJECT_STORAGE_SANDBOX_DAEMON_URL",
                    "https://127.0.0.1:4095",
                )
                .with_value("OBJECT_STORAGE_SANDBOX_KEK_KEYRING", &sandbox)
                .with_value("BACKUP_SANDBOX_PG_DB_NAME", "payment_gateway_sandbox"),
        )
        .expect("distinct plane keyrings");
        let plane = cfg.object_storage_plane("LIVE").expect("live plane");
        let rendered = format!("{plane:?}");
        assert!(rendered.contains("<redacted>"), "{rendered}");
        assert!(
            !rendered.contains(&live),
            "KEK leaked through Debug: {rendered}"
        );
        if !plane.pg_endpoint.password.is_empty() {
            assert!(
                !rendered.contains(&plane.pg_endpoint.password),
                "PG password leaked: {rendered}"
            );
        }
        assert!(!rendered.contains("33"), "{rendered}");
    }

    #[test]
    fn redaction_removes_secret_values_and_credential_pairs() {
        let secrets = vec!["super-secret-password".to_owned()];
        let text = redact_text("password=super-secret-password token: abc", &secrets);
        assert!(!text.contains("super-secret-password"));
        assert!(!text.contains("abc"));
        let redacted = redact_sensitive_data(
            &serde_json::json!({"nested": {"secret": "abc", "keep": "yes"}}),
            &secrets,
        );
        assert_eq!(redacted["nested"]["secret"], "[REDACTED]");
        assert_eq!(redacted["nested"]["keep"], "yes");

        let url_text = redact_text(
            "connect failed rediss://:my-redis-pass@10.0.0.31:6379/0 and postgres://app:db%21pass@db/pg",
            &[],
        );
        assert!(!url_text.contains("my-redis-pass"), "{url_text}");
        assert!(!url_text.contains("db%21pass"), "{url_text}");
        assert!(
            url_text.contains("rediss://:[REDACTED]@10.0.0.31:6379/0"),
            "{url_text}"
        );
        assert!(
            url_text.contains("postgres://app:[REDACTED]@db/pg"),
            "{url_text}"
        );

        let cfg = Config::from_env(
            &base_env().with_value("REDIS_URL", "rediss://:my-redis-pass@10.0.0.31:6379/0"),
        )
        .expect("config");
        assert!(cfg.secret_values().iter().any(|v| v == "my-redis-pass"));
    }
}
