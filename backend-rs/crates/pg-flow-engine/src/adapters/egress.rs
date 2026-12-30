//! [`EgressPort`] and [`CredentialResolver`] on `pg-egress`.
//!
//! Port of `apiConsumer/ApiConsumer.ts` + `runtime/platform.ts:loadConsumerConfig`:
//!
//! - the consumer configuration is resolved from the **pinned** gateway version (`gateway_auth`,
//!   `gateway_environments.allowed_hosts`, `gateway_settings.timeout_ms`) and the pinned credential
//!   set (`credential_sets.entries_ciphertext`, decrypted with the Vault under `credential-set`);
//! - one [`pg_egress::EgressClient`] is cached per `(gateway version, environment)` so the token
//!   cache and the per-destination TLS clients survive across attempts;
//! - every gateway answer, including 4xx/5xx, is returned as an engine [`EgressResponse`] so the
//!   declarative status rules map it (the documented executor contract); only a transport or
//!   response-validation failure becomes an [`EgressError`], and `money_uncertain` is preserved.
//!
//! The ports are `&self` and the engine's egress request carries no attempt id, so the pool-backed
//! [`PgEgressAdapter`] is a factory: [`PgEgressAdapter::bind`] resolves the attempt's pinned
//! configuration and returns a [`BoundEgress`] that implements both ports for that attempt. The core
//! wiring builds the step executor per attempt (or uses [`PgEgressAdapter::prefetch`] with the
//! cached [`PgCredentialResolver`]).

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use pg_egress::body::{MultipartBody, RequestBody};
use pg_egress::credentials::{GatewayAuthConfig, GatewayCredentials};
use pg_egress::error::GatewayError;
use pg_egress::executor::{
    CallContext, EgressClient, EgressConfig, EgressRequest as GatewayRequest,
    EgressResponse as GatewayResponse,
};
use pg_egress::executor::{RetryPolicy as GatewayRetryPolicy, SideEffect as GatewaySideEffect};
use pg_egress::target::{EgressPolicy, HostAllowlist, SystemResolver};
use pg_egress::token_cache::TokenKey;
use serde_json::{Map, Value};
use sqlx::PgPool;

use crate::adapters::vault::{PgVaultAdapter, CREDENTIAL_SET_KEY};
use crate::error::{codes, EngineError};
use crate::ports::{
    Attempt, CredentialResolver, EgressBody, EgressError, EgressPort, EgressRequest,
    EgressResponse, Environment,
};
use crate::schema::{HttpMethod, RetryPolicy, SideEffect};

/// The process egress policy inputs that are deployment configuration, not database rows.
#[derive(Clone)]
pub struct EgressAdapterConfig {
    /// `FAKE_RAILS_ALLOW_INSECURE_HTTP` / development Fake Rails (legacy policy-less mode, and
    /// emulated endpoints when a policy context is configured).
    pub allow_insecure_http: bool,
    /// The scoped Fake Rails private-host relaxation. Never enable in production (legacy mode).
    pub allow_private_hosts: bool,
    /// Extra ports (the Fake Rails emulator listens off 443).
    pub extra_ports: Vec<u16>,
    /// `ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST` (`allowAnyHost`). Ignored when policy_context set.
    pub allow_any_host: bool,
    /// Deployment trust roots (PEM), never tenant input.
    pub trust_roots_pem: Vec<String>,
    /// Emulator-only internal CA trust roots (PEM). Never applied to official provider calls.
    pub emulator_trust_roots_pem: Vec<String>,
    /// Injected resolver; `None` uses the OS resolver.
    pub resolver: Option<Arc<dyn pg_egress::target::Resolver + Send + Sync>>,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub total_timeout: Duration,
    /// Provider-policy context (AD-04/AD-07). When set, the adapter derives the per-gateway
    /// allowlist and TLS/private rules from the gateway classification instead of applying the
    /// global relaxations above to every integration.
    pub policy_context: Option<pg_provider_policy::PolicyContext>,
    /// Optional runtime provider-policy refresher. When present it is evaluated on every bind
    /// and every outbound send so an expired testing-server attestation takes effect immediately
    /// on all egress paths (including direct credential probes) without a restart.
    pub policy_context_provider:
        Option<Arc<dyn Fn() -> pg_provider_policy::PolicyContext + Send + Sync>>,
    /// Maximum age of the credential/version/client resolution caches. Bounded so credential
    /// rotation and `allowed_hosts` edits converge in a running process/replica even without an
    /// invalidation event.
    pub cache_ttl: Duration,
    /// The scoped emulator (Fake Rails) host allowlist, used only for emulated gateways.
    pub emulator_hosts: Vec<String>,
    /// Extra ports permitted only for emulated gateways.
    pub emulator_extra_ports: Vec<u16>,
}

impl std::fmt::Debug for EgressAdapterConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EgressAdapterConfig")
            .field("allow_insecure_http", &self.allow_insecure_http)
            .field("allow_private_hosts", &self.allow_private_hosts)
            .field("extra_ports", &self.extra_ports)
            .field("allow_any_host", &self.allow_any_host)
            .field("trust_roots", &self.trust_roots_pem.len())
            .field("emulator_trust_roots", &self.emulator_trust_roots_pem.len())
            .field("policy_context", &self.policy_context.is_some())
            .field(
                "policy_context_provider",
                &self.policy_context_provider.is_some(),
            )
            .field("cache_ttl", &self.cache_ttl)
            .field("emulator_hosts", &self.emulator_hosts.len())
            .finish_non_exhaustive()
    }
}

impl Default for EgressAdapterConfig {
    fn default() -> Self {
        Self {
            allow_insecure_http: false,
            allow_private_hosts: false,
            extra_ports: Vec::new(),
            allow_any_host: false,
            trust_roots_pem: Vec::new(),
            emulator_trust_roots_pem: Vec::new(),
            resolver: None,
            connect_timeout: Duration::from_millis(pg_egress::DEFAULT_CONNECT_TIMEOUT_MS),
            read_timeout: Duration::from_millis(pg_egress::DEFAULT_TIMEOUT_MS),
            total_timeout: Duration::from_millis(pg_egress::DEFAULT_TIMEOUT_MS),
            policy_context: None,
            policy_context_provider: None,
            cache_ttl: Duration::from_secs(1),
            emulator_hosts: Vec::new(),
            emulator_extra_ports: Vec::new(),
        }
    }
}

type CredentialMap = Arc<Map<String, Value>>;

/// The shared, bounded credential cache the sync [`CredentialResolver`] reads.
#[derive(Clone, Default)]
struct CredentialCache {
    entries: Arc<RwLock<HashMap<String, CachedCredential>>>,
}

#[derive(Clone)]
struct CachedCredential {
    loaded_at: Instant,
    values: CredentialMap,
}

impl CredentialCache {
    fn get_with_ttl(&self, credential_set_id: &str, ttl: Duration) -> Option<CredentialMap> {
        self.entries.read().ok().and_then(|entries| {
            entries
                .get(credential_set_id)
                .filter(|entry| entry.loaded_at.elapsed() < ttl)
                .map(|entry| entry.values.clone())
        })
    }

    fn insert(&self, credential_set_id: &str, values: CredentialMap) {
        if let Ok(mut entries) = self.entries.write() {
            if entries.len() > 4096 {
                entries.clear();
            }
            entries.insert(
                credential_set_id.to_owned(),
                CachedCredential {
                    loaded_at: Instant::now(),
                    values,
                },
            );
        }
    }
}

/// [`CredentialResolver`] over the credential cache filled by [`PgEgressAdapter::prefetch`].
///
/// The port is synchronous, so a miss returns an empty map instead of blocking the runtime. The
/// route layer must call `prefetch` before the engine runs a step (the bind path does it
/// automatically for the egress call itself).
#[derive(Clone)]
pub struct PgCredentialResolver {
    cache: CredentialCache,
    ttl: Duration,
}

impl Default for PgCredentialResolver {
    fn default() -> Self {
        Self {
            cache: CredentialCache::default(),
            ttl: Duration::from_secs(1),
        }
    }
}

impl PgCredentialResolver {
    fn with_ttl(ttl: Duration) -> Self {
        Self {
            cache: CredentialCache::default(),
            ttl,
        }
    }
}

impl std::fmt::Debug for PgCredentialResolver {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PgCredentialResolver")
            .finish_non_exhaustive()
    }
}

impl CredentialResolver for PgCredentialResolver {
    fn credentials(&self, attempt: &Attempt) -> Map<String, Value> {
        attempt
            .credential_set_id
            .as_deref()
            .and_then(|credential_set_id| self.cache.get_with_ttl(credential_set_id, self.ttl))
            .map(|values| values.as_ref().clone())
            .unwrap_or_default()
    }
}

#[derive(Clone)]
struct CachedVersionRow {
    loaded_at: Instant,
    row: VersionRow,
}

/// The resolved per-attempt gateway configuration.
struct LoadedCall {
    client: Arc<EgressClient>,
    auth: GatewayAuthConfig,
    credentials: GatewayCredentials,
    credential_map: CredentialMap,
    token_key: TokenKey,
    timeout_ms: u64,
    policy: Option<crate::policy::OutboundPolicyOptions>,
    /// Explicit Fake Rails plane header for emulated providers (token endpoint and API calls).
    emulated_plane: Option<String>,
}

/// Resolves the pinned gateway/credential configuration and runs one attempt's calls.
pub struct PgEgressAdapter {
    pool: PgPool,
    vault: Arc<PgVaultAdapter>,
    config: EgressAdapterConfig,
    clients: RwLock<HashMap<String, Arc<EgressClient>>>,
    version_configs: RwLock<HashMap<(String, String), CachedVersionRow>>,
    credentials: PgCredentialResolver,
}

impl std::fmt::Debug for PgEgressAdapter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PgEgressAdapter")
            .field("config", &self.config)
            .field(
                "clients",
                &self
                    .clients
                    .read()
                    .map(|clients| clients.len())
                    .unwrap_or(0),
            )
            .field(
                "version_configs",
                &self
                    .version_configs
                    .read()
                    .map(|configs| configs.len())
                    .unwrap_or(0),
            )
            .finish_non_exhaustive()
    }
}

impl PgEgressAdapter {
    #[must_use]
    pub fn new(pool: PgPool, vault: Arc<PgVaultAdapter>, config: EgressAdapterConfig) -> Self {
        let credentials = PgCredentialResolver::with_ttl(config.cache_ttl);
        Self {
            pool,
            vault,
            config,
            clients: RwLock::new(HashMap::new()),
            version_configs: RwLock::new(HashMap::new()),
            credentials,
        }
    }

    /// The shared resolver (for `RailEngineOptions::credentials`).
    #[must_use]
    pub fn resolver(&self) -> PgCredentialResolver {
        self.credentials.clone()
    }

    /// Drops the cached clients, version configs and credentials of a gateway version (a credential
    /// rotation or a version activation).
    pub fn invalidate_version(&self, gateway_version_id: &str) {
        if let Ok(mut clients) = self.clients.write() {
            clients.retain(|key, _| !key.starts_with(&format!("{gateway_version_id}|")));
        }
        if let Ok(mut configs) = self.version_configs.write() {
            configs.retain(|(version_id, _), _| version_id != gateway_version_id);
        }
    }

    /// Drops every cached client, version config and credential entry.
    pub fn invalidate_all(&self) {
        if let Ok(mut clients) = self.clients.write() {
            clients.clear();
        }
        if let Ok(mut configs) = self.version_configs.write() {
            configs.clear();
        }
        if let Ok(mut entries) = self.credentials.cache.entries.write() {
            entries.clear();
        }
    }

    /// Loads the attempt's credential entries into the shared cache.
    pub async fn prefetch(&self, attempt: &Attempt) -> Result<(), EngineError> {
        let _ = self.credentials_for(attempt).await?;
        Ok(())
    }

    /// Resolves the pinned configuration and returns an executor bound to that attempt.
    pub async fn bind(&self, attempt: &Attempt) -> Result<BoundEgress, EngineError> {
        let loaded = self.load_call(attempt).await?;
        Ok(BoundEgress {
            client: loaded.client,
            auth: loaded.auth,
            credentials: loaded.credentials,
            credential_map: loaded.credential_map,
            token_key: loaded.token_key,
            timeout_ms: loaded.timeout_ms,
            attempt_id: attempt.id.clone(),
            policy: loaded.policy,
            policy_context_provider: self.config.policy_context_provider.clone(),
            emulated_fee: emulated_fee(
                loaded.emulated_plane.as_deref(),
                attempt.gateway_fee_amount,
            ),
            emulated_plane: loaded.emulated_plane,
        })
    }

    async fn load_call(&self, attempt: &Attempt) -> Result<LoadedCall, EngineError> {
        let credential_set_id = attempt.credential_set_id.as_deref().ok_or_else(|| {
            EngineError::new(
                500,
                "EGRESS_CONTEXT_MISSING",
                "The attempt has no credential set; the outbound consumer cannot be resolved",
            )
        })?;
        let gateway_version_id = attempt.gateway_version_id.as_deref().ok_or_else(|| {
            EngineError::new(
                500,
                "EGRESS_CONTEXT_MISSING",
                "The attempt has no gateway version; the outbound consumer cannot be resolved",
            )
        })?;
        let credentials = self.credentials_for(attempt).await?;
        let env = attempt.env.as_str();
        let row = self.load_version_row(gateway_version_id, env).await?;
        let auth = build_auth(
            row.auth_method.as_deref(),
            row.auth_apply.as_deref(),
            row.refresh_config.as_ref(),
        )?;

        let allowed_hosts: Vec<String> = match row.allowed_hosts.as_ref() {
            Some(Value::Array(entries)) => entries
                .iter()
                .filter_map(|entry| entry.as_str())
                .filter(|entry| !entry.is_empty())
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        };
        let policy = self.policy_for_row(&row, &allowed_hosts)?;
        let client = self.client_for(
            gateway_version_id,
            attempt.env.as_str(),
            &allowed_hosts,
            row.timeout_ms.unwrap_or(15_000),
            &row,
            policy.as_ref(),
        )?;
        let emulated_plane = emulated_provider_plane(
            row.gateway_provider_source.as_deref(),
            row.gateway_provider_environment.as_deref(),
            attempt.env.as_str(),
        );
        let credential_map = Arc::new(credentials_as_map(&credentials));
        self.credentials
            .cache
            .insert(credential_set_id, credential_map.clone());
        Ok(LoadedCall {
            client,
            auth,
            credentials,
            credential_map,
            token_key: TokenKey::new(
                row.gateway_id,
                credential_set_id.to_owned(),
                attempt.env.as_str().to_owned(),
            ),
            timeout_ms: row
                .timeout_ms
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or(15_000),
            policy,
            emulated_plane,
        })
    }

    /// The current runtime policy context. A configured provider is re-evaluated on every call
    /// (attestation expiry/keyring checks); otherwise the static configuration is used.
    fn current_policy_context(&self) -> Option<pg_provider_policy::PolicyContext> {
        self.config
            .policy_context_provider
            .as_ref()
            .map(|provider| provider())
            .or(self.config.policy_context)
    }

    /// Derives the provider-policy egress options for one gateway version when a policy context
    /// is configured. Missing/invalid classification fails closed.
    fn policy_for_row(
        &self,
        row: &VersionRow,
        gateway_allowed_hosts: &[String],
    ) -> Result<Option<crate::policy::OutboundPolicyOptions>, EngineError> {
        let Some(context) = self.current_policy_context() else {
            return Ok(None);
        };
        let source = row
            .gateway_provider_source
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .and_then(pg_provider_policy::ProviderSource::parse)
            .ok_or_else(|| {
                EngineError::new(
                    400,
                    codes::PROVIDER_POLICY_UNRESOLVED,
                    "The gateway has no valid provider source classification; refusing outbound execution",
                )
            })?;
        let environment = row
            .gateway_provider_environment
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .and_then(pg_provider_policy::ProviderEnvironment::parse)
            .ok_or_else(|| {
                EngineError::new(
                    400,
                    codes::PROVIDER_POLICY_UNRESOLVED,
                    "The gateway has no valid provider environment classification; refusing outbound execution",
                )
            })?;
        pg_provider_policy::validate_provider_classification(&context, source, environment)
            .map_err(|denial| {
                EngineError::new(400, codes::PROVIDER_POLICY_VIOLATION, denial.message)
            })?;
        let emulated = matches!(
            (source, environment),
            (
                pg_provider_policy::ProviderSource::EmulatedFakeRails,
                pg_provider_policy::ProviderEnvironment::Emulator
            )
        );
        let emulator_hosts = self.config.emulator_hosts.clone();
        Ok(Some(crate::policy::OutboundPolicyOptions {
            policy_context: context,
            provider_source: Some(source.as_str().to_owned()),
            provider_environment: Some(environment.as_str().to_owned()),
            endpoint_class: None,
            gateway_allowed_hosts: if emulated {
                Vec::new()
            } else {
                gateway_allowed_hosts.to_vec()
            },
            emulator_hosts,
            emulator_extra_ports: if self.config.emulator_extra_ports.is_empty() {
                self.config.extra_ports.clone()
            } else {
                self.config.emulator_extra_ports.clone()
            },
            allow_insecure_http_emulator: self.config.allow_insecure_http,
            official_extra_ports: Vec::new(),
        }))
    }

    async fn load_version_row(
        &self,
        gateway_version_id: &str,
        env: &str,
    ) -> Result<VersionRow, EngineError> {
        let key = (gateway_version_id.to_owned(), env.to_owned());
        if let Ok(configs) = self.version_configs.read() {
            if let Some(cached) = configs
                .get(&key)
                .filter(|cached| cached.loaded_at.elapsed() < self.config.cache_ttl)
            {
                return Ok(cached.row.clone());
            }
        }
        let row = sqlx::query_as::<_, VersionRow>(
            r#"
SELECT gv.gateway_id::text                       AS gateway_id,
       gv.id::text                               AS gateway_version_id,
       g.provider_source::text                   AS gateway_provider_source,
       g.provider_environment::text              AS gateway_provider_environment,
       ga.method::text                           AS auth_method,
       ga.auth_apply::text                       AS auth_apply,
       ga.refresh_config_json                    AS refresh_config,
       ge.env::text                              AS env,
       ge.allowed_hosts                          AS allowed_hosts,
       gs.timeout_ms                             AS timeout_ms
  FROM gateway_versions gv
  JOIN gateways g ON g.id = gv.gateway_id
  LEFT JOIN LATERAL (
       SELECT * FROM gateway_auth a
        WHERE a.gateway_version_id = gv.id AND a.env = $2
        ORDER BY a.created_at ASC LIMIT 1
  ) ga ON true
  LEFT JOIN LATERAL (
       SELECT * FROM gateway_environments e
        WHERE e.gateway_version_id = gv.id AND e.env = $2::text::"GatewayEnvironmentType"
        ORDER BY e.created_at ASC LIMIT 1
  ) ge ON true
  LEFT JOIN gateway_settings gs ON gs.gateway_version_id = gv.id
 WHERE gv.id = $1::uuid
"#,
        )
        .bind(uuid(gateway_version_id)?)
        .bind(env)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| database_error(&error))?;
        let mut row = row.ok_or_else(|| {
            EngineError::new(
                500,
                "EGRESS_CONTEXT_MISSING",
                format!("Gateway version '{gateway_version_id}' does not exist"),
            )
        })?;

        // `loadConsumerConfig` falls back to the first auth recipe when the environment has none.
        if row.auth_method.is_none() {
            row.auth_method = self.any_auth_method(&row.gateway_version_id, env).await?;
        }
        if let Ok(mut configs) = self.version_configs.write() {
            if configs.len() > 4096 {
                configs.clear();
            }
            configs.insert(
                key,
                CachedVersionRow {
                    loaded_at: Instant::now(),
                    row: row.clone(),
                },
            );
        }
        Ok(row)
    }

    async fn any_auth_method(
        &self,
        gateway_version_id: &str,
        env: &str,
    ) -> Result<Option<String>, EngineError> {
        let method: Option<String> = sqlx::query_scalar(
            "SELECT method::text FROM gateway_auth WHERE gateway_version_id = $1::uuid \
             AND env = $2 ORDER BY created_at ASC LIMIT 1",
        )
        .bind(uuid(gateway_version_id)?)
        .bind(env)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| database_error(&error))?;
        Ok(method)
    }

    fn client_for(
        &self,
        gateway_version_id: &str,
        env: &str,
        allowed_hosts: &[String],
        _timeout_ms: i32,
        row: &VersionRow,
        policy: Option<&crate::policy::OutboundPolicyOptions>,
    ) -> Result<Arc<EgressClient>, EngineError> {
        let (hosts, allow_any, allow_insecure_http, allow_private_hosts, extra_ports) =
            if let Some(policy) = policy {
                let source = policy
                    .provider_source
                    .as_deref()
                    .and_then(pg_provider_policy::ProviderSource::parse);
                let emulated = matches!(
                    source,
                    Some(pg_provider_policy::ProviderSource::EmulatedFakeRails)
                );
                if emulated {
                    (
                        policy.emulator_hosts.clone(),
                        false,
                        policy.allow_insecure_http_emulator
                            && !policy.policy_context.is_production(),
                        true,
                        policy.emulator_extra_ports.clone(),
                    )
                } else {
                    (
                        policy.gateway_allowed_hosts.clone(),
                        false,
                        false,
                        false,
                        policy.official_extra_ports.clone(),
                    )
                }
            } else {
                (
                    allowed_hosts.to_vec(),
                    self.config.allow_any_host,
                    self.config.allow_insecure_http,
                    self.config.allow_private_hosts,
                    self.config.extra_ports.clone(),
                )
            };
        // The client embeds the derived allowlist/TLS policy, so its cache key includes a
        // fingerprint of every policy input. A changed `allowed_hosts` or classification gets a
        // fresh client even while the version-row cache entry is still alive.
        let mut fingerprinter = std::collections::hash_map::DefaultHasher::new();
        hosts.hash(&mut fingerprinter);
        allow_any.hash(&mut fingerprinter);
        allow_insecure_http.hash(&mut fingerprinter);
        allow_private_hosts.hash(&mut fingerprinter);
        let mut extra_sorted = extra_ports.clone();
        extra_sorted.sort_unstable();
        extra_sorted.hash(&mut fingerprinter);
        let policy_tag = policy.is_some_and(|policy| {
            matches!(
                policy
                    .provider_source
                    .as_deref()
                    .and_then(pg_provider_policy::ProviderSource::parse),
                Some(pg_provider_policy::ProviderSource::EmulatedFakeRails)
            )
        });
        policy_tag.hash(&mut fingerprinter);
        let key = format!("{gateway_version_id}|{env}|{:016x}", fingerprinter.finish());
        if let Ok(clients) = self.clients.read() {
            if let Some(client) = clients.get(&key) {
                return Ok(client.clone());
            }
        }
        let hosts_refs: Vec<&str> = hosts.iter().map(String::as_str).collect();
        let mut allowlist = HostAllowlist::new(&hosts_refs);
        if allow_any {
            allowlist = allowlist.with_allow_any();
        }
        let mut egress_policy = EgressPolicy::new(allowlist);
        egress_policy.allow_insecure_http = allow_insecure_http;
        egress_policy.allow_private_hosts = allow_private_hosts;
        egress_policy.extra_ports = extra_ports;
        let resolver: Arc<dyn pg_egress::target::Resolver + Send + Sync> = self
            .config
            .resolver
            .clone()
            .unwrap_or_else(|| Arc::new(SystemResolver));
        let config = EgressConfig::new(egress_policy, resolver).with_timeouts(
            self.config.connect_timeout,
            self.config.read_timeout,
            self.config.total_timeout,
        );
        let mut config = config;
        let trust_roots = if let Some(policy) = policy {
            let emulated = matches!(
                policy
                    .provider_source
                    .as_deref()
                    .and_then(pg_provider_policy::ProviderSource::parse),
                Some(pg_provider_policy::ProviderSource::EmulatedFakeRails)
            );
            if emulated {
                self.config.emulator_trust_roots_pem.clone()
            } else {
                self.config.trust_roots_pem.clone()
            }
        } else {
            self.config.trust_roots_pem.clone()
        };
        config.trust_roots_pem = trust_roots;
        let _ = row;
        let client = EgressClient::new(config).map_err(|error| {
            EngineError::new(
                500,
                "EGRESS_CLIENT_INVALID",
                format!("The outbound gateway client could not be built: {error}"),
            )
        })?;
        let client = Arc::new(client);
        if let Ok(mut clients) = self.clients.write() {
            clients.insert(key, client.clone());
        }
        Ok(client)
    }

    async fn credentials_for(&self, attempt: &Attempt) -> Result<GatewayCredentials, EngineError> {
        let credential_set_id = attempt.credential_set_id.as_deref().ok_or_else(|| {
            EngineError::new(
                500,
                "EGRESS_CONTEXT_MISSING",
                "The attempt has no credential set",
            )
        })?;
        if let Some(cached) = self
            .credentials
            .cache
            .get_with_ttl(credential_set_id, self.config.cache_ttl)
        {
            let mut credentials = GatewayCredentials::new();
            for (key, value) in cached.iter() {
                if let Some(plaintext) = value.as_str() {
                    credentials.insert(key, plaintext);
                }
            }
            return Ok(credentials);
        }
        let rows: Option<(Value,)> =
            sqlx::query_as("SELECT entries_ciphertext FROM credential_sets WHERE id = $1::uuid")
                .bind(uuid(credential_set_id)?)
                .fetch_optional(&self.pool)
                .await
                .map_err(|error| database_error(&error))?;
        let (entries,) = rows.ok_or_else(|| {
            EngineError::new(
                500,
                "CREDENTIAL_SET_NOT_FOUND",
                format!("Credential set '{credential_set_id}' does not exist"),
            )
        })?;
        let entries = match entries {
            Value::Array(entries) => entries,
            _ => Vec::new(),
        };
        let mut credentials = GatewayCredentials::new();
        let mut values = Map::new();
        for entry in entries {
            let Value::Object(entry) = entry else {
                continue;
            };
            let Some(key) = entry.get("key").and_then(Value::as_str) else {
                continue;
            };
            if key.is_empty() {
                continue;
            }
            let Some(value) = entry.get("value").and_then(Value::as_str) else {
                continue;
            };
            let is_secret = entry
                .get("isSecret")
                .or_else(|| entry.get("is_secret"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let plaintext = if is_secret {
                self.vault
                    .open_with(value, CREDENTIAL_SET_KEY)
                    .map_err(|error| {
                        EngineError::new(
                            500,
                            "CREDENTIAL_DECRYPT_FAILED",
                            format!("Credential '{key}' could not be decrypted: {error}"),
                        )
                    })?
            } else {
                value.to_owned()
            };
            values.insert(key.to_owned(), Value::String(plaintext.clone()));
            credentials.insert(key, plaintext);
        }
        let cache = Arc::new(values);
        self.credentials.cache.insert(credential_set_id, cache);
        Ok(credentials)
    }
}

/// One attempt's resolved outbound configuration. Implements both ports so the engine can use it as
/// the egress executor and as the credential resolver of the same attempt.
pub struct BoundEgress {
    client: Arc<EgressClient>,
    auth: GatewayAuthConfig,
    credentials: GatewayCredentials,
    credential_map: CredentialMap,
    token_key: TokenKey,
    timeout_ms: u64,
    attempt_id: String,
    policy: Option<crate::policy::OutboundPolicyOptions>,
    policy_context_provider:
        Option<Arc<dyn Fn() -> pg_provider_policy::PolicyContext + Send + Sync>>,
    emulated_plane: Option<String>,
    emulated_fee: Option<String>,
}

impl BoundEgress {
    /// A resolved executor. The factory ([`PgEgressAdapter::bind`]) is the normal constructor; this
    /// one exists for the core wiring and the tests that already hold the resolved configuration.
    #[must_use]
    pub fn new(
        client: Arc<EgressClient>,
        auth: GatewayAuthConfig,
        credentials: GatewayCredentials,
        token_key: TokenKey,
        timeout_ms: u64,
        attempt_id: impl Into<String>,
    ) -> Self {
        let credential_map = Arc::new(credentials_as_map(&credentials));
        Self {
            client,
            auth,
            credentials,
            credential_map,
            token_key,
            timeout_ms,
            attempt_id: attempt_id.into(),
            policy: None,
            policy_context_provider: None,
            emulated_plane: None,
            emulated_fee: None,
        }
    }
}

impl std::fmt::Debug for BoundEgress {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BoundEgress")
            .field("attempt_id", &self.attempt_id)
            .field("token_key", &self.token_key)
            .finish_non_exhaustive()
    }
}

impl CredentialResolver for BoundEgress {
    fn credentials(&self, _attempt: &Attempt) -> Map<String, Value> {
        self.credential_map.as_ref().clone()
    }
}

#[async_trait]
impl EgressPort for BoundEgress {
    async fn send(&self, request: EgressRequest) -> Result<EgressResponse, EgressError> {
        // Defense in depth: re-evaluate the provider destination policy for every request.
        if let Some(policy) = &self.policy {
            let mut current = policy.clone();
            if let Some(provider) = &self.policy_context_provider {
                current.policy_context = provider();
            }
            crate::policy::resolve_outbound_target(&current, &request.url)
                .map_err(|error| EgressError::blocked(error.message))?;
        }
        let method = request
            .method
            .as_str()
            .parse()
            .map_err(|_| EgressError::blocked("The gateway request method is invalid"))?;
        let request_url = request.url.clone();
        let mut gateway = GatewayRequest::new(method, request_url.clone())
            .with_side_effect(map_side_effect(request.side_effect))
            .with_retry_policy(map_retry_policy(request.retry_policy))
            .with_point_of_no_return(request.point_of_no_return)
            .with_timeout(Duration::from_millis(if request.timeout_ms == 0 {
                self.timeout_ms.max(1)
            } else {
                request.timeout_ms
            }));
        let multipart = matches!(&request.body, Some(EgressBody::Multipart(_)));
        for (name, value) in &request.headers {
            if name.eq_ignore_ascii_case(FEE_HEADER) {
                // Flow templates cannot override or forward this internal metadata.
                continue;
            }
            if multipart && name.eq_ignore_ascii_case("content-type") {
                // The adapter owns the multipart boundary (`EgressBody::Multipart` contract).
                continue;
            }
            gateway = gateway.with_header(name.clone(), value.clone());
        }
        if let Some(fee) = &self.emulated_fee {
            // Only the provider request carries pricing, never the token exchange.
            gateway = gateway.with_header(FEE_HEADER, fee.clone());
        }
        if let Some(body) = request.body {
            gateway = gateway.with_body(map_body(body, &request.headers)?);
        }
        let mut context = CallContext::new(&self.auth, &self.credentials, self.token_key.clone());
        if let Some(plane) = &self.emulated_plane {
            context = context.with_header("x-pg-plane", plane.clone());
        }
        match self.client.request(&context, gateway).await {
            Ok(response) => Ok(map_response(response)),
            Err(GatewayError::Http {
                status,
                raw_text,
                data,
            }) => Ok(EgressResponse {
                status,
                headers: BTreeMap::new(),
                raw_text,
                data,
                url: request_url,
            }),
            Err(error) => Err(map_error(error)),
        }
    }
}

fn map_body(
    body: EgressBody,
    headers: &BTreeMap<String, String>,
) -> Result<RequestBody, EgressError> {
    let content_type = header(headers, "content-type");
    Ok(match body {
        EgressBody::Json(value) => RequestBody::Json(value),
        EgressBody::Text(text) => match content_type {
            Some(value) if value.contains("xml") => RequestBody::Xml(text),
            Some(value) => RequestBody::Bytes {
                content_type: Some(value),
                bytes: text.into_bytes(),
            },
            None => RequestBody::Text(text),
        },
        EgressBody::Form(fields) => RequestBody::Form(fields),
        EgressBody::Multipart(fields) => {
            let mut multipart = MultipartBody::new();
            for (name, value) in fields {
                multipart = multipart.field(name, value);
            }
            RequestBody::Multipart(multipart)
        }
        EgressBody::Bytes(bytes) => RequestBody::Bytes {
            content_type,
            bytes,
        },
    })
}

fn header(headers: &BTreeMap<String, String>, name: &str) -> Option<String> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

fn map_response(response: GatewayResponse) -> EgressResponse {
    let mut headers = BTreeMap::new();
    for (name, value) in &response.headers {
        let entry = headers
            .entry(name.as_str().to_owned())
            .or_insert_with(String::new);
        if !entry.is_empty() {
            entry.push_str(", ");
        }
        entry.push_str(value.to_str().unwrap_or(""));
    }
    EgressResponse {
        status: response.status,
        headers,
        raw_text: response.raw_text,
        data: response.data,
        url: response.url,
    }
}

fn map_error(error: GatewayError) -> EgressError {
    let status = error.status();
    let retryable = error.retryable();
    let money_uncertain = error.money_uncertain();
    EgressError {
        message: error.to_string(),
        status,
        retryable,
        money_uncertain,
    }
}

fn map_side_effect(side_effect: SideEffect) -> GatewaySideEffect {
    match side_effect {
        SideEffect::ReadOnly => GatewaySideEffect::ReadOnly,
        SideEffect::SendsNotification => GatewaySideEffect::SendsNotification,
        SideEffect::MovesMoney => GatewaySideEffect::MovesMoney,
    }
}

fn map_retry_policy(policy: RetryPolicy) -> GatewayRetryPolicy {
    match policy {
        RetryPolicy::Never => GatewayRetryPolicy::Never,
        RetryPolicy::Safe => GatewayRetryPolicy::Safe,
        RetryPolicy::SafeWithCooldown => GatewayRetryPolicy::SafeWithCooldown,
    }
}

fn build_auth(
    method: Option<&str>,
    apply: Option<&str>,
    refresh: Option<&Value>,
) -> Result<GatewayAuthConfig, EngineError> {
    let mut object = Map::new();
    object.insert(
        "method".to_owned(),
        Value::String(method.unwrap_or("API_KEY").to_owned()),
    );
    object.insert(
        "apply".to_owned(),
        Value::String(apply.unwrap_or("HEADER").to_owned()),
    );
    if let Some(Value::Object(refresh)) = refresh {
        for (key, value) in refresh {
            object.insert(key.clone(), value.clone());
        }
    }
    GatewayAuthConfig::from_json(&Value::Object(object)).map_err(|error| {
        EngineError::new(
            500,
            "GATEWAY_AUTH_INVALID",
            format!("The stored gateway auth configuration is invalid: {error}"),
        )
    })
}

fn credentials_as_map(credentials: &GatewayCredentials) -> Map<String, Value> {
    let mut map = Map::new();
    for key in credentials.keys() {
        if let Some(value) = credentials.get(key) {
            map.insert(key.to_owned(), Value::String(value.to_owned()));
        }
    }
    map
}

fn uuid(value: &str) -> Result<uuid::Uuid, EngineError> {
    uuid::Uuid::parse_str(value).map_err(|error| {
        EngineError::with_code(
            500,
            codes::STEP_REQUEST_INVALID,
            format!("The outbound gateway context id '{value}' is invalid: {error}"),
        )
    })
}

fn database_error(error: &sqlx::Error) -> EngineError {
    EngineError::with_code(
        500,
        "DATABASE_ERROR",
        format!("The outbound gateway configuration could not be read: {error}"),
    )
}

#[derive(Clone, sqlx::FromRow)]
struct VersionRow {
    gateway_id: String,
    gateway_version_id: String,
    gateway_provider_source: Option<String>,
    gateway_provider_environment: Option<String>,
    auth_method: Option<String>,
    auth_apply: Option<String>,
    refresh_config: Option<Value>,
    #[allow(dead_code)]
    env: Option<String>,
    allowed_hosts: Option<Value>,
    timeout_ms: Option<i32>,
}

const FEE_HEADER: &str = "x-pg-gateway-fee";

fn emulated_fee(plane: Option<&str>, fee: Option<rust_decimal::Decimal>) -> Option<String> {
    plane?;
    fee.map(|amount| format!("{amount:.4}"))
}

/// `true` when a request to an emulated Fake Rails provider must carry the target plane header.
///
/// Fake Rails serves both execution-plane namespaces from one process; official providers never
/// receive this internal header.
fn emulated_provider_plane(
    source: Option<&str>,
    provider_environment: Option<&str>,
    attempt_environment: &str,
) -> Option<String> {
    let source = source
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(pg_provider_policy::ProviderSource::parse)?;
    let environment = provider_environment
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(pg_provider_policy::ProviderEnvironment::parse)?;
    matches!(
        (source, environment),
        (
            pg_provider_policy::ProviderSource::EmulatedFakeRails,
            pg_provider_policy::ProviderEnvironment::Emulator
        )
    )
    .then(|| attempt_environment.to_owned())
}

/// Converts the engine's `Environment` to the string `gateway_auth.env` stores.
#[must_use]
pub fn environment_str(environment: Environment) -> &'static str {
    environment.as_str()
}

/// Converts the engine's `HttpMethod` to the wire method; kept public for the tests.
#[must_use]
pub fn method_str(method: HttpMethod) -> &'static str {
    method.as_str()
}

/// `true` when the engine's request body is dropped for the method, matching `fetch`.
#[must_use]
pub fn method_sends_body(method: HttpMethod) -> bool {
    method.sends_body()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emulated_provider_plane_selects_only_emulated_classifications() {
        assert_eq!(
            emulated_provider_plane(Some("EMULATED_FAKE_RAILS"), Some("EMULATOR"), "LIVE")
                .as_deref(),
            Some("LIVE")
        );
        assert_eq!(
            emulated_provider_plane(Some("EMULATED_FAKE_RAILS"), Some("EMULATOR"), "SANDBOX")
                .as_deref(),
            Some("SANDBOX")
        );
        assert!(
            emulated_provider_plane(Some("OFFICIAL_PROVIDER"), Some("PRODUCTION"), "LIVE")
                .is_none()
        );
        assert!(
            emulated_provider_plane(Some("OFFICIAL_PROVIDER"), Some("SANDBOX"), "SANDBOX")
                .is_none()
        );
        assert!(emulated_provider_plane(None, None, "LIVE").is_none());
        assert!(
            emulated_provider_plane(Some("EMULATED_FAKE_RAILS"), Some("SANDBOX"), "LIVE").is_none()
        );
    }

    #[test]
    fn only_emulated_attempts_send_the_pinned_fee() {
        let fee = Some(rust_decimal::Decimal::new(3, 1));
        assert_eq!(
            emulated_fee(Some("SANDBOX"), fee).as_deref(),
            Some("0.3000")
        );
        assert_eq!(emulated_fee(None, fee), None);
        assert_eq!(emulated_fee(Some("LIVE"), None), None);
    }

    #[test]
    fn multipart_body_drops_the_explicit_content_type() {
        let mut headers = BTreeMap::new();
        headers.insert("content-type".to_owned(), "multipart/form-data".to_owned());
        let body = map_body(
            EgressBody::Multipart(vec![("MID".to_owned(), "1".to_owned())]),
            &headers,
        )
        .expect("body");
        match body {
            RequestBody::Multipart(multipart) => {
                assert_eq!(multipart.fields, vec![("MID".to_owned(), "1".to_owned())]);
                assert!(multipart.files.is_empty());
            }
            other => panic!("expected multipart, got {other:?}"),
        }
    }

    #[test]
    fn xml_text_keeps_the_xml_body() {
        let body = map_body(
            EgressBody::Text("<a/>".to_owned()),
            &BTreeMap::from([("content-type".to_owned(), "application/xml".to_owned())]),
        )
        .expect("body");
        assert!(matches!(body, RequestBody::Xml(value) if value == "<a/>"));
    }

    #[test]
    fn transport_mapping_preserves_money_uncertainty() {
        let mapped = map_error(GatewayError::Transport {
            message: "connection reset".to_owned(),
            timeout: false,
            money_uncertain: true,
        });
        assert!(mapped.retryable);
        assert!(mapped.money_uncertain);
        assert_eq!(mapped.status, None);
    }

    #[test]
    fn methods_and_policies_map_one_to_one() {
        assert_eq!(method_str(HttpMethod::Get), "GET");
        assert!(!method_sends_body(HttpMethod::Delete));
        assert_eq!(
            map_retry_policy(RetryPolicy::SafeWithCooldown),
            GatewayRetryPolicy::SafeWithCooldown
        );
        assert_eq!(
            map_side_effect(SideEffect::MovesMoney),
            GatewaySideEffect::MovesMoney
        );
        assert_eq!(environment_str(Environment::Live), "LIVE");
    }

    #[test]
    fn auth_defaults_to_api_key_header() {
        let auth = build_auth(None, None, None).expect("auth");
        assert_eq!(
            auth.method,
            pg_egress::ApiConsumerAuth::ApiKey {
                placement: pg_egress::AuthPlacement::Header
            }
        );
    }

    #[tokio::test]
    async fn version_config_cache_invalidates_by_version_and_all() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://postgres:postgres@127.0.0.1:5432/postgres")
            .expect("lazy pool");
        let vault = Arc::new(PgVaultAdapter::from_process_env());
        let adapter = PgEgressAdapter::new(pool, vault, EgressAdapterConfig::default());
        let sample = |vid: &str, env: &str| VersionRow {
            gateway_id: "gw-1".to_owned(),
            gateway_version_id: vid.to_owned(),
            gateway_provider_source: Some("OFFICIAL_PROVIDER".to_owned()),
            gateway_provider_environment: Some("PRODUCTION".to_owned()),
            auth_method: Some("API_KEY".to_owned()),
            auth_apply: Some("HEADER".to_owned()),
            refresh_config: None,
            env: Some(env.to_owned()),
            allowed_hosts: None,
            timeout_ms: Some(10_000),
        };
        {
            let mut configs = adapter.version_configs.write().expect("write lock");
            let cache = |row: VersionRow| CachedVersionRow {
                loaded_at: Instant::now(),
                row,
            };
            configs.insert(
                ("v1".to_owned(), "SANDBOX".to_owned()),
                cache(sample("v1", "SANDBOX")),
            );
            configs.insert(
                ("v1".to_owned(), "LIVE".to_owned()),
                cache(sample("v1", "LIVE")),
            );
            configs.insert(
                ("v2".to_owned(), "SANDBOX".to_owned()),
                cache(sample("v2", "SANDBOX")),
            );
        }
        adapter.invalidate_version("v1");
        {
            let configs = adapter.version_configs.read().expect("read lock");
            assert_eq!(configs.len(), 1);
            assert!(configs.contains_key(&("v2".to_owned(), "SANDBOX".to_owned())));
        }
        adapter.invalidate_all();
        assert!(adapter
            .version_configs
            .read()
            .expect("read lock")
            .is_empty());
    }

    #[tokio::test]
    async fn policy_context_provider_is_re_evaluated_and_credentials_cache_expires() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://postgres:postgres@127.0.0.1:5432/postgres")
            .expect("lazy pool");
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let calls_for_provider = calls.clone();
        let provider: Arc<dyn Fn() -> pg_provider_policy::PolicyContext + Send + Sync> =
            Arc::new(move || {
                let call = calls_for_provider.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                pg_provider_policy::PolicyContext::new(
                    pg_provider_policy::DeploymentEnvironment::Test,
                    pg_provider_policy::ExecutionPlane::Live,
                )
                .with_testing_server(call == 0)
            });
        let adapter = PgEgressAdapter::new(
            pool,
            Arc::new(PgVaultAdapter::from_process_env()),
            EgressAdapterConfig {
                policy_context_provider: Some(provider),
                cache_ttl: Duration::from_millis(1),
                ..EgressAdapterConfig::default()
            },
        );
        let first = adapter.current_policy_context().expect("first context");
        assert!(first.testing_server_attested);
        let second = adapter.current_policy_context().expect("second context");
        assert!(
            !second.testing_server_attested,
            "provider must be re-evaluated, not captured once"
        );
        assert!(calls.load(std::sync::atomic::Ordering::SeqCst) >= 2);

        let cache = CredentialCache::default();
        let mut map = Map::new();
        map.insert("apiKey".to_owned(), Value::String("k".to_owned()));
        let values = Arc::new(map);
        cache.insert("cs", values.clone());
        assert!(cache.get_with_ttl("cs", Duration::from_secs(60)).is_some());
        assert!(cache.get_with_ttl("cs", Duration::ZERO).is_none());
    }

    #[tokio::test]
    async fn credentials_for_returns_cached_credentials_without_querying_db() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://postgres:postgres@127.0.0.1:5432/postgres")
            .expect("lazy pool");
        let vault = Arc::new(PgVaultAdapter::from_process_env());
        let adapter = PgEgressAdapter::new(pool, vault, EgressAdapterConfig::default());
        let mut cached = Map::new();
        cached.insert("apiKey".to_owned(), Value::String("secret-123".to_owned()));
        adapter.credentials.cache.insert("cs-1", Arc::new(cached));

        let mut attempt = Attempt::new("a1", "ORD-1", rust_decimal::Decimal::ZERO, "LYD");
        attempt.credential_set_id = Some("cs-1".to_owned());

        let credentials = adapter
            .credentials_for(&attempt)
            .await
            .expect("cached credentials");
        assert_eq!(credentials.get("apiKey"), Some("secret-123"));
    }

    #[tokio::test]
    async fn adapter_policy_derivation_fails_closed_and_scopes_by_classification() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://postgres:postgres@127.0.0.1:5432/postgres")
            .expect("lazy pool");
        let vault = Arc::new(PgVaultAdapter::from_process_env());
        let context = pg_provider_policy::PolicyContext::new(
            pg_provider_policy::DeploymentEnvironment::Test,
            pg_provider_policy::ExecutionPlane::Sandbox,
        );
        let adapter = PgEgressAdapter::new(
            pool.clone(),
            vault.clone(),
            EgressAdapterConfig {
                policy_context: Some(context),
                emulator_hosts: vec!["fake-rails.internal".to_owned()],
                allow_insecure_http: true,
                extra_ports: vec![8444],
                ..EgressAdapterConfig::default()
            },
        );
        let row = |source: Option<&str>, environment: Option<&str>| VersionRow {
            gateway_id: "gw".to_owned(),
            gateway_version_id: "v".to_owned(),
            gateway_provider_source: source.map(str::to_owned),
            gateway_provider_environment: environment.map(str::to_owned),
            auth_method: None,
            auth_apply: None,
            refresh_config: None,
            env: Some("SANDBOX".to_owned()),
            allowed_hosts: None,
            timeout_ms: None,
        };
        let missing = adapter
            .policy_for_row(&row(None, None), &[])
            .expect_err("missing classification");
        assert_eq!(missing.code, codes::PROVIDER_POLICY_UNRESOLVED);
        let illegal = adapter
            .policy_for_row(&row(Some("EMULATED_FAKE_RAILS"), Some("SANDBOX")), &[])
            .expect_err("illegal pair");
        assert_eq!(illegal.code, codes::PROVIDER_POLICY_VIOLATION);

        let emulated = adapter
            .policy_for_row(
                &row(Some("EMULATED_FAKE_RAILS"), Some("EMULATOR")),
                &["ignored.provider.example".to_owned()],
            )
            .expect("emulated policy")
            .expect("policy");
        assert_eq!(
            emulated.provider_source.as_deref(),
            Some("EMULATED_FAKE_RAILS")
        );
        assert_eq!(emulated.emulator_hosts, vec!["fake-rails.internal"]);
        assert!(!emulated.emulator_extra_ports.is_empty());

        let official = adapter
            .policy_for_row(
                &row(Some("OFFICIAL_PROVIDER"), Some("SANDBOX")),
                &["sandbox.provider.example".to_owned()],
            )
            .expect("official policy")
            .expect("policy");
        assert_eq!(
            official.gateway_allowed_hosts,
            vec!["sandbox.provider.example"]
        );
        assert!(official.official_extra_ports.is_empty());

        // Without a policy context the legacy mode is returned (simulators and unit tests).
        let legacy = PgEgressAdapter::new(pool, vault, EgressAdapterConfig::default());
        assert!(legacy
            .policy_for_row(&row(None, None), &[])
            .expect("legacy")
            .is_none());
    }
}
