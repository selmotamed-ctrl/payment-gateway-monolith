//! Core configuration: the subset of `core-back/lib/env/index.ts` the P3 shell needs.
//!
//! Every key name, default and cross-field rule is copied from the TS zod schema. Rust-only knobs
//! are marked `DEV` and only exist where the shell needs them (`MTLS_REQUIRED` for plain-HTTP
//! development and tests). Unknown keys are ignored like process environment; secrets are read as
//! `SecretValue` where the TS code treats them as secret.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use pg_config::{ConfigError, Env};
use pg_db::{verify_session_safety_error, DatabaseConfig, PoolTuning};
use pg_domain_auth::{ExecutionPlane, SessionSigningSettings};
use pg_provider_policy::TestingServerAttestationClaims;

/// Default `PORT` (`core-back/lib/env/index.ts:46`).
pub const DEFAULT_PORT: u16 = 4000;
/// Default `HOST`.
pub const DEFAULT_HOST: &str = "127.0.0.1";
/// `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS` default.
pub const DEFAULT_QUEUE_THRESHOLD_MS: u64 = 300_000;
/// `STORAGE_LOG_BUFFER_MAX` default.
pub const DEFAULT_LOG_BUFFER_MAX: usize = 5_000;
/// `STORAGE_LOG_FLUSH_INTERVAL_MS` default (TS flushes every 250 ms).
pub const DEFAULT_LOG_FLUSH_INTERVAL_MS: u64 = 250;

/// Files of the internal mTLS material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MtlsPaths {
    pub ca_cert: PathBuf,
    pub server_cert: PathBuf,
    pub server_key: PathBuf,
    /// `MTLS_CRL_PATH` (comma-separated PEM/DER CRLs). Empty keeps TS-parity behaviour (no CRL).
    pub crl_paths: Vec<PathBuf>,
}

/// Signed testing-server attestation material kept for runtime re-verification (health check).
#[derive(Debug, Clone)]
pub struct TestingServerAttestationState {
    /// Raw signed envelope JSON (`TESTING_SERVER_ATTESTATION`).
    pub raw: String,
    /// Single verifying public key (`TESTING_SERVER_ATTESTATION_PUBKEY`).
    pub pubkey: String,
    /// Optional rotation-overlap keyring JSON (`TESTING_SERVER_ATTESTATION_PUBKEYS`).
    pub keyring_json: Option<String>,
    /// Optional key-id allowlist (`TESTING_SERVER_ATTESTATION_KEY_IDS`).
    pub allowed_key_ids: Vec<String>,
    /// Expected deployment configuration fingerprint (`TESTING_SERVER_CONFIG_FINGERPRINT`).
    pub expected_fingerprint: String,
    /// Signing key id recorded in the envelope.
    pub key_id: String,
    /// Issued-at timestamp (Unix seconds).
    pub issued_at: i64,
    /// Expiry timestamp (Unix seconds).
    pub expires_at: i64,
}

/// Everything the P3 shell reads from the environment.
///
/// `Debug` is hand-written: `master_key` (KMS master key) and `redis_url` (may embed a password)
/// are never printed.
#[derive(Clone)]
pub struct CoreConfig {
    pub host: String,
    pub port: u16,
    /// `MTLS_REQUIRED` (DEV knob, default `true`): `false` serves plain HTTP and skips the CN gate
    /// so a developer or a test can call the shell without certificates.
    pub mtls_required: bool,
    pub mtls: Option<MtlsPaths>,
    /// `MTLS_RELOAD_SECONDS` (default 60, 0 disables): re-read the leaf/CA/CRL material.
    pub mtls_reload_seconds: u64,
    /// `KMS_MASTER_KEY`, used to derive the session signing key.
    pub master_key: Option<String>,
    pub execution_plane: ExecutionPlane,
    /// Deployment environment profile (`development`/`test`/`staging`/`production`), separate
    /// from the PG execution plane and provider environments.
    pub deployment_environment: pg_provider_policy::DeploymentEnvironment,
    /// Deployment display name bound into the testing-server attestation.
    pub deployment_name: String,
    /// True only after a valid non-production Ed25519 testing-server attestation was verified.
    pub testing_server_attested: bool,
    /// Verified attestation material retained for runtime expiry/signature re-checks.
    pub testing_server_attestation: Option<TestingServerAttestationState>,
    /// Testing-server Live policy opt-in for official provider sandbox APIs.
    pub allow_official_sandbox_on_live: bool,
    pub redis_url: Option<String>,
    pub redis_tls: Option<pg_redis::RedisTlsConfig>,
    pub release: Option<String>,
    pub commit: Option<String>,
    pub node_id: Option<String>,
    pub workers_enabled: bool,
    pub background_jobs_enabled: bool,
    pub background_jobs_drained_externally: bool,
    pub queue_threshold_ms: u64,
    pub log_buffer_max: usize,
    pub log_flush_interval_ms: u64,
    pub database: DatabaseConfig,
    /// `VAULT_V2_WRITE_ENABLED` / `VAULT_V2_ACTIVE_VERSIONS` (E-SEC-03), read with the same
    /// parser the Vault resolver uses.
    pub vault_v2: pg_crypto::VaultV2Settings,
    /// `SESSION_SIGNING_*` / `SESSION_REFRESH_*` (E-SEC-01/02), validated at boot so a missing seed
    /// fails startup instead of silently keeping HS256.
    pub session_signing: SessionSigningSettings,
}

impl std::fmt::Debug for CoreConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted = |present: bool| if present { "<redacted>" } else { "<unset>" };
        f.debug_struct("CoreConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("mtls_required", &self.mtls_required)
            .field("mtls", &self.mtls)
            .field("mtls_reload_seconds", &self.mtls_reload_seconds)
            .field("master_key", &redacted(self.master_key.is_some()))
            .field("execution_plane", &self.execution_plane)
            .field("deployment_environment", &self.deployment_environment)
            .field("deployment_name", &self.deployment_name)
            .field("testing_server_attested", &self.testing_server_attested)
            .field(
                "testing_server_attestation",
                &self
                    .testing_server_attestation
                    .as_ref()
                    .map(|state| &state.key_id),
            )
            .field(
                "allow_official_sandbox_on_live",
                &self.allow_official_sandbox_on_live,
            )
            .field("redis_url", &redacted(self.redis_url.is_some()))
            .field("release", &self.release)
            .field("commit", &self.commit)
            .field("node_id", &self.node_id)
            .field("workers_enabled", &self.workers_enabled)
            .field("background_jobs_enabled", &self.background_jobs_enabled)
            .field(
                "background_jobs_drained_externally",
                &self.background_jobs_drained_externally,
            )
            .field("queue_threshold_ms", &self.queue_threshold_ms)
            .field("log_buffer_max", &self.log_buffer_max)
            .field("log_flush_interval_ms", &self.log_flush_interval_ms)
            .field("database", &self.database)
            .field("vault_v2", &self.vault_v2)
            .field("session_signing", &self.session_signing)
            .finish()
    }
}

impl CoreConfig {
    /// Read the environment exactly like the TS schema (`.env`, then process, then systemd
    /// credentials).
    pub fn from_env(env: &Env) -> Result<Self, ConfigError> {
        let port = env.u16("PORT", DEFAULT_PORT)?;
        let host = env
            .get_non_empty("HOST")
            .unwrap_or_else(|| DEFAULT_HOST.to_owned());
        let mtls_required = env.bool("MTLS_REQUIRED", true)?;

        let combined = [
            env.get_non_empty("MTLS_CA_CERT_PATH"),
            env.get_non_empty("MTLS_SERVER_CERT_PATH"),
            env.get_non_empty("MTLS_SERVER_KEY_PATH"),
        ];
        let mtls = match combined {
            [Some(ca), Some(cert), Some(key)] => Some(MtlsPaths {
                ca_cert: ca.into(),
                server_cert: cert.into(),
                server_key: key.into(),
                crl_paths: env
                    .get_non_empty("MTLS_CRL_PATH")
                    .map(|raw| {
                        raw.split(',')
                            .map(str::trim)
                            .filter(|path| !path.is_empty())
                            .map(PathBuf::from)
                            .collect()
                    })
                    .unwrap_or_default(),
            }),
            [None, None, None] => None,
            _ => {
                return Err(ConfigError::new(
                    "MTLS_CA_CERT_PATH",
                    "MTLS_CA_CERT_PATH, MTLS_SERVER_CERT_PATH and MTLS_SERVER_KEY_PATH must be set together",
                ));
            }
        };
        if mtls_required && mtls.is_none() {
            return Err(ConfigError::new(
                "MTLS_CA_CERT_PATH",
                "MTLS_CA_CERT_PATH, MTLS_SERVER_CERT_PATH and MTLS_SERVER_KEY_PATH are required",
            ));
        }

        let master_key = env.get_non_empty("KMS_MASTER_KEY");
        if master_key.as_deref().is_some_and(|key| key.len() < 16) {
            return Err(ConfigError::new(
                "KMS_MASTER_KEY",
                "KMS_MASTER_KEY must be at least 16 characters long",
            ));
        }

        let execution_plane =
            match ExecutionPlane::parse(env.get_non_empty("EXECUTION_PLANE").as_deref()) {
                Some(plane) => plane,
                None => {
                    return Err(ConfigError::new(
                        "EXECUTION_PLANE",
                        "EXECUTION_PLANE must be LIVE or SANDBOX",
                    ));
                }
            };
        let deployment_environment_name = env
            .get_non_empty("DEPLOYMENT_ENV")
            .or_else(|| env.get_non_empty("DEPLOYMENT_ENVIRONMENT"))
            .or_else(|| env.get_non_empty("ENVIRONMENT"))
            .unwrap_or_else(|| {
                if env.get_non_empty("NODE_ENV").as_deref() == Some("production") {
                    "production".to_owned()
                } else {
                    "development".to_owned()
                }
            });
        let deployment_environment =
            pg_provider_policy::DeploymentEnvironment::parse(&deployment_environment_name)
                .ok_or_else(|| {
                    ConfigError::new(
                        "DEPLOYMENT_ENV",
                        "deployment environment must be development, test, staging or production",
                    )
                })?;
        let deployment_name = env
            .get_non_empty("DEPLOYMENT_NAME")
            .unwrap_or_else(|| "payment-gateway".to_owned());
        let testing_server_requested = env.bool("TESTING_SERVER", false)?;
        let mut testing_server_attestation: Option<TestingServerAttestationState> = None;
        let testing_server_attested = if testing_server_requested {
            if deployment_environment.is_production() {
                return Err(ConfigError::new(
                    "TESTING_SERVER",
                    "deployment.testing_server cannot be enabled in production",
                ));
            }
            let raw = env
                .get_non_empty("TESTING_SERVER_ATTESTATION")
                .ok_or_else(|| {
                    ConfigError::new(
                        "TESTING_SERVER_ATTESTATION",
                        "TESTING_SERVER_ATTESTATION is required when TESTING_SERVER=true",
                    )
                })?;
            let pubkey = env
                .get_non_empty("TESTING_SERVER_ATTESTATION_PUBKEY")
                .ok_or_else(|| {
                    ConfigError::new(
                        "TESTING_SERVER_ATTESTATION_PUBKEY",
                        "TESTING_SERVER_ATTESTATION_PUBKEY is required when TESTING_SERVER=true",
                    )
                })?;
            let expected_fingerprint = env
                .get_non_empty("TESTING_SERVER_CONFIG_FINGERPRINT")
                .ok_or_else(|| {
                    ConfigError::new(
                        "TESTING_SERVER_CONFIG_FINGERPRINT",
                        "TESTING_SERVER_CONFIG_FINGERPRINT is required when TESTING_SERVER=true (the deploy renders the signed deployment fingerprint)",
                    )
                })?;
            let keyring_json = env.get_non_empty("TESTING_SERVER_ATTESTATION_PUBKEYS");
            let allowed_key_ids: Vec<String> = env
                .get_non_empty("TESTING_SERVER_ATTESTATION_KEY_IDS")
                .map(|raw| {
                    raw.split(',')
                        .map(|id| id.trim().to_owned())
                        .filter(|id| !id.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let now = chrono::Utc::now().timestamp();
            let claims = verify_attestation_material(
                &raw,
                &pubkey,
                keyring_json.as_deref(),
                &expected_fingerprint,
                &allowed_key_ids,
                &deployment_name,
                deployment_environment,
                now,
            )
            .map_err(|error| ConfigError::new("TESTING_SERVER_ATTESTATION", error))?;
            testing_server_attestation = Some(TestingServerAttestationState {
                raw,
                pubkey,
                keyring_json,
                allowed_key_ids,
                expected_fingerprint,
                key_id: claims.key_id.clone(),
                issued_at: claims.claims.issued_at,
                expires_at: claims.claims.expires_at,
            });
            true
        } else {
            false
        };
        let allow_official_sandbox_on_live = env.bool("ALLOW_OFFICIAL_SANDBOX_ON_LIVE", false)?
            || env.bool("PROVIDER_ALLOW_OFFICIAL_SANDBOX_ON_LIVE", false)?;
        if allow_official_sandbox_on_live
            && (deployment_environment.is_production() || !testing_server_attested)
        {
            return Err(ConfigError::new(
                "ALLOW_OFFICIAL_SANDBOX_ON_LIVE",
                "allow_official_sandbox_on_live requires an attested non-production testing server",
            ));
        }

        let redis_url = resolve_redis_url(env);
        let redis_ca = env
            .get_non_empty("REDIS_CA_CERT_PATH")
            .or_else(|| mtls.as_ref().map(|m| m.ca_cert.display().to_string()));
        let redis_tls = pg_redis::RedisTlsConfig::from_env_paths(
            redis_ca.as_deref(),
            env.get_non_empty("REDIS_CLIENT_CERT_PATH").as_deref(),
            env.get_non_empty("REDIS_CLIENT_KEY_PATH").as_deref(),
        );

        let pgbouncer = env.bool("PGBOUNCER_ENABLED", false)?;
        let database_url = env.require("DATABASE_URL")?;
        let leader_url = env.get_non_empty("LEADER_ELECTION_DATABASE_URL");
        if let Some(error) =
            verify_session_safety_error(pgbouncer, leader_url.as_deref(), &database_url)
        {
            return Err(ConfigError::new("LEADER_ELECTION_DATABASE_URL", error));
        }

        let max_connections = env
            .get_non_empty("SQLX_MAX_CONNECTIONS")
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|&n| n >= 1)
            .unwrap_or(pg_db::DEFAULT_MAX_CONNECTIONS);
        let tuning = PoolTuning {
            max_connections,
            acquire_timeout_ms: env.u64(
                "PG_POOL_CONNECT_TIMEOUT_MS",
                pg_db::DEFAULT_ACQUIRE_TIMEOUT_MS,
            )?,
            idle_timeout_ms: pg_db::DEFAULT_IDLE_TIMEOUT_MS,
            statement_cache: env
                .u64(
                    "PG_STATEMENT_CACHE",
                    u64::from(pg_db::DEFAULT_STATEMENT_CACHE),
                )?
                .try_into()
                .unwrap_or(pg_db::DEFAULT_STATEMENT_CACHE),
        };
        let worker_max = env
            .get_non_empty("WORKER_SQLX_MAX_CONNECTIONS")
            .and_then(|v| v.parse::<u32>().ok());
        let database = DatabaseConfig::from_values(
            &database_url,
            env.get_non_empty("DATABASE_REPLICA_URLS")
                .as_deref()
                .unwrap_or_default(),
            env.get_non_empty("AUDIT_DATABASE_URL").as_deref(),
            env.get_non_empty("LOG_DATABASE_URL").as_deref(),
            leader_url.as_deref(),
            env.get_non_empty("REPORT_READONLY_DATABASE_URL").as_deref(),
            tuning,
        )
        .and_then(|cfg| {
            cfg.with_worker(
                env.get_non_empty("WORKER_DATABASE_URL").as_deref(),
                worker_max,
            )
        })
        .map_err(|error| ConfigError::new("DATABASE_URL", error.to_string()))?;

        let vault_v2 = pg_crypto::VaultV2Settings::from_map(&configuration_map(
            env,
            &[
                pg_crypto::VAULT_V2_WRITE_ENABLED_ENV,
                pg_crypto::VAULT_V2_ACTIVE_VERSIONS_ENV,
                pg_crypto::VAULT_V2_BOUND_AAD_ENABLED_ENV,
            ],
        ));
        if vault_v2.invalid_active_versions() {
            return Err(ConfigError::new(
                pg_crypto::VAULT_V2_ACTIVE_VERSIONS_ENV,
                "must be a JSON object of {\"keyId\": version >= 1}",
            ));
        }
        let session_signing = SessionSigningSettings::from_map(&configuration_map(
            env,
            &[
                pg_domain_auth::SESSION_SIGNING_V2_ENABLED_ENV,
                pg_domain_auth::SESSION_SIGNING_ED25519_SEED_ENV,
                pg_domain_auth::SESSION_SIGNING_KEY_ID_ENV,
                pg_domain_auth::SESSION_REFRESH_TOKENS_ENABLED_ENV,
                pg_domain_auth::SESSION_REFRESH_TTL_SECONDS_ENV,
            ],
        ));
        if session_signing.eddsa_enabled() {
            session_signing.load_keypair().map_err(|error| {
                ConfigError::new(
                    pg_domain_auth::SESSION_SIGNING_ED25519_SEED_ENV,
                    error.message,
                )
            })?;
        }

        let config = Self {
            host,
            port,
            mtls_required,
            mtls,
            mtls_reload_seconds: env.u64("MTLS_RELOAD_SECONDS", 60)?,
            master_key,
            execution_plane,
            deployment_environment,
            deployment_name,
            testing_server_attested,
            testing_server_attestation,
            allow_official_sandbox_on_live,
            redis_url,
            redis_tls,
            release: env.get_non_empty("APP_RELEASE"),
            commit: env
                .get_non_empty("APP_COMMIT")
                .or_else(|| env.get_non_empty("GIT_COMMIT")),
            node_id: env.get_non_empty("NODE_ID"),
            workers_enabled: env.bool("WORKER_ENABLED", true)?,
            background_jobs_enabled: env.bool("WORKER_BACKGROUND_JOBS_ENABLED", true)?,
            background_jobs_drained_externally: env
                .bool("WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY", false)?,
            queue_threshold_ms: env.u64(
                "WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS",
                DEFAULT_QUEUE_THRESHOLD_MS,
            )?,
            log_buffer_max: usize::try_from(
                env.u64("STORAGE_LOG_BUFFER_MAX", DEFAULT_LOG_BUFFER_MAX as u64)?,
            )
            .unwrap_or(DEFAULT_LOG_BUFFER_MAX),
            log_flush_interval_ms: env.u64(
                "STORAGE_LOG_FLUSH_INTERVAL_MS",
                DEFAULT_LOG_FLUSH_INTERVAL_MS,
            )?,
            database,
            vault_v2,
            session_signing,
        };
        if config.session_signing.eddsa_enabled() {
            tracing::info!(
                refresh_tokens = config.session_signing.refresh_tokens_enabled(),
                "Ed25519 session signing enabled"
            );
        }
        if config.vault_v2.write_enabled || config.vault_v2.bound_aad_enabled {
            tracing::info!(
                write = config.vault_v2.write_enabled,
                bound_aad = config.vault_v2.bound_aad_enabled,
                "Vault v2 writes enabled"
            );
        }
        Ok(config)
    }

    /// Re-verify the retained testing-server attestation at `now` (Unix seconds).
    ///
    /// Boot verification alone is not enough for a long-running process: the attestation has an
    /// expiry and the rotation overlap keyring can change. The health check calls this on every
    /// scrape and reports the process degraded when it fails.
    pub fn recheck_testing_server_attestation(
        &self,
        now: i64,
    ) -> Result<Option<TestingServerAttestationClaims>, String> {
        let Some(state) = &self.testing_server_attestation else {
            if self.testing_server_attested {
                return Err("testing-server attestation state is missing".to_owned());
            }
            return Ok(None);
        };
        if !self.testing_server_attested {
            return Err("testing-server attestation state is not active".to_owned());
        }
        let verified = verify_attestation_material(
            &state.raw,
            &state.pubkey,
            state.keyring_json.as_deref(),
            &state.expected_fingerprint,
            &state.allowed_key_ids,
            &self.deployment_name,
            self.deployment_environment,
            now,
        )?;
        Ok(Some(verified.claims))
    }

    /// Runtime provider-policy context for authorization decisions.
    ///
    /// The testing-server attestation is re-verified (signature, binding, keyring and expiry) on
    /// every call; an expired or no-longer-verifiable attestation degrades to an unattested
    /// policy immediately instead of waiting for the next `/health` scrape (finding POL-02).
    #[must_use]
    pub fn runtime_policy_context(&self, now: i64) -> pg_provider_policy::PolicyContext {
        let attested =
            self.testing_server_attested && self.recheck_testing_server_attestation(now).is_ok();
        pg_provider_policy::PolicyContext {
            deployment_environment: self.deployment_environment,
            testing_server_attested: attested,
            allow_official_sandbox_on_live: self.allow_official_sandbox_on_live && attested,
            execution_plane: match self.execution_plane {
                pg_domain_auth::ExecutionPlane::Live => pg_provider_policy::ExecutionPlane::Live,
                pg_domain_auth::ExecutionPlane::Sandbox => {
                    pg_provider_policy::ExecutionPlane::Sandbox
                }
            },
        }
    }

    /// Whether the testing-server attestation is currently active (not expired).
    #[must_use]
    pub fn runtime_testing_server_attested(&self, now: i64) -> bool {
        self.runtime_policy_context(now).testing_server_attested
    }

    /// The release label the TS health payload reports (`process.env.APP_RELEASE ?? null`).
    #[must_use]
    pub fn release_or_null(&self) -> serde_json::Value {
        self.release
            .as_ref()
            .map_or(serde_json::Value::Null, |value| {
                serde_json::Value::String(value.clone())
            })
    }

    /// `process.env.APP_COMMIT ?? null`.
    #[must_use]
    pub fn commit_or_null(&self) -> serde_json::Value {
        self.commit
            .as_ref()
            .map_or(serde_json::Value::Null, |value| {
                serde_json::Value::String(value.clone())
            })
    }

    /// A configuration for tests and embedders: plain HTTP, explicit database and master key.
    #[must_use]
    pub fn for_tests(database_url: &str, master_key: &str) -> Self {
        let tuning = PoolTuning::default();
        Self {
            host: DEFAULT_HOST.to_owned(),
            port: 0,
            mtls_required: false,
            mtls: None,
            mtls_reload_seconds: 0,
            master_key: Some(master_key.to_owned()),
            execution_plane: ExecutionPlane::Live,
            deployment_environment: pg_provider_policy::DeploymentEnvironment::Development,
            deployment_name: "core-rs-tests".to_owned(),
            testing_server_attested: false,
            testing_server_attestation: None,
            allow_official_sandbox_on_live: false,
            redis_url: None,
            redis_tls: None,
            release: None,
            commit: None,
            node_id: None,
            workers_enabled: false,
            background_jobs_enabled: false,
            background_jobs_drained_externally: true,
            queue_threshold_ms: DEFAULT_QUEUE_THRESHOLD_MS,
            log_buffer_max: DEFAULT_LOG_BUFFER_MAX,
            log_flush_interval_ms: DEFAULT_LOG_FLUSH_INTERVAL_MS,
            database: DatabaseConfig::from_values(database_url, "", None, None, None, None, tuning)
                .expect("the test database URL must parse"),
            vault_v2: pg_crypto::VaultV2Settings::default(),
            session_signing: SessionSigningSettings::default(),
        }
    }

    /// Check the mTLS files exist, with the legacy startup message (`index.ts:55-63`).
    pub fn validate_files(&self) -> Result<(), ConfigError> {
        let Some(mtls) = &self.mtls else {
            return Ok(());
        };
        for (label, key, path) in [
            (
                "internal CA certificate",
                "MTLS_CA_CERT_PATH",
                &mtls.ca_cert,
            ),
            (
                "mTLS server certificate",
                "MTLS_SERVER_CERT_PATH",
                &mtls.server_cert,
            ),
            ("mTLS server key", "MTLS_SERVER_KEY_PATH", &mtls.server_key),
        ] {
            if !path.is_file() {
                return Err(ConfigError::new(
                    key,
                    format!(
                        "Unable to read {label} from '{}'. Run 'pgctl pki dev' before starting core-rs.",
                        path.display()
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Connection acquire budget of the main pool.
    #[must_use]
    pub fn acquire_timeout(&self) -> Duration {
        Duration::from_millis(self.database.primary.tuning.acquire_timeout_ms)
    }
}

/// Read the named keys from the resolved environment (`.env`, process, systemd credentials) into
/// the map shape of the pure config parsers.
fn configuration_map(env: &Env, keys: &[&str]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for key in keys {
        if let Some(value) = env.get(key) {
            map.insert((*key).to_owned(), value);
        }
    }
    map
}

/// `REDIS_URL` else `redis://<first REDIS_NODES entry>` (`storageEngine/index.ts:84-90`).
#[must_use]
pub fn resolve_redis_url(env: &Env) -> Option<String> {
    if let Some(url) = env
        .get_non_empty("REDIS_URL")
        .filter(|value| !value.trim().is_empty())
    {
        return Some(url);
    }
    env.get_non_empty("REDIS_NODES")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .find(|node| !node.is_empty())
        .map(|node| format!("redis://{node}"))
}

/// `assertBackgroundJobQueueDrainable` (`productionRuntime.ts:224`).
///
/// The statement upload and dispute intake are queue-only routes: a process that cannot drain the
/// durable jobs refuses to start unless another runtime was explicitly handed the queue.
pub fn assert_background_job_queue_drainable(
    worker_enabled: bool,
    background_jobs_enabled: bool,
    drained_externally: bool,
) -> Result<(), String> {
    if !worker_enabled && !drained_externally {
        return Err(
            "Refusing to start core-back: WORKER_ENABLED is disabled while the statement \
             upload and the dispute intake are queue-only routes (202 Accepted). Enable \
             WORKER_ENABLED, set WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY=true, or jobs will \
             be accepted and never executed."
                .to_owned(),
        );
    }
    if !background_jobs_enabled && !drained_externally {
        return Err(
            "Refusing to start core-back: WORKER_BACKGROUND_JOBS_ENABLED is disabled while the \
             statement upload and the dispute intake are queue-only routes (202 Accepted). Every \
             queued job would be stranded without a drain. Set \
             WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY=true when another runtime drains the queue."
                .to_owned(),
        );
    }
    Ok(())
}

struct VerifiedAttestation {
    key_id: String,
    claims: TestingServerAttestationClaims,
}

#[allow(clippy::too_many_arguments)]
fn verify_attestation_material(
    raw: &str,
    pubkey: &str,
    keyring_json: Option<&str>,
    expected_fingerprint: &str,
    allowed_key_ids: &[String],
    deployment_name: &str,
    deployment_environment: pg_provider_policy::DeploymentEnvironment,
    now: i64,
) -> Result<VerifiedAttestation, String> {
    let envelope = pg_provider_policy::SignedTestingServerAttestation::from_json(raw)
        .map_err(|error| error.message)?;
    let key_id = envelope.key_id.clone();
    let claims = if let Some(keyring_raw) = keyring_json {
        let keys = pg_provider_policy::parse_attestation_keyring(keyring_raw)
            .map_err(|error| error.message)?;
        if keys.is_empty() {
            let verifying_key =
                pg_provider_policy::decode_verifying_key(pubkey).map_err(|error| error.message)?;
            pg_provider_policy::verify_testing_server_attestation_bound(
                raw,
                &verifying_key,
                deployment_name,
                deployment_environment,
                Some(expected_fingerprint),
                allowed_key_ids,
                now,
            )
            .map_err(|error| error.message)?
        } else {
            pg_provider_policy::verify_testing_server_attestation_keyring(
                raw,
                &keys,
                deployment_name,
                deployment_environment,
                Some(expected_fingerprint),
                allowed_key_ids,
                now,
            )
            .map_err(|error| error.message)?
        }
    } else {
        let verifying_key =
            pg_provider_policy::decode_verifying_key(pubkey).map_err(|error| error.message)?;
        pg_provider_policy::verify_testing_server_attestation_bound(
            raw,
            &verifying_key,
            deployment_name,
            deployment_environment,
            Some(expected_fingerprint),
            allowed_key_ids,
            now,
        )
        .map_err(|error| error.message)?
    };
    Ok(VerifiedAttestation { key_id, claims })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_env() -> Env {
        Env::process()
            .with_value("DATABASE_URL", "postgresql://postgres@127.0.0.1:5432/app")
            .with_value("MTLS_REQUIRED", "false")
            .with_value("KMS_MASTER_KEY", "0123456789abcdef0123456789abcdef")
    }

    #[test]
    fn defaults_match_the_ts_schema() {
        let config = CoreConfig::from_env(&base_env()).expect("config");
        assert_eq!(config.port, DEFAULT_PORT);
        assert_eq!(config.host, DEFAULT_HOST);
        assert!(!config.mtls_required);
        assert_eq!(config.execution_plane, ExecutionPlane::Live);
        assert!(config.workers_enabled);
        assert!(config.background_jobs_enabled);
        assert_eq!(config.queue_threshold_ms, DEFAULT_QUEUE_THRESHOLD_MS);
        assert_eq!(config.log_buffer_max, DEFAULT_LOG_BUFFER_MAX);
        assert_eq!(
            config.database.primary.url,
            "postgresql://postgres@127.0.0.1:5432/app"
        );
    }

    #[test]
    fn testing_server_attestation_is_verified_and_production_refused() {
        use pg_provider_policy::{
            decode_signing_key, encode_verifying_key, sign_testing_server_attestation,
            DeploymentEnvironment, TestingServerAttestationClaims,
        };
        let signing_key = decode_signing_key(&"0b".repeat(32)).expect("signing key");
        let now = chrono::Utc::now().timestamp();
        let claims = TestingServerAttestationClaims::new(
            "dev-test-server",
            DeploymentEnvironment::Test,
            now - 60,
            now + 3600,
            "fingerprint-1",
        )
        .expect("claims");
        let signed = sign_testing_server_attestation(&claims, &signing_key, "key-1")
            .expect("signed attestation");
        let pubkey = encode_verifying_key(&signing_key.verifying_key());
        let env = base_env()
            .with_value("EXECUTION_PLANE", "LIVE")
            .with_value("DEPLOYMENT_ENV", "test")
            .with_value("DEPLOYMENT_NAME", "dev-test-server")
            .with_value("TESTING_SERVER", "true")
            .with_value("TESTING_SERVER_CONFIG_FINGERPRINT", "fingerprint-1")
            .with_value("TESTING_SERVER_ATTESTATION", signed.to_json())
            .with_value("TESTING_SERVER_ATTESTATION_PUBKEY", &pubkey);
        let config = CoreConfig::from_env(&env).expect("attested testing server");
        assert!(config.testing_server_attested);
        assert!(!config.allow_official_sandbox_on_live);
        assert!(config
            .recheck_testing_server_attestation(now)
            .expect("recheck")
            .is_some());
        assert_eq!(
            config
                .testing_server_attestation
                .as_ref()
                .map(|s| s.key_id.as_str()),
            Some("key-1")
        );
        // Expired attestation fails the runtime re-check (health marks the process degraded).
        assert!(config
            .recheck_testing_server_attestation(now + 7_200)
            .is_err());

        // Fingerprint mismatch is refused at boot.
        let wrong_fp = env
            .clone()
            .with_value("TESTING_SERVER_CONFIG_FINGERPRINT", "fingerprint-other");
        let error = CoreConfig::from_env(&wrong_fp).expect_err("fingerprint mismatch");
        assert_eq!(error.key, "TESTING_SERVER_ATTESTATION");
        assert!(error.message.contains("fingerprint"));

        // Missing expected fingerprint is refused at boot.
        let no_fp = env
            .clone()
            .with_value("TESTING_SERVER_CONFIG_FINGERPRINT", "");
        let error = CoreConfig::from_env(&no_fp).expect_err("fingerprint required");
        assert_eq!(error.key, "TESTING_SERVER_CONFIG_FINGERPRINT");

        // Unknown / disallowed key id is refused.
        let bad_kid = env
            .clone()
            .with_value("TESTING_SERVER_ATTESTATION_KEY_IDS", "key-other");
        let error = CoreConfig::from_env(&bad_kid).expect_err("key id not allowed");
        assert_eq!(error.key, "TESTING_SERVER_ATTESTATION");
        assert!(error.message.contains("key_id"));
        let good_kid = env
            .clone()
            .with_value("TESTING_SERVER_ATTESTATION_KEY_IDS", "key-1,key-old");
        assert!(CoreConfig::from_env(&good_kid).is_ok());

        // Rotation-overlap keyring accepts a token signed by the previous key.
        let old_key = decode_signing_key(&"0c".repeat(32)).expect("old key");
        let old_claims = TestingServerAttestationClaims::new(
            "dev-test-server",
            DeploymentEnvironment::Test,
            now - 30,
            now + 3600,
            "fingerprint-1",
        )
        .expect("old claims");
        let old_signed =
            sign_testing_server_attestation(&old_claims, &old_key, "key-old").expect("old signed");
        let keyring = format!(
            r#"{{"key-1":"{}","key-old":"{}"}}"#,
            pubkey,
            encode_verifying_key(&old_key.verifying_key())
        );
        let overlap = env
            .clone()
            .with_value("TESTING_SERVER_ATTESTATION", old_signed.to_json())
            .with_value("TESTING_SERVER_ATTESTATION_PUBKEYS", keyring.clone())
            .with_value("TESTING_SERVER_ATTESTATION_KEY_IDS", "key-1,key-old");
        let overlap_config = CoreConfig::from_env(&overlap).expect("overlap key verifies");
        assert!(overlap_config
            .recheck_testing_server_attestation(now)
            .expect("overlap recheck")
            .is_some());
        assert!(overlap_config
            .recheck_testing_server_attestation(now + 7_200)
            .is_err());
        // A key id absent from the keyring is rejected.
        let unknown = decode_signing_key(&"0d".repeat(32)).expect("unknown key");
        let unknown_signed =
            sign_testing_server_attestation(&old_claims, &unknown, "key-unknown").expect("sign");
        let unknown_env = env
            .clone()
            .with_value("TESTING_SERVER_ATTESTATION", unknown_signed.to_json())
            .with_value("TESTING_SERVER_ATTESTATION_PUBKEYS", keyring)
            .with_value("TESTING_SERVER_ATTESTATION_KEY_IDS", "key-1,key-old");
        let error = CoreConfig::from_env(&unknown_env).expect_err("unknown keyring key");
        assert_eq!(error.key, "TESTING_SERVER_ATTESTATION");

        let with_official = env
            .clone()
            .with_value("ALLOW_OFFICIAL_SANDBOX_ON_LIVE", "true");
        let config = CoreConfig::from_env(&with_official).expect("explicit policy flag");
        assert!(config.allow_official_sandbox_on_live);

        let production = env.clone().with_value("DEPLOYMENT_ENV", "production");
        let error = CoreConfig::from_env(&production).expect_err("production refusal");
        assert_eq!(error.key, "TESTING_SERVER");

        let tampered = env.clone().with_value(
            "TESTING_SERVER_ATTESTATION",
            signed.to_json().replace("fingerprint-1", "fingerprint-2"),
        );
        let error = CoreConfig::from_env(&tampered).expect_err("tampered signature");
        assert_eq!(error.key, "TESTING_SERVER_ATTESTATION");

        let missing = base_env()
            .with_value("EXECUTION_PLANE", "LIVE")
            .with_value("DEPLOYMENT_ENV", "test")
            .with_value("TESTING_SERVER", "true");
        let error = CoreConfig::from_env(&missing).expect_err("attestation required");
        assert_eq!(error.key, "TESTING_SERVER_ATTESTATION");

        let unflagged = base_env()
            .with_value("EXECUTION_PLANE", "LIVE")
            .with_value("DEPLOYMENT_ENV", "test")
            .with_value("ALLOW_OFFICIAL_SANDBOX_ON_LIVE", "true");
        let error = CoreConfig::from_env(&unflagged)
            .expect_err("policy flag requires attested testing server");
        assert_eq!(error.key, "ALLOW_OFFICIAL_SANDBOX_ON_LIVE");
    }

    #[test]
    fn mtls_files_must_be_configured_together() {
        let env = base_env()
            .with_value("MTLS_REQUIRED", "true")
            .with_value("MTLS_CA_CERT_PATH", "/tmp/ca.pem");
        let error = CoreConfig::from_env(&env).expect_err("partial mTLS is refused");
        assert_eq!(error.key, "MTLS_CA_CERT_PATH");
    }

    #[test]
    fn a_short_master_key_is_refused() {
        let env = base_env().with_value("KMS_MASTER_KEY", "short");
        let error = CoreConfig::from_env(&env).expect_err("short key");
        assert_eq!(error.key, "KMS_MASTER_KEY");
    }

    #[test]
    fn redis_falls_back_to_the_first_node() {
        let env = Env::process()
            .with_value("REDIS_URL", "")
            .with_value("REDIS_NODES", " 10.0.0.1:6379 , 10.0.0.2:6379");
        assert_eq!(
            resolve_redis_url(&env),
            Some("redis://10.0.0.1:6379".to_owned())
        );
        let env = Env::process().with_value("REDIS_URL", "redis://cache:6379");
        assert_eq!(
            resolve_redis_url(&env),
            Some("redis://cache:6379".to_owned())
        );
    }

    #[test]
    fn queue_drain_gate_matches_the_ts_rule() {
        assert!(assert_background_job_queue_drainable(true, true, false).is_ok());
        assert!(assert_background_job_queue_drainable(false, true, true).is_ok());
        assert!(assert_background_job_queue_drainable(false, true, false).is_err());
        assert!(assert_background_job_queue_drainable(true, false, false).is_err());
        assert_eq!(
            assert_background_job_queue_drainable(false, false, true),
            Ok(())
        );
    }

    #[test]
    fn session_signing_v2_is_exposed_and_requires_a_seed() {
        let seed = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let env = base_env()
            .with_value("SESSION_SIGNING_V2_ENABLED", "true")
            .with_value("SESSION_SIGNING_ED25519_SEED", seed)
            .with_value("SESSION_SIGNING_KEY_ID", "key-2026-q4");
        let config = CoreConfig::from_env(&env).expect("valid signing config");
        assert!(config.session_signing.eddsa_enabled());
        assert!(config.session_signing.refresh_tokens_enabled());

        let env = base_env().with_value("SESSION_SIGNING_V2_ENABLED", "true");
        let error = CoreConfig::from_env(&env).expect_err("missing seed");
        assert_eq!(error.key, "SESSION_SIGNING_ED25519_SEED");
    }

    #[test]
    fn vault_v2_settings_are_exposed_to_the_process() {
        let env = base_env()
            .with_value("VAULT_V2_WRITE_ENABLED", "true")
            .with_value("VAULT_V2_ACTIVE_VERSIONS", r#"{"pii-enc":2}"#);
        let config = CoreConfig::from_env(&env).expect("valid vault config");
        assert!(config.vault_v2.write_enabled);
        assert_eq!(config.vault_v2.active_version("pii-enc"), 2);

        let env = base_env().with_value("VAULT_V2_ACTIVE_VERSIONS", "not-json");
        let error = CoreConfig::from_env(&env).expect_err("invalid versions");
        assert_eq!(error.key, "VAULT_V2_ACTIVE_VERSIONS");
    }

    #[test]
    fn sqlx_max_connections_is_respected_and_ignores_invalid_or_zero() {
        let default_config = CoreConfig::from_env(&base_env()).expect("default config");
        assert_eq!(
            default_config.database.primary.tuning.max_connections,
            pg_db::DEFAULT_MAX_CONNECTIONS
        );

        let custom_env = base_env().with_value("SQLX_MAX_CONNECTIONS", "40");
        let custom_config = CoreConfig::from_env(&custom_env).expect("custom max connections");
        assert_eq!(custom_config.database.primary.tuning.max_connections, 40);

        for invalid in ["0", "-5", "abc", ""] {
            let env = base_env().with_value("SQLX_MAX_CONNECTIONS", invalid);
            let config = CoreConfig::from_env(&env).expect("fallback on invalid");
            assert_eq!(
                config.database.primary.tuning.max_connections,
                pg_db::DEFAULT_MAX_CONNECTIONS,
                "expected fallback for SQLX_MAX_CONNECTIONS={invalid:?}"
            );
        }
    }
}
