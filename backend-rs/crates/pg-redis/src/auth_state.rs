//! Login/MFA throttle policy, the atomic increment-with-window Lua and the bounded memory
//! fallback store.
//!
//! Port of `core-back/lib/auth/sharedState.ts` and `core-back/lib/auth/throttle.ts`.
//!
//! Policy (GAP-027 in the TypeScript tree): counters live in Redis when `REDIS_URL` is set and are
//! shared by every core instance; any Redis failure degrades to a per-process store so login keeps
//! working during an outage. Identifiers are hashed before they become keys (see
//! [`crate::keys::auth_digest`]) so a phone number or e-mail is never stored in clear.
//!
//! `INCR_WINDOW_LUA` is copied byte-for-byte from the TS source: `INCR` and `PEXPIRE` are one
//! atomic step, and a key found without an expiry gets one re-applied.
//!
//! [`AuthStateStore`] is the port of the TS `AuthStateStore` interface. [`MemoryAuthStateStore`]
//! is the bounded per-process implementation, [`RedisAuthStateStore`] is the shared one and
//! [`FallbackAuthStateStore`] is the TS `FallbackAuthStateStore`: Redis first, a per-process copy
//! on a Redis error (the TS policy is deliberately availability-over-strictness; the durable MFA
//! attempt counter and the `session_revocations` row bound the exposure). [`auth_state_for`] is
//! the composition helper used by the core binary: shared when a Redis connection exists,
//! process-local otherwise.

#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use async_trait::async_trait;
use chrono::Utc;
use redis::aio::ConnectionManager;

/// Maximum entries of the per-process fallback before it drops the oldest half.
pub const MEMORY_MAX_ENTRIES: usize = 20_000;

/// The atomic `SET NX PX` flag primitive used by the return-inquiry cooldown.
///
/// The full shared store of `core-back/lib/auth/sharedState.ts` is [`RedisAuthStateStore`]; this
/// type stays separate because `SET ... NX` (exactly one caller wins a window) is not one of the
/// `AuthStateStore` operations.
#[derive(Debug, Clone)]
pub struct RedisAuthState {
    connection: ConnectionManager,
}

impl RedisAuthState {
    #[must_use]
    pub fn new(connection: ConnectionManager) -> Self {
        Self { connection }
    }

    /// `SET key 1 NX PX ttl`: `true` only when this caller created the flag.
    ///
    /// One atomic round trip, unlike the TS `flagRemainingMs` then `setFlag` pair, so two core
    /// instances can never both acquire the same window.
    ///
    /// # Errors
    /// Returns the Redis error when the command cannot be executed. The caller decides whether
    /// that is a fail-open or fail-closed condition; a cooldown must fail closed.
    pub async fn set_flag_nx(&self, key: &str, ttl_ms: u64) -> Result<bool, redis::RedisError> {
        let mut connection = self.connection.clone();
        let ttl_ms = i64::try_from(ttl_ms.max(1)).unwrap_or(i64::MAX);
        let result: Option<String> = redis::cmd("SET")
            .arg(key)
            .arg("1")
            .arg("NX")
            .arg("PX")
            .arg(ttl_ms)
            .query_async(&mut connection)
            .await?;
        Ok(result.is_some())
    }
}

pub const SCOPE_LOGIN_ID: &str = "login-id";
pub const SCOPE_LOGIN_PAIR: &str = "login-pair";
pub const SCOPE_LOGIN_IP: &str = "login-ip";
pub const SCOPE_MFA_IP: &str = "mfa-ip";

/// Byte-for-byte copy of `INCR_WINDOW_LUA` (156 bytes including the template newlines).
pub const INCR_WINDOW_LUA: &str = r"
local count = redis.call('INCR', KEYS[1])
if count == 1 or redis.call('PTTL', KEYS[1]) < 0 then
  redis.call('PEXPIRE', KEYS[1], ARGV[1])
end
return count
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThrottlePolicy {
    pub max_failures: u64,
    pub window_ms: u64,
    pub lock_ms: u64,
}

impl ThrottlePolicy {
    #[must_use]
    pub const fn new(max_failures: u64, window_ms: u64, lock_ms: u64) -> Self {
        Self {
            max_failures,
            window_ms,
            lock_ms,
        }
    }

    /// `recordFailure` sets the lock once the counter reaches the maximum.
    #[must_use]
    pub fn should_lock(self, failures: u64) -> bool {
        failures >= self.max_failures
    }
}

/// Every throttle window and lock is 15 minutes.
pub const THROTTLE_WINDOW_MS: u64 = 15 * 60_000;

/// Tight lock on identifier + client address (5 failures).
pub const LOGIN_PAIR_POLICY: ThrottlePolicy =
    ThrottlePolicy::new(5, THROTTLE_WINDOW_MS, THROTTLE_WINDOW_MS);

/// Identifier-only ceiling against guessing spread over many addresses (50 failures).
pub const LOGIN_IDENTIFIER_POLICY: ThrottlePolicy =
    ThrottlePolicy::new(50, THROTTLE_WINDOW_MS, THROTTLE_WINDOW_MS);

/// Per-address login throttle (30 failures).
pub const LOGIN_IP_POLICY: ThrottlePolicy =
    ThrottlePolicy::new(30, THROTTLE_WINDOW_MS, THROTTLE_WINDOW_MS);

/// Per-address MFA throttle (20 failures).
pub const MFA_IP_POLICY: ThrottlePolicy =
    ThrottlePolicy::new(20, THROTTLE_WINDOW_MS, THROTTLE_WINDOW_MS);

/// `identifier.toLowerCase()|ip`, with one shared bucket when the address is unknown.
#[must_use]
pub fn pair_value(identifier: &str, ip: Option<&str>) -> String {
    format!("{}|{}", identifier.to_lowercase(), ip.unwrap_or("unknown"))
}

/// `details.retryAfterSeconds` = `Math.ceil(remaining / 1000)`.
#[must_use]
pub fn retry_after_seconds(remaining_ms: u64) -> u64 {
    remaining_ms.div_ceil(1_000)
}

/* ------------------------------------------------------------- shared store */

/// A shared auth-state failure.
///
/// The message never contains a key: throttle keys are SHA-256 digests of a lower-cased
/// identifier, and a revocation key is an opaque `jti`. A Redis error carries the command class
/// only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthStateError {
    message: String,
}

impl AuthStateError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AuthStateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for AuthStateError {}

/// `pTTL` mapped to the TS `flagRemainingMs` answer: only a positive lifetime is a live flag.
#[must_use]
pub fn remaining_from_pttl(ttl_ms: i64) -> u64 {
    if ttl_ms > 0 {
        u64::try_from(ttl_ms).unwrap_or(0)
    } else {
        0
    }
}

/// `Math.max(1, ttl)`: an expiry of zero would create a key without one.
#[must_use]
pub fn bounded_ttl_ms(ttl_ms: u64) -> u64 {
    ttl_ms.max(1)
}

/// Port of the TS `AuthStateStore` interface (`core-back/lib/auth/sharedState.ts`).
///
/// Keys are full Redis keys (`pgauth:<scope>:<digest>:(count|lock)`, `pgauth:revoked:<jti>`); the
/// TS store prepends its `pgauth:` prefix internally and the `crate::keys` helpers already carry
/// it, so the bytes on the wire are identical.
#[async_trait]
pub trait AuthStateStore: Send + Sync {
    /// `incrWindow(key, windowMs)`: start a fresh window when none is active, then increment.
    async fn incr_window(&self, key: &str, window_ms: u64) -> Result<u64, AuthStateError>;
    /// `setFlag(key, ttlMs)`: mark the key for at most `ttlMs`.
    async fn set_flag(&self, key: &str, ttl_ms: u64) -> Result<(), AuthStateError>;
    /// `flagRemainingMs(key)`: `0` when absent or expired.
    async fn flag_remaining_ms(&self, key: &str) -> Result<u64, AuthStateError>;
    /// `del(keys)`: remove every key; an empty slice is a no-op.
    async fn del(&self, keys: &[String]) -> Result<(), AuthStateError>;
    /// `clear()`: wipes the process copy; intentionally a no-op for a shared store (TS does the
    /// same so a test reset cannot flush production Redis).
    async fn clear(&self) -> Result<(), AuthStateError>;

    /// Optional arbitrary small value (used for plane-neutral auth-context snapshots on the
    /// shared auth store). Stores that only support counters/flags return `false` from
    /// [`AuthStateStore::supports_values`].
    async fn set_value(
        &self,
        _key: &str,
        _value: &str,
        _ttl_ms: u64,
    ) -> Result<(), AuthStateError> {
        Err(AuthStateError::new(
            "value storage is not supported by this auth state store",
        ))
    }

    /// Read a value written by [`AuthStateStore::set_value`]. `Ok(None)` means absent/expired.
    async fn get_value(&self, _key: &str) -> Result<Option<String>, AuthStateError> {
        Err(AuthStateError::new(
            "value storage is not supported by this auth state store",
        ))
    }

    /// Whether this store supports [`AuthStateStore::set_value`]/[`AuthStateStore::get_value`].
    fn supports_values(&self) -> bool {
        false
    }
}

/// The clock of a [`MemoryAuthStateStore`], injectable for deterministic expiry tests.
pub type AuthClock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The in-process store (`MemoryAuthStateStore` in `core-back/lib/auth/sharedState.ts`).
pub struct MemoryAuthStateStore {
    store: StdMutex<MemoryAuthState>,
    clock: AuthClock,
}

impl std::fmt::Debug for MemoryAuthStateStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MemoryAuthStateStore")
            .field("capacity", &self.capacity())
            .finish_non_exhaustive()
    }
}

impl Default for MemoryAuthStateStore {
    fn default() -> Self {
        Self::new(MEMORY_MAX_ENTRIES)
    }
}

impl MemoryAuthStateStore {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self::with_clock(capacity, Arc::new(|| Utc::now().timestamp_millis()))
    }

    #[must_use]
    pub fn with_clock(capacity: usize, clock: AuthClock) -> Self {
        Self {
            store: StdMutex::new(MemoryAuthState::new(capacity)),
            clock,
        }
    }

    #[must_use]
    pub fn capacity(&self) -> usize {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .capacity()
    }

    /// Test/observability hook: counters plus flags currently held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MemoryAuthState> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl AuthStateStore for MemoryAuthStateStore {
    async fn incr_window(&self, key: &str, window_ms: u64) -> Result<u64, AuthStateError> {
        let now_ms = (self.clock)();
        Ok(self.lock().incr_window(key, window_ms, now_ms))
    }

    async fn set_flag(&self, key: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
        let now_ms = (self.clock)();
        self.lock().set_flag(key, bounded_ttl_ms(ttl_ms), now_ms);
        Ok(())
    }

    async fn flag_remaining_ms(&self, key: &str) -> Result<u64, AuthStateError> {
        let now_ms = (self.clock)();
        Ok(self.lock().flag_remaining_ms(key, now_ms))
    }

    async fn del(&self, keys: &[String]) -> Result<(), AuthStateError> {
        self.lock().del(keys);
        Ok(())
    }

    async fn clear(&self) -> Result<(), AuthStateError> {
        self.lock().clear();
        Ok(())
    }
}

/// The four Redis commands the shared store needs (`RedisLike` in `sharedState.ts`).
///
/// A trait, not a direct `ConnectionManager` call, so the wire contract (full keys, clamped TTLs,
/// `PTTL` mapping) is exercised without a server and two stores can be proven to share one Redis.
#[async_trait]
pub trait RedisAuthCommands: Send + Sync {
    /// `EVAL INCR_WINDOW_LUA 1 <key> <windowMs>`.
    async fn incr_window(&self, key: &str, window_ms: u64) -> Result<u64, AuthStateError>;
    /// `SET <key> 1 PX <ttlMs>`.
    async fn set_px(&self, key: &str, ttl_ms: u64) -> Result<(), AuthStateError>;
    /// `PTTL <key>` (`-2` absent, `-1` without expiry).
    async fn pttl(&self, key: &str) -> Result<i64, AuthStateError>;
    /// `DEL <keys...>`.
    async fn del(&self, keys: &[String]) -> Result<(), AuthStateError>;
    /// `SET <key> <value> PX <ttlMs>`.
    async fn set_value(
        &self,
        _key: &str,
        _value: &str,
        _ttl_ms: u64,
    ) -> Result<(), AuthStateError> {
        Err(AuthStateError::new(
            "value storage is not supported by this Redis command surface",
        ))
    }
    /// `GET <key>`.
    async fn get_value(&self, _key: &str) -> Result<Option<String>, AuthStateError> {
        Err(AuthStateError::new(
            "value storage is not supported by this Redis command surface",
        ))
    }
}

#[async_trait]
impl RedisAuthCommands for ConnectionManager {
    async fn incr_window(&self, key: &str, window_ms: u64) -> Result<u64, AuthStateError> {
        let mut connection = self.clone();
        let window = i64::try_from(bounded_ttl_ms(window_ms)).unwrap_or(i64::MAX);
        let count: i64 = redis::cmd("EVAL")
            .arg(INCR_WINDOW_LUA)
            .arg(1)
            .arg(key)
            .arg(window)
            .query_async(&mut connection)
            .await
            .map_err(|error| AuthStateError::new(error.to_string()))?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    async fn set_px(&self, key: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
        let mut connection = self.clone();
        let millis = i64::try_from(bounded_ttl_ms(ttl_ms)).unwrap_or(i64::MAX);
        let _: () = redis::cmd("SET")
            .arg(key)
            .arg("1")
            .arg("PX")
            .arg(millis)
            .query_async(&mut connection)
            .await
            .map_err(|error| AuthStateError::new(error.to_string()))?;
        Ok(())
    }

    async fn pttl(&self, key: &str) -> Result<i64, AuthStateError> {
        let mut connection = self.clone();
        redis::cmd("PTTL")
            .arg(key)
            .query_async(&mut connection)
            .await
            .map_err(|error| AuthStateError::new(error.to_string()))
    }

    async fn del(&self, keys: &[String]) -> Result<(), AuthStateError> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut connection = self.clone();
        let mut command = redis::cmd("DEL");
        for key in keys {
            command.arg(key.as_str());
        }
        let _: i64 = command
            .query_async(&mut connection)
            .await
            .map_err(|error| AuthStateError::new(error.to_string()))?;
        Ok(())
    }

    async fn set_value(&self, key: &str, value: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
        let mut connection = self.clone();
        let millis = i64::try_from(bounded_ttl_ms(ttl_ms)).unwrap_or(i64::MAX);
        let _: () = redis::cmd("SET")
            .arg(key)
            .arg(value)
            .arg("PX")
            .arg(millis)
            .query_async(&mut connection)
            .await
            .map_err(|error| AuthStateError::new(error.to_string()))?;
        Ok(())
    }

    async fn get_value(&self, key: &str) -> Result<Option<String>, AuthStateError> {
        let mut connection = self.clone();
        redis::cmd("GET")
            .arg(key)
            .query_async(&mut connection)
            .await
            .map_err(|error| AuthStateError::new(error.to_string()))
    }
}

/// The shared store (`RedisAuthStateStore` in `core-back/lib/auth/sharedState.ts`).
#[derive(Clone)]
pub struct RedisAuthStateStore {
    commands: Arc<dyn RedisAuthCommands>,
}

impl std::fmt::Debug for RedisAuthStateStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RedisAuthStateStore")
            .finish_non_exhaustive()
    }
}

impl RedisAuthStateStore {
    #[must_use]
    pub fn new(connection: ConnectionManager) -> Self {
        Self {
            commands: Arc::new(connection),
        }
    }

    /// Test/embedding seam: run the store over another Redis command surface.
    #[must_use]
    pub fn with_commands(commands: Arc<dyn RedisAuthCommands>) -> Self {
        Self { commands }
    }
}

#[async_trait]
impl AuthStateStore for RedisAuthStateStore {
    async fn incr_window(&self, key: &str, window_ms: u64) -> Result<u64, AuthStateError> {
        self.commands.incr_window(key, window_ms).await
    }

    async fn set_flag(&self, key: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
        self.commands.set_px(key, bounded_ttl_ms(ttl_ms)).await
    }

    async fn flag_remaining_ms(&self, key: &str) -> Result<u64, AuthStateError> {
        Ok(remaining_from_pttl(self.commands.pttl(key).await?))
    }

    async fn del(&self, keys: &[String]) -> Result<(), AuthStateError> {
        if keys.is_empty() {
            return Ok(());
        }
        self.commands.del(keys).await
    }

    async fn clear(&self) -> Result<(), AuthStateError> {
        // Intentionally a no-op: only the memory store is wiped by tests (TS does the same).
        Ok(())
    }

    async fn set_value(&self, key: &str, value: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
        self.commands.set_value(key, value, ttl_ms).await
    }

    async fn get_value(&self, key: &str) -> Result<Option<String>, AuthStateError> {
        self.commands.get_value(key).await
    }

    fn supports_values(&self) -> bool {
        true
    }
}

/// Redis first, per-process copy on any failure (`FallbackAuthStateStore`).
///
/// This is the TS availability-over-strictness policy and **not** a fail-closed store: an
/// authentication outage must not lock every operator out, and the durable MFA attempt counter plus
/// the 12 h session lifetime bound the exposure. A flag is mirrored locally before the Redis write,
/// so a lockout or revocation written during a Redis outage is still honoured on this node; a Redis
/// write that succeeds is still seen by every other node. Primary failures on counter/flag
/// operations are logged (without keys or values) and masked with the local copy / `Ok(())`.
///
/// Fail-closed callers (such as `core-rs` auth throttles and `merchant/auth_writes.rs`) must
/// construct [`RedisAuthStateStore`] directly and never use [`FallbackAuthStateStore`] or
/// [`auth_state_for`]. Value operations (`set_value`/`get_value`/`supports_values`) are forwarded
/// directly to `primary` without masking errors because [`MemoryAuthStateStore`] does not store
/// arbitrary values.
#[derive(Clone)]
pub struct FallbackAuthStateStore {
    primary: Arc<dyn AuthStateStore>,
    fallback: Arc<dyn AuthStateStore>,
}

impl std::fmt::Debug for FallbackAuthStateStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FallbackAuthStateStore")
            .finish_non_exhaustive()
    }
}

impl FallbackAuthStateStore {
    #[must_use]
    pub fn new(primary: Arc<dyn AuthStateStore>, fallback: Arc<dyn AuthStateStore>) -> Self {
        Self { primary, fallback }
    }

    /// The production pair: the shared Redis store with a bounded process copy behind it.
    #[must_use]
    pub fn redis_with_memory(connection: ConnectionManager) -> Self {
        Self::new(
            Arc::new(RedisAuthStateStore::new(connection)),
            Arc::new(MemoryAuthStateStore::default()),
        )
    }
}

#[async_trait]
impl AuthStateStore for FallbackAuthStateStore {
    async fn incr_window(&self, key: &str, window_ms: u64) -> Result<u64, AuthStateError> {
        match self.primary.incr_window(key, window_ms).await {
            Ok(count) => Ok(count),
            // The counter is not mirrored: the shared window is the authority, and a local copy
            // would double-count once Redis recovers.
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "fallback auth state primary incr_window failed; using local fallback"
                );
                self.fallback.incr_window(key, window_ms).await
            }
        }
    }

    async fn set_flag(&self, key: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
        // Mirrored first so an outage cannot lose the flag for this node.
        if let Err(error) = self.fallback.set_flag(key, ttl_ms).await {
            tracing::warn!(
                error = %error,
                "fallback auth state local set_flag mirror failed"
            );
        }
        if let Err(error) = self.primary.set_flag(key, ttl_ms).await {
            tracing::warn!(
                error = %error,
                "fallback auth state primary set_flag failed; flag mirrored locally only"
            );
        }
        Ok(())
    }

    async fn flag_remaining_ms(&self, key: &str) -> Result<u64, AuthStateError> {
        let local = self
            .fallback
            .flag_remaining_ms(key)
            .await
            .unwrap_or_default();
        match self.primary.flag_remaining_ms(key).await {
            Ok(shared) => Ok(local.max(shared)),
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "fallback auth state primary flag_remaining_ms failed; using local copy"
                );
                Ok(local)
            }
        }
    }

    async fn del(&self, keys: &[String]) -> Result<(), AuthStateError> {
        if let Err(error) = self.fallback.del(keys).await {
            tracing::warn!(
                error = %error,
                "fallback auth state local del failed"
            );
        }
        if let Err(error) = self.primary.del(keys).await {
            tracing::warn!(
                error = %error,
                "fallback auth state primary del failed; local copy cleared only"
            );
        }
        Ok(())
    }

    async fn clear(&self) -> Result<(), AuthStateError> {
        if let Err(error) = self.fallback.clear().await {
            tracing::warn!(
                error = %error,
                "fallback auth state local clear failed"
            );
        }
        if let Err(error) = self.primary.clear().await {
            tracing::warn!(
                error = %error,
                "fallback auth state primary clear failed"
            );
        }
        Ok(())
    }

    async fn set_value(&self, key: &str, value: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
        self.primary.set_value(key, value, ttl_ms).await
    }

    async fn get_value(&self, key: &str) -> Result<Option<String>, AuthStateError> {
        self.primary.get_value(key).await
    }

    fn supports_values(&self) -> bool {
        self.primary.supports_values()
    }
}

/// The auth-state store of a process.
///
/// Port of `getAuthStateStore()`: a configured Redis connection means the shared store (with the
/// TS memory fallback on a runtime failure); no connection means the bounded process copy. The
/// caller decides which of the two it has, so a deployment that never configured Redis is the only
/// one that starts memory-only.
#[must_use]
pub fn auth_state_for(redis: Option<ConnectionManager>) -> Arc<dyn AuthStateStore> {
    match redis {
        Some(connection) => Arc::new(FallbackAuthStateStore::redis_with_memory(connection)),
        None => Arc::new(MemoryAuthStateStore::default()),
    }
}

#[derive(Debug, Clone, Copy)]
struct Counter {
    count: u64,
    expires_at_ms: i64,
    generation: u64,
}

#[derive(Debug, Clone, Copy)]
struct Flag {
    expires_at_ms: i64,
    generation: u64,
}

/// One live map entry in insertion order. Stale entries (removed by `del`, expiry or eviction)
/// are skipped lazily when popped or pruned during bounded compaction; `generation` prevents a
/// stale entry from evicting a key that was re-inserted after the original was removed.
#[derive(Debug, Clone)]
struct OrderEntry {
    key: String,
    generation: u64,
}

/// The bounded maps behind [`MemoryAuthStateStore`] (the TS `MemoryAuthStateStore` data).
///
/// Capacity is the hard cap on **counters + flags together** (20,000 in production, not per map).
/// Existing-key updates never trigger eviction. When inserting a new entry at the cap, expired
/// entries go first, then the oldest live counters are evicted until at most half the capacity
/// remains. Counter inserts never evict live lockout/revocation flags; flag inserts only evict
/// oldest live flags when counters are already empty and flags alone fill the cap. Insertion-order
/// queues are lazily compacted when they reach `2 * capacity` so deletions and expiries cannot leak
/// memory.
#[derive(Debug, Clone)]
pub struct MemoryAuthState {
    capacity: usize,
    counters: HashMap<String, Counter>,
    flags: HashMap<String, Flag>,
    counter_order: VecDeque<OrderEntry>,
    flag_order: VecDeque<OrderEntry>,
    generation_counter: u64,
}

impl Default for MemoryAuthState {
    fn default() -> Self {
        Self::new(MEMORY_MAX_ENTRIES)
    }
}

impl MemoryAuthState {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            counters: HashMap::new(),
            flags: HashMap::new(),
            counter_order: VecDeque::new(),
            flag_order: VecDeque::new(),
            generation_counter: 0,
        }
    }

    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.counters.len() + self.flags.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Test/observability hook: is this counter key present (expiry is applied lazily on read or
    /// when the store next reaches its capacity)?
    #[must_use]
    pub fn contains_counter(&self, key: &str) -> bool {
        self.counters.contains_key(key)
    }

    /// Test/observability hook: is this flag key present (expiry is applied lazily on read or when
    /// the store next reaches its capacity)?
    #[must_use]
    pub fn contains_flag(&self, key: &str) -> bool {
        self.flags.contains_key(key)
    }

    /// Port of `incrWindow`: start a fresh window when none is active, then increment.
    pub fn incr_window(&mut self, key: &str, window_ms: u64, now_ms: i64) -> u64 {
        let window_ms = i64::try_from(window_ms).unwrap_or(i64::MAX);
        if let Some(entry) = self.counters.get_mut(key) {
            if entry.expires_at_ms <= now_ms {
                entry.count = 0;
                entry.expires_at_ms = now_ms.saturating_add(window_ms);
            }
            entry.count = entry.count.saturating_add(1);
            return entry.count;
        }
        if !self.reserve_slot(now_ms, false) {
            // Preserve live lock/revocation flags when flags alone fill capacity.
            return 1;
        }
        if self.counter_order.len() >= self.capacity.saturating_mul(2) {
            self.compact_counter_order();
        }
        let generation = self.next_generation();
        let owned_key = key.to_owned();
        self.counters.insert(
            owned_key.clone(),
            Counter {
                count: 1,
                expires_at_ms: now_ms.saturating_add(window_ms),
                generation,
            },
        );
        self.counter_order.push_back(OrderEntry {
            key: owned_key,
            generation,
        });
        1
    }

    /// Port of `setFlag`: `SET key 1 PX ttl`, stored here as an absolute expiry.
    pub fn set_flag(&mut self, key: &str, ttl_ms: u64, now_ms: i64) {
        let ttl_ms = i64::try_from(ttl_ms.max(1)).unwrap_or(i64::MAX);
        let expires_at_ms = now_ms.saturating_add(ttl_ms);
        if let Some(flag) = self.flags.get_mut(key) {
            // `SET ... PX` replaces the expiry in place; insertion order is unchanged.
            flag.expires_at_ms = expires_at_ms;
            return;
        }
        if !self.reserve_slot(now_ms, true) {
            return;
        }
        if self.flag_order.len() >= self.capacity.saturating_mul(2) {
            self.compact_flag_order();
        }
        let generation = self.next_generation();
        let owned_key = key.to_owned();
        self.flags.insert(
            owned_key.clone(),
            Flag {
                expires_at_ms,
                generation,
            },
        );
        self.flag_order.push_back(OrderEntry {
            key: owned_key,
            generation,
        });
    }

    /// Port of `flagRemainingMs`: `0` when absent or already expired.
    pub fn flag_remaining_ms(&mut self, key: &str, now_ms: i64) -> u64 {
        match self.flags.get(key).copied() {
            None => 0,
            Some(flag) if flag.expires_at_ms <= now_ms => {
                self.flags.remove(key);
                0
            }
            Some(flag) => u64::try_from(flag.expires_at_ms - now_ms).unwrap_or(0),
        }
    }

    /// Port of `del`: removes both the counter and the flag of each key.
    pub fn del(&mut self, keys: &[String]) {
        for key in keys {
            self.counters.remove(key);
            self.flags.remove(key);
        }
    }

    /// Port of `clear` (tests and the explicit reset hook only).
    pub fn clear(&mut self) {
        self.counters.clear();
        self.flags.clear();
        self.counter_order.clear();
        self.flag_order.clear();
    }

    fn next_generation(&mut self) -> u64 {
        let generation = self.generation_counter;
        self.generation_counter = self.generation_counter.wrapping_add(1);
        generation
    }

    fn compact_counter_order(&mut self) {
        self.counter_order.retain(|entry| {
            self.counters
                .get(&entry.key)
                .is_some_and(|counter| counter.generation == entry.generation)
        });
    }

    fn compact_flag_order(&mut self) {
        self.flag_order.retain(|entry| {
            self.flags
                .get(&entry.key)
                .is_some_and(|flag| flag.generation == entry.generation)
        });
    }

    /// Make room for one new insert. Below the cap this is a no-op (no full scan on every login
    /// failure); at the cap, expired entries go first, then oldest live counters are evicted, and
    /// oldest live flags are only evicted when `allow_flag_eviction` is true and no live counters
    /// remain. Returns `true` when `self.len() < self.capacity`.
    fn reserve_slot(&mut self, now_ms: i64, allow_flag_eviction: bool) -> bool {
        if self.len() < self.capacity {
            return true;
        }
        self.counters
            .retain(|_, entry| entry.expires_at_ms > now_ms);
        self.flags.retain(|_, entry| entry.expires_at_ms > now_ms);
        let compact_threshold = self.capacity.saturating_mul(2);
        if self.counter_order.len() >= compact_threshold {
            self.compact_counter_order();
        }
        if self.flag_order.len() >= compact_threshold {
            self.compact_flag_order();
        }
        if self.len() < self.capacity {
            return true;
        }
        let target = self.capacity / 2;
        while self.len() > target {
            if self.evict_oldest_counter() {
                continue;
            }
            if !allow_flag_eviction || !self.evict_oldest_flag() {
                break;
            }
        }
        self.len() < self.capacity
    }

    /// Remove the oldest live counter. Stale order entries are skipped.
    fn evict_oldest_counter(&mut self) -> bool {
        while let Some(entry) = self.counter_order.pop_front() {
            if self
                .counters
                .get(&entry.key)
                .is_some_and(|counter| counter.generation == entry.generation)
            {
                self.counters.remove(&entry.key);
                return true;
            }
        }
        false
    }

    /// Remove the oldest live flag. Stale order entries are skipped.
    fn evict_oldest_flag(&mut self) -> bool {
        while let Some(entry) = self.flag_order.pop_front() {
            if self
                .flags
                .get(&entry.key)
                .is_some_and(|flag| flag.generation == entry.generation)
            {
                self.flags.remove(&entry.key);
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sha256::sha256_hex;

    #[test]
    fn incr_window_lua_is_byte_identical_to_the_typescript_source() {
        assert_eq!(
            sha256_hex(INCR_WINDOW_LUA.as_bytes()),
            "a934395199d90fca943b898d5bb141fb5c8cb7ce4246fd0119287a8025bb84fd"
        );
        assert_eq!(INCR_WINDOW_LUA.len(), 156);
        assert!(INCR_WINDOW_LUA.starts_with('\n'));
        assert!(INCR_WINDOW_LUA.ends_with('\n'));
    }

    #[test]
    fn policies_match_the_typescript_limits() {
        assert_eq!(LOGIN_PAIR_POLICY.max_failures, 5);
        assert_eq!(LOGIN_IDENTIFIER_POLICY.max_failures, 50);
        assert_eq!(LOGIN_IP_POLICY.max_failures, 30);
        assert_eq!(MFA_IP_POLICY.max_failures, 20);
        for policy in [
            LOGIN_PAIR_POLICY,
            LOGIN_IDENTIFIER_POLICY,
            LOGIN_IP_POLICY,
            MFA_IP_POLICY,
        ] {
            assert_eq!(policy.window_ms, 15 * 60_000);
            assert_eq!(policy.lock_ms, 15 * 60_000);
        }
        assert!(!LOGIN_PAIR_POLICY.should_lock(4));
        assert!(LOGIN_PAIR_POLICY.should_lock(5));
    }

    #[test]
    fn pair_value_and_retry_after() {
        assert_eq!(
            pair_value("Alice@Example.com", Some("1.2.3.4")),
            "alice@example.com|1.2.3.4"
        );
        assert_eq!(pair_value("Alice", None), "alice|unknown");
        assert_eq!(retry_after_seconds(1), 1);
        assert_eq!(retry_after_seconds(1_001), 2);
        assert_eq!(retry_after_seconds(900_000), 900);
    }

    #[test]
    fn counters_start_and_reset_a_window() {
        let mut store = MemoryAuthState::new(10);
        assert_eq!(store.incr_window("k", 1_000, 0), 1);
        assert_eq!(store.incr_window("k", 1_000, 500), 2);
        assert_eq!(store.incr_window("k", 1_000, 1_000), 1); // window expired
        assert_eq!(store.incr_window("k", 1_000, 1_001), 2);
    }

    #[test]
    fn flags_expire() {
        let mut store = MemoryAuthState::new(10);
        assert_eq!(store.flag_remaining_ms("flag", 0), 0);
        store.set_flag("flag", 5_000, 1_000);
        assert_eq!(store.flag_remaining_ms("flag", 1_000), 5_000);
        assert_eq!(store.flag_remaining_ms("flag", 5_999), 1);
        assert_eq!(store.flag_remaining_ms("flag", 6_000), 0);
        assert_eq!(store.flag_remaining_ms("flag", 6_001), 0);
    }

    #[test]
    fn del_removes_counters_and_flags() {
        let mut store = MemoryAuthState::new(10);
        store.incr_window("k", 1_000, 0);
        store.set_flag("k", 1_000, 0);
        store.incr_window("other", 1_000, 0);
        assert_eq!(store.len(), 3);
        store.del(&["k".to_owned()]);
        assert_eq!(store.len(), 1);
        store.clear();
        assert!(store.is_empty());
    }

    #[test]
    fn store_is_bounded() {
        let mut store = MemoryAuthState::new(50);
        for index in 0..500 {
            store.incr_window(&format!("key-{index}"), 60_000, index);
        }
        // Hard cap: counters + flags never exceed `capacity`, and the oldest entries are gone.
        assert!(store.len() <= store.capacity(), "len={}", store.len());
        assert!(!store.is_empty());
        assert!(store.contains_counter("key-499"));
        assert!(!store.contains_counter("key-0"));
    }

    #[test]
    fn flags_are_bounded_and_evict_oldest() {
        let mut store = MemoryAuthState::new(50);
        for index in 0..500 {
            store.set_flag(&format!("flag-{index}"), 60_000, index);
        }
        assert!(store.len() <= store.capacity(), "len={}", store.len());
        assert!(store.contains_flag("flag-499"));
        assert!(!store.contains_flag("flag-0"));
    }

    #[test]
    fn a_cleared_store_can_be_reused() {
        let mut store = MemoryAuthState::new(2);
        store.incr_window("a", 1_000, 0);
        store.set_flag("b", 1_000, 0);
        store.clear();
        assert!(store.is_empty());
        assert_eq!(store.incr_window("a", 1_000, 0), 1);
        assert!(store.contains_counter("a"));
    }

    #[test]
    fn existing_key_updates_at_capacity_do_not_evict_or_reset() {
        let mut store = MemoryAuthState::new(4);
        assert_eq!(store.incr_window("hot", 60_000, 0), 1);
        assert_eq!(store.incr_window("hot", 60_000, 0), 2);
        store.set_flag("lock", 60_000, 0);
        store.incr_window("c1", 60_000, 0);
        store.incr_window("c2", 60_000, 0);
        assert_eq!(store.len(), 4);
        // Updating an existing counter or flag at capacity must never trigger eviction.
        assert_eq!(store.incr_window("hot", 60_000, 10), 3);
        store.set_flag("lock", 90_000, 10);
        assert!(store.contains_counter("hot"));
        assert!(store.contains_flag("lock"));
        assert!(store.contains_counter("c1"));
        assert!(store.contains_counter("c2"));
    }

    #[test]
    fn counter_flood_never_evicts_live_flags() {
        let mut store = MemoryAuthState::new(10);
        store.set_flag("active-lock", 60_000, 0);
        for index in 0..200 {
            store.incr_window(&format!("flood-{index}"), 60_000, index);
        }
        assert!(store.len() <= store.capacity(), "len={}", store.len());
        assert!(store.contains_flag("active-lock"));
    }

    #[test]
    fn order_queues_are_compacted_on_repeated_deletions() {
        let mut store = MemoryAuthState::new(10);
        for index in 0..200 {
            let key = format!("ephemeral-{index}");
            store.incr_window(&key, 60_000, index);
            store.set_flag(&key, 60_000, index);
            store.del(&[key]);
        }
        assert!(store.is_empty());
        assert!(
            store.counter_order.len() <= store.capacity() * 2,
            "counter_order={}",
            store.counter_order.len()
        );
        assert!(
            store.flag_order.len() <= store.capacity() * 2,
            "flag_order={}",
            store.flag_order.len()
        );
    }

    #[test]
    fn ttl_of_zero_is_at_least_one_millisecond() {
        let mut store = MemoryAuthState::new(10);
        store.set_flag("flag", 0, 0);
        assert!(store.flag_remaining_ms("flag", 0) >= 1);
    }

    /* ----------------------------------------------------- shared-store tests */

    use std::collections::HashMap as StdHashMap;
    use std::sync::atomic::{AtomicI64, Ordering};

    use async_trait::async_trait;

    /// A clock the test advances by hand.
    fn test_clock(start_ms: i64) -> (Arc<AtomicI64>, AuthClock) {
        let millis = Arc::new(AtomicI64::new(start_ms));
        let handle = millis.clone();
        let clock: AuthClock = Arc::new(move || handle.load(Ordering::SeqCst));
        (millis, clock)
    }

    /// The shared Redis simulated for two "instances": counters with a window, flags with a TTL.
    #[derive(Default)]
    struct FakeRedis {
        state: StdMutex<FakeRedisState>,
    }

    #[derive(Default)]
    struct FakeRedisState {
        now_ms: i64,
        counters: StdHashMap<String, (i64, i64)>,
        flags: StdHashMap<String, i64>,
        values: StdHashMap<String, String>,
    }

    impl FakeRedis {
        fn lock(&self) -> std::sync::MutexGuard<'_, FakeRedisState> {
            self.state.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn advance(&self, millis: i64) {
            self.lock().now_ms += millis;
        }
    }

    #[async_trait]
    impl RedisAuthCommands for FakeRedis {
        async fn incr_window(&self, key: &str, window_ms: u64) -> Result<u64, AuthStateError> {
            let window = i64::try_from(bounded_ttl_ms(window_ms)).unwrap_or(i64::MAX);
            let mut state = self.lock();
            let now = state.now_ms;
            if let Some((count, expires_at)) = state.counters.get_mut(key) {
                if *expires_at > now {
                    *count = count.saturating_add(1);
                    return Ok(u64::try_from(*count).unwrap_or(0));
                }
            }
            state.counters.insert(key.to_owned(), (1, now + window));
            Ok(1)
        }

        async fn set_px(&self, key: &str, ttl_ms: u64) -> Result<(), AuthStateError> {
            let ttl = i64::try_from(bounded_ttl_ms(ttl_ms)).unwrap_or(i64::MAX);
            let mut state = self.lock();
            let expires_at = state.now_ms + ttl;
            state.flags.insert(key.to_owned(), expires_at);
            Ok(())
        }

        async fn pttl(&self, key: &str) -> Result<i64, AuthStateError> {
            let state = self.lock();
            if let Some((_, expires_at)) = state.counters.get(key) {
                return Ok(expires_at - state.now_ms);
            }
            match state.flags.get(key) {
                None => Ok(-2),
                Some(expires_at) => Ok(expires_at - state.now_ms),
            }
        }

        async fn del(&self, keys: &[String]) -> Result<(), AuthStateError> {
            let mut state = self.lock();
            for key in keys {
                state.counters.remove(key);
                state.flags.remove(key);
            }
            Ok(())
        }

        async fn set_value(
            &self,
            key: &str,
            value: &str,
            _ttl_ms: u64,
        ) -> Result<(), AuthStateError> {
            self.lock().values.insert(key.to_owned(), value.to_owned());
            Ok(())
        }

        async fn get_value(&self, key: &str) -> Result<Option<String>, AuthStateError> {
            Ok(self.lock().values.get(key).cloned())
        }
    }

    /// Always fails: the Redis outage of the fallback tests.
    struct FailingRedis;

    #[async_trait]
    impl RedisAuthCommands for FailingRedis {
        async fn incr_window(&self, _key: &str, _window_ms: u64) -> Result<u64, AuthStateError> {
            Err(AuthStateError::new("redis down"))
        }

        async fn set_px(&self, _key: &str, _ttl_ms: u64) -> Result<(), AuthStateError> {
            Err(AuthStateError::new("redis down"))
        }

        async fn pttl(&self, _key: &str) -> Result<i64, AuthStateError> {
            Err(AuthStateError::new("redis down"))
        }

        async fn del(&self, _keys: &[String]) -> Result<(), AuthStateError> {
            Err(AuthStateError::new("redis down"))
        }
    }

    /// A primary that answers a fixed remaining lifetime.
    struct FixedFlag(u64);

    #[async_trait]
    impl AuthStateStore for FixedFlag {
        async fn incr_window(&self, _key: &str, _window_ms: u64) -> Result<u64, AuthStateError> {
            Err(AuthStateError::new("not counted"))
        }

        async fn set_flag(&self, _key: &str, _ttl_ms: u64) -> Result<(), AuthStateError> {
            Err(AuthStateError::new("not written"))
        }

        async fn flag_remaining_ms(&self, _key: &str) -> Result<u64, AuthStateError> {
            Ok(self.0)
        }

        async fn del(&self, _keys: &[String]) -> Result<(), AuthStateError> {
            Err(AuthStateError::new("not written"))
        }

        async fn clear(&self) -> Result<(), AuthStateError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn memory_store_expires_counters_and_flags() {
        let (millis, clock) = test_clock(1_000);
        let store = MemoryAuthStateStore::with_clock(100, clock);
        assert_eq!(store.incr_window("k", 60_000).await.expect("count"), 1);
        assert_eq!(store.incr_window("k", 60_000).await.expect("count"), 2);
        millis.store(61_000, Ordering::SeqCst);
        // The window expired: the next failure starts a fresh one.
        assert_eq!(store.incr_window("k", 60_000).await.expect("count"), 1);

        store.set_flag("flag", 30_000).await.expect("flag");
        assert_eq!(
            store.flag_remaining_ms("flag").await.expect("remaining"),
            30_000
        );
        millis.store(91_000, Ordering::SeqCst);
        assert_eq!(store.flag_remaining_ms("flag").await.expect("expired"), 0);
    }

    #[tokio::test]
    async fn memory_store_del_and_clear() {
        let store = MemoryAuthStateStore::new(10);
        store.incr_window("k", 60_000).await.expect("count");
        store.set_flag("k", 60_000).await.expect("flag");
        store.incr_window("other", 60_000).await.expect("count");
        assert_eq!(store.len(), 3);
        store.del(&["k".to_owned()]).await.expect("del");
        assert_eq!(store.len(), 1);
        store.clear().await.expect("clear");
        assert!(store.is_empty());
    }

    #[tokio::test]
    async fn memory_store_stays_bounded() {
        let store = MemoryAuthStateStore::new(50);
        for index in 0..500 {
            store
                .incr_window(&format!("key-{index}"), 60_000)
                .await
                .expect("count");
        }
        assert!(store.len() <= store.capacity(), "len={}", store.len());
        assert!(!store.is_empty());
    }

    #[tokio::test]
    async fn redis_store_writes_full_keys_and_increments_atomically() {
        let redis = Arc::new(FakeRedis::default());
        let store = RedisAuthStateStore::with_commands(redis.clone());
        let key = crate::keys::auth_count_key("login-pair", "alice@example.com|203.0.113.9");
        assert_eq!(store.incr_window(&key, 900_000).await.expect("count"), 1);
        assert_eq!(store.incr_window(&key, 900_000).await.expect("count"), 2);
        assert!(key.starts_with("pgauth:login-pair:"));
        assert!(key.ends_with(":count"));
        // The window is a real TTL, not an unbounded counter.
        let ttl = redis.pttl(&key).await.expect("pttl");
        assert!(ttl > 0 && ttl <= 900_000, "ttl={ttl}");
    }

    #[tokio::test]
    async fn two_instances_share_the_redis_counter_and_flag() {
        let redis = Arc::new(FakeRedis::default());
        let first = RedisAuthStateStore::with_commands(redis.clone());
        let second = RedisAuthStateStore::with_commands(redis.clone());
        let key = crate::keys::auth_count_key("login-id", "user@example.com");
        for _ in 0..4 {
            first.incr_window(&key, 900_000).await.expect("count");
        }
        // The fifth failure may arrive on another node and still reaches the limit.
        assert_eq!(second.incr_window(&key, 900_000).await.expect("count"), 5);

        let lock = crate::keys::auth_lock_key("login-id", "user@example.com");
        first.set_flag(&lock, 900_000).await.expect("flag");
        let seen = second.flag_remaining_ms(&lock).await.expect("remaining");
        assert!(seen > 0, "the second instance must see the lock");
    }

    #[tokio::test]
    async fn the_login_pair_limit_is_enforced_across_instances() {
        // The `recordFailure` sequence, alternating between two core nodes that share one Redis.
        let redis = Arc::new(FakeRedis::default());
        let first = RedisAuthStateStore::with_commands(redis.clone());
        let second = RedisAuthStateStore::with_commands(redis);
        let pair = pair_value("Alice@Example.com", Some("203.0.113.9"));
        let count = crate::keys::auth_count_key("login-pair", &pair);
        let lock = crate::keys::auth_lock_key("login-pair", &pair);
        let mut locked = false;
        for attempt in 0..LOGIN_PAIR_POLICY.max_failures {
            let store = if attempt % 2 == 0 { &first } else { &second };
            let failures = store
                .incr_window(&count, LOGIN_PAIR_POLICY.window_ms)
                .await
                .expect("count");
            if LOGIN_PAIR_POLICY.should_lock(failures) {
                store
                    .set_flag(&lock, LOGIN_PAIR_POLICY.lock_ms)
                    .await
                    .expect("lock");
                locked = true;
            }
        }
        assert!(locked, "the fifth failure acquired the lock");
        let remaining = second.flag_remaining_ms(&lock).await.expect("remaining");
        assert!(remaining > 0, "both instances see the lock");
    }

    #[tokio::test]
    async fn redis_windows_and_flags_expire() {
        let redis = Arc::new(FakeRedis::default());
        let store = RedisAuthStateStore::with_commands(redis.clone());
        assert_eq!(store.incr_window("k", 1_000).await.expect("count"), 1);
        assert_eq!(store.incr_window("k", 1_000).await.expect("count"), 2);
        redis.advance(1_000);
        // The TTL (not a fixed map) starts a fresh window at the boundary.
        assert_eq!(store.incr_window("k", 1_000).await.expect("count"), 1);

        store.set_flag("flag", 5_000).await.expect("flag");
        assert_eq!(store.flag_remaining_ms("flag").await.expect("ttl"), 5_000);
        redis.advance(5_000);
        assert_eq!(store.flag_remaining_ms("flag").await.expect("expired"), 0);
    }

    #[tokio::test]
    async fn redis_ttls_are_never_zero_and_absent_flags_are_zero() {
        let redis = Arc::new(FakeRedis::default());
        let store = RedisAuthStateStore::with_commands(redis.clone());
        assert_eq!(store.incr_window("k", 0).await.expect("count"), 1);
        assert_eq!(redis.pttl("k").await.expect("pttl"), 1);
        store.set_flag("flag", 0).await.expect("flag");
        assert_eq!(store.flag_remaining_ms("flag").await.expect("remaining"), 1);
        assert_eq!(store.flag_remaining_ms("absent").await.expect("absent"), 0);
    }

    #[test]
    fn pttl_mapping_matches_flag_remaining_ms() {
        assert_eq!(remaining_from_pttl(-2), 0);
        assert_eq!(remaining_from_pttl(-1), 0);
        assert_eq!(remaining_from_pttl(0), 0);
        assert_eq!(remaining_from_pttl(1), 1);
        assert_eq!(remaining_from_pttl(900_000), 900_000);
        assert_eq!(bounded_ttl_ms(0), 1);
    }

    #[tokio::test]
    async fn redis_del_is_a_no_op_for_an_empty_slice() {
        let store = RedisAuthStateStore::with_commands(Arc::new(FailingRedis));
        store.del(&[]).await.expect("no command is issued");
    }

    #[tokio::test]
    async fn fallback_uses_the_process_copy_when_redis_fails() {
        let fallback = Arc::new(MemoryAuthStateStore::new(100));
        let store = FallbackAuthStateStore::new(
            Arc::new(RedisAuthStateStore::with_commands(Arc::new(FailingRedis))),
            fallback.clone(),
        );
        assert_eq!(
            store
                .incr_window("login-id:deadbeef:count", 60_000)
                .await
                .expect("count"),
            1
        );
        assert_eq!(
            store
                .incr_window("login-id:deadbeef:count", 60_000)
                .await
                .expect("count"),
            2
        );
        store
            .set_flag("login-id:deadbeef:lock", 60_000)
            .await
            .expect("flag");
        assert!(
            store
                .flag_remaining_ms("login-id:deadbeef:lock")
                .await
                .expect("remaining")
                > 0
        );
        // The mirror is local, so a Redis recovery still sees the lock.
        assert!(
            fallback
                .flag_remaining_ms("login-id:deadbeef:lock")
                .await
                .expect("remaining")
                > 0
        );
        store
            .del(&["login-id:deadbeef:lock".to_owned()])
            .await
            .expect("del");
        assert_eq!(
            store
                .flag_remaining_ms("login-id:deadbeef:lock")
                .await
                .expect("remaining"),
            0
        );
    }

    #[tokio::test]
    async fn fallback_forwards_value_operations_to_primary() {
        let redis = Arc::new(FakeRedis::default());
        let store = FallbackAuthStateStore::new(
            Arc::new(RedisAuthStateStore::with_commands(redis)),
            Arc::new(MemoryAuthStateStore::new(10)),
        );
        assert!(store.supports_values());
        store
            .set_value("ctx:1", "payload", 60_000)
            .await
            .expect("set_value");
        assert_eq!(
            store
                .get_value("ctx:1")
                .await
                .expect("get_value")
                .as_deref(),
            Some("payload")
        );
        assert_eq!(store.get_value("ctx:missing").await.expect("missing"), None);
    }

    #[tokio::test]
    async fn fallback_uses_the_longer_of_the_two_flags() {
        let fallback = Arc::new(MemoryAuthStateStore::new(10));
        let store = FallbackAuthStateStore::new(Arc::new(FixedFlag(900_000)), fallback);
        assert_eq!(
            store
                .flag_remaining_ms("revoked:jti")
                .await
                .expect("remaining"),
            900_000
        );
    }

    #[tokio::test]
    async fn unconfigured_redis_uses_the_bounded_process_store() {
        let store = auth_state_for(None);
        for expected in 1_u64..=5 {
            assert_eq!(
                store
                    .incr_window("pgauth:login-pair:aa:count", 900_000)
                    .await
                    .expect("count"),
                expected
            );
        }
        store
            .set_flag("pgauth:login-pair:aa:lock", 900_000)
            .await
            .expect("flag");
        let remaining = store
            .flag_remaining_ms("pgauth:login-pair:aa:lock")
            .await
            .expect("remaining");
        assert!(remaining > 0 && remaining <= 900_000);
        // Every call without a connection is its own process copy (a test cannot clear another
        // test's store through it).
        assert!(!Arc::ptr_eq(&store, &auth_state_for(None)));
    }

    #[test]
    fn the_pair_key_is_identifier_and_address_specific() {
        let first = pair_value("Alice@Example.com", Some("203.0.113.9"));
        let same = pair_value("ALICE@example.com", Some("203.0.113.9"));
        let other_ip = pair_value("alice@example.com", Some("198.51.100.7"));
        let unknown = pair_value("alice@example.com", None);
        assert_eq!(
            crate::keys::auth_lock_key("login-pair", &first),
            crate::keys::auth_lock_key("login-pair", &same)
        );
        assert_ne!(
            crate::keys::auth_lock_key("login-pair", &first),
            crate::keys::auth_lock_key("login-pair", &other_ip)
        );
        assert_ne!(
            crate::keys::auth_lock_key("login-pair", &first),
            crate::keys::auth_lock_key("login-pair", &unknown)
        );
        assert_ne!(
            crate::keys::auth_lock_key("login-id", "alice@example.com"),
            crate::keys::auth_lock_key("login-pair", &first)
        );
        assert_eq!(unknown, "alice@example.com|unknown");
    }
}
