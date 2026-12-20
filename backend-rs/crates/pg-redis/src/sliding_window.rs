//! Distributed Redis sliding-window rate limiter with atomic Lua script and local fallback
//! (E-SEC-07).
//!
//! Uses a sorted set (`ZREMRANGEBYSCORE` -> `ZCARD` -> conditional `ZADD` + `PEXPIRE`) so every edge
//! and core node shares exact sliding-window quotas for auth, pay, and external API token routes,
//! degrading to an in-memory sliding window when Redis is temporarily unreachable.

#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex as StdMutex, OnceLock, PoisonError};

use chrono::Utc;
use redis::aio::ConnectionManager;
use uuid::Uuid;

/// Atomic Redis sliding-window Lua script (`E-SEC-07`).
///
/// KEYS[1]: rate bucket key
/// ARGV[1]: now_ms
/// ARGV[2]: window_ms
/// ARGV[3]: limit (max allowed requests inside `[now_ms - window_ms, now_ms]`)
/// ARGV[4]: unique member token for this request
///
/// Returns `{ allowed (0|1), current_count, retry_after_ms }`.
pub const SLIDING_WINDOW_LUA: &str = r"
local key = KEYS[1]
local now_ms = tonumber(ARGV[1])
local window_ms = tonumber(ARGV[2])
local limit = tonumber(ARGV[3])
local member = ARGV[4]
local cutoff = now_ms - window_ms

redis.call('ZREMRANGEBYSCORE', key, '-inf', cutoff)
local count = tonumber(redis.call('ZCARD', key))
if count >= limit then
  local oldest = redis.call('ZRANGE', key, 0, 0, 'WITHSCORES')
  local retry_ms = window_ms
  if #oldest >= 2 then
    retry_ms = math.max(1, (tonumber(oldest[2]) + window_ms) - now_ms)
  end
  return {0, count, retry_ms}
end

redis.call('ZADD', key, now_ms, member)
redis.call('PEXPIRE', key, window_ms)
return {1, count + 1, 0}
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlidingWindowDecision {
    pub allowed: bool,
    pub remaining: u64,
    pub retry_after_ms: u64,
    pub used_fallback: bool,
}

/// Upper bound on in-memory fallback buckets so a Redis outage cannot exhaust process memory.
const MAX_MEMORY_BUCKETS: usize = 16_384;
/// Upper bound on one Redis sliding-window command before the caller degrades to its local window.
const REDIS_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(800);

static SLIDING_WINDOW_SCRIPT: OnceLock<redis::Script> = OnceLock::new();

fn sliding_window_script() -> &'static redis::Script {
    SLIDING_WINDOW_SCRIPT.get_or_init(|| redis::Script::new(SLIDING_WINDOW_LUA))
}

#[derive(Debug, Default)]
struct Bucket {
    timestamps: VecDeque<i64>,
    expires_at_ms: i64,
}

#[derive(Debug, Default)]
pub struct MemorySlidingWindow {
    buckets: StdMutex<HashMap<String, Bucket>>,
}

impl MemorySlidingWindow {
    #[must_use]
    pub fn check_at(
        &self,
        key: &str,
        now_ms: i64,
        window_ms: i64,
        limit: u64,
    ) -> SlidingWindowDecision {
        let mut guard = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        if !guard.contains_key(key) && guard.len() >= MAX_MEMORY_BUCKETS {
            guard.retain(|_, bucket| bucket.expires_at_ms > now_ms);
            if guard.len() >= MAX_MEMORY_BUCKETS {
                // Never evict a still-active quota bucket: key flooding could otherwise reset
                // another caller's counter. New keys fail closed until expired buckets free room.
                let retry_after_ms = guard
                    .values()
                    .map(|bucket| bucket.expires_at_ms.saturating_sub(now_ms).max(1))
                    .min()
                    .unwrap_or_else(|| window_ms.max(1))
                    as u64;
                return SlidingWindowDecision {
                    allowed: false,
                    remaining: 0,
                    retry_after_ms: retry_after_ms.max(1),
                    used_fallback: true,
                };
            }
        }
        let entry = guard.entry(key.to_owned()).or_default();
        entry.expires_at_ms = entry.expires_at_ms.max(now_ms.saturating_add(window_ms));
        let cutoff = now_ms - window_ms;
        while let Some(&front) = entry.timestamps.front() {
            if front <= cutoff {
                entry.timestamps.pop_front();
            } else {
                break;
            }
        }
        let used = u64::try_from(entry.timestamps.len()).unwrap_or(u64::MAX);
        if used >= limit {
            let oldest = entry.timestamps.front().copied().unwrap_or(now_ms);
            let retry = ((oldest + window_ms) - now_ms).max(1) as u64;
            return SlidingWindowDecision {
                allowed: false,
                remaining: 0,
                retry_after_ms: retry,
                used_fallback: true,
            };
        }
        entry.timestamps.push_back(now_ms);
        SlidingWindowDecision {
            allowed: true,
            remaining: limit.saturating_sub(used + 1),
            retry_after_ms: 0,
            used_fallback: true,
        }
    }
}

/// Shared Redis sliding-window rate limiter with per-process fallback (`E-SEC-07`).
#[derive(Clone, Default)]
pub struct GlobalRateLimiter {
    redis: Option<ConnectionManager>,
    fallback: std::sync::Arc<MemorySlidingWindow>,
}

impl std::fmt::Debug for GlobalRateLimiter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlobalRateLimiter")
            .field("has_redis", &self.redis.is_some())
            .finish()
    }
}

impl GlobalRateLimiter {
    #[must_use]
    pub fn new(redis: Option<ConnectionManager>) -> Self {
        Self {
            redis,
            fallback: std::sync::Arc::new(MemorySlidingWindow::default()),
        }
    }

    pub async fn check(&self, key: &str, window_ms: i64, limit: u64) -> SlidingWindowDecision {
        let now_ms = Utc::now().timestamp_millis();
        if let Some(conn) = &self.redis {
            if let Ok(Ok(decision)) = tokio::time::timeout(
                REDIS_COMMAND_TIMEOUT,
                eval_redis_sliding_window(conn.clone(), key, now_ms, window_ms, limit),
            )
            .await
            {
                return decision;
            }
        }
        self.fallback.check_at(key, now_ms, window_ms, limit)
    }
}

async fn eval_redis_sliding_window(
    mut conn: ConnectionManager,
    key: &str,
    now_ms: i64,
    window_ms: i64,
    limit: u64,
) -> Result<SlidingWindowDecision, redis::RedisError> {
    let member = Uuid::new_v4().to_string();
    let result: Vec<i64> = sliding_window_script()
        .key(key)
        .arg(now_ms)
        .arg(window_ms)
        .arg(i64::try_from(limit).unwrap_or(i64::MAX))
        .arg(member)
        .invoke_async(&mut conn)
        .await?;
    let allowed = result.first().copied().unwrap_or(0) == 1;
    let count = u64::try_from(result.get(1).copied().unwrap_or(0).max(0)).unwrap_or(0);
    let retry_after_ms = u64::try_from(result.get(2).copied().unwrap_or(0).max(0)).unwrap_or(0);
    Ok(SlidingWindowDecision {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_sliding_window_enforces_exact_quota_and_rolls_forward() {
        let win = MemorySlidingWindow::default();
        let key = "ratelimit:auth:ip:1";
        let d1 = win.check_at(key, 1_000, 10_000, 2);
        let d2 = win.check_at(key, 5_000, 10_000, 2);
        let d3 = win.check_at(key, 6_000, 10_000, 2);
        assert!(d1.allowed && d1.remaining == 1);
        assert!(d2.allowed && d2.remaining == 0);
        assert!(!d3.allowed && d3.retry_after_ms == 5_000);

        // Once t=1_000 falls out of [11_001 - 10_000, 11_001], slot opens.
        let d4 = win.check_at(key, 11_001, 10_000, 2);
        assert!(d4.allowed);
    }

    #[test]
    fn memory_sliding_window_bounds_buckets_and_evicts_expired() {
        let win = MemorySlidingWindow::default();
        for i in 0..MAX_MEMORY_BUCKETS {
            let key = format!("ratelimit:expired:{i}");
            let decision = win.check_at(&key, 1_000, 500, 5);
            assert!(decision.allowed);
        }
        // All prior buckets expire at t=1_500; inserting at t=2_000 evicts them.
        let fresh = win.check_at("ratelimit:fresh", 2_000, 500, 5);
        assert!(fresh.allowed);
        let guard = win.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(guard.len(), 1);
        assert!(guard.contains_key("ratelimit:fresh"));
        drop(guard);

        // Even with non-expired buckets, the map never exceeds MAX_MEMORY_BUCKETS and a flood of
        // new keys cannot evict an active caller's quota counter.
        for i in 0..(MAX_MEMORY_BUCKETS + 32) {
            let key = format!("ratelimit:active:{i}");
            let decision = win.check_at(&key, 2_100 + i as i64, 60_000, 5);
            if i < MAX_MEMORY_BUCKETS {
                assert!(decision.allowed, "key {i} should fit before the cap");
            } else {
                assert!(!decision.allowed, "new key over the cap must fail closed");
            }
        }
        let guard = win.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(guard.len(), MAX_MEMORY_BUCKETS);
        // The `fresh` bucket expired before the flood finished; active buckets are all retained.
        assert!(!guard.contains_key("ratelimit:fresh"));
        assert!(guard.contains_key("ratelimit:active:0"));
        assert!(guard.contains_key(&format!("ratelimit:active:{}", MAX_MEMORY_BUCKETS - 1)));
        drop(guard);
        // An existing key at the cap still gets its own exact quota.
        let existing = win.check_at("ratelimit:active:0", 2_150, 60_000, 5);
        assert!(existing.allowed);
    }
}
