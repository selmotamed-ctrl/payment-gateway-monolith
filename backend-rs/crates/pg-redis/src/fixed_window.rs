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
const CONNECT_TIMEOUT: Duration = Duration::from_millis(1_500);
const COMMAND_TIMEOUT: Duration = Duration::from_millis(800);
const RECONNECT_BACKOFF: Duration = Duration::from_secs(5);

const HIT_LUA: &str = r"
local count = redis.call('INCR', KEYS[1])
if count == 1 then
  redis.call('PEXPIRE', KEYS[1], ARGV[1])
end
local ttl = redis.call('PTTL', KEYS[1])
return {count, ttl}
";

const PEEK_LUA: &str = r"
local count = tonumber(redis.call('GET', KEYS[1]) or '0')
local ttl = redis.call('PTTL', KEYS[1])
return {count, ttl}
";

const UNDO_LUA: &str = r"
local count = tonumber(redis.call('GET', KEYS[1]) or '0')
if count > 0 then
  redis.call('DECR', KEYS[1])
end
return count
";

/// One fixed-window decision (the edge limiter shape: count, limit, remaining, retry-after).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedWindowDecision {
    pub allowed: bool,
    pub limit: u64,
    pub remaining: u64,
    pub retry_after_seconds: u64,
}

impl FixedWindowDecision {
    fn from_parts(count: u64, limit: u64, ttl_ms: i64, window_ms: u64) -> Self {
        let allowed = count <= limit;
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
        *self.inner.connection.lock().await = None;
        *self
            .inner
            .last_failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
    }

    fn key(key: &str) -> String {
        format!("{KEY_PREFIX}{key}")
    }

    async fn eval_pair(
        &self,
        script: &'static str,
        key: &str,
        arg: Option<i64>,
    ) -> Option<(u64, i64)> {
        let mut connection = self.connection().await?;
        let script_ref = redis::Script::new(script);
        let mut invocation = script_ref.key(Self::key(key));
        if let Some(arg) = arg {
            invocation.arg(arg);
        }
        let future = invocation.invoke_async::<Vec<i64>>(&mut connection);
        match tokio::time::timeout(COMMAND_TIMEOUT, future).await {
            Ok(Ok(values)) => {
                let count = u64::try_from(values.first().copied().unwrap_or(0).max(0)).unwrap_or(0);
                let ttl = values.get(1).copied().unwrap_or(-1);
                Some((count, ttl))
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
        let (count, ttl) = self.eval_pair(HIT_LUA, key, Some(window)).await?;
        Some(FixedWindowDecision::from_parts(
            count, limit, ttl, window_ms,
        ))
    }

    /// Inspect the current budget without consuming it.
    pub async fn peek(&self, key: &str, limit: u64) -> Option<FixedWindowDecision> {
        let (count, ttl) = self.eval_pair(PEEK_LUA, key, None).await?;
        Some(FixedWindowDecision::from_parts(count, limit, ttl, 1_000))
    }

    /// Release one hit (`skipSuccessfulRequests`). Best effort.
    pub async fn undo(&self, key: &str) {
        let Some(mut connection) = self.connection().await else {
            return;
        };
        let script = redis::Script::new(UNDO_LUA);
        let invocation = script.key(Self::key(key));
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
        let allowed = FixedWindowDecision::from_parts(2, 5, 60_000, 60_000);
        assert!(allowed.allowed);
        assert_eq!(allowed.remaining, 3);
        assert_eq!(allowed.retry_after_seconds, 0);
        let denied = FixedWindowDecision::from_parts(6, 5, 12_500, 60_000);
        assert!(!denied.allowed);
        assert_eq!(denied.remaining, 0);
        assert_eq!(denied.retry_after_seconds, 13);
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
