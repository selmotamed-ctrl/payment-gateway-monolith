//! Shared return-inquiry cooldown (`DEV-CHECKOUT-RETURN-COOLDOWN-01`).
//!
//! Port of the `getAuthStateStore().flagRemainingMs` / `setFlag` pair in
//! `core-back/api/internal/checkout.ts:1793-1806`, with one correction: the flag is acquired with
//! an atomic Redis `SET key 1 NX PX <window>` instead of a read followed by a write, so two core
//! instances cannot both pass the check.
//!
//! The Redis key is the full shared auth-state key `pgauth:return-inquiry:<attempt id>`: the TS
//! `getAuthStateStore().flagRemainingMs/setFlag` calls run through the store, which prefixes every
//! key with `pgauth:`. Using the bare key here would make the cooldown invisible to the
//! TypeScript service sharing the same Redis during a mixed-version cutover.
//!
//! Policy:
//! - `REDIS_URL` configured and connected: Redis owns the flag; one inquiry per attempt across
//!   every core instance.
//! - `REDIS_URL` configured but unreachable: **fail closed** (no inquiry). Falling back to a
//!   process map here would silently restore the multi-instance race this module exists to close.
//! - `REDIS_URL` absent: the bounded process-local map is used, exactly like the TS memory
//!   fallback, and this is the only configuration where it is used.
//!
//! A store error is logged without the attempt key; the caller skips the gateway inquiry and
//! answers from the stored status, so the response stays available even when Redis is down.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use redis::aio::ConnectionManager;
use uuid::Uuid;

use pg_redis::auth_state::RedisAuthState;

/// The TS key prefix (`return-inquiry:${attempt.id}`).
pub const KEY_PREFIX: &str = "return-inquiry:";

/// The full shared auth-state key: `pgauth:return-inquiry:<attempt id>`.
#[must_use]
pub fn shared_key(key: &str) -> String {
    format!("{}{key}", pg_redis::AUTH_PREFIX)
}

/// A cooldown store failure. The message is a Redis error; it never contains the attempt key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CooldownError {
    message: String,
}

impl CooldownError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for CooldownError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CooldownError {}

/// Per-attempt return-inquiry gate.
#[async_trait]
pub trait ReturnInquiryCooldown: Send + Sync {
    /// Returns `true` only for the caller that created the flag for `key`.
    ///
    /// # Errors
    /// The shared store could not be reached. Callers must not treat this as an acquisition.
    async fn try_acquire(&self, key: &str, window: Duration) -> Result<bool, CooldownError>;
}

/// The bounded process-local fallback, used only when `REDIS_URL` is not configured.
#[derive(Debug, Default)]
pub struct ProcessReturnInquiryCooldown {
    store: Mutex<HashMap<String, Instant>>,
}

impl ProcessReturnInquiryCooldown {
    /// Threshold that triggers pruning of expired entries.
    pub const MAX_ENTRIES: usize = 10_000;

    fn allow_at(&self, key: &str, now: Instant, window: Duration) -> bool {
        let mut store = self
            .store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if store.len() > Self::MAX_ENTRIES {
            store.retain(|_, at| now.saturating_duration_since(*at) < window);
        }
        match store.get(key) {
            Some(at) if now.saturating_duration_since(*at) < window => false,
            _ => {
                store.insert(key.to_owned(), now);
                true
            }
        }
    }
}

#[async_trait]
impl ReturnInquiryCooldown for ProcessReturnInquiryCooldown {
    async fn try_acquire(&self, key: &str, window: Duration) -> Result<bool, CooldownError> {
        Ok(self.allow_at(key, Instant::now(), window))
    }
}

/// Redis-backed cooldown: one `SET NX PX` round trip.
#[derive(Debug, Clone)]
pub struct RedisReturnInquiryCooldown {
    state: RedisAuthState,
}

impl RedisReturnInquiryCooldown {
    #[must_use]
    pub fn new(connection: ConnectionManager) -> Self {
        Self {
            state: RedisAuthState::new(connection),
        }
    }
}

#[async_trait]
impl ReturnInquiryCooldown for RedisReturnInquiryCooldown {
    async fn try_acquire(&self, key: &str, window: Duration) -> Result<bool, CooldownError> {
        let ttl_ms = u64::try_from(window.as_millis()).unwrap_or(u64::MAX);
        self.state
            .set_flag_nx(&shared_key(key), ttl_ms)
            .await
            .map_err(|error| CooldownError::new(error.to_string()))
    }
}

/// Redis was configured but the process could not connect: deny rather than fall back.
#[derive(Debug, Default)]
pub struct UnavailableReturnInquiryCooldown;

#[async_trait]
impl ReturnInquiryCooldown for UnavailableReturnInquiryCooldown {
    async fn try_acquire(&self, _key: &str, _window: Duration) -> Result<bool, CooldownError> {
        Ok(false)
    }
}

/// Pick the cooldown store for this process.
///
/// `redis_configured` is `REDIS_URL is set`, which is deliberately not the same as
/// `connection.is_some()`: a configured-but-unreachable Redis must not silently degrade to the
/// per-process map.
#[must_use]
pub fn from_redis(
    redis_configured: bool,
    connection: Option<ConnectionManager>,
) -> Arc<dyn ReturnInquiryCooldown> {
    match (redis_configured, connection) {
        (true, Some(connection)) => Arc::new(RedisReturnInquiryCooldown::new(connection)),
        (true, None) => {
            tracing::warn!(
                "Redis is configured but unreachable; return inquiries are disabled to keep the \
                 shared cooldown (no per-process fallback)"
            );
            Arc::new(UnavailableReturnInquiryCooldown)
        }
        (false, _) => {
            tracing::info!(
                "REDIS_URL is not configured; the return-inquiry cooldown is process-local"
            );
            Arc::new(ProcessReturnInquiryCooldown::default())
        }
    }
}

/// `return-inquiry:<attempt id>` and the one decision the return handler needs.
///
/// A store error fails closed: the caller does not call the gateway. The warning intentionally
/// omits the key (the attempt id) and only names the failure class.
pub async fn reserve(
    store: &dyn ReturnInquiryCooldown,
    attempt_id: Uuid,
    window: Duration,
) -> bool {
    let key = format!("{KEY_PREFIX}{attempt_id}");
    match store.try_acquire(&key, window).await {
        Ok(acquired) => acquired,
        Err(error) => {
            tracing::warn!(%error, "return-inquiry cooldown store failed; skipping the inquiry");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::Mutex as StdMutex;

    #[derive(Default)]
    struct FakeCooldown {
        seen: StdMutex<Vec<(String, Duration)>>,
        answers: StdMutex<Vec<bool>>,
    }

    #[async_trait]
    impl ReturnInquiryCooldown for FakeCooldown {
        async fn try_acquire(&self, key: &str, window: Duration) -> Result<bool, CooldownError> {
            self.seen
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((key.to_owned(), window));
            let mut answers = self
                .answers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            Ok(if answers.is_empty() {
                false
            } else {
                answers.remove(0)
            })
        }
    }

    #[tokio::test]
    async fn a_fake_store_allows_one_inquiry_per_window() {
        let store = FakeCooldown {
            answers: StdMutex::new(vec![true, false]),
            ..FakeCooldown::default()
        };
        let attempt_id = Uuid::nil();
        assert!(reserve(&store, attempt_id, Duration::from_secs(10)).await);
        assert!(!reserve(&store, attempt_id, Duration::from_secs(10)).await);

        let seen = store
            .seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(seen.len(), 2);
        assert_eq!(
            seen[0].0,
            "return-inquiry:00000000-0000-0000-0000-000000000000"
        );
        assert_eq!(seen[0].1, Duration::from_secs(10));
        assert_eq!(seen[1].1, Duration::from_secs(10));
    }

    #[tokio::test]
    async fn the_process_fallback_enforces_the_window() {
        let store = ProcessReturnInquiryCooldown::default();
        let key = format!("{KEY_PREFIX}{}", Uuid::new_v4());
        let window = Duration::from_secs(10);
        assert!(store
            .try_acquire(&key, window)
            .await
            .expect("process store never fails"));
        assert!(!store
            .try_acquire(&key, window)
            .await
            .expect("process store never fails"));
    }

    #[test]
    fn the_redis_key_is_the_shared_auth_state_key() {
        assert_eq!(
            shared_key(&format!("{KEY_PREFIX}{}", Uuid::nil())),
            "pgauth:return-inquiry:00000000-0000-0000-0000-000000000000"
        );
    }

    #[test]
    fn the_process_fallback_expires_at_the_window_boundary() {
        let store = ProcessReturnInquiryCooldown::default();
        let key = format!("{KEY_PREFIX}{}", Uuid::new_v4());
        let start = Instant::now();
        let window = Duration::from_secs(10);
        assert!(store.allow_at(&key, start, window));
        assert!(!store.allow_at(&key, start + Duration::from_millis(9_999), window));
        assert!(store.allow_at(&key, start + Duration::from_secs(10), window));
    }

    struct ErrorCooldown;

    #[async_trait]
    impl ReturnInquiryCooldown for ErrorCooldown {
        async fn try_acquire(&self, _key: &str, _window: Duration) -> Result<bool, CooldownError> {
            Err(CooldownError::new("redis down"))
        }
    }

    #[tokio::test]
    async fn a_store_error_skips_the_inquiry() {
        let acquired = reserve(&ErrorCooldown, Uuid::nil(), Duration::from_secs(10)).await;
        assert!(!acquired);
    }

    #[tokio::test]
    async fn a_configured_but_unavailable_redis_fails_closed() {
        let store = from_redis(true, None);
        assert!(!reserve(&*store, Uuid::nil(), Duration::from_secs(10)).await);
    }

    #[tokio::test]
    async fn absent_redis_uses_the_process_fallback() {
        let store = from_redis(false, None);
        assert!(reserve(&*store, Uuid::nil(), Duration::from_secs(10)).await);
        assert!(!reserve(&*store, Uuid::nil(), Duration::from_secs(10)).await);
    }
}
