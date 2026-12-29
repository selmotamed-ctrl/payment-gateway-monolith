//! Authentication double check: session JWTs and API tokens.
//!
//! Port of `core-back/api/middleware/authDoubleCheck.ts` (`authenticate`, `resolveApiTokenPrincipal`,
//! `resolveSessionPrincipal`), `core-back/lib/auth/revocation.ts` and
//! `core-back/api/middleware/mtlsGuard.ts`.
//!
//! Order and error codes are the TS contract (chapter 2 §5):
//!
//! - bearer token required → `401 AUTH_REQUIRED`;
//! - `pg_live_`/`pg_test_` prefix → API token: plane prefix → row by hex SHA-256 → plane column →
//!   revoked → scopes → IP allow-list → expiry → merchant ACTIVE → `lastUsedAt`;
//! - otherwise a session JWT: HS256 signature/audience/expiry → `jti` revocation (Redis then the
//!   `session_revocations` table) → user row ACTIVE → `sessionsInvalidBefore` → authorities from
//!   the row (must be non-empty).
//!
//! Deliberate parity notes:
//!
//! - the revoke list uses the shared auth-state store of `crate::auth::AuthService` (the same
//!   Redis-backed store the login/MFA throttles use, `core-back/lib/auth/sharedState.ts`), so a
//!   revocation written by one core node is enforced by every node. The durable
//!   `session_revocations` row stays the fallback copy and re-warms a Redis flag after an eviction;
//! - the `mfa` claim is **not** inspected here; the central authoriser re-checks it on every
//!   staff route and the sensitive merchant families (`crate::security::mfa`, S-SEC-04). API
//!   tokens are exempt there, exactly like the TS guard;
//! - on the Sandbox plane a verified Live session whose user is absent from the Sandbox database
//!   is mirrored into it from the signed claims (`sandbox_mirror`, port of
//!   `ensureSandboxMirrorUser`, P8-T05); the Live plane never writes a user row here.

#![forbid(unsafe_code)]

mod sandbox_mirror;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex as StdMutex, OnceLock, RwLock as StdRwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use ntex::http::HeaderMap;
use ntex::web::HttpRequest;
use ntex_tls::PeerCertDer;
use pg_db::{AccessTokenRow, DbError, UserRow};
use pg_domain_auth::{
    check_session_liveness_for_claims, hash_access_token, is_api_token, parse_authorities,
    plane_mismatch_error, session_algorithm, sign_session_eddsa, token_matches_plane,
    verify_session, ApiToken, ApiTokenV2, AuthError, Channel, Ed25519SessionKeyPair,
    ExecutionPlane, JsonWebKeySet, OkpJwk, Principal, SessionClaims, SessionKeyManager,
    SessionLifecyclePolicy, SessionSigningSettings, SessionVerifier, SessionVerifyMode,
    VerifiedSession,
};
use pg_http::ApiError;
use pg_provider_policy::DeploymentEnvironment;
use pg_redis::auth_state::{AuthStateError, AuthStateStore, RedisAuthStateStore};
use pg_redis::revocation::RevocationEntry;
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row as _;
use uuid::Uuid;

/// Result of authenticating one request.
pub type AuthResult = Result<Principal, ApiError>;

/// Server-side revoke list: the shared auth-state store first, `session_revocations` as the
/// durable copy.
///
/// Port of `core-back/lib/auth/revocation.ts`: the TS `getAuthStateStore()` is the Redis-backed
/// store when `REDIS_URL` is set, so a revocation written on one node is enforced on every node;
/// the row re-warms a flag that Redis lost (eviction or restart).
#[derive(Clone)]
pub struct RevocationStore {
    pool: sqlx::PgPool,
    /// Shared, plane-neutral auth state (Redis logical DB 0, or an explicit shared store in
    /// tests). `None` means durable-table-only (no shared Redis configured).
    state: Option<Arc<dyn AuthStateStore>>,
}

impl std::fmt::Debug for RevocationStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RevocationStore")
            .field("pool", &"<pool>")
            .finish_non_exhaustive()
    }
}

impl RevocationStore {
    /// Build the store from one process Redis connection (tests and explicit embeddings): this is
    /// Redis-only without the process mirror. The connection should target the shared revocation
    /// logical DB (`AuthService::new` derives it from `AUTH_REVOCATION_REDIS_URL` / `REDIS_URL`).
    #[must_use]
    pub fn new(pool: sqlx::PgPool, redis: Option<ConnectionManager>) -> Self {
        let state = redis.map(|connection| {
            Arc::new(RedisAuthStateStore::new(connection)) as Arc<dyn AuthStateStore>
        });
        Self { pool, state }
    }

    /// Build the store over an explicit shared auth-state store.
    #[must_use]
    pub fn with_auth_state(pool: sqlx::PgPool, state: Arc<dyn AuthStateStore>) -> Self {
        Self {
            pool,
            state: Some(state),
        }
    }

    /// Durable `session_revocations` only (no shared flag store). A read/write that the table
    /// cannot confirm fails closed instead of pretending the session is valid.
    #[must_use]
    pub fn durable_only(pool: sqlx::PgPool) -> Self {
        Self { pool, state: None }
    }

    /// Read one revocation flag. `Ok(0)` means absent; `Err` means the shared store did not answer.
    async fn flag_remaining(&self, jti: &str) -> Result<u64, AuthStateError> {
        match &self.state {
            Some(state) => {
                state
                    .flag_remaining_ms(&pg_redis::revocation_key(jti))
                    .await
            }
            None => Ok(0),
        }
    }

    async fn set_flag(&self, jti: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
        match &self.state {
            Some(state) => state.set_flag(&pg_redis::revocation_key(jti), ttl_ms).await,
            None => Ok(()),
        }
    }

    fn has_shared_store(&self) -> bool {
        self.state.is_some()
    }

    fn supports_values(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|state| state.supports_values())
    }

    /// `isSessionRevoked(jti, nowMs)` with fail-closed semantics (`P3-T02`, `AD-12`, finding 7).
    ///
    /// The revocation flag is stored in the plane-neutral shared auth store (Redis logical DB 0),
    /// so a Live logout is visible to the Sandbox core and vice versa. The durable
    /// `session_revocations` row is the per-plane fallback for a lost/evicted flag.
    ///
    /// A positive flag or a non-expired durable row proves revocation. If the shared store errors
    /// or the durable lookup fails the answer is `503 AUTH_STATE_UNAVAILABLE`, never "not revoked":
    /// a Redis/DB outage can no longer silently resurrect a logged-out session. A missing `jti` is
    /// not revoked (token validation rejects tokens without `jti` before this point).
    ///
    /// # Errors
    /// `503 AUTH_STATE_UNAVAILABLE` when revocation status cannot be established.
    pub async fn is_revoked(
        &self,
        jti: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool, ApiError> {
        let Some(jti) = jti.filter(|value| !value.is_empty()) else {
            return Ok(false);
        };
        let now_ms = now.timestamp_millis();
        let mut shared_failed = false;
        let remaining = match self.flag_remaining(jti).await {
            Ok(remaining) => remaining,
            Err(error) => {
                shared_failed = true;
                tracing::warn!(
                    error = %error,
                    "shared session-revocation flag read failed"
                );
                0
            }
        };
        // A live shared flag is authoritative and needs no table round trip.
        if remaining > 0 {
            return Ok(true);
        }
        let table = match pg_db::find_session_revocation(&self.pool, jti).await {
            Ok(row) => row,
            Err(error) => {
                tracing::warn!(
                    error = %crate::security::pan::redact_text(&error.to_string()),
                    "session revocation table read failed"
                );
                return Err(api_error(AuthError::auth_state_unavailable()));
            }
        };
        let table_live = table.filter(|expires_at| expires_at.timestamp_millis() > now_ms);
        if let Some(expires_at) = table_live {
            if !shared_failed {
                let ttl = u64::try_from(expires_at.timestamp_millis() - now_ms)
                    .unwrap_or(1)
                    .max(1);
                let _ = self.set_flag(jti, ttl).await;
            }
            return Ok(true);
        }
        if shared_failed {
            // Without a shared flag answer we cannot prove a revocation written by another plane
            // is absent: fail closed rather than accept the session.
            return Err(api_error(AuthError::auth_state_unavailable()));
        }
        Ok(false)
    }

    /// `revokeSession(jti, expiresAtSeconds)`: shared flag + durable row.
    ///
    /// When the shared store is configured, its write is what makes the revocation cross-plane.
    /// The call fails closed with `503 AUTH_STATE_UNAVAILABLE` when the shared store did not
    /// accept the flag (even if the local row was written), so a logout cannot report success
    /// while the other plane would still accept the token. If only the local durable row fails
    /// after the shared flag was set, the revocation is still effective on both planes and the
    /// failure is logged.
    ///
    /// # Errors
    /// `503 AUTH_STATE_UNAVAILABLE` when no shared/durable authority accepted the revocation.
    pub async fn revoke(
        &self,
        jti: &str,
        expires_at_seconds: i64,
        now: DateTime<Utc>,
    ) -> Result<(), ApiError> {
        let now_ms = now.timestamp_millis();
        let entry = RevocationEntry::from_expiry_seconds(jti, expires_at_seconds, now_ms);
        let ttl_ms = entry.remaining_ms(now_ms).max(1);
        let has_shared = self.has_shared_store();
        let shared = self.set_flag(jti, ttl_ms).await;
        let flagged = match &shared {
            // With no shared store configured the durable row is the only authority: never count
            // the no-op flag write as a successful shared revocation.
            Ok(()) if has_shared => true,
            Ok(()) => false,
            Err(error) => {
                tracing::warn!(error = %error, "shared session-revocation flag write failed");
                false
            }
        };
        let durable = pg_db::upsert_session_revocation(
            &self.pool,
            jti,
            DateTime::<Utc>::from_timestamp_millis(entry.expires_at_ms)
                .unwrap_or_else(|| now + chrono::Duration::hours(12)),
        )
        .await;
        match (flagged, durable) {
            (true, Ok(())) => {}
            (true, Err(error)) => {
                tracing::warn!(
                    error = %crate::security::pan::redact_text(&error.to_string()),
                    "session revocation stored in the shared flag only; the durable copy failed"
                );
            }
            (false, Ok(())) if !self.has_shared_store() => {}
            (false, _) => {
                // A configured shared store did not accept the flag: the other plane would not
                // see this revocation. Fail closed so the client knows logout did not complete.
                return Err(api_error(AuthError::auth_state_unavailable()));
            }
        }
        // Prune expired rows ~1 in 50 like the TS helper.
        let sample = pg_domain_auth::api_token::random_bytes()[0] % 50;
        if pg_redis::revocation::should_prune(u32::from(sample)) {
            let _ = pg_db::prune_expired_revocations(&self.pool, now).await;
        }
        Ok(())
    }

    /// Store a plane-neutral authoritative auth-context snapshot (used by the Sandbox mirror
    /// when Live introspection is not configured).
    async fn put_context(
        &self,
        user_id: Uuid,
        context: &AuthContextSnapshot,
    ) -> Result<(), AuthStateError> {
        let Some(state) = &self.state else {
            return Err(AuthStateError::new("no shared auth store"));
        };
        if !state.supports_values() {
            return Err(AuthStateError::new("shared store has no value support"));
        }
        let payload = serde_json::to_string(context)
            .map_err(|error| AuthStateError::new(error.to_string()))?;
        state
            .set_value(&auth_context_key(user_id), &payload, AUTH_CONTEXT_TTL_MS)
            .await
    }

    async fn get_context(
        &self,
        user_id: Uuid,
    ) -> Result<Option<AuthContextSnapshot>, AuthStateError> {
        let Some(state) = &self.state else {
            return Err(AuthStateError::new("no shared auth store"));
        };
        if !state.supports_values() {
            return Err(AuthStateError::new("shared store has no value support"));
        }
        match state.get_value(&auth_context_key(user_id)).await? {
            None => Ok(None),
            Some(payload) => serde_json::from_str::<AuthContextSnapshot>(&payload)
                .map(Some)
                .map_err(|error| AuthStateError::new(error.to_string())),
        }
    }

    async fn clear_context(&self, user_id: Uuid) -> Result<(), AuthStateError> {
        let Some(state) = &self.state else {
            return Ok(());
        };
        state.del(&[auth_context_key(user_id)]).await
    }
}

/// Shared auth-context snapshot key on the plane-neutral auth store.
const AUTH_CONTEXT_KEY_PREFIX: &str = "pgauth:context:";
/// Bound the snapshot lifetime: at least the 12 h absolute session lifetime; Live republishes
/// on login, refresh rotation, security changes and active requests.
const AUTH_CONTEXT_TTL_MS: u64 = 13 * 60 * 60 * 1000;
/// Plane-neutral shared key for the Live core's public Ed25519 JWKS. Sandbox merges these public
/// keys so it can verify Live-signed EdDSA sessions while its own signing key stays plane-scoped.
const LIVE_SHARED_JWKS_KEY: &str = "pgauth:jwks:live";
const LIVE_SHARED_JWKS_TTL_MS: u64 = 10 * 365 * 24 * 60 * 60 * 1000;

fn auth_context_key(user_id: Uuid) -> String {
    format!("{AUTH_CONTEXT_KEY_PREFIX}{user_id}")
}

/// The authoritative user/merchant auth context copied across the Live → Sandbox bridge.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuthContextSnapshot {
    pub user_id: String,
    pub status: String,
    pub role: String,
    pub merchant_id: Option<String>,
    pub authorities: Vec<String>,
    pub app_scope_ids: Vec<String>,
    pub mfa_required: bool,
    pub is_maker: bool,
    pub is_checker: bool,
    pub sessions_invalid_before_ms: Option<i64>,
    pub merchant_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merchant_trade_name: Option<String>,
    pub updated_at_ms: i64,
    /// Last authenticated activity observed by the authoritative (Live) core; used by the
    /// Sandbox snapshot bridge to enforce the same idle timeout without guessing from `updated_at`.
    #[serde(default)]
    pub last_activity_at_ms: Option<i64>,
}

/// Maximum tolerated future clock skew of a shared auth-context snapshot timestamp.
const SNAPSHOT_MAX_FUTURE_SKEW_MS: i64 = 60_000;

/// A shared snapshot must carry a real publication timestamp and be at most one channel idle
/// window old. Deployed Test/Production/Live mirrors fail closed on missing or stale snapshots;
/// local development can only use the explicit claims fallback when the snapshot is absent.
fn snapshot_is_fresh(context: &AuthContextSnapshot, now: DateTime<Utc>, channel: Channel) -> bool {
    if context.updated_at_ms <= 0 {
        return false;
    }
    let now_ms = now.timestamp_millis();
    let max_age_ms = SessionLifecyclePolicy::for_channel(channel)
        .idle_timeout_seconds
        .saturating_mul(1_000)
        .max(60_000);
    let age_ms = now_ms.saturating_sub(context.updated_at_ms);
    let future_ms = context.updated_at_ms.saturating_sub(now_ms);
    age_ms <= max_age_ms && future_ms <= SNAPSHOT_MAX_FUTURE_SKEW_MS
}

/// Response of `POST /internal/auth/introspect` and the input to the Sandbox mirror.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntrospectionResponse {
    pub active: bool,
    #[serde(flatten)]
    pub context: AuthContextSnapshot,
    pub channel: String,
    pub jti: String,
    pub exp: i64,
    pub iat: i64,
    pub iat_ms: i64,
    pub mfa_completed: bool,
    pub plane: Option<String>,
}

/// How the Sandbox core establishes the authoritative identity of a Live session.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MirrorMode {
    Live,
    /// Live mTLS introspection (authoritative, fail-closed).
    Introspect {
        url: String,
    },
    /// Plane-neutral shared auth-context snapshot published by Live (with a development/test
    /// claims fallback when no snapshot exists yet; production/staging fail closed).
    SharedSnapshot,
}

/// Process-wide session signing and verification runtime (`E-SEC-01`).
///
/// The Ed25519 private key exists only here; `session_signing_keys` holds the public JWK. The
/// verifier cache is rebuilt from the database on boot, on an unknown `kid` and on demand, so a
/// key rotated on another node is picked up without a restart while old keys stay published for the
/// overlap window.
struct SessionRuntime {
    /// `None` keeps the HS256-only posture (the flag is off or the key failed to load).
    manager: Option<SessionKeyManager>,
    /// Set after the public JWK was written to `session_signing_keys` by this process.
    registered: OnceLock<()>,
    verifier: StdRwLock<Option<SessionVerifier>>,
    jwks: StdRwLock<JsonWebKeySet>,
    /// This plane's own + database-loaded keys, without the cross-plane Live shared set. Used to
    /// rebuild the Sandbox verifier so removed Live keys are dropped instead of accumulating.
    local_jwks: StdRwLock<JsonWebKeySet>,
    last_refresh: StdMutex<Option<Instant>>,
    refresh_enabled: bool,
    refresh_ttl_seconds: i64,
}

impl std::fmt::Debug for SessionRuntime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SessionRuntime")
            .field("signing", &self.manager.is_some())
            .field("registered", &self.registered.get().is_some())
            .field("jwks_keys", &self.cached_jwks().keys.len())
            .field("refresh_enabled", &self.refresh_enabled)
            .finish()
    }
}

impl SessionRuntime {
    fn from_environment(plane: ExecutionPlane) -> Self {
        // `.env`, process environment and systemd credentials, exactly like `pg_config::Env`
        // (the process environment alone would miss a deploy's `.env` file).
        let env = pg_config::Env::load_default().unwrap_or_else(|_| pg_config::Env::process());
        let mut values = BTreeMap::new();
        for key in [
            pg_domain_auth::SESSION_SIGNING_V2_ENABLED_ENV,
            pg_domain_auth::SESSION_SIGNING_ED25519_SEED_ENV,
            pg_domain_auth::SESSION_SIGNING_ED25519_SEED_LIVE_ENV,
            pg_domain_auth::SESSION_SIGNING_ED25519_SEED_SANDBOX_ENV,
            pg_domain_auth::SESSION_SIGNING_KEY_ID_ENV,
            pg_domain_auth::SESSION_REFRESH_TOKENS_ENABLED_ENV,
            pg_domain_auth::SESSION_REFRESH_TTL_SECONDS_ENV,
        ] {
            if let Some(value) = env.get(key) {
                values.insert(key.to_owned(), value);
            }
        }
        let settings = SessionSigningSettings::from_map(&values);
        let plane_name = match plane {
            ExecutionPlane::Live => "LIVE",
            ExecutionPlane::Sandbox => "SANDBOX",
        };
        let manager = match settings.load_keypair_for_plane(&values, plane_name) {
            Ok(keypair) => keypair.map(SessionKeyManager::new),
            Err(error) => {
                // A misconfigured v2 switch never silently degrades to an ephemeral key: the
                // process keeps HS256 (dual-accept keeps working) and the error is loud.
                tracing::error!(
                    code = error.code,
                    "session signing v2 is enabled but its plane key could not be loaded; \
                     sessions stay on HS256 until SESSION_SIGNING_ED25519_SEED is fixed"
                );
                None
            }
        };
        let local_jwks = manager
            .as_ref()
            .map(SessionKeyManager::jwks)
            .unwrap_or_default();
        Self {
            manager,
            registered: OnceLock::new(),
            verifier: StdRwLock::new(None),
            jwks: StdRwLock::new(local_jwks.clone()),
            local_jwks: StdRwLock::new(local_jwks),
            last_refresh: StdMutex::new(None),
            refresh_enabled: settings.refresh_tokens_enabled(),
            refresh_ttl_seconds: settings.refresh_ttl_seconds(),
        }
    }

    fn cached_jwks(&self) -> JsonWebKeySet {
        self.jwks
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    fn has_verifier(&self) -> bool {
        self.verifier
            .read()
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }

    fn refresh_allowed(&self) -> bool {
        let last = *self
            .last_refresh
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        last.is_none_or(|at| at.elapsed() >= JWKS_REFRESH_COOLDOWN)
    }

    fn mark_refreshed(&self) {
        *self
            .last_refresh
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(Instant::now());
    }
}

/// Minimum spacing between database JWKS reloads triggered by an unknown `kid`.
const JWKS_REFRESH_COOLDOWN: Duration = Duration::from_secs(30);

/// Minimum spacing between `access_tokens.last_used_at` updates per token.
const TOKEN_TOUCH_DEBOUNCE_WINDOW: Duration = Duration::from_secs(60);
const TOKEN_TOUCH_SHARDS: usize = 16;
const TOKEN_TOUCH_MAX_ENTRIES_PER_SHARD: usize = 4_096;

/// Sharded in-memory debouncer for `pg_db::touch_access_token`.
struct TokenTouchDebouncer {
    shards:
        [parking_lot::Mutex<std::collections::HashMap<uuid::Uuid, Instant>>; TOKEN_TOUCH_SHARDS],
}

impl Default for TokenTouchDebouncer {
    fn default() -> Self {
        Self {
            shards: std::array::from_fn(|_| {
                parking_lot::Mutex::new(std::collections::HashMap::new())
            }),
        }
    }
}

impl TokenTouchDebouncer {
    fn should_touch(&self, token_id: uuid::Uuid, now: Instant) -> bool {
        let shard_idx = (token_id.as_u128() as usize) & (TOKEN_TOUCH_SHARDS - 1);
        let mut guard = self.shards[shard_idx].lock();
        if let Some(&last) = guard.get(&token_id) {
            if now.saturating_duration_since(last) < TOKEN_TOUCH_DEBOUNCE_WINDOW {
                return false;
            }
        }
        if guard.len() >= TOKEN_TOUCH_MAX_ENTRIES_PER_SHARD && !guard.contains_key(&token_id) {
            guard.retain(|_, last| {
                now.saturating_duration_since(*last) < TOKEN_TOUCH_DEBOUNCE_WINDOW
            });
            if guard.len() >= TOKEN_TOUCH_MAX_ENTRIES_PER_SHARD {
                guard.clear();
            }
        }
        guard.insert(token_id, now);
        true
    }
}

/// How this process enforces session revocations across execution planes at boot.
///
/// A shared cross-plane store is mandatory for Sandbox/multi-plane and for staging/production
/// deployments. Durable-table-only mode is a clearly logged local single-plane development/test
/// allowance; it is never a silent fallback for a Sandbox, multi-plane or deployed process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevocationBootDecision {
    /// A shared (plane-neutral) store was constructed; revocations are cross-plane. A lazy
    /// connection that cannot reach Redis at boot still fails closed on reads/writes.
    Shared,
    /// Local single-plane Live development/test with no shared Redis configured: durable
    /// `session_revocations` rows are the complete revocation view (logged loudly).
    DurableOnly,
    /// Shared revocation cannot be established in this non-production posture: boot may continue
    /// for handler/test availability, but every session revocation lookup/write is denied with
    /// `503 AUTH_STATE_UNAVAILABLE` (fail closed) until restart with a working shared store.
    FailClosed,
    /// Shared revocation is required and cannot be established: refuse to boot.
    RefuseBoot,
}

/// Classify the revocation store posture for one core process.
///
/// This is deliberately pure so boot policy is testable without Redis or PostgreSQL.
#[must_use]
pub fn classify_revocation_boot(
    plane: ExecutionPlane,
    deployment_environment: DeploymentEnvironment,
    shared_configured: bool,
    shared_connection_available: bool,
) -> RevocationBootDecision {
    if shared_connection_available {
        return RevocationBootDecision::Shared;
    }
    let non_production = matches!(
        deployment_environment,
        DeploymentEnvironment::Development | DeploymentEnvironment::Test
    );
    let single_plane_local_dev =
        plane == ExecutionPlane::Live && non_production && !shared_configured;
    if single_plane_local_dev {
        return RevocationBootDecision::DurableOnly;
    }
    if non_production {
        // Sandbox/multi-plane in development/test, or a shared Redis that was configured but could
        // not be established: deny sessions fail-closed instead of silently using durable-only.
        return RevocationBootDecision::FailClosed;
    }
    // Staging/production always requires the shared revocation store.
    RevocationBootDecision::RefuseBoot
}

/// A boot-time failure constructing the authenticator.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct AuthStartupError {
    pub message: String,
}

impl AuthStartupError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Fail-closed shared auth-state placeholder used when a non-production Sandbox/configured core
/// cannot establish its cross-plane revocation store at boot. Every flag/value operation errors,
/// so `RevocationStore` denies sessions (`503 AUTH_STATE_UNAVAILABLE`) rather than degrading to
/// durable-only rows that the other plane can never see.
struct UnavailableAuthStateStore {
    reason: String,
}

impl std::fmt::Debug for UnavailableAuthStateStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UnavailableAuthStateStore")
            .finish_non_exhaustive()
    }
}

impl UnavailableAuthStateStore {
    fn error(&self) -> AuthStateError {
        AuthStateError::new(self.reason.clone())
    }
}

#[async_trait::async_trait]
impl AuthStateStore for UnavailableAuthStateStore {
    async fn incr_window(&self, _key: &str, _window_ms: u64) -> Result<u64, AuthStateError> {
        Err(self.error())
    }

    async fn set_flag(&self, _key: &str, _ttl_ms: u64) -> Result<(), AuthStateError> {
        Err(self.error())
    }

    async fn flag_remaining_ms(&self, _key: &str) -> Result<u64, AuthStateError> {
        Err(self.error())
    }

    async fn del(&self, _keys: &[String]) -> Result<(), AuthStateError> {
        Err(self.error())
    }

    async fn clear(&self) -> Result<(), AuthStateError> {
        Err(self.error())
    }

    async fn set_value(
        &self,
        _key: &str,
        _value: &str,
        _ttl_ms: u64,
    ) -> Result<(), AuthStateError> {
        Err(self.error())
    }

    async fn get_value(&self, _key: &str) -> Result<Option<String>, AuthStateError> {
        Err(self.error())
    }
}

/// Read the deployment profile from the same keys `CoreConfig` uses.
fn deployment_environment_from_env(env: &pg_config::Env) -> DeploymentEnvironment {
    let raw = env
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
    DeploymentEnvironment::parse(&raw).unwrap_or(DeploymentEnvironment::Development)
}

/// Whether a shared revocation URL is configured in the environment.
#[must_use]
pub fn shared_revocation_configured(env: &pg_config::Env) -> bool {
    env.get_non_empty("AUTH_REVOCATION_REDIS_URL").is_some()
        || env.get_non_empty("REDIS_URL").is_some()
        || env
            .get_non_empty("REDIS_NODES")
            .is_some_and(|nodes| nodes.split(',').any(|node| !node.trim().is_empty()))
}

/// Parse a truthy flag without panicking on malformed input; malformed values fail closed.
fn env_truthy(env: &pg_config::Env, key: &str) -> Option<bool> {
    let value = env.get_non_empty(key)?;
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => Some(false),
    }
}

/// Claims-only fallback for the Sandbox shared-snapshot bridge is restricted to an explicit local
/// development posture: never a deployed Test server, staging, production, or an introspection
/// deployment. The defaults fail closed.
#[must_use]
pub fn claims_fallback_allowed_for(
    env: &pg_config::Env,
    plane: ExecutionPlane,
    deployment_environment: DeploymentEnvironment,
) -> bool {
    if plane != ExecutionPlane::Sandbox {
        return false;
    }
    if deployment_environment != DeploymentEnvironment::Development {
        return false;
    }
    // An explicit introspection URL means the process must resolve through Live mTLS
    // introspection, not trust signed claims directly.
    if env
        .get_non_empty("LIVE_AUTH_INTROSPECT_URL")
        .or_else(|| env.get_non_empty("LIVE_AUTH_INTROSPECTION_URL"))
        .is_some()
    {
        return false;
    }
    // When the shared revocation/auth-state store is configured, a Live-published snapshot is
    // expected; a missing/stale snapshot must fail closed rather than trust signed claims.
    if shared_revocation_configured(env) {
        return false;
    }
    // A deployed test-server `NODE_ENV=test` is never a local development fallback, even with the
    // explicit flag: tests use explicit auth state and must exercise snapshot freshness/status.
    if env
        .get_non_empty("NODE_ENV")
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("test"))
    {
        return false;
    }
    if let Some(explicit) = env_truthy(env, "AUTH_CLAIMS_FALLBACK_ALLOWED") {
        return explicit;
    }
    // No default fallback: require an explicit local development `NODE_ENV=development` posture.
    env.get_non_empty("NODE_ENV").is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "development" | "local" | "dev"
        )
    })
}

/// Verified session claims attached to the request by [`AuthService::authenticate_request`].
#[derive(Debug, Clone)]
pub struct VerifiedSessionExtension(pub pg_domain_auth::VerifiedSession);

/// Read the verified session claims attached during authentication, if any.
#[must_use]
pub fn verified_session_from_request(
    request: &HttpRequest,
) -> Option<pg_domain_auth::VerifiedSession> {
    request
        .extensions()
        .get::<VerifiedSessionExtension>()
        .map(|ext| ext.0.clone())
}

/// The authenticator of one process.
#[derive(Clone)]
pub struct AuthService {
    pool: sqlx::PgPool,
    master_key: String,
    plane: ExecutionPlane,
    deployment_environment: DeploymentEnvironment,
    auth_state: Arc<dyn AuthStateStore>,
    revocations: RevocationStore,
    session: Arc<SessionRuntime>,
    touch_debouncer: Arc<TokenTouchDebouncer>,
    activity_debouncer: Arc<TokenTouchDebouncer>,
    mirror_mode: MirrorMode,
    claims_fallback_allowed: bool,
    introspect_client: Option<reqwest::Client>,
}

impl std::fmt::Debug for AuthService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AuthService")
            .field("plane", &self.plane)
            .field("session", &self.session)
            .field("mirror_mode", &self.mirror_mode)
            .finish_non_exhaustive()
    }
}

impl AuthService {
    /// Build the authenticator with a fail-closed revocation boot policy.
    ///
    /// `redis` is the process connection manager (`state.rs` connects it from `REDIS_URL`). The
    /// throttle store keeps the TS `FallbackAuthStateStore` (availability over strictness for
    /// login/MFA counters). Session revocations deliberately do **not** use that fallback: they
    /// use a plane-neutral shared Redis logical DB (DB 0, or `AUTH_REVOCATION_REDIS_URL`) with
    /// fail-closed reads/writes (`P3-T02`, `AD-12`, finding 7).
    ///
    /// # Errors
    /// [`AuthStartupError`] when a staging/production deployment or required shared-revocation
    /// posture cannot establish the shared store.
    pub fn try_new(
        pool: sqlx::PgPool,
        master_key: String,
        plane: ExecutionPlane,
        deployment_environment: DeploymentEnvironment,
        redis: Option<ConnectionManager>,
        redis_configured: bool,
    ) -> Result<Self, AuthStartupError> {
        let env = pg_config::Env::load_default().unwrap_or_else(|_| pg_config::Env::process());
        let shared_configured =
            redis_configured || redis.is_some() || shared_revocation_configured(&env);
        // `state.rs` owns the normal `REDIS_URL`/`REDIS_NODES` connection and passes it as `redis`.
        // Only the dedicated `AUTH_REVOCATION_REDIS_URL` (which the operational Redis connection
        // does not open) is built here; an absent `redis` must count as unavailable, not silently
        // become another lazy connection from the process environment.
        let shared_connection = if env.get_non_empty("AUTH_REVOCATION_REDIS_URL").is_some() {
            shared_revocation_connection_from_env(&env).or_else(|| redis.clone())
        } else {
            redis.clone()
        };
        // Login/MFA throttles share one authority across replicas and fail closed when the
        // configured shared store is unavailable: never silently degrade to a per-process
        // memory window (finding RL-02 / AUTH-04).
        let auth_state: Arc<dyn AuthStateStore> = match redis {
            Some(connection) => Arc::new(RedisAuthStateStore::new(connection)),
            None if redis_configured || shared_configured => Arc::new(UnavailableAuthStateStore {
                reason: "shared auth throttle store unavailable at boot".to_owned(),
            }),
            None => Arc::new(pg_redis::auth_state::MemoryAuthStateStore::default()),
        };
        let decision = classify_revocation_boot(
            plane,
            deployment_environment,
            shared_configured,
            shared_connection.is_some(),
        );
        let revocations = match decision {
            RevocationBootDecision::Shared => {
                // `classify_revocation_boot` only returns `Shared` with a connection. If a lazy
                // connection is installed because boot-time `connect_redis` failed, every
                // revocation lookup/write inside `RevocationStore` still fails closed (503).
                let connection = shared_connection.ok_or_else(|| {
                    AuthStartupError::new("shared revocation connection disappeared")
                })?;
                RevocationStore::new(pool.clone(), Some(connection))
            }
            RevocationBootDecision::DurableOnly => {
                tracing::warn!(
                    plane = plane.as_str(),
                    deployment = deployment_environment.as_str(),
                    "session revocation uses durable-only mode (no shared cross-plane store \
                     configured); this is allowed only for a single-plane local development/test \
                     Live process and is NOT cross-plane revocation"
                );
                RevocationStore::durable_only(pool.clone())
            }
            RevocationBootDecision::FailClosed => {
                let reason = format!(
                    "shared session-revocation store unavailable at boot (plane {}, deployment {})",
                    plane.as_str(),
                    deployment_environment.as_str()
                );
                tracing::warn!(
                    plane = plane.as_str(),
                    deployment = deployment_environment.as_str(),
                    "shared session revocation is unavailable; failing closed (denying sessions \
                     until the shared store is reachable)"
                );
                RevocationStore::with_auth_state(
                    pool.clone(),
                    Arc::new(UnavailableAuthStateStore { reason }),
                )
            }
            RevocationBootDecision::RefuseBoot => {
                return Err(AuthStartupError::new(format!(
                    "refusing to boot: a shared cross-plane session-revocation store is required \
                     on plane {} in deployment {} (configure REDIS_URL or \
                     AUTH_REVOCATION_REDIS_URL; durable-only is never allowed here)",
                    plane.as_str(),
                    deployment_environment.as_str()
                )));
            }
        };
        Ok(Self::assemble(
            pool,
            master_key,
            plane,
            deployment_environment,
            auth_state,
            revocations,
        ))
    }

    /// Build the authenticator for tests and embedders from the environment-derived deployment
    /// profile, panicking if the deployment refuses boot. Production/state wiring calls
    /// [`AuthService::try_new`] with the explicit `CoreConfig` profile instead.
    #[must_use]
    pub fn new(
        pool: sqlx::PgPool,
        master_key: String,
        plane: ExecutionPlane,
        redis: Option<ConnectionManager>,
    ) -> Self {
        let env = pg_config::Env::load_default().unwrap_or_else(|_| pg_config::Env::process());
        let deployment_environment = deployment_environment_from_env(&env);
        let configured = redis.is_some();
        Self::try_new(
            pool,
            master_key,
            plane,
            deployment_environment,
            redis,
            configured,
        )
        .unwrap_or_else(|error| panic!("auth startup refused: {error}"))
    }

    /// Build the authenticator over an explicit shared auth-state store (tests and a future
    /// composition root that knows whether `REDIS_URL` was configured but unreachable at boot).
    #[must_use]
    pub fn with_auth_state(
        pool: sqlx::PgPool,
        master_key: String,
        plane: ExecutionPlane,
        auth_state: Arc<dyn AuthStateStore>,
    ) -> Self {
        let env = pg_config::Env::load_default().unwrap_or_else(|_| pg_config::Env::process());
        let deployment_environment = deployment_environment_from_env(&env);
        let revocations = RevocationStore::with_auth_state(pool.clone(), auth_state.clone());
        Self::assemble(
            pool,
            master_key,
            plane,
            deployment_environment,
            auth_state,
            revocations,
        )
    }

    fn assemble(
        pool: sqlx::PgPool,
        master_key: String,
        plane: ExecutionPlane,
        deployment_environment: DeploymentEnvironment,
        auth_state: Arc<dyn AuthStateStore>,
        revocations: RevocationStore,
    ) -> Self {
        let session = Arc::new(SessionRuntime::from_environment(plane));
        // Boot registration: publish the public JWK without waiting for the first login. The
        // process may be built from a synchronous embedder (tests), so spawning is best effort;
        // `initialize_session_signing` performs the same idempotent write on the login paths.
        if session.manager.is_some() {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                let pool = pool.clone();
                let session = session.clone();
                let hs256_master_key = master_key.clone();
                let revocations = revocations.clone();
                handle.spawn(async move {
                    let Some(manager) = session.manager.as_ref() else {
                        return;
                    };
                    if let Err(error) = register_session_signing_key(&pool, manager.keypair()).await
                    {
                        tracing::error!(
                            error = %crate::security::pan::redact_text(&error.to_string()),
                            "session signing key registration failed at boot"
                        );
                        return;
                    }
                    let _ = session.registered.set(());
                    if let Err(error) = load_jwks(&pool, &session, &hs256_master_key).await {
                        tracing::warn!(
                            error = %crate::security::pan::redact_text(&error.to_string()),
                            "initial session JWKS load failed; it is retried on the first session"
                        );
                    } else {
                        publish_live_shared_jwks(&revocations, &session).await;
                    }
                });
            }
        }
        let env = pg_config::Env::load_default().unwrap_or_else(|_| pg_config::Env::process());
        let (mirror_mode, introspection_url) = resolve_mirror_mode(plane, &env);
        let claims_fallback_allowed =
            claims_fallback_allowed_for(&env, plane, deployment_environment);
        let introspect_client = if introspection_url.is_some() {
            build_introspection_client(&env)
        } else {
            None
        };
        Self {
            revocations,
            pool,
            master_key,
            plane,
            deployment_environment,
            auth_state,
            session,
            touch_debouncer: Arc::new(TokenTouchDebouncer::default()),
            activity_debouncer: Arc::new(TokenTouchDebouncer::default()),
            mirror_mode,
            claims_fallback_allowed,
            introspect_client,
        }
    }

    #[must_use]
    pub fn plane(&self) -> ExecutionPlane {
        self.plane
    }

    /// True when this process has a shared cross-plane revocation store (or the fail-closed
    /// placeholder standing in for one). `false` means the logged durable-only development mode.
    #[must_use]
    pub fn has_shared_revocation_store(&self) -> bool {
        self.revocations.has_shared_store()
    }

    /// Whether deployed snapshot freshness/status enforcement is active for the Sandbox bridge.
    #[must_use]
    pub fn claims_fallback_allowed(&self) -> bool {
        self.claims_fallback_allowed
    }

    /// The deployment profile this authenticator was built for.
    #[must_use]
    pub fn deployment_environment(&self) -> DeploymentEnvironment {
        self.deployment_environment
    }

    /// True when this process signs with Ed25519 (`SESSION_SIGNING_V2_ENABLED` and a valid seed).
    ///
    /// Kept as a diagnostics hook for `/health`/admin status endpoints.
    #[allow(dead_code)]
    #[must_use]
    pub fn session_signing_v2_enabled(&self) -> bool {
        self.session.manager.is_some()
    }

    /// True when refresh-token families are issued on this deployment.
    #[must_use]
    pub fn refresh_tokens_enabled(&self) -> bool {
        self.session.refresh_enabled
    }

    /// Refresh-token lifetime in seconds (`SESSION_REFRESH_TTL_SECONDS`).
    #[must_use]
    pub fn refresh_ttl_seconds(&self) -> i64 {
        self.session.refresh_ttl_seconds
    }

    /// Register this process's public JWK (idempotent) and load the active JWKS.
    ///
    /// Login handlers call this before minting a session so an EdDSA token is never issued before
    /// its verifying key is published. A deployment that enables v2 should also call it once from
    /// its composition root so rotation happens even with zero logins.
    pub async fn initialize_session_signing(&self) -> Result<(), ApiError> {
        let Some(manager) = &self.session.manager else {
            // HS256 posture: nothing to publish. Verification still loads a JWKS lazily if an
            // EdDSA token from a previous deployment or another node arrives.
            return Ok(());
        };
        register_session_signing_key(&self.pool, manager.keypair())
            .await
            .map_err(db_error)?;
        let _ = self.session.registered.set(());
        load_jwks(&self.pool, &self.session, &self.master_key)
            .await
            .map_err(db_error)?;
        if self.plane == ExecutionPlane::Live {
            publish_live_shared_jwks(&self.revocations, &self.session).await;
        }
        Ok(())
    }

    /// The public JWKS this process publishes (own key first, then every active key).
    ///
    /// The `GET /internal/auth/jwks.json` route is owned by `merchant_evolution.rs`; switching it
    /// to this method replaces its per-request database query with the cached document.
    #[allow(dead_code)]
    pub async fn jwks_document(&self) -> JsonWebKeySet {
        let verifier_missing = self
            .session
            .verifier
            .read()
            .map(|guard| guard.is_none())
            .unwrap_or(true);
        if verifier_missing && self.session.refresh_allowed() {
            if let Err(error) = load_jwks(&self.pool, &self.session, &self.master_key).await {
                tracing::warn!(
                    error = %crate::security::pan::redact_text(&error.to_string()),
                    "session JWKS could not be loaded for the JWKS document"
                );
            }
        }
        self.session.cached_jwks()
    }

    /// Sign a session: EdDSA once this process has published its key, HS256 otherwise.
    ///
    /// Every token this process mints carries the execution-plane claim (`pln`); Live refuses a
    /// token stamped SANDBOX and the Sandbox key is domain-separated from Live's (`P3-T02`,
    /// finding 14).
    pub fn sign_session(&self, claims: &SessionClaims) -> Result<String, AuthError> {
        let mut claims = claims.clone();
        if claims.plane.is_none() {
            claims.plane = Some(match self.plane {
                ExecutionPlane::Live => "LIVE".to_owned(),
                ExecutionPlane::Sandbox => "SANDBOX".to_owned(),
            });
        }
        if let (Some(manager), true) = (
            &self.session.manager,
            self.session.registered.get().is_some(),
        ) {
            let prepared = claims.prepared(Utc::now())?;
            return sign_session_eddsa(&prepared, manager.keypair());
        }
        // Plane-scoped HS256 key derivation: Sandbox-minted tokens are signed with a
        // domain-separated key Live never accepts, while Sandbox still verifies Live tokens with
        // the shared base key (bridge verification).
        let sandbox_key = (self.plane == ExecutionPlane::Sandbox)
            .then(|| pg_domain_auth::plane_scoped_seed(&self.master_key, "SANDBOX_HS256"));
        let signing_key = sandbox_key.as_deref().unwrap_or(&self.master_key);
        pg_domain_auth::sign_session(&claims, signing_key)
    }

    /// Cached verifier chain (signature only; revocation and the user row come later).
    fn verify_session_cached(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<VerifiedSession, AuthError> {
        {
            let guard = self
                .session
                .verifier
                .read()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Some(verifier) = guard.as_ref() {
                return verifier.verify(token, None, now, None);
            }
        }
        // No JWKS has ever been loaded: HS256 is the only readable format.
        if session_algorithm(token)? != "HS256" {
            return Err(AuthError::session_invalid());
        }
        verify_session(token, &self.master_key, None, now)
    }

    /// Merge the Live core's published public JWKS into this Sandbox process's verifier so
    /// EdDSA sessions signed with Live's plane-scoped key still verify across the plane bridge.
    async fn merge_live_shared_jwks(&self) {
        let Some(state) = &self.revocations.state else {
            return;
        };
        if !state.supports_values() {
            return;
        }
        // Always rebuild from this plane's own keys and the current shared Live document. Keys
        // that Live rotated away or removed are therefore dropped instead of staying trusted for
        // the process lifetime. Shared-store read errors keep the previous cache (availability);
        // a missing/expired or unreadable value removes stale cross-plane keys (fail shut).
        let live = match state.get_value(LIVE_SHARED_JWKS_KEY).await {
            Ok(Some(raw)) => serde_json::from_str::<JsonWebKeySet>(&raw).unwrap_or_default(),
            Ok(None) => JsonWebKeySet::default(),
            Err(_) => return,
        };
        let mut current = self
            .session
            .local_jwks
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone();
        if let Some(manager) = &self.session.manager {
            let own = manager.current_jwk();
            if !current.keys.iter().any(|existing| existing.kid == own.kid) {
                current.keys.insert(0, own);
            }
        }
        for key in live.keys {
            if !current.keys.iter().any(|existing| existing.kid == key.kid) {
                current.keys.push(key);
            }
        }
        let verifier = (self.session.manager.is_some() || !current.keys.is_empty()).then(|| {
            SessionVerifier::new(
                SessionVerifyMode::DualAccept,
                Some(self.master_key.clone()),
                current.clone(),
            )
        });
        *self
            .session
            .jwks
            .write()
            .unwrap_or_else(|poison| poison.into_inner()) = current;
        *self
            .session
            .verifier
            .write()
            .unwrap_or_else(|poison| poison.into_inner()) = verifier;
    }

    /// Verify a session, refreshing the JWKS once when an `EdDSA` token names an unknown key.
    async fn verify_session_token(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<VerifiedSession, AuthError> {
        let algorithm = session_algorithm(token)?;
        if !self.session.has_verifier() {
            let _ = load_jwks(&self.pool, &self.session, &self.master_key).await;
        }
        if self.plane == ExecutionPlane::Sandbox && algorithm == "EdDSA" {
            self.merge_live_shared_jwks().await;
        }
        match self.verify_session_cached(token, now) {
            Ok(verified) => Ok(verified),
            Err(error) if algorithm == "EdDSA" && self.session.refresh_allowed() => {
                if load_jwks(&self.pool, &self.session, &self.master_key)
                    .await
                    .is_err()
                {
                    return Err(error);
                }
                if self.plane == ExecutionPlane::Sandbox {
                    self.merge_live_shared_jwks().await;
                }
                match self.verify_session_cached(token, now) {
                    Ok(verified) => Ok(verified),
                    Err(_) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// Verify a session locally and enforce the plane claim.
    async fn verify_and_check_plane(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<VerifiedSession, ApiError> {
        let verified = self
            .verify_session_token(token, now)
            .await
            .map_err(api_error)?;
        match self.plane {
            ExecutionPlane::Live => {
                if verified.claims.plane.as_deref() == Some("SANDBOX") {
                    return Err(api_error(AuthError::sandbox_token_on_live_plane()));
                }
            }
            ExecutionPlane::Sandbox => {
                // A Sandbox-minted token is never accepted by the Sandbox plane either; sessions
                // are minted on Live and bridged. Legacy tokens carry no plane claim.
                if verified.claims.plane.as_deref() == Some("SANDBOX") {
                    return Err(api_error(AuthError::session_invalid()));
                }
            }
        }
        Ok(verified)
    }

    /// The shared throttle/revocation state (`getAuthStateStore()`).
    #[must_use]
    pub fn auth_state(&self) -> &dyn AuthStateStore {
        self.auth_state.as_ref()
    }

    #[must_use]
    pub fn revocations(&self) -> &RevocationStore {
        &self.revocations
    }

    /// Verify the bearer session token again for a route guard that only has the resolved
    /// [`Principal`] (the MFA re-check of S-SEC-04). The token already passed
    /// [`AuthService::authenticate`]; this is a signature/claims read, not a new authority.
    ///
    /// # Errors
    /// `401 SESSION_INVALID` when the token is not a valid session (API tokens never reach this
    /// helper: the route guard skips them explicitly).
    pub fn verify_session_claims(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<pg_domain_auth::VerifiedSession, ApiError> {
        self.verify_session_cached(token, now)
            .map_err(|_| api_error(AuthError::session_invalid()))
    }

    /// `users.mfaRequired` for the principal's user, read on demand by the MFA route guard.
    pub async fn mfa_required_for(&self, principal: &Principal) -> Result<bool, ApiError> {
        let Some(user_id) = principal.user_id.as_deref() else {
            return Err(api_error(AuthError::session_user_missing()));
        };
        let id = user_id
            .parse::<uuid::Uuid>()
            .map_err(|_| api_error(AuthError::session_user_missing()))?;
        let user = pg_db::find_user(&self.pool, id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| api_error(AuthError::session_user_missing()))?;
        Ok(user.mfa_required)
    }

    // Fetch the public shop name with the existing status check, without copying contact data.
    async fn merchant_identity(&self, id: Uuid) -> Result<Option<(String, String)>, DbError> {
        Ok(
            sqlx::query_as("SELECT status::text, trade_name FROM merchants WHERE id = $1")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    /// Snapshot of the authoritative Live auth context for a user and their shop.
    fn context_snapshot(
        &self,
        user: &UserRow,
        merchant: Option<(String, String)>,
        now: DateTime<Utc>,
    ) -> AuthContextSnapshot {
        let authorities = parse_authorities(&user.authorities_map);
        let app_scope_ids = string_array(&user.app_scope_ids);
        AuthContextSnapshot {
            user_id: user.id.to_string(),
            status: user.status.clone(),
            role: user.role.clone(),
            merchant_id: user.merchant_id.map(|id| id.to_string()),
            authorities,
            app_scope_ids,
            mfa_required: user.mfa_required,
            is_maker: user.is_maker,
            is_checker: user.is_checker,
            sessions_invalid_before_ms: user
                .sessions_invalid_before
                .map(|at| at.timestamp_millis()),
            merchant_status: merchant.as_ref().map(|(status, _)| status.clone()),
            merchant_trade_name: merchant.map(|(_, name)| name),
            updated_at_ms: now.timestamp_millis(),
            last_activity_at_ms: user.last_activity_at.map(|at| at.timestamp_millis()),
        }
    }

    /// Publish the authoritative auth context to the plane-neutral shared store so the Sandbox
    /// mirror can copy Live status/MFA/maker-checker/authority state without trusting claims.
    ///
    /// Best effort: a shared-store outage is logged and the snapshot is cleared (Sandbox reads
    /// fail closed). It never makes a committed DB mutation report failure.
    pub async fn publish_user_context(&self, user_id: Uuid, now: DateTime<Utc>) {
        if !self.revocations.supports_values() {
            return;
        }
        let Ok(Some(user)) = pg_db::find_user(&self.pool, user_id).await else {
            let _ = self.revocations.clear_context(user_id).await;
            return;
        };
        let merchant = match user.merchant_id {
            Some(merchant_id) => self.merchant_identity(merchant_id).await.ok().flatten(),
            None => None,
        };
        let snapshot = self.context_snapshot(&user, merchant, now);
        if let Err(error) = self.revocations.put_context(user_id, &snapshot).await {
            let _ = self.revocations.clear_context(user_id).await;
            tracing::warn!(
                error = %error,
                user_id = %user_id,
                "failed to publish authoritative auth context to the shared auth store"
            );
        }
    }

    /// Best-effort asynchronous context publication from the request path (debounced by caller
    /// through the shared key write; small JSON SET).
    /// Debounced per-request side effects: the idle-activity timestamp and (Live only) the
    /// plane-neutral auth-context snapshot for the Sandbox mirror.
    fn after_authenticated_async(&self, user_id: Uuid, now: DateTime<Utc>, publish: bool) {
        if !self
            .activity_debouncer
            .should_touch(user_id, Instant::now())
        {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let service = self.clone();
            handle.spawn(async move {
                let _ = pg_db::touch_user_activity(&service.pool, user_id, now).await;
                if publish && service.revocations.supports_values() {
                    service.publish_user_context(user_id, now).await;
                }
            });
        }
    }

    fn touch_activity_async(&self, user_id: Uuid, now: DateTime<Utc>) {
        self.after_authenticated_async(user_id, now, false);
    }

    /// Load the authoritative Live user row and enforce active status, cutoff, merchant status,
    /// absolute lifetime and idle timeout.
    async fn load_live_user(
        &self,
        verified: &VerifiedSession,
        now: DateTime<Utc>,
    ) -> Result<(UserRow, Option<(String, String)>), ApiError> {
        let claims: &SessionClaims = &verified.claims;
        let user_id = claims
            .sub
            .parse::<uuid::Uuid>()
            .map_err(|_| api_error(AuthError::session_user_missing()))?;
        let user = pg_db::find_user(&self.pool, user_id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| api_error(AuthError::session_user_missing()))?;
        if !user.is_active() {
            return Err(api_error(AuthError::session_user_inactive()));
        }
        if let (Some(invalid_before), Some(issued_at)) =
            (user.sessions_invalid_before, claims.issued_at_millis())
        {
            if issued_at <= i128::from(invalid_before.timestamp_millis()) {
                return Err(api_error(AuthError::session_revoked(
                    "The session was invalidated by a security action",
                )));
            }
        }
        let merchant = self.merchant_identity_for_user(&user).await?;
        let issued_at = claims
            .issued_at_millis()
            .and_then(|millis| i64::try_from(millis).ok())
            .and_then(DateTime::<Utc>::from_timestamp_millis)
            .ok_or_else(|| api_error(AuthError::session_invalid()))?;
        let last_activity = user
            .last_activity_at
            .map(|at| at.max(issued_at))
            .unwrap_or(issued_at);
        let channel = claims.channel().unwrap_or(Channel::Admin);
        check_session_liveness_for_claims(
            now,
            claims,
            user.sessions_invalid_before,
            Some(last_activity),
            SessionLifecyclePolicy::for_channel(channel),
        )
        .map_err(api_error)?;
        Ok((user, merchant))
    }

    async fn merchant_identity_for_user(
        &self,
        user: &UserRow,
    ) -> Result<Option<(String, String)>, ApiError> {
        let is_merchant_role = user.role.starts_with("MERCHANT_");
        if !is_merchant_role {
            return Ok(None);
        }
        let Some(merchant_id) = user.merchant_id else {
            // A merchant-channel/role session must always name an active merchant envelope.
            return Err(api_error(AuthError::merchant_not_active("MISSING")));
        };
        let merchant = self
            .merchant_identity(merchant_id)
            .await
            .map_err(db_error)?;
        let status = merchant.as_ref().map(|(status, _)| status.as_str());
        if status != Some("ACTIVE") {
            return Err(api_error(AuthError::merchant_not_active(
                status.unwrap_or("MISSING"),
            )));
        }
        Ok(merchant)
    }

    /// `authenticate(request)`: choose the token family and resolve the principal.
    pub async fn authenticate(&self, headers: &HeaderMap, now: DateTime<Utc>) -> AuthResult {
        let (principal, _) = self
            .authenticate_with_client_ip(headers, client_ip_from_header(headers), now)
            .await?;
        Ok(principal)
    }

    /// `authenticate` for a real request, with the trusted client address.
    pub async fn authenticate_request(
        &self,
        request: &HttpRequest,
        now: DateTime<Utc>,
    ) -> AuthResult {
        let (principal, verified) = self
            .authenticate_with_client_ip(request.headers(), crate::http::client_ip(request), now)
            .await?;
        if let Some(session) = verified {
            request
                .extensions_mut()
                .insert(VerifiedSessionExtension(session));
        }
        Ok(principal)
    }

    async fn authenticate_with_client_ip(
        &self,
        headers: &HeaderMap,
        client_ip: Option<String>,
        now: DateTime<Utc>,
    ) -> Result<(Principal, Option<VerifiedSession>), ApiError> {
        let token = bearer_token(headers).ok_or_else(|| api_error(AuthError::auth_required()))?;
        if is_api_token(&token) {
            if !token_matches_plane(&token, self.plane) {
                return Err(api_error(plane_mismatch_error(
                    token_plane(&token),
                    self.plane,
                )));
            }
            let principal = self.resolve_api_token(&token, client_ip, now).await?;
            return Ok((principal, None));
        }
        let (principal, verified) = self.resolve_session(&token, now).await?;
        Ok((principal, Some(verified)))
    }

    /// `resolveApiTokenPrincipal` supporting v1 SHA-256 and v2 `public_id` + HMAC tokens
    /// (`E-SEC-04`), with application-status, fail-closed whitelist and request-clock expiry checks.
    async fn resolve_api_token(
        &self,
        token: &str,
        client_ip: Option<String>,
        now: DateTime<Utc>,
    ) -> AuthResult {
        enum ParsedToken {
            V1(ApiToken),
            V2(ApiTokenV2),
        }

        let (parsed, row) = match ApiTokenV2::parse(token) {
            Ok(v2) => match pg_db::find_access_token_v2_by_public_id(&self.pool, v2.public_id())
                .await
                .map_err(db_error)?
            {
                Some((row, stored_hmac)) => {
                    let expected_hmac = v2.secret_hmac_hex(self.master_key.as_bytes());
                    let valid_secret = stored_hmac.as_deref().is_some_and(|hex| {
                        pg_crypto::timing_safe_string_equal(
                            hex.as_bytes(),
                            expected_hmac.as_bytes(),
                        )
                    });
                    if !valid_secret {
                        return Err(api_error(AuthError::access_token_invalid(
                            "The supplied access token is not recognised",
                        )));
                    }
                    (ParsedToken::V2(v2), row)
                }
                None => {
                    let parsed = ApiToken::parse(token).map_err(api_error)?;
                    let row = pg_db::find_access_token(&self.pool, &hash_access_token(token))
                        .await
                        .map_err(db_error)?
                        .ok_or_else(|| {
                            api_error(AuthError::access_token_invalid(
                                "The supplied access token is not recognised",
                            ))
                        })?;
                    (ParsedToken::V1(parsed), row)
                }
            },
            Err(_) => {
                let parsed = ApiToken::parse(token).map_err(api_error)?;
                let row = pg_db::find_access_token(&self.pool, &hash_access_token(token))
                    .await
                    .map_err(db_error)?
                    .ok_or_else(|| {
                        api_error(AuthError::access_token_invalid(
                            "The supplied access token is not recognised",
                        ))
                    })?;
                (ParsedToken::V1(parsed), row)
            }
        };
        if row.env != self.plane.as_str() {
            return Err(api_error(plane_mismatch_error(
                plane_from_record(&row),
                self.plane,
            )));
        }
        if row.is_revoked() {
            return Err(api_error(AuthError::access_token_revoked()));
        }
        let scopes = parse_authorities(&row.scopes);
        if row.ip_whitelist_enabled {
            // Fail closed: an enabled allow-list with zero CIDRs permits no client.
            if row.cidrs.is_empty() || !ip_allowed(client_ip, &row.cidrs) {
                return Err(api_error(AuthError::access_token_ip_not_allowed()));
            }
        }
        if row.is_expired(now) {
            return Err(api_error(AuthError::access_token_expired()));
        }
        if row.merchant_id.is_some() {
            match row.merchant_status.as_deref() {
                None => {
                    return Err(api_error(AuthError::access_token_invalid(
                        "The token's merchant no longer exists",
                    )))
                }
                Some("ACTIVE") => {}
                Some(status) => return Err(api_error(AuthError::merchant_not_active(status))),
            }
        }
        // The application owning the token must still be ACTIVE (suspension/closure kills tokens).
        if row.application_status.as_deref() != Some("ACTIVE") {
            return Err(api_error(AuthError::application_not_active(
                row.application_status.as_deref(),
            )));
        }
        // `lastUsedAt` is best effort and debounced (60s window).
        if self.touch_debouncer.should_touch(row.id, Instant::now()) {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                let pool = self.pool.clone();
                let token_id = row.id;
                let touched_at = Utc::now();
                handle.spawn(async move {
                    let _ = pg_db::touch_access_token(&pool, token_id, touched_at).await;
                });
            }
        }
        Ok(match &parsed {
            ParsedToken::V1(v1) => Principal::from_api_token(
                v1,
                row.id.to_string(),
                row.merchant_id.map(|id| id.to_string()),
                row.application_id.map(|id| id.to_string()),
                scopes,
            ),
            ParsedToken::V2(v2) => Principal::from_api_token_v2(
                v2,
                row.id.to_string(),
                row.merchant_id.map(|id| id.to_string()),
                row.application_id.map(|id| id.to_string()),
                scopes,
            ),
        })
    }

    /// `resolveSessionPrincipal`.
    async fn resolve_session(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<(Principal, VerifiedSession), ApiError> {
        match self.plane {
            ExecutionPlane::Live => self.resolve_live_session(token, now).await,
            ExecutionPlane::Sandbox => self.resolve_sandbox_session(token, now).await,
        }
    }

    async fn resolve_live_session(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<(Principal, VerifiedSession), ApiError> {
        let verified = self.verify_and_check_plane(token, now).await?;
        if self.revocations.is_revoked(verified.jti(), now).await? {
            return Err(api_error(AuthError::session_revoked(
                "The session has been revoked",
            )));
        }
        let (user, _merchant_status) = self.load_live_user(&verified, now).await?;
        let authorities = parse_authorities(&user.authorities_map);
        if authorities.is_empty() {
            return Err(api_error(AuthError::session_authorities_empty()));
        }
        // Keep the activity clock and shared auth-context snapshot fresh (debounced).
        self.after_authenticated_async(user.id, now, true);
        let principal = Principal::from_session(
            &verified,
            user.id.to_string(),
            user.role,
            user.merchant_id.map(|id| id.to_string()),
            authorities,
            string_array(&user.app_scope_ids),
        );
        Ok((principal, verified))
    }

    async fn resolve_sandbox_session(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<(Principal, VerifiedSession), ApiError> {
        match &self.mirror_mode {
            MirrorMode::Live => self.resolve_live_session(token, now).await,
            MirrorMode::Introspect { .. } => self.resolve_sandbox_introspected(token, now).await,
            MirrorMode::SharedSnapshot => self.resolve_sandbox_bridged(token, now).await,
        }
    }

    /// Sandbox session resolution when Live introspection is configured: Live verifies the token,
    /// revocation, MFA/status and merchant state, and the mirror copies that authoritative context.
    async fn resolve_sandbox_introspected(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<(Principal, VerifiedSession), ApiError> {
        let response = self.introspect_live(token).await?;
        let context = &response.context;
        if !response.active || context.status != "ACTIVE" {
            return Err(api_error(AuthError::session_user_inactive()));
        }
        if context.role.starts_with("MERCHANT_") {
            if context.merchant_id.is_none() {
                return Err(api_error(AuthError::merchant_not_active("MISSING")));
            }
            if context.merchant_status.as_deref() != Some("ACTIVE") {
                return Err(api_error(AuthError::merchant_not_active(
                    context.merchant_status.as_deref().unwrap_or("MISSING"),
                )));
            }
        }
        if let Some(cutoff_ms) = context.sessions_invalid_before_ms {
            if i128::from(response.iat_ms) <= i128::from(cutoff_ms) {
                return Err(api_error(AuthError::session_revoked(
                    "The session was invalidated by a security action",
                )));
            }
        }
        let channel = Channel::parse(&response.channel).ok_or_else(|| {
            api_error(AuthError::session_audience_invalid(
                "The session token was not issued for an accepted channel",
            ))
        })?;
        if !matches!(channel, Channel::Admin | Channel::Merchant) {
            return Err(api_error(AuthError::session_audience_invalid(
                "The session token was not issued for the sandbox plane",
            )));
        }
        if now.timestamp() >= response.exp {
            return Err(api_error(AuthError::session_invalid()));
        }
        let mirror = sandbox_mirror::AuthoritativeMirror {
            user_id: Uuid::parse_str(&context.user_id)
                .map_err(|_| api_error(AuthError::session_user_missing()))?,
            status: context.status.clone(),
            role: context.role.clone(),
            merchant_id: context
                .merchant_id
                .as_deref()
                .map(Uuid::parse_str)
                .transpose()
                .map_err(|_| api_error(AuthError::session_user_missing()))?,
            authorities: context.authorities.clone(),
            app_scope_ids: context.app_scope_ids.clone(),
            mfa_required: context.mfa_required,
            is_maker: context.is_maker,
            is_checker: context.is_checker,
            merchant_status: context.merchant_status.clone(),
            merchant_trade_name: context.merchant_trade_name.clone(),
        };
        let user = sandbox_mirror::sync_authoritative(&self.pool, &mirror, now)
            .await
            .map_err(db_error)?
            .ok_or_else(|| api_error(AuthError::session_user_missing()))?;
        if !user.is_active() {
            return Err(api_error(AuthError::session_user_inactive()));
        }
        let authorities = context.authorities.clone();
        if authorities.is_empty() {
            return Err(api_error(AuthError::session_authorities_empty()));
        }
        let mut claims = SessionClaims::new(context.user_id.clone(), context.role.clone())
            .with_authorities(authorities.clone())
            .with_app_scope_ids(context.app_scope_ids.clone())
            .with_mfa(response.mfa_completed)
            .with_user_flags(context.mfa_required, context.is_maker, context.is_checker);
        if let Some(merchant_id) = &context.merchant_id {
            claims = claims.with_merchant(merchant_id.clone());
        }
        let mut claims = claims
            .with_channel(channel)
            .map_err(|_| api_error(AuthError::session_invalid()))?;
        claims = claims.with_plane(response.plane.clone().unwrap_or_else(|| "LIVE".to_owned()));
        claims.jti = Some(response.jti.clone());
        claims.iat = Some(response.iat);
        claims.exp = Some(response.exp);
        claims.issued_at_ms = Some(response.iat_ms);
        let verified = VerifiedSession {
            channel: Some(channel),
            claims,
        };
        let principal = Principal::from_session(
            &verified,
            user.id.to_string(),
            user.role,
            user.merchant_id.map(|id| id.to_string()),
            authorities,
            context.app_scope_ids.clone(),
        );
        Ok((principal, verified))
    }

    /// Sandbox fallback bridge using the plane-neutral snapshot published by Live; in
    /// development/test only, a missing snapshot falls back to signed claims. Production/staging
    /// fails closed when neither introspection nor a snapshot is available.
    async fn resolve_sandbox_bridged(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<(Principal, VerifiedSession), ApiError> {
        let verified = self.verify_and_check_plane(token, now).await?;
        if self.revocations.is_revoked(verified.jti(), now).await? {
            return Err(api_error(AuthError::session_revoked(
                "The session has been revoked",
            )));
        }
        let claims = &verified.claims;
        let user_id = claims
            .sub
            .parse::<uuid::Uuid>()
            .map_err(|_| api_error(AuthError::session_user_missing()))?;

        let snapshot = if self.revocations.supports_values() {
            match self.revocations.get_context(user_id).await {
                Ok(Some(snapshot)) => Some(snapshot),
                Ok(None) => None,
                Err(error) => {
                    tracing::warn!(error = %error, "shared auth-context snapshot read failed");
                    None
                }
            }
        } else {
            None
        };

        if let Some(context) = snapshot {
            let freshness_channel = claims.channel().unwrap_or(Channel::Admin);
            if !snapshot_is_fresh(&context, now, freshness_channel) {
                tracing::warn!(
                    user_id = %user_id,
                    updated_at_ms = context.updated_at_ms,
                    "stale or missing-timestamp auth-context snapshot; failing closed"
                );
                return Err(api_error(AuthError::auth_state_unavailable()));
            }
            if context.status != "ACTIVE" {
                return Err(api_error(AuthError::session_user_inactive()));
            }
            if context.role.starts_with("MERCHANT_") {
                if context.merchant_id.is_none() {
                    return Err(api_error(AuthError::merchant_not_active("MISSING")));
                }
                if context.merchant_status.as_deref() != Some("ACTIVE") {
                    return Err(api_error(AuthError::merchant_not_active(
                        context.merchant_status.as_deref().unwrap_or("MISSING"),
                    )));
                }
            }
            if let (Some(cutoff_ms), Some(issued_at)) = (
                context.sessions_invalid_before_ms,
                claims.issued_at_millis(),
            ) {
                if issued_at <= i128::from(cutoff_ms) {
                    return Err(api_error(AuthError::session_revoked(
                        "The session was invalidated by a security action",
                    )));
                }
            }
            let merchant_id = context
                .merchant_id
                .as_deref()
                .map(Uuid::parse_str)
                .transpose()
                .map_err(|_| api_error(AuthError::session_user_missing()))?;
            let mirror = sandbox_mirror::AuthoritativeMirror {
                user_id,
                status: context.status.clone(),
                role: context.role.clone(),
                merchant_id,
                authorities: context.authorities.clone(),
                app_scope_ids: context.app_scope_ids.clone(),
                mfa_required: context.mfa_required,
                is_maker: context.is_maker,
                is_checker: context.is_checker,
                merchant_status: context.merchant_status.clone(),
                merchant_trade_name: context.merchant_trade_name.clone(),
            };
            let user = sandbox_mirror::sync_authoritative(&self.pool, &mirror, now)
                .await
                .map_err(db_error)?
                .ok_or_else(|| api_error(AuthError::session_user_missing()))?;
            if !user.is_active() {
                return Err(api_error(AuthError::session_user_inactive()));
            }
            let issued_at = claims
                .issued_at_millis()
                .and_then(|millis| i64::try_from(millis).ok())
                .and_then(DateTime::<Utc>::from_timestamp_millis)
                .ok_or_else(|| api_error(AuthError::session_invalid()))?;
            let last_activity = [
                Some(issued_at),
                context
                    .last_activity_at_ms
                    .and_then(DateTime::<Utc>::from_timestamp_millis),
                user.last_activity_at,
            ]
            .into_iter()
            .flatten()
            .max()
            .unwrap_or(issued_at);
            let channel = claims.channel().unwrap_or(Channel::Admin);
            check_session_liveness_for_claims(
                now,
                claims,
                user.sessions_invalid_before,
                Some(last_activity),
                SessionLifecyclePolicy::for_channel(channel),
            )
            .map_err(api_error)?;
            self.touch_activity_async(user.id, now);
            let principal = self.build_sandbox_principal(
                &verified,
                &user,
                &context.authorities,
                &context.app_scope_ids,
            )?;
            return Ok((principal, verified));
        }

        if !self.claims_fallback_allowed {
            // In production/staging a missing authoritative snapshot fails closed; only a
            // development/test deployment may bootstrap the mirror from signed claims.
            return Err(api_error(AuthError::auth_state_unavailable()));
        }
        // Local development fallback: mirror from signed claims (which now carry user flags).
        let claims = &verified.claims;
        let Some(mirror_claims) = sandbox_mirror::MirrorClaims::from_session(claims) else {
            return Err(api_error(AuthError::session_user_missing()));
        };
        if claims.role.starts_with("MERCHANT_") && mirror_claims.merchant_id.is_none() {
            return Err(api_error(AuthError::merchant_not_active("MISSING")));
        }
        let user = sandbox_mirror::ensure_user(&self.pool, &mirror_claims)
            .await
            .map_err(db_error)?
            .ok_or_else(|| api_error(AuthError::session_user_missing()))?;
        if !user.is_active() {
            return Err(api_error(AuthError::session_user_inactive()));
        }
        if let (Some(invalid_before), Some(issued_at)) =
            (user.sessions_invalid_before, claims.issued_at_millis())
        {
            if issued_at <= i128::from(invalid_before.timestamp_millis()) {
                return Err(api_error(AuthError::session_revoked(
                    "The session was invalidated by a security action",
                )));
            }
        }
        let _merchant_status = self.merchant_identity_for_user(&user).await?;
        let issued_at = claims
            .issued_at_millis()
            .and_then(|millis| i64::try_from(millis).ok())
            .and_then(DateTime::<Utc>::from_timestamp_millis)
            .ok_or_else(|| api_error(AuthError::session_invalid()))?;
        let last_activity = user
            .last_activity_at
            .map(|at| at.max(issued_at))
            .unwrap_or(issued_at);
        let channel = claims.channel().unwrap_or(Channel::Admin);
        check_session_liveness_for_claims(
            now,
            claims,
            user.sessions_invalid_before,
            Some(last_activity),
            SessionLifecyclePolicy::for_channel(channel),
        )
        .map_err(api_error)?;
        self.touch_activity_async(user.id, now);
        let authorities = parse_authorities(&user.authorities_map);
        if authorities.is_empty() {
            return Err(api_error(AuthError::session_authorities_empty()));
        }
        let app_scope_ids = string_array(&user.app_scope_ids);
        let principal =
            self.build_sandbox_principal(&verified, &user, &authorities, &app_scope_ids)?;
        Ok((principal, verified))
    }

    fn build_sandbox_principal(
        &self,
        verified: &VerifiedSession,
        user: &UserRow,
        authorities: &[String],
        app_scope_ids: &[String],
    ) -> AuthResult {
        if authorities.is_empty() {
            return Err(api_error(AuthError::session_authorities_empty()));
        }
        Ok(Principal::from_session(
            verified,
            user.id.to_string(),
            user.role.clone(),
            user.merchant_id.map(|id| id.to_string()),
            authorities.to_vec(),
            app_scope_ids.to_vec(),
        ))
    }

    /// Call Live's `/internal/auth/introspect` over mTLS and map its refusal faithfully.
    async fn introspect_live(&self, token: &str) -> Result<IntrospectionResponse, ApiError> {
        let MirrorMode::Introspect { url } = &self.mirror_mode else {
            return Err(api_error(AuthError::auth_state_unavailable()));
        };
        let Some(client) = &self.introspect_client else {
            return Err(api_error(AuthError::auth_state_unavailable()));
        };
        let response = client
            .post(url)
            .json(&json!({ "token": token }))
            .send()
            .await
            .map_err(|error| {
                tracing::warn!(error = %error, "Live auth introspection request failed");
                api_error(AuthError::auth_state_unavailable())
            })?;
        let status = response.status().as_u16();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        if status == 200 {
            let parsed: IntrospectionResponse = serde_json::from_value(body).map_err(|error| {
                tracing::warn!(error = %error, "Live auth introspection returned an invalid payload");
                api_error(AuthError::auth_state_unavailable())
            })?;
            return Ok(parsed);
        }
        Err(map_introspection_error(status, &body))
    }

    /// `POST /internal/auth/introspect` implementation on the Live core.
    pub async fn introspect_token(
        &self,
        token: &str,
        now: DateTime<Utc>,
    ) -> Result<IntrospectionResponse, ApiError> {
        if self.plane != ExecutionPlane::Live {
            return Err(ApiError::new(
                403,
                "INTROSPECTION_PLANE_UNAVAILABLE",
                "Live auth introspection is only served by the Live core",
            ));
        }
        let verified = self.verify_and_check_plane(token, now).await?;
        if self.revocations.is_revoked(verified.jti(), now).await? {
            return Err(api_error(AuthError::session_revoked(
                "The session has been revoked",
            )));
        }
        let (user, merchant) = self.load_live_user(&verified, now).await?;
        self.after_authenticated_async(user.id, now, false);
        let authorities = parse_authorities(&user.authorities_map);
        if authorities.is_empty() {
            return Err(api_error(AuthError::session_authorities_empty()));
        }
        let claims = &verified.claims;
        let channel = verified.channel.or_else(|| claims.channel());
        let context = self.context_snapshot(&user, merchant, now);
        let issued_at_ms = claims.issued_at_millis().unwrap_or(0);
        Ok(IntrospectionResponse {
            active: true,
            context,
            channel: channel
                .map(|value| value.as_str().to_owned())
                .unwrap_or_default(),
            jti: verified.jti().unwrap_or_default().to_owned(),
            exp: claims.exp.unwrap_or_default(),
            iat: claims.iat.unwrap_or_default(),
            iat_ms: i64::try_from(issued_at_ms).unwrap_or(i64::MAX),
            mfa_completed: claims.mfa,
            plane: claims.plane.clone(),
        })
    }
}

/// Resolve the Sandbox mirror mode from the environment.
fn resolve_mirror_mode(
    plane: ExecutionPlane,
    env: &pg_config::Env,
) -> (MirrorMode, Option<String>) {
    if plane != ExecutionPlane::Sandbox {
        return (MirrorMode::Live, None);
    }
    if let Some(url) = env
        .get_non_empty("LIVE_AUTH_INTROSPECT_URL")
        .or_else(|| env.get_non_empty("LIVE_AUTH_INTROSPECTION_URL"))
    {
        return (MirrorMode::Introspect { url: url.clone() }, Some(url));
    }
    (MirrorMode::SharedSnapshot, None)
}

/// Build the mTLS HTTP client used by the Sandbox core to introspect Live sessions.
fn build_introspection_client(env: &pg_config::Env) -> Option<reqwest::Client> {
    pg_mtls::install_crypto_provider();
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .redirect(reqwest::redirect::Policy::none());
    let cert_path = env
        .get_non_empty("MTLS_SERVER_CERT_PATH")
        .or_else(|| env.get_non_empty("MTLS_CLIENT_CERT_PATH"));
    let key_path = env
        .get_non_empty("MTLS_SERVER_KEY_PATH")
        .or_else(|| env.get_non_empty("MTLS_CLIENT_KEY_PATH"));
    if let (Some(cert_path), Some(key_path)) = (cert_path, key_path) {
        match (
            std::fs::read_to_string(&cert_path),
            std::fs::read_to_string(&key_path),
        ) {
            (Ok(cert), Ok(key)) => {
                match reqwest::Identity::from_pem(format!("{cert}\n{key}").as_bytes()) {
                    Ok(identity) => builder = builder.identity(identity),
                    Err(error) => {
                        tracing::warn!(error = %error, "Live introspection client identity could not be loaded");
                    }
                }
            }
            (cert, key) => {
                tracing::warn!(
                    cert_ok = cert.is_ok(),
                    key_ok = key.is_ok(),
                    "Live introspection client certificate material could not be read"
                );
            }
        }
    }
    if let Some(ca_path) = env.get_non_empty("MTLS_CA_CERT_PATH") {
        if let Ok(ca) = std::fs::read(&ca_path) {
            match reqwest::Certificate::from_pem(&ca) {
                Ok(certificate) => builder = builder.add_root_certificate(certificate),
                Err(error) => {
                    tracing::warn!(error = %error, "Live introspection CA certificate could not be loaded");
                }
            }
        }
    }
    builder.build().ok()
}

fn shared_revocation_connection_from_env(env: &pg_config::Env) -> Option<ConnectionManager> {
    let explicit = env.get_non_empty("AUTH_REVOCATION_REDIS_URL");
    let base = if let Some(url) = env.get_non_empty("REDIS_URL") {
        Some(url)
    } else {
        env.get_non_empty("REDIS_NODES").and_then(|nodes| {
            nodes
                .split(',')
                .map(str::trim)
                .find(|node| !node.is_empty())
                .map(|node| format!("redis://{node}"))
        })
    };
    let url = match (explicit, base) {
        (Some(url), _) => url,
        (None, Some(url)) => force_redis_db_zero(&url),
        (None, None) => return None,
    };
    let tls = pg_redis::RedisTlsConfig::from_env_paths(
        env.get_non_empty("REDIS_CA_CERT_PATH").as_deref(),
        env.get_non_empty("REDIS_CLIENT_CERT_PATH").as_deref(),
        env.get_non_empty("REDIS_CLIENT_KEY_PATH").as_deref(),
    );
    let client = pg_redis::build_redis_client(&url, tls.as_ref()).ok()?;
    if tokio::runtime::Handle::try_current().is_err() {
        return None;
    }
    let config = ConnectionManagerConfig::new()
        .set_connection_timeout(Some(Duration::from_millis(750)))
        .set_response_timeout(Some(Duration::from_millis(750)))
        .set_number_of_retries(1)
        .set_min_delay(Duration::from_millis(100));
    client.get_connection_manager_lazy(config).ok()
}

/// Rewrite a Redis URL to logical DB 0 so Live (`/0`) and Sandbox (`/1`) share the auth
/// revocation keyspace while operational caches/throttles stay isolated.
fn force_redis_db_zero(url: &str) -> String {
    let trimmed = url.trim();
    let Some(scheme_end) = trimmed.find("://") else {
        return trimmed.to_owned();
    };
    let scheme = &trimmed[..scheme_end + 3];
    let rest = &trimmed[scheme_end + 3..];
    let (rest, query) = match rest.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (rest, None),
    };
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    let has_db = path
        .strip_prefix('/')
        .and_then(|tail| tail.split('/').next())
        .is_some_and(|db| !db.is_empty() && db.chars().all(|c| c.is_ascii_digit()));
    let new_path = if has_db || path.is_empty() {
        "/0".to_owned()
    } else {
        format!("/0{path}")
    };
    let mut out = format!("{scheme}{authority}{new_path}");
    if let Some(query) = query {
        out.push('?');
        out.push_str(query);
    }
    out
}

/// Map a failed Live introspection HTTP response back to the session error contract.
fn map_introspection_error(status: u16, body: &Value) -> ApiError {
    let code = body.get("code").and_then(Value::as_str).unwrap_or("");
    match (status, code) {
        (401, "SESSION_REVOKED") => {
            api_error(AuthError::session_revoked("The session has been revoked"))
        }
        (403, "SESSION_USER_INACTIVE") => api_error(AuthError::session_user_inactive()),
        (403, "MERCHANT_NOT_ACTIVE") => {
            let status = body
                .get("details")
                .and_then(|details| details.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("INACTIVE");
            api_error(AuthError::merchant_not_active(status))
        }
        (403, "SESSION_AUTHORITIES_EMPTY") => api_error(AuthError::session_authorities_empty()),
        (401, "SESSION_USER_MISSING") => api_error(AuthError::session_user_missing()),
        (401, "SESSION_INVALID") => api_error(AuthError::session_invalid()),
        (503, _) => api_error(AuthError::auth_state_unavailable()),
        _ => api_error(AuthError::session_invalid()),
    }
}

/// Write this process's public JWK to `session_signing_keys` (idempotent, keeps prior rows active
/// for the rotation overlap window).
///
/// # Errors
/// A database failure, so the caller can refuse to mint a token whose key was not published.
pub async fn register_session_signing_key(
    pool: &sqlx::PgPool,
    keypair: &Ed25519SessionKeyPair,
) -> Result<(), DbError> {
    let jwk = serde_json::to_value(keypair.to_jwk()).map_err(|_| DbError::InvalidFilter {
        field: "session_signing_keys.public_jwk".to_owned(),
    })?;
    sqlx::query(
        "INSERT INTO session_signing_keys (kid, algorithm, public_jwk, active, expires_at, created_at)
         VALUES ($1, 'EdDSA', $2, TRUE, NULL, now())
         ON CONFLICT (kid) DO UPDATE
            SET algorithm = EXCLUDED.algorithm,
                public_jwk = EXCLUDED.public_jwk,
                active = TRUE",
    )
    .bind(keypair.kid())
    .bind(jwk)
    .execute(pool)
    .await?;
    Ok(())
}

/// Load every unexpired active public JWK (the same rows the `get_jwks` route serves).
pub async fn active_session_jwks(pool: &sqlx::PgPool) -> Result<JsonWebKeySet, DbError> {
    let rows = sqlx::query(
        "SELECT kid, public_jwk
           FROM session_signing_keys
          WHERE active = TRUE AND (expires_at IS NULL OR expires_at > now())
          ORDER BY created_at DESC",
    )
    .fetch_all(pool)
    .await?;
    let mut keys = Vec::with_capacity(rows.len());
    for row in rows {
        let kid: String = row.try_get("kid")?;
        let value: serde_json::Value = row.try_get("public_jwk")?;
        match serde_json::from_value::<OkpJwk>(value) {
            Ok(jwk) if jwk.kid == kid => keys.push(jwk),
            Ok(_) => tracing::warn!(
                kid = %kid,
                "session_signing_keys row public_jwk names a different kid; skipped"
            ),
            Err(_) => tracing::warn!(
                kid = %kid,
                "session_signing_keys row public_jwk is not an OKP JWK; skipped"
            ),
        }
    }
    Ok(JsonWebKeySet { keys })
}

/// Publish the Live public JWKS to the plane-neutral shared auth store for Sandbox verification.
async fn publish_live_shared_jwks(revocations: &RevocationStore, session: &SessionRuntime) {
    let Some(state) = &revocations.state else {
        return;
    };
    if !state.supports_values() {
        return;
    }
    let jwks = session.cached_jwks();
    if jwks.keys.is_empty() {
        return;
    }
    let Ok(raw) = serde_json::to_string(&jwks) else {
        return;
    };
    if let Err(error) = state
        .set_value(LIVE_SHARED_JWKS_KEY, &raw, LIVE_SHARED_JWKS_TTL_MS)
        .await
    {
        tracing::warn!(
            error = %error,
            "failed to publish Live public JWKS to the shared auth store"
        );
    }
}

/// Reload the JWKS cache and rebuild the verifier chain.
///
/// Always includes this process's own public key when a keypair exists, even if the database read
/// is stale or fails. Returns the database error so a caller that must fail closed can; the
/// request path treats a failed reload as "keep the previous cache".
async fn load_jwks(
    pool: &sqlx::PgPool,
    session: &SessionRuntime,
    hs256_master_key: &str,
) -> Result<(), DbError> {
    session.mark_refreshed();
    let mut jwks = active_session_jwks(pool).await?;
    if let Some(manager) = &session.manager {
        manager.merge_public_jwks(jwks);
        jwks = manager.jwks();
    }
    let verifier = if session.manager.is_some() || !jwks.is_empty() {
        // Dual accept is the rollout contract: existing HS256 sessions stay usable and EdDSA is
        // accepted as soon as any published key exists (E-SEC-01).
        Some(SessionVerifier::new(
            SessionVerifyMode::DualAccept,
            Some(hs256_master_key.to_owned()),
            jwks.clone(),
        ))
    } else {
        None
    };
    *session
        .local_jwks
        .write()
        .unwrap_or_else(|poison| poison.into_inner()) = jwks.clone();
    *session
        .jwks
        .write()
        .unwrap_or_else(|poison| poison.into_inner()) = jwks;
    *session
        .verifier
        .write()
        .unwrap_or_else(|poison| poison.into_inner()) = verifier;
    Ok(())
}

fn token_plane(token: &str) -> ExecutionPlane {
    if token.starts_with(pg_domain_auth::SANDBOX_TOKEN_PREFIX) {
        ExecutionPlane::Sandbox
    } else {
        ExecutionPlane::Live
    }
}

fn plane_from_record(row: &AccessTokenRow) -> ExecutionPlane {
    if row.env == "SANDBOX" {
        ExecutionPlane::Sandbox
    } else {
        ExecutionPlane::Live
    }
}

/// `parseAuthorities` for a JSON array of strings (`appScopeIds`).
#[must_use]
pub fn string_array(value: &serde_json::Value) -> Vec<String> {
    match value {
        serde_json::Value::Array(entries) => entries
            .iter()
            .filter_map(|entry| match entry {
                serde_json::Value::String(text) => Some(text.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `^Bearer\s+(.+)$` (case-insensitive scheme, trimmed value).
#[must_use]
pub fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let value = headers.get("authorization")?.to_str().ok()?;
    let (scheme, rest) = value.split_once(char::is_whitespace)?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = rest.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_owned())
    }
}

/// `clientIp` when only the headers are available: the `x-real-client-ip` value.
///
/// The value must parse as an IP address. The TypeScript helper falls back to the socket address,
/// which needs the request; [`AuthService::authenticate_request`] supplies it through
/// [`crate::http::client_ip`]. A malformed header is ignored rather than becoming an allow-list or
/// rate-limit key.
#[must_use]
pub fn client_ip_from_header(headers: &HeaderMap) -> Option<String> {
    forwarded_ip_from_header(headers)
}

/// The `x-real-client-ip` value when it parses as an IP address.
///
/// This is only the parsing half: callers that have the request must first prove that the request
/// came from an edge channel (`edge_common_name`), which is what [`crate::http::client_ip`] does.
#[must_use]
pub fn forwarded_ip_from_header(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-real-client-ip")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<std::net::IpAddr>().ok())
        .map(|address| address.to_string())
}

/// True when the path belongs to a channel that permits at least one edge client certificate
/// (`/internal/{admin,merchant,checkout,sandbox}/*`).
///
/// `pg_mtls::allowed_channel_cns` returns `Some(&[])` for an unknown `/internal/*` route: the table
/// fails closed and permits no certificate there. An empty allowlist is therefore **not** an edge
/// channel, and `x-real-client-ip` must not be trusted on it.
#[must_use]
pub fn edge_channel(path: &str) -> bool {
    pg_mtls::allowed_channel_cns(path).is_some_and(|cns| !cns.is_empty())
}

/// The verified edge common name of the request, when it carries a permitted channel certificate.
///
/// This is the S-SEC-05 trust anchor for `x-real-client-ip`: the header is only meaningful when the
/// caller has already proved an edge identity. A plain-HTTP development request has no certificate
/// and therefore no trusted forwarded address.
#[must_use]
pub fn edge_common_name(request: &HttpRequest) -> Option<String> {
    let allowed = pg_mtls::allowed_channel_cns(request.path())?;
    if allowed.is_empty() {
        return None;
    }
    let identity = peer_identity(request)?;
    if !identity.authorized_by_ca {
        return None;
    }
    let cn = identity.primary_cn()?;
    if allowed.contains(&cn) {
        Some(cn.to_owned())
    } else {
        None
    }
}

/// Backwards-compatible name for [`client_ip_from_header`].
#[must_use]
pub fn client_ip(headers: &HeaderMap) -> Option<String> {
    client_ip_from_header(headers)
}

/// `ipAllowed`: an empty list allows every address; a missing address never matches a list.
#[must_use]
pub fn ip_allowed(address: Option<String>, cidrs: &[String]) -> bool {
    if cidrs.is_empty() {
        return true;
    }
    let Some(address) = address else {
        return false;
    };
    cidrs
        .iter()
        .any(|cidr| pg_domain_auth::ip_within_cidr(&address, cidr))
}

/// Convert an authentication refusal into the HTTP envelope.
#[must_use]
pub fn api_error(error: AuthError) -> ApiError {
    let mut api = ApiError::new(error.status, error.code, error.message);
    if let Some(details) = error.details {
        api = api.with_details(details);
    }
    api
}

/// Convert a database failure into the generic 500 envelope (the TS handler does the same for an
/// unmapped error).
///
/// The database message is logged (never returned) and PAN-redacted first: a constraint or cast
/// error can quote a request value, and an authentication log must not become a card-data sink.
#[must_use]
pub fn db_error(error: DbError) -> ApiError {
    tracing::error!(
        error = %crate::security::pan::redact_text(&error.to_string()),
        "authentication database read failed"
    );
    ApiError::server_error()
}

/// mTLS channel guard: the CN table of chapter 2 §1.
///
/// `/health` accepted a valid client certificate without a CN check in TS, so it is not passed
/// here. When `mtls_required` is false (development and tests) the guard is skipped entirely.
pub fn require_channel_identity(
    request: &HttpRequest,
    mtls_required: bool,
) -> Result<(), ApiError> {
    if !mtls_required {
        return Ok(());
    }
    let allowed = pg_mtls::allowed_channel_cns(request.path()).ok_or_else(|| {
        ApiError::new(
            403,
            "FORBIDDEN_SERVICE_IDENTITY",
            "This route has no client-identity channel",
        )
    })?;
    // An unknown `/internal/*` route has an empty allowlist: the table fails closed and permits no
    // certificate. Refuse before inspecting the peer certificate, and never produce an empty
    // channel list in the message.
    if allowed.is_empty() {
        return Err(ApiError::new(
            403,
            "FORBIDDEN_SERVICE_IDENTITY",
            "This route has no permitted client-identity channel",
        ));
    }
    let identity = peer_identity(request).ok_or_else(ApiError::mtls_uninspectable)?;
    if !identity.authorized_by_ca {
        return Err(ApiError::mtls_unauthorized());
    }
    let Some(common_name) = identity.primary_cn() else {
        return Err(ApiError::mtls_uninspectable());
    };
    if allowed.contains(&common_name) {
        return Ok(());
    }
    Err(ApiError::new(
        403,
        "FORBIDDEN_SERVICE_IDENTITY",
        format!(
            "Certificate CN '{common_name}' is not permitted on {} channel",
            allowed.join(", ")
        ),
    ))
}

#[derive(Clone)]
struct CachedPeerIdentity(Option<pg_mtls::PeerIdentity>);

/// Peer certificate identity when the connection presented one.
///
/// Cached in `request.extensions()` so X.509 DER parsing runs at most once per request across
/// `meta.peer`, `meta.edge_cn`, `require_channel_identity`, and `authenticate_request`.
#[must_use]
pub fn peer_identity(request: &HttpRequest) -> Option<pg_mtls::PeerIdentity> {
    if let Some(cached) = request.extensions().get::<CachedPeerIdentity>() {
        return cached.0.clone();
    }
    let identity = extract_peer_identity(request);
    request
        .extensions_mut()
        .insert(CachedPeerIdentity(identity.clone()));
    identity
}

fn extract_peer_identity(request: &HttpRequest) -> Option<pg_mtls::PeerIdentity> {
    let io = request.io()?;
    let certificate = io.query::<PeerCertDer>().into_inner()?;
    pg_mtls::identity_from_ntex(&certificate.0).ok()
}

/// Revoke the session that authenticated a request (`POST /auth/logout` behaviour).
///
/// Without the raw bearer token only the access `jti` can be revoked; callers that have the
/// request should use [`revoke_principal_session_with_token`] so the linked refresh-token family
/// (`fam` claim) is revoked too.
pub async fn revoke_principal_session(
    auth: &AuthService,
    principal: &Principal,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    revoke_principal_session_with_token(auth, principal, None, now).await
}

/// Revoke the access session and the refresh-token family bound to it (`fam` claim). If the token
/// carries no family (legacy/bootstrap session) every refresh family of the user is revoked so a
/// logout can never leave a refresh token able to mint a new session.
pub async fn revoke_principal_session_with_token(
    auth: &AuthService,
    principal: &Principal,
    token: Option<&str>,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let jti = principal.session_jti.as_deref().ok_or_else(|| {
        api_error(AuthError::new(
            400,
            "NOT_A_SESSION",
            "Only an interactive session can be logged out",
        ))
    })?;
    let expires = principal
        .session_exp
        .unwrap_or_else(|| now.timestamp() + pg_domain_auth::SESSION_TTL_SECONDS);
    let user_id = principal
        .user_id
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok());
    if let Some(user_id) = user_id {
        let family_id = token
            .and_then(|raw| auth.verify_session_claims(raw, now).ok())
            .and_then(|verified| verified.claims.family_id)
            .and_then(|value| Uuid::parse_str(&value).ok());
        match family_id {
            Some(family_id) => {
                pg_db::revoke_refresh_family(&auth.pool, family_id, user_id, now)
                    .await
                    .map_err(db_error)?;
            }
            None => {
                pg_db::revoke_refresh_families_for_user(&auth.pool, user_id, now)
                    .await
                    .map_err(db_error)?;
            }
        }
    }
    auth.revocations.revoke(jti, expires, now).await?;
    // Refresh the authoritative snapshot timestamp/state after the security mutation so the
    // Sandbox mirror cannot keep an older snapshot alive after logout.
    if let Some(user_id) = user_id {
        auth.publish_user_context(user_id, now).await;
    }
    Ok(())
}

/// Default Redis connect timeout used when a process builds the manager.
pub const REDIS_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearer_parsing_is_case_insensitive_and_trims() {
        use ntex::http::header::{HeaderName, HeaderValue};
        let name = HeaderName::from_static("authorization");
        let mut headers = HeaderMap::new();
        headers.insert(
            name.clone(),
            HeaderValue::from_static("Bearer  abc.def.ghi "),
        );
        assert_eq!(bearer_token(&headers).as_deref(), Some("abc.def.ghi"));
        headers.insert(name.clone(), HeaderValue::from_static("basic abc"));
        assert_eq!(bearer_token(&headers), None);
        headers.insert(name.clone(), HeaderValue::from_static("Bearer   "));
        assert_eq!(bearer_token(&headers), None);
        headers.remove(name);
        assert_eq!(bearer_token(&headers), None);
    }

    #[test]
    fn forwarded_client_ip_must_parse_and_is_trimmed() {
        use ntex::http::header::{HeaderName, HeaderValue};
        let name = HeaderName::from_static("x-real-client-ip");
        let mut headers = HeaderMap::new();
        headers.insert(name.clone(), HeaderValue::from_static(" 10.1.2.3 "));
        assert_eq!(client_ip_from_header(&headers).as_deref(), Some("10.1.2.3"));
        headers.insert(name.clone(), HeaderValue::from_static("::1"));
        assert_eq!(client_ip_from_header(&headers).as_deref(), Some("::1"));
        // A list, a hostname or arbitrary text is not an address: the socket peer must decide.
        headers.insert(name.clone(), HeaderValue::from_static("10.0.0.1, 10.0.0.2"));
        assert_eq!(client_ip_from_header(&headers), None);
        headers.insert(name.clone(), HeaderValue::from_static("localhost"));
        assert_eq!(client_ip_from_header(&headers), None);
        headers.remove(name);
        assert_eq!(client_ip_from_header(&headers), None);
    }

    #[test]
    fn only_edge_channels_have_a_trusted_forwarded_address() {
        for path in [
            "/internal/admin",
            "/internal/admin/merchants",
            "/internal/merchant/payments",
            "/internal/checkout/pay",
            "/internal/sandbox/admin/overview",
        ] {
            assert!(edge_channel(path), "{path} must be an edge channel");
        }
        for path in [
            "/health",
            "/api/public/links",
            // An unknown internal route has an empty allowlist: fail closed, not an edge channel.
            "/internal/unknown",
            "/internal/unknown/route",
            // Whole-segment matching: these are not the admin channel.
            "/internal/administrator/merchants",
            "/internal/adminx",
        ] {
            assert!(!edge_channel(path), "{path} must not be an edge channel");
        }
    }

    #[test]
    fn an_unknown_internal_channel_admits_no_certificate() {
        let request = ntex::web::test::TestRequest::default()
            .uri("/internal/unknown/route")
            .to_http_request();
        // The empty allowlist is refused before the certificate is inspected, so a request without
        // a peer certificate is enough to exercise it.
        let error = require_channel_identity(&request, true).expect_err("empty allowlist");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "FORBIDDEN_SERVICE_IDENTITY");
        assert!(error
            .message
            .contains("no permitted client-identity channel"));
    }

    #[test]
    fn ip_allowlist_rules_match_the_ts_helper() {
        assert!(ip_allowed(None, &[]));
        assert!(!ip_allowed(None, &["10.0.0.0/8".to_owned()]));
        assert!(ip_allowed(
            Some("10.1.2.3".to_owned()),
            &["10.0.0.0/8".to_owned()]
        ));
        assert!(!ip_allowed(
            Some("11.1.2.3".to_owned()),
            &["10.0.0.0/8".to_owned()]
        ));
        assert!(ip_allowed(
            Some("::1".to_owned()),
            &["::1/128".to_owned(), "10.0.0.0/8".to_owned()]
        ));
    }

    #[test]
    fn auth_errors_keep_status_and_code() {
        let error = api_error(AuthError::session_invalid());
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "SESSION_INVALID");
        let error = api_error(AuthError::session_authorities_empty());
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "SESSION_AUTHORITIES_EMPTY");
    }

    #[test]
    fn string_arrays_ignore_non_strings() {
        assert_eq!(
            string_array(&serde_json::json!(["a", 1, "b"])),
            vec!["a".to_owned(), "b".to_owned()]
        );
        assert!(string_array(&serde_json::json!(null)).is_empty());
    }

    /* ------------------------------------------------- shared revocation tests */

    use std::collections::HashMap;
    use std::sync::{Mutex as StdMutex, PoisonError};

    use async_trait::async_trait;
    use pg_redis::auth_state::AuthStateError;

    /// The shared store of two core "instances"; the database is never reached in these tests.
    #[derive(Default)]
    struct SharedFlags {
        flags: StdMutex<HashMap<String, u64>>,
    }

    #[async_trait]
    impl AuthStateStore for SharedFlags {
        async fn incr_window(&self, _key: &str, _window_ms: u64) -> Result<u64, AuthStateError> {
            Ok(1)
        }

        async fn set_flag(&self, key: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
            self.flags
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key.to_owned(), ttl_ms.max(1));
            Ok(())
        }

        async fn flag_remaining_ms(&self, key: &str) -> Result<u64, AuthStateError> {
            Ok(self
                .flags
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(key)
                .copied()
                .unwrap_or_default())
        }

        async fn del(&self, keys: &[String]) -> Result<(), AuthStateError> {
            let mut flags = self.flags.lock().unwrap_or_else(PoisonError::into_inner);
            for key in keys {
                flags.remove(key);
            }
            Ok(())
        }

        async fn clear(&self) -> Result<(), AuthStateError> {
            self.flags
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            Ok(())
        }
    }

    fn unreachable_pool() -> sqlx::PgPool {
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_millis(50))
            .connect_lazy("postgresql://postgres@127.0.0.1:1/unreachable")
            .expect("a lazy pool parses the URL without connecting")
    }

    #[tokio::test]
    async fn a_revocation_written_on_one_instance_is_enforced_on_another() {
        let shared: Arc<dyn AuthStateStore> = Arc::new(SharedFlags::default());
        let first = RevocationStore::with_auth_state(unreachable_pool(), shared.clone());
        let second = RevocationStore::with_auth_state(unreachable_pool(), shared.clone());
        let jti = "cross-instance-jti";
        let now = Utc::now();

        // No flag and an unreachable durable table: revocation cannot be proven absent, so the
        // store fails closed with 503 instead of accepting the session.
        let error = second
            .is_revoked(Some(jti), now)
            .await
            .expect_err("fail closed without shared or durable state");
        assert_eq!(error.status, 503);
        assert_eq!(error.code, "AUTH_STATE_UNAVAILABLE");

        // The first node logs the session out; the shared flag is the authoritative copy and is
        // visible to the second node/plane without querying the local table.
        shared
            .set_flag(&pg_redis::revocation_key(jti), 60_000)
            .await
            .expect("shared flag");
        assert!(first.is_revoked(Some(jti), now).await.expect("flag set"));
        assert!(second.is_revoked(Some(jti), now).await.expect("flag set"));

        // Losing the shared flag while the durable table is unreachable still fails closed.
        shared
            .del(&[pg_redis::revocation_key(jti)])
            .await
            .expect("del");
        assert_eq!(
            second
                .is_revoked(Some(jti), now)
                .await
                .expect_err("fail closed")
                .code,
            "AUTH_STATE_UNAVAILABLE"
        );
        // A missing/empty jti is not revoked (token validation rejects missing jti first).
        assert!(!first.is_revoked(None, now).await.expect("none"));
        assert!(!first.is_revoked(Some(""), now).await.expect("empty"));
    }

    #[test]
    fn shared_auth_redis_url_is_forced_to_logical_db_zero() {
        assert_eq!(
            force_redis_db_zero("redis://core:secret@10.0.0.5:6379/1"),
            "redis://core:secret@10.0.0.5:6379/0"
        );
        assert_eq!(
            force_redis_db_zero("rediss://cache.example:6380"),
            "rediss://cache.example:6380/0"
        );
        assert_eq!(
            force_redis_db_zero("redis://[::1]:6379/2?protocol=resp3"),
            "redis://[::1]:6379/0?protocol=resp3"
        );
        // Live `/0` stays `/0`, and an explicit path segment that is not a DB index is preserved
        // after `/0` (Redis only accepts numeric path DBs, so this is conservative).
        assert_eq!(
            force_redis_db_zero("redis://127.0.0.1:6379/0"),
            "redis://127.0.0.1:6379/0"
        );
    }

    #[test]
    fn plane_scoped_eddsa_keys_never_verify_across_planes() {
        use pg_domain_auth::{
            verify_session_eddsa, Ed25519SessionKeyPair, JsonWebKeySet, SessionClaims,
            SESSION_SIGNING_ED25519_SEED_ENV,
        };
        let base = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let live_seed = BTreeMap::from([
            (
                pg_domain_auth::SESSION_SIGNING_V2_ENABLED_ENV.to_owned(),
                "true".to_owned(),
            ),
            (SESSION_SIGNING_ED25519_SEED_ENV.to_owned(), base.to_owned()),
        ]);
        let sandbox_seed = pg_domain_auth::plane_scoped_seed(base, "SANDBOX");
        assert_ne!(base, sandbox_seed);
        assert_eq!(
            SessionSigningSettings::plane_seed(&live_seed, "SANDBOX").expect("sandbox seed"),
            Some(sandbox_seed.clone())
        );
        assert_eq!(
            SessionSigningSettings::plane_seed(&live_seed, "LIVE").expect("live seed"),
            Some(base.to_owned())
        );
        let live = Ed25519SessionKeyPair::parse_seed(base, None).expect("live key");
        let sandbox = Ed25519SessionKeyPair::parse_seed(&sandbox_seed, None).expect("sandbox key");
        assert_ne!(live.kid(), sandbox.kid());
        let mut claims = SessionClaims::new("00000000-0000-4000-8000-000000000001", "COMPLIANCE")
            .with_authorities(["sandbox:read"])
            .with_channel(Channel::Admin)
            .expect("channel");
        claims.jti = Some("jti-plane".to_owned());
        claims.iat = Some(Utc::now().timestamp());
        claims.exp = Some(Utc::now().timestamp() + 600);
        let sandbox_token = pg_domain_auth::sign_session_eddsa(&claims, &sandbox).expect("sign");
        let live_jwks = JsonWebKeySet::from_pairs(std::slice::from_ref(&live));
        assert!(verify_session_eddsa(&sandbox_token, &live_jwks, None, Utc::now(), None).is_err());
        let live_token = pg_domain_auth::sign_session_eddsa(&claims, &live).expect("sign");
        assert!(verify_session_eddsa(
            &live_token,
            &JsonWebKeySet::from_pairs(&[live]),
            None,
            Utc::now(),
            None
        )
        .is_ok());
    }

    #[test]
    fn jwks_and_introspection_are_reachable_only_by_authorized_service_channels() {
        assert!(edge_channel("/internal/auth/jwks.json"));
        assert!(edge_channel("/internal/auth/introspect"));
        let req = ntex::web::test::TestRequest::default()
            .uri("/internal/auth/jwks.json")
            .to_http_request();
        // MTLS_REQUIRED rejects a request without a client certificate even on the JWKS route.
        let error = require_channel_identity(&req, true).expect_err("no peer certificate");
        assert_eq!(error.status, 401);
    }

    #[test]
    fn token_touch_debouncer_enforces_window_per_token() {
        let debouncer = TokenTouchDebouncer::default();
        let token_a = uuid::Uuid::new_v4();
        let token_b = uuid::Uuid::new_v4();
        let start = Instant::now();

        assert!(debouncer.should_touch(token_a, start));
        assert!(!debouncer.should_touch(token_a, start + Duration::from_secs(30)));
        assert!(debouncer.should_touch(token_b, start + Duration::from_secs(30)));
        assert!(debouncer.should_touch(token_a, start + TOKEN_TOUCH_DEBOUNCE_WINDOW));
    }

    #[test]
    fn edge_common_name_requires_channel_allowed_cn_and_uses_cache() {
        let allowed_cn = pg_mtls::allowed_channel_cns("/internal/admin/merchants")
            .and_then(|cns| cns.first().copied())
            .expect("admin channel CN");

        let wrong_cn_req = ntex::web::test::TestRequest::default()
            .uri("/internal/admin/merchants")
            .to_http_request();
        wrong_cn_req
            .extensions_mut()
            .insert(CachedPeerIdentity(Some(pg_mtls::PeerIdentity {
                common_names: vec!["unlisted-edge.local".to_owned()],
                dns_names: Vec::new(),
                ip_addresses: Vec::new(),
                authorized_by_ca: true,
            })));
        assert_eq!(edge_common_name(&wrong_cn_req), None);

        let right_cn_req = ntex::web::test::TestRequest::default()
            .uri("/internal/admin/merchants")
            .to_http_request();
        right_cn_req
            .extensions_mut()
            .insert(CachedPeerIdentity(Some(pg_mtls::PeerIdentity {
                common_names: vec![allowed_cn.to_owned()],
                dns_names: Vec::new(),
                ip_addresses: Vec::new(),
                authorized_by_ca: true,
            })));
        assert_eq!(edge_common_name(&right_cn_req).as_deref(), Some(allowed_cn));
    }

    #[tokio::test]
    async fn an_unconfigured_redis_uses_the_process_copy() {
        // The selection helper is the composition rule applied by `AuthService::new`: no
        // connection means the bounded process store, and it answers every call.
        let store = pg_redis::auth_state::auth_state_for(None);
        assert!(store.flag_remaining_ms("pgauth:revoked:x").await.is_ok());
        assert_eq!(
            store.incr_window("pgauth:login-id:x:count", 60_000).await,
            Ok(1)
        );
    }

    #[tokio::test]
    async fn sandbox_hs256_signing_key_is_plane_scoped_and_live_rejects_it() {
        let pool = unreachable_pool();
        let sandbox = AuthService::with_auth_state(
            pool.clone(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Sandbox,
            Arc::new(pg_redis::auth_state::MemoryAuthStateStore::default()),
        );
        let live = AuthService::with_auth_state(
            pool,
            DB_MASTER.to_owned(),
            ExecutionPlane::Live,
            Arc::new(pg_redis::auth_state::MemoryAuthStateStore::default()),
        );
        let claims = SessionClaims::new("00000000-0000-4000-8000-000000000001", "COMPLIANCE")
            .with_authorities(["sandbox:read"])
            .with_channel(Channel::Admin)
            .expect("channel");
        let sandbox_token = sandbox.sign_session(&claims).expect("sandbox sign");
        assert!(live
            .verify_session_claims(&sandbox_token, Utc::now())
            .is_err());
        let live_token = live.sign_session(&claims).expect("live sign");
        // Sandbox bridge verification still accepts Live sessions signed with the base key.
        sandbox
            .verify_session_claims(&live_token, Utc::now())
            .expect("sandbox verifies live token");
    }

    #[test]
    fn revocation_boot_policy_matrix_fails_closed_without_shared_store() {
        use DeploymentEnvironment as D;
        let cases = [
            // Only explicit single-plane local/dev/test Live without a shared store is durable.
            (
                ExecutionPlane::Live,
                D::Development,
                false,
                false,
                RevocationBootDecision::DurableOnly,
            ),
            (
                ExecutionPlane::Live,
                D::Test,
                false,
                false,
                RevocationBootDecision::DurableOnly,
            ),
            // Sandbox/multi-plane must never silently degrade to durable-only.
            (
                ExecutionPlane::Sandbox,
                D::Development,
                false,
                false,
                RevocationBootDecision::FailClosed,
            ),
            (
                ExecutionPlane::Sandbox,
                D::Test,
                false,
                false,
                RevocationBootDecision::FailClosed,
            ),
            // A configured shared store that could not be established fails closed in dev/test.
            (
                ExecutionPlane::Live,
                D::Development,
                true,
                false,
                RevocationBootDecision::FailClosed,
            ),
            (
                ExecutionPlane::Live,
                D::Test,
                true,
                false,
                RevocationBootDecision::FailClosed,
            ),
            // Staging/production refuse to boot without a shared connection.
            (
                ExecutionPlane::Live,
                D::Staging,
                false,
                false,
                RevocationBootDecision::RefuseBoot,
            ),
            (
                ExecutionPlane::Live,
                D::Production,
                false,
                false,
                RevocationBootDecision::RefuseBoot,
            ),
            (
                ExecutionPlane::Sandbox,
                D::Staging,
                false,
                false,
                RevocationBootDecision::RefuseBoot,
            ),
            (
                ExecutionPlane::Sandbox,
                D::Production,
                false,
                false,
                RevocationBootDecision::RefuseBoot,
            ),
            // An established shared connection is always Shared (even for a lazy runtime handle).
            (
                ExecutionPlane::Live,
                D::Development,
                false,
                true,
                RevocationBootDecision::Shared,
            ),
            (
                ExecutionPlane::Sandbox,
                D::Production,
                true,
                true,
                RevocationBootDecision::Shared,
            ),
        ];
        for (plane, deployment, configured, available, expected) in cases {
            assert_eq!(
                classify_revocation_boot(plane, deployment, configured, available),
                expected,
                "plane={plane:?} deployment={deployment:?} configured={configured} available={available}"
            );
        }
    }

    #[test]
    fn claims_fallback_requires_explicit_local_sandbox_development() {
        use pg_config::Env;
        let base = || Env::default();
        assert!(!claims_fallback_allowed_for(
            &base(),
            ExecutionPlane::Sandbox,
            DeploymentEnvironment::Development
        ));
        assert!(claims_fallback_allowed_for(
            &base().with_value("NODE_ENV", "development"),
            ExecutionPlane::Sandbox,
            DeploymentEnvironment::Development
        ));
        assert!(claims_fallback_allowed_for(
            &base().with_value("AUTH_CLAIMS_FALLBACK_ALLOWED", "true"),
            ExecutionPlane::Sandbox,
            DeploymentEnvironment::Development
        ));
        for blocked in [
            base().with_value("NODE_ENV", "test"),
            base()
                .with_value("NODE_ENV", "test")
                .with_value("AUTH_CLAIMS_FALLBACK_ALLOWED", "true"),
            base()
                .with_value("NODE_ENV", "development")
                .with_value("AUTH_CLAIMS_FALLBACK_ALLOWED", "false"),
            base().with_value("NODE_ENV", "development").with_value(
                "LIVE_AUTH_INTROSPECT_URL",
                "https://live.internal/introspect",
            ),
            base()
                .with_value("NODE_ENV", "development")
                .with_value("REDIS_URL", "redis://127.0.0.1:6379/0"),
            base()
                .with_value("AUTH_CLAIMS_FALLBACK_ALLOWED", "true")
                .with_value("AUTH_REVOCATION_REDIS_URL", "redis://127.0.0.1:6379/0"),
        ] {
            assert!(!claims_fallback_allowed_for(
                &blocked,
                ExecutionPlane::Sandbox,
                DeploymentEnvironment::Development
            ));
        }
        // Deployed test / production / staging never allow claims fallback, even with the flag.
        for deployment in [
            DeploymentEnvironment::Test,
            DeploymentEnvironment::Staging,
            DeploymentEnvironment::Production,
        ] {
            assert!(!claims_fallback_allowed_for(
                &base()
                    .with_value("NODE_ENV", "development")
                    .with_value("AUTH_CLAIMS_FALLBACK_ALLOWED", "true"),
                ExecutionPlane::Sandbox,
                deployment
            ));
        }
        // Live plane never uses the Sandbox claims fallback.
        assert!(!claims_fallback_allowed_for(
            &base()
                .with_value("NODE_ENV", "development")
                .with_value("AUTH_CLAIMS_FALLBACK_ALLOWED", "true"),
            ExecutionPlane::Live,
            DeploymentEnvironment::Development
        ));
    }

    #[test]
    fn snapshot_freshness_rejects_old_zero_and_future_timestamps() {
        let now = Utc::now();
        let mut snapshot = AuthContextSnapshot {
            user_id: "00000000-0000-4000-8000-000000000001".to_owned(),
            status: "ACTIVE".to_owned(),
            role: "COMPLIANCE".to_owned(),
            merchant_id: None,
            authorities: vec!["*".to_owned()],
            app_scope_ids: Vec::new(),
            mfa_required: false,
            is_maker: false,
            is_checker: false,
            sessions_invalid_before_ms: None,
            merchant_status: None,
            merchant_trade_name: None,
            updated_at_ms: now.timestamp_millis(),
            last_activity_at_ms: None,
        };
        assert!(snapshot_is_fresh(&snapshot, now, Channel::Admin));
        snapshot.updated_at_ms = 0;
        assert!(!snapshot_is_fresh(&snapshot, now, Channel::Admin));
        snapshot.updated_at_ms = (now - chrono::Duration::minutes(31)).timestamp_millis();
        assert!(!snapshot_is_fresh(&snapshot, now, Channel::Admin));
        snapshot.updated_at_ms = (now + chrono::Duration::minutes(10)).timestamp_millis();
        assert!(!snapshot_is_fresh(&snapshot, now, Channel::Admin));
        snapshot.updated_at_ms = (now + chrono::Duration::seconds(30)).timestamp_millis();
        assert!(snapshot_is_fresh(&snapshot, now, Channel::Admin));
    }

    #[tokio::test]
    async fn fail_closed_revocation_placeholder_denies_every_session() {
        let store: Arc<dyn AuthStateStore> = Arc::new(UnavailableAuthStateStore {
            reason: "shared revocation unavailable".to_owned(),
        });
        let service = AuthService::assemble(
            unreachable_pool(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Live,
            DeploymentEnvironment::Development,
            store.clone(),
            RevocationStore::with_auth_state(unreachable_pool(), store),
        );
        let claims = SessionClaims::new("00000000-0000-4000-8000-000000000001", "COMPLIANCE")
            .with_authorities(["*"])
            .with_channel(Channel::Admin)
            .expect("channel");
        let token = service.sign_session(&claims).expect("sign");
        let error = service
            .authenticate(&bearer_headers(&token), Utc::now())
            .await
            .expect_err("fail-closed revocation store denies session");
        assert_eq!(error.status, 503);
        assert_eq!(error.code, "AUTH_STATE_UNAVAILABLE");
    }

    /* ---------------------------------------------------- database auth tests */

    const DB_MASTER: &str = "auth-integration-master-key-0123456789";
    const DB_DEFAULT_URL: &str =
        "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

    async fn test_pool() -> Option<sqlx::PgPool> {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| DB_DEFAULT_URL.to_owned());
        match sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await
        {
            Ok(pool) => Some(pool),
            Err(error) => {
                if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                    panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}: {error}");
                }
                eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
                None
            }
        }
    }

    #[derive(Clone)]
    struct TestUser {
        id: Uuid,
    }

    async fn insert_test_user(
        pool: &sqlx::PgPool,
        role: &str,
        merchant_id: Option<Uuid>,
        authorities: &[&str],
        mfa_required: bool,
        is_maker: bool,
        is_checker: bool,
    ) -> TestUser {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, email, role, merchant_id, authorities_map, status,
                                is_maker, is_checker, mfa_required)
             VALUES ($1, $2, $3::\"UserRole\", $4, $5::jsonb, 'ACTIVE'::\"UserStatus\",
                     $6, $7, $8)",
        )
        .bind(id)
        .bind(format!("auth-test-{id}@example.test"))
        .bind(role)
        .bind(merchant_id)
        .bind(serde_json::json!(authorities))
        .bind(is_maker)
        .bind(is_checker)
        .bind(mfa_required)
        .execute(pool)
        .await
        .expect("insert auth test user");
        TestUser { id }
    }

    async fn delete_test_user(pool: &sqlx::PgPool, id: Uuid) {
        let _ = sqlx::query("DELETE FROM refresh_token_families WHERE user_id = $1")
            .bind(id)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await;
    }

    async fn insert_test_family(pool: &sqlx::PgPool, user: Uuid, now: DateTime<Utc>) -> Uuid {
        let family_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO refresh_token_families
               (id, user_id, active_token_id, retired_token_ids, revoked, expires_at,
                mfa_completed)
             VALUES ($1, $2, $3, '[]'::jsonb, FALSE, $4, FALSE)",
        )
        .bind(family_id)
        .bind(user)
        .bind(format!("hash-{family_id}"))
        .bind(now + chrono::Duration::days(1))
        .execute(pool)
        .await
        .expect("insert refresh family");
        family_id
    }

    #[allow(clippy::too_many_arguments)]
    fn session_token(
        user: Uuid,
        role: &str,
        merchant_id: Option<Uuid>,
        channel: Channel,
        jti: &str,
        family: Option<Uuid>,
        issued_ms: i64,
        now: DateTime<Utc>,
    ) -> String {
        let mut claims = SessionClaims::new(user.to_string(), role)
            .with_authorities(["*"])
            .with_channel(channel)
            .expect("channel")
            .with_plane("LIVE");
        if let Some(merchant_id) = merchant_id {
            claims = claims.with_merchant(merchant_id.to_string());
        }
        if let Some(family) = family {
            claims = claims.with_family_id(family.to_string());
        }
        claims.jti = Some(jti.to_owned());
        claims.iat = Some(issued_ms / 1000);
        claims.issued_at_ms = Some(issued_ms);
        claims.exp = Some(issued_ms / 1000 + pg_domain_auth::SESSION_TTL_SECONDS);
        pg_domain_auth::sign_session_at(&claims, DB_MASTER, now).expect("sign")
    }

    fn bearer_headers(token: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            ntex::http::header::AUTHORIZATION,
            ntex::http::header::HeaderValue::from_str(&format!("Bearer {token}")).expect("header"),
        );
        headers
    }

    #[tokio::test]
    async fn logout_revokes_the_access_jti_and_the_linked_refresh_family() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let user = insert_test_user(&pool, "COMPLIANCE", None, &["*"], false, true, true).await;
        let now = Utc::now();
        let family = insert_test_family(&pool, user.id, now).await;
        let jti = Uuid::new_v4().to_string();
        let token = session_token(
            user.id,
            "COMPLIANCE",
            None,
            Channel::Admin,
            &jti,
            Some(family),
            now.timestamp_millis(),
            now,
        );
        let auth = AuthService::with_auth_state(
            pool.clone(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Live,
            Arc::new(pg_redis::auth_state::MemoryAuthStateStore::default()),
        );
        let principal = auth
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect("session accepted before logout");
        revoke_principal_session_with_token(&auth, &principal, Some(&token), now)
            .await
            .expect("logout revokes session and family");
        let revoked: bool =
            sqlx::query_scalar("SELECT revoked FROM refresh_token_families WHERE id = $1")
                .bind(family)
                .fetch_one(&pool)
                .await
                .expect("family read");
        assert!(
            revoked,
            "logout must revoke the linked refresh-token family"
        );
        let error = auth
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect_err("access session revoked");
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "SESSION_REVOKED");
        let _ = sqlx::query("DELETE FROM session_revocations WHERE jti = $1")
            .bind(&jti)
            .execute(&pool)
            .await;
        delete_test_user(&pool, user.id).await;
    }

    #[tokio::test]
    async fn session_cutoff_uses_millisecond_issue_time_idle_timeout_and_merchant_status() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let now = Utc::now();
        let merchant_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO merchants (id, legal_name, trade_name, status, onboarding_channel, country)
             VALUES ($1, 'auth-test-legal', 'auth-test-trade', 'ACTIVE'::\"MerchantStatus\",
                     'TEST', 'LY')",
        )
        .bind(merchant_id)
        .execute(&pool)
        .await
        .expect("merchant");
        let user = insert_test_user(
            &pool,
            "MERCHANT_ADMIN",
            Some(merchant_id),
            &["merchant:read"],
            false,
            false,
            false,
        )
        .await;
        let auth = AuthService::with_auth_state(
            pool.clone(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Live,
            Arc::new(pg_redis::auth_state::MemoryAuthStateStore::default()),
        );

        // Same-second cutoff precision: iat_ms is compared with sessions_invalid_before.
        let issued_ms = now.timestamp_millis() - 200;
        let cutoff_ms = now.timestamp_millis() - 100;
        let old_token = session_token(
            user.id,
            "MERCHANT_ADMIN",
            Some(merchant_id),
            Channel::Merchant,
            &Uuid::new_v4().to_string(),
            None,
            issued_ms,
            now,
        );
        sqlx::query("UPDATE users SET sessions_invalid_before = $2 WHERE id = $1")
            .bind(user.id)
            .bind(DateTime::<Utc>::from_timestamp_millis(cutoff_ms).expect("cutoff"))
            .execute(&pool)
            .await
            .expect("set cutoff");
        let error = auth
            .authenticate(&bearer_headers(&old_token), now)
            .await
            .expect_err("token issued before the millisecond cutoff");
        assert_eq!(error.code, "SESSION_REVOKED");
        sqlx::query("UPDATE users SET sessions_invalid_before = NULL WHERE id = $1")
            .bind(user.id)
            .execute(&pool)
            .await
            .expect("clear cutoff");

        // Idle timeout: staff 30 minutes; a token issued an hour ago with no activity is idle.
        let idle_user =
            insert_test_user(&pool, "COMPLIANCE", None, &["*"], false, false, false).await;
        let idle_issued = now - chrono::Duration::minutes(60);
        let idle_token = session_token(
            idle_user.id,
            "COMPLIANCE",
            None,
            Channel::Admin,
            &Uuid::new_v4().to_string(),
            None,
            idle_issued.timestamp_millis(),
            now,
        );
        let error = auth
            .authenticate(&bearer_headers(&idle_token), now)
            .await
            .expect_err("idle session expired");
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "SESSION_INVALID");
        sqlx::query("UPDATE users SET last_activity_at = $2 WHERE id = $1")
            .bind(idle_user.id)
            .bind(now - chrono::Duration::minutes(5))
            .execute(&pool)
            .await
            .expect("recent activity");
        // Absolute lifetime is still within 12h; recent activity keeps the session alive.
        // The token was issued an hour ago; simulate activity after issue and before now.
        let active_token = session_token(
            idle_user.id,
            "COMPLIANCE",
            None,
            Channel::Admin,
            &Uuid::new_v4().to_string(),
            None,
            idle_issued.timestamp_millis(),
            now,
        );
        auth.authenticate(&bearer_headers(&active_token), now)
            .await
            .expect("recent activity keeps the session alive");

        // Suspended merchant refuses merchant sessions; reinstating alone does not revive the old
        // token once sessions were invalidated (cutoff persists).
        let live_token = session_token(
            user.id,
            "MERCHANT_ADMIN",
            Some(merchant_id),
            Channel::Merchant,
            &Uuid::new_v4().to_string(),
            None,
            now.timestamp_millis(),
            now,
        );
        sqlx::query("UPDATE merchants SET status = 'SUSPENDED'::\"MerchantStatus\" WHERE id = $1")
            .bind(merchant_id)
            .execute(&pool)
            .await
            .expect("suspend merchant");
        let error = auth
            .authenticate(&bearer_headers(&live_token), now)
            .await
            .expect_err("suspended merchant session refused");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "MERCHANT_NOT_ACTIVE");
        sqlx::query("UPDATE merchants SET status = 'ACTIVE'::\"MerchantStatus\" WHERE id = $1")
            .bind(merchant_id)
            .execute(&pool)
            .await
            .expect("reinstate merchant");
        pg_db::invalidate_user_sessions(&pool, user.id, now + chrono::Duration::seconds(2))
            .await
            .expect("invalidate");
        let error = auth
            .authenticate(&bearer_headers(&live_token), now)
            .await
            .expect_err("old token invalid after reactivation cutoff");
        assert_eq!(error.code, "SESSION_REVOKED");

        delete_test_user(&pool, user.id).await;
        delete_test_user(&pool, idle_user.id).await;
        let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .execute(&pool)
            .await;
    }

    #[tokio::test]
    async fn sandbox_verifies_live_eddsa_tokens_via_the_shared_public_jwks() {
        use pg_domain_auth::{sign_session_eddsa, Ed25519SessionKeyPair, JsonWebKeySet};
        let keypair = Ed25519SessionKeyPair::generate(Some("live-test-key".to_owned()));
        let jwks = JsonWebKeySet::from_pairs(std::slice::from_ref(&keypair));
        let shared = Arc::new(SharedFlagsWithValues::default());
        shared
            .set_value(
                LIVE_SHARED_JWKS_KEY,
                &serde_json::to_string(&jwks).expect("jwks json"),
                60_000,
            )
            .await
            .expect("store live jwks");
        let store: Arc<dyn AuthStateStore> = shared.clone();
        let sandbox = AuthService::with_auth_state(
            unreachable_pool(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Sandbox,
            store,
        );
        let now = Utc::now();
        let mut claims = SessionClaims::new("00000000-0000-4000-8000-000000000001", "COMPLIANCE")
            .with_authorities(["sandbox:read"])
            .with_channel(Channel::Admin)
            .expect("channel")
            .with_plane("LIVE");
        claims.jti = Some(Uuid::new_v4().to_string());
        claims.iat = Some(now.timestamp());
        claims.issued_at_ms = Some(now.timestamp_millis());
        claims.exp = Some(now.timestamp() + 600);
        let token = sign_session_eddsa(&claims, &keypair).expect("eddsa token");
        // Without the shared Live public JWKS the Sandbox verifier cannot validate the token.
        assert!(sandbox.verify_session_claims(&token, now).is_err());
        sandbox.merge_live_shared_jwks().await;
        let verified = sandbox
            .verify_session_claims(&token, now)
            .expect("merged Live public key verifies Live EdDSA token");
        assert_eq!(verified.claims.plane.as_deref(), Some("LIVE"));

        // Live rotates/removes its published JWKS: the removed key must stop verifying on
        // Sandbox instead of remaining trusted for the process lifetime.
        let replacement = Ed25519SessionKeyPair::generate(Some("live-test-key-2".to_owned()));
        let next_jwks = JsonWebKeySet::from_pairs(std::slice::from_ref(&replacement));
        shared
            .set_value(
                LIVE_SHARED_JWKS_KEY,
                &serde_json::to_string(&next_jwks).expect("next jwks json"),
                60_000,
            )
            .await
            .expect("store rotated live jwks");
        sandbox.merge_live_shared_jwks().await;
        assert!(
            sandbox.verify_session_claims(&token, now).is_err(),
            "removed Live key must be dropped"
        );
        let mut next_claims = claims.clone();
        next_claims.jti = Some(Uuid::new_v4().to_string());
        let next_token = sign_session_eddsa(&next_claims, &replacement).expect("next token");
        assert!(
            sandbox.verify_session_claims(&next_token, now).is_ok(),
            "replacement Live key verifies"
        );
        // An emptied shared document removes the cross-plane keys too.
        shared
            .set_value(
                LIVE_SHARED_JWKS_KEY,
                &serde_json::to_string(&JsonWebKeySet::default()).expect("empty jwks json"),
                60_000,
            )
            .await
            .expect("store empty live jwks");
        sandbox.merge_live_shared_jwks().await;
        assert!(sandbox.verify_session_claims(&next_token, now).is_err());
    }

    #[tokio::test]
    async fn sandbox_mirror_uses_authoritative_snapshot_and_plane_revocation_flag() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let now = Utc::now();
        let user = insert_test_user(
            &pool,
            "COMPLIANCE",
            None,
            &["sandbox:read"],
            true,
            true,
            false,
        )
        .await;
        let shared: Arc<dyn AuthStateStore> = Arc::new(SharedFlagsWithValues::default());
        let live = AuthService::with_auth_state(
            pool.clone(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Live,
            shared.clone(),
        );
        let sandbox = AuthService::with_auth_state(
            pool.clone(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Sandbox,
            shared.clone(),
        );
        let claims = SessionClaims::new(user.id.to_string(), "COMPLIANCE")
            .with_authorities(["sandbox:read"])
            .with_channel(Channel::Admin)
            .expect("channel");
        let token = live.sign_session(&claims).expect("sign");
        live.publish_user_context(user.id, now).await;

        let sandbox_principal = sandbox
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect("sandbox accepts Live session from authoritative snapshot");
        assert_eq!(
            sandbox_principal.user_id.as_deref(),
            Some(user.id.to_string().as_str())
        );
        let mirrored = pg_db::find_user(&pool, user.id)
            .await
            .expect("read")
            .expect("mirror row");
        assert!(mirrored.mfa_required, "authoritative mfa_required copied");
        assert!(mirrored.is_maker, "authoritative is_maker copied");
        assert!(!mirrored.is_checker, "authoritative is_checker copied");

        // Changing Live flags/status updates the snapshot; the same token resolves the new state.
        sqlx::query("UPDATE users SET mfa_required = FALSE, is_checker = TRUE WHERE id = $1")
            .bind(user.id)
            .execute(&pool)
            .await
            .expect("update flags");
        live.publish_user_context(user.id, now).await;
        sandbox
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect("updated flags accepted");
        let mirrored = pg_db::find_user(&pool, user.id)
            .await
            .expect("read")
            .expect("mirror row");
        assert!(!mirrored.mfa_required);
        assert!(mirrored.is_checker);

        // Live logout writes the shared revocation flag; the Sandbox plane sees it immediately.
        let sandbox_principal = sandbox
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect("still valid");
        revoke_principal_session_with_token(&live, &sandbox_principal, Some(&token), now)
            .await
            .expect("logout");
        let error = sandbox
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect_err("sandbox sees Live revocation");
        assert_eq!(error.code, "SESSION_REVOKED");

        // Suspending the Live user propagates as SESSION_USER_INACTIVE via the snapshot.
        let token2 = live
            .sign_session(
                &SessionClaims::new(user.id.to_string(), "COMPLIANCE")
                    .with_authorities(["sandbox:read"])
                    .with_channel(Channel::Admin)
                    .expect("channel"),
            )
            .expect("sign");
        sqlx::query("UPDATE users SET status = 'SUSPENDED' WHERE id = $1")
            .bind(user.id)
            .execute(&pool)
            .await
            .expect("suspend");
        live.publish_user_context(user.id, now).await;
        let error = sandbox
            .authenticate(&bearer_headers(&token2), now)
            .await
            .expect_err("suspended Live user refused");
        assert_eq!(error.code, "SESSION_USER_INACTIVE");

        // A token claiming the SANDBOX plane is refused by Live even when signed with a local key.
        let mut fabricated = SessionClaims::new(user.id.to_string(), "COMPLIANCE")
            .with_authorities(["*"])
            .with_channel(Channel::Admin)
            .expect("channel");
        fabricated.plane = Some("SANDBOX".to_owned());
        fabricated.jti = Some(Uuid::new_v4().to_string());
        fabricated.iat = Some(now.timestamp());
        fabricated.issued_at_ms = Some(now.timestamp_millis());
        fabricated.exp = Some(now.timestamp() + 600);
        // sign_session stamps the Live plane when absent; sign directly to keep SANDBOX.
        let sandbox_plane_token =
            pg_domain_auth::sign_session_at(&fabricated, DB_MASTER, now).expect("sign");
        let error = live
            .authenticate(&bearer_headers(&sandbox_plane_token), now)
            .await
            .expect_err("sandbox-plane token on Live");
        assert_eq!(error.code, "SANDBOX_TOKEN_ON_LIVE_PLANE");

        delete_test_user(&pool, user.id).await;
    }

    #[tokio::test]
    async fn deployed_test_sandbox_fails_closed_on_missing_or_stale_snapshot_and_enforces_status() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let now = Utc::now();
        let shared: Arc<dyn AuthStateStore> = Arc::new(SharedFlagsWithValues::default());
        let live = AuthService::assemble(
            pool.clone(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Live,
            DeploymentEnvironment::Development,
            shared.clone(),
            RevocationStore::with_auth_state(pool.clone(), shared.clone()),
        );
        let sandbox = AuthService::assemble(
            pool.clone(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Sandbox,
            DeploymentEnvironment::Test,
            shared.clone(),
            RevocationStore::with_auth_state(pool.clone(), shared),
        );
        assert!(!sandbox.claims_fallback_allowed());
        let merchant_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO merchants (id, legal_name, trade_name, status, onboarding_channel, country)
             VALUES ($1, 'snapshot-test-legal', 'snapshot-test-trade', 'ACTIVE'::\"MerchantStatus\",
                     'TEST', 'LY')",
        )
        .bind(merchant_id)
        .execute(&pool)
        .await
        .expect("merchant");
        let user = insert_test_user(
            &pool,
            "MERCHANT_ADMIN",
            Some(merchant_id),
            &["merchant:read"],
            false,
            false,
            false,
        )
        .await;
        let claims = SessionClaims::new(user.id.to_string(), "MERCHANT_ADMIN")
            .with_authorities(["merchant:read"])
            .with_channel(Channel::Merchant)
            .expect("channel")
            .with_merchant(merchant_id.to_string());
        let token = live.sign_session(&claims).expect("sign live token");

        // Missing shared snapshot in deployed Test must fail closed (no claims fallback).
        let error = sandbox
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect_err("missing snapshot");
        assert_eq!(error.status, 503);
        assert_eq!(error.code, "AUTH_STATE_UNAVAILABLE");

        // A stale snapshot is refused even on the Sandbox plane in Test.
        live.publish_user_context(user.id, now - chrono::Duration::hours(2))
            .await;
        let error = sandbox
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect_err("stale snapshot");
        assert_eq!(error.status, 503);
        assert_eq!(error.code, "AUTH_STATE_UNAVAILABLE");

        // Fresh snapshot: accepted.
        live.publish_user_context(user.id, now).await;
        let principal = sandbox
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect("fresh snapshot accepted");
        assert_eq!(
            principal.user_id.as_deref(),
            Some(user.id.to_string().as_str())
        );

        // Merchant status is enforced from the snapshot in deployed Test.
        sqlx::query("UPDATE merchants SET status = 'SUSPENDED'::\"MerchantStatus\" WHERE id = $1")
            .bind(merchant_id)
            .execute(&pool)
            .await
            .expect("suspend merchant");
        live.publish_user_context(user.id, now).await;
        let error = sandbox
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect_err("suspended merchant snapshot refused");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "MERCHANT_NOT_ACTIVE");

        // A suspended account snapshot is refused as inactive.
        sqlx::query("UPDATE users SET status = 'SUSPENDED' WHERE id = $1")
            .bind(user.id)
            .execute(&pool)
            .await
            .expect("suspend user");
        live.publish_user_context(user.id, now).await;
        let error = sandbox
            .authenticate(&bearer_headers(&token), now)
            .await
            .expect_err("suspended account snapshot refused");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "SESSION_USER_INACTIVE");

        delete_test_user(&pool, user.id).await;
        let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .execute(&pool)
            .await;
    }

    #[derive(Default)]
    struct SharedFlagsWithValues {
        flags: StdMutex<HashMap<String, u64>>,
        values: StdMutex<HashMap<String, String>>,
    }

    #[async_trait]
    impl AuthStateStore for SharedFlagsWithValues {
        async fn incr_window(&self, _key: &str, _window_ms: u64) -> Result<u64, AuthStateError> {
            Ok(1)
        }

        async fn set_flag(&self, key: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
            self.flags
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key.to_owned(), ttl_ms.max(1));
            Ok(())
        }

        async fn flag_remaining_ms(&self, key: &str) -> Result<u64, AuthStateError> {
            Ok(self
                .flags
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(key)
                .copied()
                .unwrap_or_default())
        }

        async fn del(&self, keys: &[String]) -> Result<(), AuthStateError> {
            let mut flags = self.flags.lock().unwrap_or_else(PoisonError::into_inner);
            let mut values = self.values.lock().unwrap_or_else(PoisonError::into_inner);
            for key in keys {
                flags.remove(key);
                values.remove(key);
            }
            Ok(())
        }

        async fn clear(&self) -> Result<(), AuthStateError> {
            Ok(())
        }

        async fn set_value(
            &self,
            key: &str,
            value: &str,
            _ttl_ms: u64,
        ) -> Result<(), AuthStateError> {
            self.values
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key.to_owned(), value.to_owned());
            Ok(())
        }

        async fn get_value(&self, key: &str) -> Result<Option<String>, AuthStateError> {
            Ok(self
                .values
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(key)
                .cloned())
        }

        fn supports_values(&self) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn live_introspection_returns_authoritative_context_and_follows_status() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let now = Utc::now();
        let user = insert_test_user(
            &pool,
            "COMPLIANCE",
            None,
            &["merchant:read"],
            true,
            true,
            true,
        )
        .await;
        let auth = AuthService::with_auth_state(
            pool.clone(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Live,
            Arc::new(pg_redis::auth_state::MemoryAuthStateStore::default()),
        );
        let claims = SessionClaims::new(user.id.to_string(), "COMPLIANCE")
            .with_authorities(["merchant:read"])
            .with_channel(Channel::Admin)
            .expect("channel");
        let token = auth.sign_session(&claims).expect("sign");
        let response = auth
            .introspect_token(&token, now)
            .await
            .expect("introspection");
        assert!(response.active);
        assert_eq!(response.channel, "admin");
        assert_eq!(response.context.user_id, user.id.to_string());
        assert_eq!(response.context.status, "ACTIVE");
        assert_eq!(response.context.role, "COMPLIANCE");
        assert_eq!(
            response.context.authorities,
            vec!["merchant:read".to_owned()]
        );
        assert!(response.context.mfa_required);
        assert!(response.context.is_maker);
        assert!(response.context.is_checker);
        assert_eq!(response.plane.as_deref(), Some("LIVE"));
        assert!(!response.jti.is_empty());

        // A suspended Live user is refused by introspection (fail closed on the Sandbox side).
        sqlx::query("UPDATE users SET status = 'SUSPENDED' WHERE id = $1")
            .bind(user.id)
            .execute(&pool)
            .await
            .expect("suspend");
        let error = auth
            .introspect_token(&token, now)
            .await
            .expect_err("suspended user refused");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "SESSION_USER_INACTIVE");
        delete_test_user(&pool, user.id).await;
    }

    #[tokio::test]
    async fn shared_revocation_flags_propagate_and_durable_rows_fallback() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let shared: Arc<dyn AuthStateStore> = Arc::new(SharedFlags::default());
        let first = RevocationStore::with_auth_state(pool.clone(), shared.clone());
        let second = RevocationStore::with_auth_state(pool.clone(), shared.clone());
        let jti = format!("auth-planetest-{}", Uuid::new_v4());
        let now = Utc::now();
        first
            .revoke(&jti, now.timestamp() + 3600, now)
            .await
            .expect("revoke");
        assert!(first.is_revoked(Some(&jti), now).await.expect("revoked"));
        assert!(second.is_revoked(Some(&jti), now).await.expect("revoked"));

        // A different shared store (the other plane's memory/Redis) still sees the durable row.
        let other_shared: Arc<dyn AuthStateStore> = Arc::new(SharedFlags::default());
        let third = RevocationStore::with_auth_state(pool.clone(), other_shared);
        // Simulate an empty shared flag by deleting the key from a fresh SharedFlags.
        assert!(third
            .is_revoked(Some(&jti), now)
            .await
            .expect("durable fallback"));
        sqlx::query("DELETE FROM session_revocations WHERE jti = $1")
            .bind(&jti)
            .execute(&pool)
            .await
            .ok();
    }

    #[allow(dead_code)]
    struct FailingStore;

    #[async_trait]
    impl AuthStateStore for FailingStore {
        async fn incr_window(&self, _key: &str, _window_ms: u64) -> Result<u64, AuthStateError> {
            Err(AuthStateError::new("down"))
        }
        async fn set_flag(&self, _key: &str, _ttl_ms: u64) -> Result<(), AuthStateError> {
            Err(AuthStateError::new("down"))
        }
        async fn flag_remaining_ms(&self, _key: &str) -> Result<u64, AuthStateError> {
            Err(AuthStateError::new("down"))
        }
        async fn del(&self, _keys: &[String]) -> Result<(), AuthStateError> {
            Err(AuthStateError::new("down"))
        }
        async fn clear(&self) -> Result<(), AuthStateError> {
            Err(AuthStateError::new("down"))
        }
    }

    #[tokio::test]
    async fn revocation_writes_and_reads_fail_closed_when_shared_and_durable_fail() {
        let store = RevocationStore::with_auth_state(unreachable_pool(), Arc::new(FailingStore));
        let now = Utc::now();
        let jti = "failing-store";
        // Both shared flag read and durable row read fail -> 503, never "not revoked".
        let error = store
            .is_revoked(Some(jti), now)
            .await
            .expect_err("fail closed read");
        assert_eq!(error.status, 503);
        assert_eq!(error.code, "AUTH_STATE_UNAVAILABLE");
        // Both writes fail -> 503, never a successful logout.
        let error = store
            .revoke(jti, now.timestamp() + 3600, now)
            .await
            .expect_err("fail closed write");
        assert_eq!(error.status, 503);
        assert_eq!(error.code, "AUTH_STATE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn durable_only_revoke_fails_closed_when_the_table_write_fails() {
        let store = RevocationStore::durable_only(unreachable_pool());
        let now = Utc::now();
        let error = store
            .revoke("durable-only-fail", now.timestamp() + 3600, now)
            .await
            .expect_err("table write failure must not report logout success");
        assert_eq!(error.status, 503);
        assert_eq!(error.code, "AUTH_STATE_UNAVAILABLE");
        let error = store
            .is_revoked(Some("durable-only-fail"), now)
            .await
            .expect_err("table read failure must fail closed");
        assert_eq!(error.status, 503);
        assert_eq!(error.code, "AUTH_STATE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn api_tokens_reject_empty_whitelist_suspended_application_and_use_request_clock() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let now = Utc::now();
        let merchant_id = Uuid::new_v4();
        let wallet_id = Uuid::new_v4();
        let gl_account = Uuid::new_v4();
        let application_id = Uuid::new_v4();
        let token_id = Uuid::new_v4();
        let raw = pg_domain_auth::generate_api_token(ExecutionPlane::Live);
        sqlx::query(
            "INSERT INTO merchants (id, legal_name, trade_name, status, onboarding_channel, country)
             VALUES ($1, 'api-test-legal', 'api-test-trade', 'ACTIVE'::\"MerchantStatus\",
                     'TEST', 'LY')",
        )
        .bind(merchant_id)
        .execute(&pool)
        .await
        .expect("merchant");
        sqlx::query(
            "INSERT INTO gl_accounts (id, account_type, owner_id, currency, shard_count)
             VALUES ($1, 'MERCHANT_WALLET'::\"GlAccountType\", $2, 'LYD', 1)",
        )
        .bind(gl_account)
        .bind(merchant_id.to_string())
        .execute(&pool)
        .await
        .expect("gl account");
        sqlx::query(
            "INSERT INTO wallets (id, merchant_id, gl_account_id, currency, status)
             VALUES ($1, $2, $3, 'LYD', 'ACTIVE'::\"WalletStatus\")",
        )
        .bind(wallet_id)
        .bind(merchant_id)
        .bind(gl_account)
        .execute(&pool)
        .await
        .expect("wallet");
        sqlx::query(
            "INSERT INTO applications (id, merchant_id, name, assigned_wallet_id, status)
             VALUES ($1, $2, 'api-test-app', $3, 'ACTIVE'::\"ApplicationStatus\")",
        )
        .bind(application_id)
        .bind(merchant_id)
        .bind(wallet_id)
        .execute(&pool)
        .await
        .expect("application");
        sqlx::query(
            "INSERT INTO access_tokens (id, merchant_id, application_id, name, token_hash,
                                        last_four, scopes, ip_whitelist_enabled, env)
             VALUES ($1, $2, $3, 'api-test', $4, 'test', '[\"payment:read\"]'::jsonb, TRUE, 'LIVE')",
        )
        .bind(token_id)
        .bind(merchant_id)
        .bind(application_id)
        .bind(hash_access_token(&raw))
        .execute(&pool)
        .await
        .expect("token");
        let auth = AuthService::with_auth_state(
            pool.clone(),
            DB_MASTER.to_owned(),
            ExecutionPlane::Live,
            Arc::new(pg_redis::auth_state::MemoryAuthStateStore::default()),
        );
        // Enabled allow-list with zero CIDRs fails closed.
        let error = auth
            .authenticate(&bearer_headers(&raw), now)
            .await
            .expect_err("empty allowlist refuses");
        assert_eq!(error.code, "ACCESS_TOKEN_IP_NOT_ALLOWED");
        sqlx::query(
            "INSERT INTO access_token_ips (id, token_id, cidr) VALUES ($1, $2, '10.0.0.0/8')",
        )
        .bind(Uuid::new_v4())
        .bind(token_id)
        .execute(&pool)
        .await
        .expect("cidr");
        let mut headers = bearer_headers(&raw);
        headers.insert(
            ntex::http::header::HeaderName::from_static("x-real-client-ip"),
            ntex::http::header::HeaderValue::from_static("10.1.2.3"),
        );
        auth.authenticate(&headers, now)
            .await
            .expect("active application + allowed address");
        // Application suspension kills the token.
        sqlx::query(
            "UPDATE applications SET status = 'SUSPENDED'::\"ApplicationStatus\" WHERE id = $1",
        )
        .bind(application_id)
        .execute(&pool)
        .await
        .expect("suspend application");
        let error = auth
            .authenticate(&headers, now)
            .await
            .expect_err("suspended application");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "APPLICATION_NOT_ACTIVE");
        sqlx::query(
            "UPDATE applications SET status = 'ACTIVE'::\"ApplicationStatus\" WHERE id = $1",
        )
        .bind(application_id)
        .execute(&pool)
        .await
        .expect("reactivate application");
        // Expiry uses the caller's request clock (`now`), not wall clock.
        sqlx::query("UPDATE access_tokens SET expires_at = $2 WHERE id = $1")
            .bind(token_id)
            .bind((now - chrono::Duration::seconds(1)).naive_utc())
            .execute(&pool)
            .await
            .expect("expire");
        let error = auth
            .authenticate(&headers, now)
            .await
            .expect_err("expired at request clock");
        assert_eq!(error.code, "ACCESS_TOKEN_EXPIRED");
        // With an earlier request clock the same row is still within its lifetime.
        sqlx::query("UPDATE access_tokens SET expires_at = $2 WHERE id = $1")
            .bind(token_id)
            .bind((now + chrono::Duration::seconds(30)).naive_utc())
            .execute(&pool)
            .await
            .expect("future expiry");
        auth.authenticate(&headers, now - chrono::Duration::seconds(60))
            .await
            .expect("request clock evaluates expiry");
        delete_test_token_rows(
            &pool,
            token_id,
            application_id,
            wallet_id,
            gl_account,
            merchant_id,
        )
        .await;
    }

    async fn delete_test_token_rows(
        pool: &sqlx::PgPool,
        token_id: Uuid,
        application_id: Uuid,
        wallet_id: Uuid,
        gl_account: Uuid,
        merchant_id: Uuid,
    ) {
        let _ = sqlx::query("DELETE FROM access_tokens WHERE id = $1")
            .bind(token_id)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM applications WHERE id = $1")
            .bind(application_id)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM wallets WHERE id = $1")
            .bind(wallet_id)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM gl_account_shards WHERE gl_account_id = $1")
            .bind(gl_account)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM gl_accounts WHERE id = $1")
            .bind(gl_account)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .execute(pool)
            .await;
    }
}
