//! Distributed fixed-window edge rate limiters backed by Redis.
//!
//! The three edge portals historically enforced fixed-window counters per process. Two replicas
//! therefore doubled every budget and a restart wiped every counter. This module keeps the exact
//! fixed-window semantics (including `skipSuccessfulRequests`-style `undo` and failure-only
//! `peek`/`record`) in one atomic Redis script shared by all replicas. When Redis is not
//! configured or a call fails/times out, methods return `None` so the caller falls back to its
//! bounded process-local limiter instead of failing open.

use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use redis::aio::ConnectionManager;
use tokio::sync::Mutex;

use crate::endpoint::{build_redis_client, RedisTlsConfig};

const KEY_PREFIX: &str = "pg:ratelimit:";
const EPOCH_PREFIX: &str = "pg:ratelimit-epoch:";
const CONNECT_TIMEOUT: Duration = Duration::from_millis(1_500);
const COMMAND_TIMEOUT: Duration = Duration::from_millis(800);
const RECONNECT_BACKOFF: Duration = Duration::from_secs(5);

const HIT_LUA: &str = r"
local count = redis.call('INCR', KEYS[1])
local epoch = tonumber(redis.call('GET', KEYS[2]) or '0')
if count == 1 or epoch <= 0 then
  local t = redis.call('TIME')
  -- Millisecond epoch stays inside Lua's exact 53-bit integer range and avoids scientific
  -- notation in tostring, so the token round-trips exactly through UNDO_LUA.
  epoch = tonumber(t[1]) * 1000 + math.floor(tonumber(t[2]) / 1000)
  redis.call('SET', KEYS[2], string.format('%.0f', epoch), 'PX', ARGV[1])
  redis.call('PEXPIRE', KEYS[1], ARGV[1])
end
local ttl = redis.call('PTTL', KEYS[1])
return {count, ttl, epoch}
";

const PEEK_LUA: &str = r"
local count = tonumber(redis.call('GET', KEYS[1]) or '0')
local ttl = redis.call('PTTL', KEYS[1])
local epoch = tonumber(redis.call('GET', KEYS[2]) or '0')
return {count, ttl, epoch}
";

const UNDO_LUA: &str = r"
local current = tonumber(redis.call('GET', KEYS[2]) or '0')
if current <= 0 or current ~= tonumber(ARGV[1]) then
  return 0
end
local count = tonumber(redis.call('GET', KEYS[1]) or '0')
if count > 0 then
  redis.call('DECR', KEYS[1])
  return count - 1
end
return 0
";

/// One fixed-window decision (the edge limiter shape: count, limit, remaining, retry-after).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedWindowDecision {
    pub allowed: bool,
    pub limit: u64,
    pub remaining: u64,
    pub retry_after_seconds: u64,
    /// Server-side epoch of the fixed window this hit belongs to (`0` when unknown/local). `undo`
    /// only releases a hit when the same window is still live, so a late undo cannot decrement a
    /// newer window's counter.
    pub window_epoch: i64,
}

impl FixedWindowDecision {
    fn from_parts(count: u64, limit: u64, ttl_ms: i64, window_ms: u64, window_epoch: i64) -> Self {
        Self::build(count, limit, ttl_ms, window_ms, window_epoch, false)
    }

    fn from_peek_parts(
        count: u64,
        limit: u64,
        ttl_ms: i64,
        window_ms: u64,
        window_epoch: i64,
    ) -> Self {
        Self::build(count, limit, ttl_ms, window_ms, window_epoch, true)
    }

    fn build(
        count: u64,
        limit: u64,
        ttl_ms: i64,
        window_ms: u64,
        window_epoch: i64,
        is_peek: bool,
    ) -> Self {
        let allowed = if is_peek {
            count < limit
        } else {
            count <= limit
        };
        let remaining = limit.saturating_sub(count);
        let retry_after_seconds = if allowed {
            0
        } else {
            let ttl = u64::try_from(ttl_ms.max(0)).unwrap_or(window_ms);
            let ttl = if ttl == 0 { window_ms } else { ttl };
            ttl.div_ceil(1_000).max(1)
        };
        Self {
            allowed,
            limit,
            remaining,
            retry_after_seconds,
            window_epoch,
        }
    }
}

struct Inner {
    endpoint: Option<(String, Option<RedisTlsConfig>)>,
    connection: Mutex<Option<ConnectionManager>>,
    last_failure: StdMutex<Option<Instant>>,
}

/// Shared fixed-window limiter connection (lazily opened; safe to clone into every handler).
#[derive(Clone)]
pub struct DistributedFixedWindow {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for DistributedFixedWindow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DistributedFixedWindow")
            .field("configured", &self.inner.endpoint.is_some())
            .finish_non_exhaustive()
    }
}

impl DistributedFixedWindow {
    /// Build from explicit endpoint values (tests and validated edge configs).
    #[must_use]
    pub fn new(url: Option<String>, tls: Option<RedisTlsConfig>) -> Self {
        let endpoint = url
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(|url| (url, tls));
        Self {
            inner: Arc::new(Inner {
                endpoint,
                connection: Mutex::new(None),
                last_failure: StdMutex::new(None),
            }),
        }
    }

    /// Build from an environment (`REDIS_URL` else first `REDIS_NODES`).
    #[must_use]
    pub fn from_env(env: &pg_config::Env) -> Self {
        let url = env.get_non_empty("REDIS_URL").or_else(|| {
            env.get_non_empty("REDIS_NODES").and_then(|nodes| {
                let first = nodes
                    .split(',')
                    .map(str::trim)
                    .find(|node| !node.is_empty())?
                    .to_owned();
                if first.contains("://") {
                    Some(first)
                } else {
                    Some(format!("redis://{first}"))
                }
            })
        });
        let tls = RedisTlsConfig::from_env_paths(
            env.get_non_empty("REDIS_CA_CERT_PATH").as_deref(),
            env.get_non_empty("REDIS_CLIENT_CERT_PATH").as_deref(),
            env.get_non_empty("REDIS_CLIENT_KEY_PATH").as_deref(),
        );
        Self::new(url, tls)
    }

    /// Whether an endpoint was configured.
    #[must_use]
    pub fn configured(&self) -> bool {
        self.inner.endpoint.is_some()
    }

    async fn connection(&self) -> Option<ConnectionManager> {
        let (url, tls) = self.inner.endpoint.as_ref()?;
        {
            let guard = self.inner.connection.lock().await;
            if let Some(connection) = guard.as_ref() {
                return Some(connection.clone());
            }
        }
        if let Some(last) = *self
            .inner
            .last_failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            if last.elapsed() < RECONNECT_BACKOFF {
                return None;
            }
        }
        let mut guard = self.inner.connection.lock().await;
        if let Some(connection) = guard.as_ref() {
            return Some(connection.clone());
        }
        // Re-check after waiting on the mutex: another task may have just attempted a reconnect
        // and failed while this one was queued.
        if let Some(last) = *self
            .inner
            .last_failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            if last.elapsed() < RECONNECT_BACKOFF {
                return None;
            }
        }
        let connected = async {
            let client =
                build_redis_client(url, tls.as_ref()).map_err(|error| error.to_string())?;
            client
                .get_connection_manager()
                .await
                .map_err(|error| error.to_string())
        };
        match tokio::time::timeout(CONNECT_TIMEOUT, connected).await {
            Ok(Ok(connection)) => {
                *guard = Some(connection.clone());
                *self
                    .inner
                    .last_failure
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                Some(connection)
            }
            _ => {
                *self
                    .inner
                    .last_failure
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
                None
            }
        }
    }

    async fn drop_connection(&self) {
        let mut guard = self.inner.connection.lock().await;
        *guard = None;
        // Set the shared backoff timestamp before releasing the connection lock so a queued
        // caller cannot observe `None` without the backoff and start another reconnect.
        *self
            .inner
            .last_failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
        drop(guard);
    }

    fn key(key: &str) -> String {
        format!("{KEY_PREFIX}{key}")
    }

    fn epoch_key(key: &str) -> String {
        format!("{EPOCH_PREFIX}{key}")
    }

    async fn eval_triple(
        &self,
        script: &'static str,
        key: &str,
        arg: Option<i64>,
    ) -> Option<(u64, i64, i64)> {
        let mut connection = self.connection().await?;
        let script_ref = redis::Script::new(script);
        let data_key = Self::key(key);
        let epoch_key = Self::epoch_key(key);
        let mut invocation = script_ref.prepare_invoke();
        invocation.key(&data_key).key(&epoch_key);
        if let Some(arg) = arg {
            invocation.arg(arg);
        }
        let future = invocation.invoke_async::<Vec<i64>>(&mut connection);
        match tokio::time::timeout(COMMAND_TIMEOUT, future).await {
            Ok(Ok(values)) => {
                let count = u64::try_from(values.first().copied().unwrap_or(0).max(0)).unwrap_or(0);
                let ttl = values.get(1).copied().unwrap_or(-1);
                let epoch = values.get(2).copied().unwrap_or(0);
                Some((count, ttl, epoch))
            }
            _ => {
                self.drop_connection().await;
                None
            }
        }
    }

    /// Shared Redis sliding-window check (search/academy buckets) using the `E-SEC-07` script.
    pub async fn sliding(
        &self,
        key: &str,
        window_ms: u64,
        limit: u64,
    ) -> Option<crate::sliding_window::SlidingWindowDecision> {
        let mut connection = self.connection().await?;
        let now_ms = chrono::Utc::now().timestamp_millis();
        let window_ms = i64::try_from(window_ms.max(1)).unwrap_or(i64::MAX);
        let member = uuid::Uuid::new_v4().to_string();
        let script = redis::Script::new(crate::sliding_window::SLIDING_WINDOW_LUA);
        let mut invocation = script.key(Self::key(key));
        invocation
            .arg(now_ms)
            .arg(window_ms)
            .arg(i64::try_from(limit).unwrap_or(i64::MAX))
            .arg(member);
        let future = invocation.invoke_async::<Vec<i64>>(&mut connection);
        match tokio::time::timeout(COMMAND_TIMEOUT, future).await {
            Ok(Ok(values)) => {
                let allowed = values.first().copied().unwrap_or(0) == 1;
                let count = u64::try_from(values.get(1).copied().unwrap_or(0).max(0)).unwrap_or(0);
                let retry_after_ms =
                    u64::try_from(values.get(2).copied().unwrap_or(0).max(0)).unwrap_or(0);
                Some(crate::sliding_window::SlidingWindowDecision {
                    allowed,
                    remaining: if allowed {
                        limit.saturating_sub(count)
                    } else {
                        0
                    },
                    retry_after_ms,
                    used_fallback: false,
                })
            }
            _ => {
                self.drop_connection().await;
                None
            }
        }
    }

    /// Count one request. `None` when Redis is unavailable (caller falls back locally).
    pub async fn hit(&self, key: &str, window_ms: u64, limit: u64) -> Option<FixedWindowDecision> {
        let window = i64::try_from(window_ms.max(1)).unwrap_or(i64::MAX);
        let (count, ttl, epoch) = self.eval_triple(HIT_LUA, key, Some(window)).await?;
        Some(FixedWindowDecision::from_parts(
            count, limit, ttl, window_ms, epoch,
        ))
    }

    /// Inspect the current budget without consuming it.
    pub async fn peek(&self, key: &str, limit: u64) -> Option<FixedWindowDecision> {
        let (count, ttl, epoch) = self.eval_triple(PEEK_LUA, key, None).await?;
        Some(FixedWindowDecision::from_peek_parts(
            count, limit, ttl, 1_000, epoch,
        ))
    }

    /// Release one hit (`skipSuccessfulRequests`). Best effort; the hit's `window_epoch` must
    /// still be the active window so an undo from a previous window cannot decrement a new one.
    pub async fn undo(&self, key: &str, window_epoch: i64) {
        if window_epoch <= 0 {
            return;
        }
        let Some(mut connection) = self.connection().await else {
            return;
        };
        let script = redis::Script::new(UNDO_LUA);
        let data_key = Self::key(key);
        let epoch_key = Self::epoch_key(key);
        let expected_epoch = window_epoch.to_string();
        let mut invocation = script.prepare_invoke();
        invocation
            .key(&data_key)
            .key(&epoch_key)
            .arg(&expected_epoch);
        let future = invocation.invoke_async::<i64>(&mut connection);
        if !matches!(
            tokio::time::timeout(COMMAND_TIMEOUT, future).await,
            Ok(Ok(_))
        ) {
            self.drop_connection().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decision_maps_count_limit_and_ttl() {
        let allowed = FixedWindowDecision::from_parts(2, 5, 60_000, 60_000, 42);
        assert!(allowed.allowed);
        assert_eq!(allowed.remaining, 3);
        assert_eq!(allowed.window_epoch, 42);
        assert_eq!(allowed.retry_after_seconds, 0);
        let hit_at_limit = FixedWindowDecision::from_parts(5, 5, 12_500, 60_000, 42);
        assert!(hit_at_limit.allowed);
        assert_eq!(hit_at_limit.remaining, 0);
        let denied = FixedWindowDecision::from_parts(6, 5, 12_500, 60_000, 42);
        assert!(!denied.allowed);
        assert_eq!(denied.remaining, 0);
        assert_eq!(denied.retry_after_seconds, 13);
        let peek_allowed = FixedWindowDecision::from_peek_parts(4, 5, 12_500, 60_000, 42);
        assert!(peek_allowed.allowed);
        assert_eq!(peek_allowed.remaining, 1);
        assert_eq!(peek_allowed.retry_after_seconds, 0);
        let peek_at_limit = FixedWindowDecision::from_peek_parts(5, 5, 12_500, 60_000, 42);
        assert!(!peek_at_limit.allowed);
        assert_eq!(peek_at_limit.remaining, 0);
        assert_eq!(peek_at_limit.retry_after_seconds, 13);
    }

    #[tokio::test]
    async fn undo_only_releases_the_same_redis_fixed_window_epoch() {
        let url = std::env::var("REDIS_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "redis://127.0.0.1:6379".to_owned());
        let limiter = DistributedFixedWindow::new(Some(url), None);
        let key = format!("epoch-undo-{}", uuid::Uuid::new_v4().simple());
        let Some(first) = limiter.hit(&key, 80, 1).await else {
            eprintln!("SKIP: Redis is unreachable for fixed-window epoch test");
            return;
        };
        assert!(first.allowed);
        assert_eq!(first.remaining, 0);
        assert!(first.window_epoch > 0);
        tokio::time::sleep(Duration::from_millis(140)).await;
        let second = limiter.hit(&key, 80, 1).await.expect("second hit");
        assert!(second.allowed, "new window starts fresh");
        assert_ne!(second.window_epoch, first.window_epoch);
        // A late undo from the previous window must not decrement the new window's count.
        limiter.undo(&key, first.window_epoch).await;
        let peeked = limiter.peek(&key, 1).await.expect("peek");
        assert!(!peeked.allowed, "budget is exhausted before undo");
        assert_eq!(peeked.remaining, 0, "stale undo must be ignored");
        assert!(peeked.retry_after_seconds >= 1);
        assert!(peeked.window_epoch >= second.window_epoch);
        // Undoing with the current epoch releases this window's hit.
        limiter.undo(&key, second.window_epoch).await;
        let after = limiter.peek(&key, 1).await.expect("peek after undo");
        assert!(after.allowed);
        assert_eq!(after.remaining, 1);
    }

    #[tokio::test]
    async fn failed_reconnect_is_shared_between_queued_callers() {
        let limiter = DistributedFixedWindow::new(Some("redis://127.0.0.1:1".to_owned()), None);
        assert!(limiter.connection().await.is_none());
        let started = Instant::now();
        let handles: Vec<_> = (0..16)
            .map(|_| {
                let limiter = limiter.clone();
                tokio::spawn(async move { limiter.connection().await.is_none() })
            })
            .collect();
        for handle in handles {
            assert!(handle.await.expect("task"));
        }
        assert!(
            started.elapsed() < Duration::from_millis(2_000),
            "queued callers must honor the shared reconnect backoff, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn unconfigured_window_returns_none_without_panicking() {
        let limiter = DistributedFixedWindow::new(None, None);
        assert!(!limiter.configured());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        assert!(runtime.block_on(limiter.hit("k", 60_000, 1)).is_none());
    }
}
