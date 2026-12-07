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

use std::sync::{Arc, Mutex as StdMutex, OnceLock, RwLock as StdRwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use ntex::http::HeaderMap;
use ntex::web::HttpRequest;
use ntex_tls::PeerCertDer;
use pg_db::{AccessTokenRow, DbError};
use pg_domain_auth::{
    check_session_liveness_for_claims, hash_access_token, is_api_token, parse_authorities,
    plane_mismatch_error, session_algorithm, sign_session_eddsa, token_matches_plane,
    verify_session, ApiToken, ApiTokenV2, AuthError, Ed25519SessionKeyPair, ExecutionPlane,
    JsonWebKeySet, OkpJwk, Principal, SessionClaims, SessionKeyManager, SessionLifecyclePolicy,
    SessionSigningSettings, SessionVerifier, SessionVerifyMode, VerifiedSession,
};
use pg_http::ApiError;
use pg_redis::auth_state::{
    auth_state_for, AuthStateStore, MemoryAuthStateStore, RedisAuthStateStore,
};
use pg_redis::revocation::{decide, RevocationEntry};
use redis::aio::ConnectionManager;
use sqlx::Row as _;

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
    state: Arc<dyn AuthStateStore>,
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
    /// Build the store from the process Redis connection.
    ///
    /// This constructor is the pre-existing contract (`tests/shell.rs` builds it directly): a
    /// configured connection means Redis only, without the process mirror of
    /// [`pg_redis::FallbackAuthStateStore`]. The production authenticator uses
    /// [`RevocationStore::with_auth_state`] with the shared store of [`AuthService`], which keeps
    /// the TS memory fallback on a runtime Redis error.
    #[must_use]
    pub fn new(pool: sqlx::PgPool, redis: Option<ConnectionManager>) -> Self {
        let state: Arc<dyn AuthStateStore> = match redis {
            Some(connection) => Arc::new(RedisAuthStateStore::new(connection)),
            None => Arc::new(MemoryAuthStateStore::default()),
        };
        Self { pool, state }
    }

    /// Build the store over an explicit auth-state store (the composition root passes the same
    /// store the throttles use, exactly like `getAuthStateStore()` in TS).
    #[must_use]
    pub fn with_auth_state(pool: sqlx::PgPool, state: Arc<dyn AuthStateStore>) -> Self {
        Self { pool, state }
    }

    /// `flagRemainingMs(key)`: 0 when absent or when the store cannot answer (the table decides).
    async fn flag_remaining_ms(&self, jti: &str) -> u64 {
        self.state
            .flag_remaining_ms(&pg_redis::revocation_key(jti))
            .await
            .unwrap_or_default()
    }

    async fn set_flag(&self, jti: &str, ttl_ms: u64) -> bool {
        self.state
            .set_flag(&pg_redis::revocation_key(jti), ttl_ms)
            .await
            .is_ok()
    }

    /// `isSessionRevoked(jti, nowMs)`. A missing `jti` is never revoked.
    pub async fn is_revoked(&self, jti: Option<&str>, now: DateTime<Utc>) -> bool {
        let Some(jti) = jti.filter(|value| !value.is_empty()) else {
            return false;
        };
        let now_ms = now.timestamp_millis();
        let remaining = self.flag_remaining_ms(jti).await;
        // `revocation.ts` returns on a live Redis flag without touching the table.
        if remaining > 0 {
            return true;
        }
        let table = match pg_db::find_session_revocation(&self.pool, jti).await {
            Ok(row) => row.map(|expires_at| RevocationEntry {
                jti: jti.to_owned(),
                expires_at_ms: expires_at.timestamp_millis(),
            }),
            // The table is best effort in one direction: if it cannot be read the store answer
            // stands (`revocation.ts:isSessionRevoked` catch).
            Err(_) => return false,
        };
        let decision = decide(remaining, table.as_ref(), now_ms);
        if decision.revoked {
            if let Some(ttl) = decision.warm_ttl_ms {
                let _ = self.set_flag(jti, ttl).await;
            }
        }
        decision.revoked
    }

    /// `revokeSession(jti, expiresAtSeconds)`: flag + durable row (+ prune ~1 in 50).
    ///
    /// `revocation.ts` treats the durable copy as best effort: once the shared flag is set, a failed
    /// row write still counts as a successful logout. The process copy of the fallback store also
    /// holds the flag, so this keeps the operation successful (and logs the durable failure) exactly
    /// like the TS `try { ... } catch {}`; a `500` would only make the portal believe the session is
    /// still live while the flag already blocks it.
    pub async fn revoke(
        &self,
        jti: &str,
        expires_at_seconds: i64,
        now: DateTime<Utc>,
    ) -> Result<(), DbError> {
        let now_ms = now.timestamp_millis();
        let entry = RevocationEntry::from_expiry_seconds(jti, expires_at_seconds, now_ms);
        let flagged = self.set_flag(jti, entry.remaining_ms(now_ms)).await;
        let durable = pg_db::upsert_session_revocation(
            &self.pool,
            jti,
            DateTime::<Utc>::from_timestamp_millis(entry.expires_at_ms)
                .unwrap_or_else(|| now + chrono::Duration::hours(12)),
        )
        .await;
        match durable {
            Ok(()) => {}
            Err(error) => {
                if !flagged {
                    return Err(error);
                }
                tracing::warn!(
                    error = %crate::security::pan::redact_text(&error.to_string()),
                    "session revocation stored in the auth-state flag only; the durable copy failed"
                );
            }
        }
        // `Math.floor(Math.random() * 50) === 0` with the crate's randomness source.
        let sample = pg_domain_auth::api_token::random_bytes()[0] % 50;
        if pg_redis::revocation::should_prune(u32::from(sample)) {
            let _ = pg_db::prune_expired_revocations(&self.pool, now).await;
        }
        Ok(())
    }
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
    fn from_environment() -> Self {
        // `.env`, process environment and systemd credentials, exactly like `pg_config::Env`
        // (the process environment alone would miss a deploy's `.env` file).
        let env = pg_config::Env::load_default().unwrap_or_else(|_| pg_config::Env::process());
        let mut values = std::collections::BTreeMap::new();
        for key in [
            pg_domain_auth::SESSION_SIGNING_V2_ENABLED_ENV,
            pg_domain_auth::SESSION_SIGNING_ED25519_SEED_ENV,
            pg_domain_auth::SESSION_SIGNING_KEY_ID_ENV,
            pg_domain_auth::SESSION_REFRESH_TOKENS_ENABLED_ENV,
            pg_domain_auth::SESSION_REFRESH_TTL_SECONDS_ENV,
        ] {
            if let Some(value) = env.get(key) {
                values.insert(key.to_owned(), value);
            }
        }
        let settings = SessionSigningSettings::from_map(&values);
        let manager = match settings.load_keypair() {
            Ok(keypair) => keypair.map(SessionKeyManager::new),
            Err(error) => {
                // A misconfigured v2 switch never silently degrades to an ephemeral key: the
                // process keeps HS256 (dual-accept keeps working) and the error is loud.
                tracing::error!(
                    code = error.code,
                    "session signing v2 is enabled but its key could not be loaded; \
                     sessions stay on HS256 until SESSION_SIGNING_ED25519_SEED is fixed"
                );
                None
            }
        };
        Self {
            manager,
            registered: OnceLock::new(),
            verifier: StdRwLock::new(None),
            jwks: StdRwLock::new(JsonWebKeySet::default()),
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

/// The authenticator of one process.
#[derive(Clone)]
pub struct AuthService {
    pool: sqlx::PgPool,
    master_key: String,
    plane: ExecutionPlane,
    auth_state: Arc<dyn AuthStateStore>,
    revocations: RevocationStore,
    session: Arc<SessionRuntime>,
    touch_debouncer: Arc<TokenTouchDebouncer>,
}

impl std::fmt::Debug for AuthService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AuthService")
            .field("plane", &self.plane)
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl AuthService {
    /// Build the authenticator and its shared auth-state store.
    ///
    /// `redis` is the process connection manager (`state.rs` connects it from `REDIS_URL`). Some
    /// connection means the TS `FallbackAuthStateStore` (Redis shared by every core node, a bounded
    /// process copy on a runtime Redis error); `None` means the process copy only.
    #[must_use]
    pub fn new(
        pool: sqlx::PgPool,
        master_key: String,
        plane: ExecutionPlane,
        redis: Option<ConnectionManager>,
    ) -> Self {
        let auth_state = auth_state_for(redis);
        Self::assemble(pool, master_key, plane, auth_state)
    }

    /// Build the authenticator over an explicit store (tests and a future composition root that
    /// knows whether `REDIS_URL` was configured but unreachable at boot).
    #[must_use]
    pub fn with_auth_state(
        pool: sqlx::PgPool,
        master_key: String,
        plane: ExecutionPlane,
        auth_state: Arc<dyn AuthStateStore>,
    ) -> Self {
        Self::assemble(pool, master_key, plane, auth_state)
    }

    fn assemble(
        pool: sqlx::PgPool,
        master_key: String,
        plane: ExecutionPlane,
        auth_state: Arc<dyn AuthStateStore>,
    ) -> Self {
        let session = Arc::new(SessionRuntime::from_environment());
        // Boot registration: publish the public JWK without waiting for the first login. The
        // process may be built from a synchronous embedder (tests), so spawning is best effort;
        // `initialize_session_signing` performs the same idempotent write on the login paths.
        if session.manager.is_some() {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                let pool = pool.clone();
                let session = session.clone();
                let hs256_master_key = master_key.clone();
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
                    }
                });
            }
        }
        Self {
            revocations: RevocationStore::with_auth_state(pool.clone(), auth_state.clone()),
            pool,
            master_key,
            plane,
            auth_state,
            session,
            touch_debouncer: Arc::new(TokenTouchDebouncer::default()),
        }
    }

    #[must_use]
    pub fn plane(&self) -> ExecutionPlane {
        self.plane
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
    /// The HS256 fallback is deliberate during the first milliseconds of a boot and on the
    /// documented flag-off posture; [`SessionVerifier`] in dual-accept mode reads both.
    pub fn sign_session(&self, claims: &SessionClaims) -> Result<String, AuthError> {
        if let (Some(manager), true) = (
            &self.session.manager,
            self.session.registered.get().is_some(),
        ) {
            let prepared = claims.prepared(Utc::now())?;
            return sign_session_eddsa(&prepared, manager.keypair());
        }
        pg_domain_auth::sign_session(claims, &self.master_key)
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
        match self.verify_session_cached(token, now) {
            Ok(verified) => Ok(verified),
            Err(error) if algorithm == "EdDSA" && self.session.refresh_allowed() => {
                if load_jwks(&self.pool, &self.session, &self.master_key)
                    .await
                    .is_err()
                {
                    return Err(error);
                }
                match self.verify_session_cached(token, now) {
                    Ok(verified) => Ok(verified),
                    Err(_) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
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
    /// The JWKS is refreshed by the authentication pass of the same request, so this synchronous
    /// read always sees the keys needed for the token it just verified (or fails closed when the
    /// DB and the cache are both unavailable).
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
    ///
    /// A row that no longer exists fails closed as `401 SESSION_USER_MISSING` (the session
    /// resolver has already proven it existed during this request; a concurrent deletion must not
    /// turn into an MFA bypass).
    ///
    /// # Errors
    /// `401 SESSION_USER_MISSING` for a token principal or a missing user; `500 SERVER_ERROR` when
    /// the database read fails.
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

    /// `authenticate(request)`: choose the token family and resolve the principal.
    ///
    /// The request-aware form is [`AuthService::authenticate_request`]: it attributes a direct
    /// caller to its socket address and honours `x-real-client-ip` only on the internal channels
    /// (S-SEC-05), which the API-token IP allow-list depends on.
    pub async fn authenticate(&self, headers: &HeaderMap, now: DateTime<Utc>) -> AuthResult {
        self.authenticate_with_client_ip(headers, client_ip_from_header(headers), now)
            .await
    }

    /// `authenticate` for a real request, with the trusted client address.
    pub async fn authenticate_request(
        &self,
        request: &HttpRequest,
        now: DateTime<Utc>,
    ) -> AuthResult {
        self.authenticate_with_client_ip(request.headers(), crate::http::client_ip(request), now)
            .await
    }

    async fn authenticate_with_client_ip(
        &self,
        headers: &HeaderMap,
        client_ip: Option<String>,
        now: DateTime<Utc>,
    ) -> AuthResult {
        let token = bearer_token(headers).ok_or_else(|| api_error(AuthError::auth_required()))?;
        if is_api_token(&token) {
            if !token_matches_plane(&token, self.plane) {
                return Err(api_error(plane_mismatch_error(
                    token_plane(&token),
                    self.plane,
                )));
            }
            return self.resolve_api_token(&token, client_ip).await;
        }
        self.resolve_session(&token, now).await
    }

    /// `resolveApiTokenPrincipal` supporting v1 SHA-256 and v2 `public_id` + HMAC tokens (`E-SEC-04`).
    async fn resolve_api_token(&self, token: &str, client_ip: Option<String>) -> AuthResult {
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
        if row.ip_whitelist_enabled && !ip_allowed(client_ip, &row.cidrs) {
            return Err(api_error(AuthError::access_token_ip_not_allowed()));
        }
        if row.is_expired(Utc::now()) {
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
        // `lastUsedAt` is best effort and debounced (60s window): dispatch off the request critical
        // path so hot API-token traffic does not pay a synchronous UPDATE per request.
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
    async fn resolve_session(&self, token: &str, now: DateTime<Utc>) -> AuthResult {
        // Dual-accept: EdDSA once a JWKS exists, HS256 for rolling-cutover tokens (E-SEC-01).
        let verified = self
            .verify_session_token(token, now)
            .await
            .map_err(|_| api_error(AuthError::session_invalid()))?;
        if self.revocations.is_revoked(verified.jti(), now).await {
            return Err(api_error(AuthError::session_revoked(
                "The session has been revoked",
            )));
        }
        let claims: &SessionClaims = &verified.claims;
        let user_id = claims
            .sub
            .parse::<uuid::Uuid>()
            .map_err(|_| api_error(AuthError::session_user_missing()))?;
        let user = match (
            self.plane,
            sandbox_mirror::MirrorClaims::from_session(claims),
        ) {
            (ExecutionPlane::Sandbox, Some(mirror)) => {
                sandbox_mirror::ensure_user(&self.pool, &mirror).await
            }
            _ => pg_db::find_user(&self.pool, user_id).await,
        }
        .map_err(db_error)?
        .ok_or_else(|| api_error(AuthError::session_user_missing()))?;
        if !user.is_active() {
            return Err(api_error(AuthError::session_user_inactive()));
        }
        if let (Some(invalid_before), Some(issued_at)) =
            (user.sessions_invalid_before, claims.issued_at_millis())
        {
            if issued_at < i128::from(invalid_before.timestamp_millis()) {
                return Err(api_error(AuthError::session_revoked(
                    "The session was invalidated by a security action",
                )));
            }
        }
        // E-SEC-02 absolute lifetime and revocation, derived from the claims. The JWT carries no
        // server-side activity clock, so the idle timeout is only enforced when a caller supplies
        // one (the refresh flow does); the 12-hour ceiling always applies.
        if let Some(channel) = claims.channel() {
            check_session_liveness_for_claims(
                now,
                claims,
                user.sessions_invalid_before,
                None,
                SessionLifecyclePolicy::for_channel(channel),
            )
            .map_err(api_error)?;
        }
        let authorities = parse_authorities(&user.authorities_map);
        if authorities.is_empty() {
            return Err(api_error(AuthError::session_authorities_empty()));
        }
        Ok(Principal::from_session(
            &verified,
            user.id.to_string(),
            user.role,
            user.merchant_id.map(|id| id.to_string()),
            authorities,
            string_array(&user.app_scope_ids),
        ))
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
pub async fn revoke_principal_session(
    auth: &AuthService,
    principal: &Principal,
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
    auth.revocations
        .revoke(jti, expires, now)
        .await
        .map_err(db_error)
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

        // No flag: the table is unreachable, so the answer is "not revoked" (fail-open).
        assert!(!second.is_revoked(Some(jti), now).await);

        // The first node logs the session out; the shared flag is the authoritative copy.
        shared
            .set_flag(&pg_redis::revocation_key(jti), 60_000)
            .await
            .expect("shared flag");
        assert!(first.is_revoked(Some(jti), now).await);
        assert!(second.is_revoked(Some(jti), now).await);

        // Redis/flag loss with an expired durable row is not revoked; a missing jti never is.
        shared
            .del(&[pg_redis::revocation_key(jti)])
            .await
            .expect("del");
        assert!(!second.is_revoked(Some(jti), now).await);
        assert!(!first.is_revoked(None, now).await);
        assert!(!first.is_revoked(Some(""), now).await);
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
        let store = auth_state_for(None);
        assert!(store.flag_remaining_ms("pgauth:revoked:x").await.is_ok());
        assert_eq!(
            store.incr_window("pgauth:login-id:x:count", 60_000).await,
            Ok(1)
        );
    }
}
