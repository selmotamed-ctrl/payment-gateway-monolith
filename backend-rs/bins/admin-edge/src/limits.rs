//! Process-wide fixed-window and sliding-window limiters.
//!
//! Port of the `express-rate-limit` instances and the hand-written buckets in
//! `admin-back/api/protected/{index,search,academy}.ts`, `admin-back/api/public/auth.ts`,
//! `admin-back/api/upload.ts`, `admin-back/api/protected/backups.ts` and
//! `admin-back/lib/authLimiters.ts`.
//!
//! One map per process (not per ntex worker) so limits do not multiply by worker count, as
//! chapter 2 §9 requires. Account failure limiters count failures only, like
//! `skipSuccessfulRequests: true`.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use dashmap::DashMap;
use parking_lot::Mutex;
use pg_http::rate_limit::FixedWindowLimiter;

/// `express-rate-limit`'s `ipKeyGenerator` (IPv4 exact, IPv6 grouped by `/56`).
pub use pg_edge::rate_limit::ip_key;

/// A limiter decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub allowed: bool,
    pub limit: u64,
    pub remaining: u64,
    pub retry_after_seconds: u64,
}

impl Decision {
    fn allowed(limit: u64, remaining: u64) -> Self {
        Self {
            allowed: true,
            limit,
            remaining,
            retry_after_seconds: 0,
        }
    }

    fn denied(limit: u64, retry_after_seconds: u64) -> Self {
        Self {
            allowed: false,
            limit,
            remaining: 0,
            retry_after_seconds: retry_after_seconds.max(1),
        }
    }
}

/// Fixed-window limiter keyed on an arbitrary string.
pub struct Fixed {
    inner: FixedWindowLimiter,
    limit: u64,
    /// `ceil(windowMs / 1000)`, the `w=` of `RateLimit-Policy`.
    window_seconds: u64,
    window_ms: u64,
    shared: Option<(String, pg_redis::DistributedFixedWindow)>,
}

impl Fixed {
    #[must_use]
    pub fn new(limit: u64, window: Duration) -> Self {
        Self {
            inner: FixedWindowLimiter::new(window, 20_000),
            limit,
            window_seconds: window.as_secs().max(1),
            window_ms: u64::try_from(window.as_millis()).unwrap_or(u64::MAX).max(1),
            shared: None,
        }
    }

    #[must_use]
    pub fn with_distributed(
        mut self,
        distributed: pg_redis::DistributedFixedWindow,
        namespace: &str,
    ) -> Self {
        self.shared = Some((namespace.to_owned(), distributed));
        self
    }

    pub async fn check_async(&self, key: &str) -> Decision {
        if let Some((namespace, distributed)) = &self.shared {
            if let Some(decision) = distributed
                .hit(&format!("{namespace}:{key}"), self.window_ms, self.limit)
                .await
            {
                return Decision {
                    allowed: decision.allowed,
                    limit: decision.limit,
                    remaining: decision.remaining,
                    retry_after_seconds: decision.retry_after_seconds.max(1),
                };
            }
        }
        self.check(key)
    }

    /// The window in whole seconds (`express-rate-limit` `ceil(windowMs / 1000)`).
    #[must_use]
    pub fn window_seconds(&self) -> u64 {
        self.window_seconds
    }

    pub fn check(&self, key: &str) -> Decision {
        let decision = self.inner.check(key, self.limit);
        Decision {
            allowed: decision.allowed,
            limit: decision.limit,
            remaining: decision.remaining,
            retry_after_seconds: decision.retry_after_seconds.max(1),
        }
    }
}

/// A fixed-window limiter whose policy is refreshed from a Platform Setting at runtime.
///
/// The admin sign-in limiter must reflect `security.login_attempt_limit` without a restart. A
/// policy change clears the counters so a raised/disabled limit applies immediately.
pub struct DynamicFixed {
    policy: Mutex<DynamicPolicy>,
    entries: DashMap<String, Mutex<FailureWindow>>,
    max_keys: usize,
    shared: Option<(String, pg_redis::DistributedFixedWindow)>,
}

struct DynamicPolicy {
    enabled: bool,
    limit: u64,
    window: Duration,
    window_seconds: u64,
}

impl DynamicFixed {
    #[must_use]
    pub fn new(limit: u64, window: Duration) -> Self {
        let window = window.max(Duration::from_secs(1));
        Self {
            policy: Mutex::new(DynamicPolicy {
                enabled: true,
                limit: limit.max(1),
                window,
                window_seconds: window.as_secs().max(1),
            }),
            entries: DashMap::new(),
            max_keys: 20_000,
            shared: None,
        }
    }

    #[must_use]
    pub fn with_distributed(
        mut self,
        distributed: pg_redis::DistributedFixedWindow,
        namespace: &str,
    ) -> Self {
        self.shared = Some((namespace.to_owned(), distributed));
        self
    }

    pub async fn check_async(&self, key: &str) -> Decision {
        let (enabled, limit, window_ms) = {
            let policy = self.policy.lock();
            (
                policy.enabled,
                policy.limit,
                u64::try_from(policy.window.as_millis())
                    .unwrap_or(u64::MAX)
                    .max(1),
            )
        };
        if !enabled {
            return Decision::allowed(limit, limit);
        }
        if let Some((namespace, distributed)) = &self.shared {
            // Including the active limit/window in the Redis key makes a Platform Setting change
            // take effect immediately instead of inheriting the old quota's counter.
            let shared_key = format!("{namespace}:{limit}:{window_ms}:{key}");
            if let Some(decision) = distributed.hit(&shared_key, window_ms, limit).await {
                return Decision {
                    allowed: decision.allowed,
                    limit: decision.limit,
                    remaining: decision.remaining,
                    retry_after_seconds: decision.retry_after_seconds.max(1),
                };
            }
        }
        self.check(key)
    }

    #[must_use]
    pub fn window_seconds(&self) -> u64 {
        self.policy.lock().window_seconds
    }

    /// Apply a refreshed policy. Unchanged policies keep their counters; a change resets them.
    pub fn set_policy(&self, enabled: bool, limit: u64, window: Duration) {
        let window = window.max(Duration::from_secs(1));
        let limit = limit.max(1);
        let mut policy = self.policy.lock();
        if policy.enabled == enabled && policy.limit == limit && policy.window == window {
            return;
        }
        *policy = DynamicPolicy {
            enabled,
            limit,
            window,
            window_seconds: window.as_secs().max(1),
        };
        drop(policy);
        self.entries.clear();
    }

    pub fn check(&self, key: &str) -> Decision {
        let policy = self.policy.lock();
        if !policy.enabled {
            return Decision::allowed(policy.limit, policy.limit);
        }
        let limit = policy.limit;
        let window = policy.window;
        drop(policy);

        let now = Instant::now();
        if self.entries.len() >= self.max_keys && !self.entries.contains_key(key) {
            self.entries.retain(|_, entry| {
                let entry = entry.lock();
                entry.reset_at > now
            });
            if self.entries.len() >= self.max_keys {
                return Decision::denied(limit, window.as_secs().max(1));
            }
        }
        let entry = self.entries.entry(key.to_owned()).or_insert_with(|| {
            Mutex::new(FailureWindow {
                count: 0,
                reset_at: now + window,
            })
        });
        let mut entry = entry.lock();
        if now >= entry.reset_at {
            entry.count = 0;
            entry.reset_at = now + window;
        }
        entry.count = entry.count.saturating_add(1);
        let allowed = entry.count <= limit;
        let retry_after_seconds = if allowed {
            0
        } else {
            entry
                .reset_at
                .saturating_duration_since(now)
                .as_secs()
                .max(1)
        };
        Decision {
            allowed,
            limit,
            remaining: limit.saturating_sub(entry.count),
            retry_after_seconds,
        }
    }
}

/// Sliding-window limiter (search 120/min, academy 60/min).
pub struct Sliding {
    window: Duration,
    limit: u64,
    max_keys: usize,
    entries: DashMap<String, Mutex<VecDeque<Instant>>>,
    shared: Option<(String, pg_redis::DistributedFixedWindow)>,
}

impl Sliding {
    #[must_use]
    pub fn new(limit: u64, window: Duration) -> Self {
        Self {
            window,
            limit,
            max_keys: 2_000,
            entries: DashMap::new(),
            shared: None,
        }
    }

    #[must_use]
    pub fn with_distributed(
        mut self,
        distributed: pg_redis::DistributedFixedWindow,
        namespace: &str,
    ) -> Self {
        self.shared = Some((namespace.to_owned(), distributed));
        self
    }

    pub async fn check_async(&self, key: &str) -> Decision {
        if let Some((namespace, distributed)) = &self.shared {
            let window_ms = u64::try_from(self.window.as_millis())
                .unwrap_or(u64::MAX)
                .max(1);
            if let Some(decision) = distributed
                .sliding(&format!("{namespace}:{key}"), window_ms, self.limit)
                .await
            {
                return Decision {
                    allowed: decision.allowed,
                    limit: self.limit,
                    remaining: decision.remaining,
                    retry_after_seconds: if decision.allowed {
                        0
                    } else {
                        decision.retry_after_ms.div_ceil(1_000).max(1)
                    },
                };
            }
        }
        self.check(key)
    }

    pub fn check(&self, key: &str) -> Decision {
        let now = Instant::now();
        if self.entries.len() >= self.max_keys && !self.entries.contains_key(key) {
            // Bound the map like the TS cleanup loop: refuse new keys rather than grow forever.
            self.sweep(now);
            if self.entries.len() >= self.max_keys {
                return Decision::denied(self.limit, self.window.as_secs());
            }
        }
        let entry = self
            .entries
            .entry(key.to_owned())
            .or_insert_with(|| Mutex::new(VecDeque::new()));
        let mut stamps = entry.lock();
        while stamps
            .front()
            .is_some_and(|stamp| *stamp + self.window <= now)
        {
            stamps.pop_front();
        }
        if stamps.len() as u64 >= self.limit {
            let oldest = stamps.front().copied().unwrap_or(now);
            let wait = (oldest + self.window).saturating_duration_since(now);
            return Decision::denied(
                self.limit,
                wait.as_secs().max(u64::from(wait.subsec_nanos() > 0)),
            );
        }
        stamps.push_back(now);
        Decision::allowed(self.limit, self.limit - stamps.len() as u64)
    }

    fn sweep(&self, now: Instant) {
        self.entries.retain(|_, stamps| {
            let mut stamps = stamps.lock();
            while stamps
                .front()
                .is_some_and(|stamp| *stamp + self.window <= now)
            {
                stamps.pop_front();
            }
            !stamps.is_empty()
        });
    }
}

/// Failure-only fixed window, the `skipSuccessfulRequests` behaviour of `lib/authLimiters.ts`.
pub struct Failures {
    window: Duration,
    max_keys: usize,
    entries: DashMap<String, Mutex<FailureWindow>>,
    /// When the bounded map is full of unexpired buckets, fail closed for new keys until the
    /// shortest active window can expire instead of silently dropping recorded failures.
    overflow_until: Mutex<Option<Instant>>,
    shared: Option<(String, pg_redis::DistributedFixedWindow)>,
}

struct FailureWindow {
    count: u64,
    reset_at: Instant,
}

impl Failures {
    #[must_use]
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            max_keys: 20_000,
            entries: DashMap::new(),
            overflow_until: Mutex::new(None),
            shared: None,
        }
    }

    #[must_use]
    pub fn with_distributed(
        mut self,
        distributed: pg_redis::DistributedFixedWindow,
        namespace: &str,
    ) -> Self {
        self.shared = Some((namespace.to_owned(), distributed));
        self
    }

    pub async fn peek_shared(&self, key: &str, limit: u64) -> Decision {
        // Always inspect the local mirror as well. Failures are mirrored into both stores so a
        // Redis transition (peek in Redis, record locally, or vice versa) can only be stricter,
        // never lose an observed failure.
        let local = self.peek(key, limit);
        if let Some((namespace, distributed)) = &self.shared {
            if let Some(decision) = distributed.peek(&format!("{namespace}:{key}"), limit).await {
                let allowed = decision.allowed && local.allowed;
                let retry_after_seconds = if allowed {
                    0
                } else {
                    decision
                        .retry_after_seconds
                        .max(local.retry_after_seconds)
                        .max(1)
                };
                return Decision {
                    allowed,
                    limit,
                    remaining: if allowed {
                        decision.remaining.min(local.remaining)
                    } else {
                        0
                    },
                    retry_after_seconds,
                };
            }
        }
        local
    }

    pub async fn record_failure_shared(&self, key: &str) {
        // Mirror first so a Redis failure never drops the failure from this process's view.
        self.record_failure(key);
        if let Some((namespace, distributed)) = &self.shared {
            let window_ms = u64::try_from(self.window.as_millis())
                .unwrap_or(u64::MAX)
                .max(1);
            let _ = distributed
                .hit(&format!("{namespace}:{key}"), window_ms, u64::MAX)
                .await;
        }
    }

    /// The window in whole seconds (only used to describe the limiter; the TS account limiters
    /// set `standardHeaders: false` and emit no `RateLimit-*` header).
    #[must_use]
    pub fn window_seconds(&self) -> u64 {
        self.window.as_secs().max(1)
    }

    /// Look at the current budget without consuming it.
    pub fn peek(&self, key: &str, limit: u64) -> Decision {
        let now = Instant::now();
        let Some(entry) = self.entries.get(key) else {
            if let Some(until) = *self.overflow_until.lock() {
                if until > now {
                    let wait = until.saturating_duration_since(now);
                    return Decision::denied(
                        limit,
                        wait.as_secs() + u64::from(wait.subsec_nanos() > 0),
                    );
                }
            }
            return Decision::allowed(limit, limit);
        };
        let window = entry.lock();
        if now >= window.reset_at {
            return Decision::allowed(limit, limit);
        }
        if window.count >= limit {
            let wait = window.reset_at.saturating_duration_since(now);
            return Decision::denied(limit, wait.as_secs() + u64::from(wait.subsec_nanos() > 0));
        }
        Decision::allowed(limit, limit.saturating_sub(window.count))
    }

    /// Count one failure. Called after the response status is known.
    pub fn record_failure(&self, key: &str) {
        let now = Instant::now();
        if self.entries.len() >= self.max_keys && !self.entries.contains_key(key) {
            self.entries
                .retain(|_, window| window.lock().reset_at > now);
            if self.entries.len() >= self.max_keys {
                *self.overflow_until.lock() = Some(now + self.window);
                return;
            }
        }
        let entry = self.entries.entry(key.to_owned()).or_insert_with(|| {
            Mutex::new(FailureWindow {
                count: 0,
                reset_at: now + self.window,
            })
        });
        let mut window = entry.lock();
        if now >= window.reset_at {
            window.count = 0;
            window.reset_at = now + self.window;
        }
        window.count = window.count.saturating_add(1);
    }
}

/// Every limiter the admin edge owns.
pub struct Limiters {
    /// 600 per `ADMIN_RATE_LIMIT_WINDOW_MS` per client address.
    pub admin: Fixed,
    /// `security.login_attempt_limit`: attempts per window per client address.
    pub auth: DynamicFixed,
    /// 20 uploads per `ADMIN_RATE_LIMIT_WINDOW_MS`.
    pub upload: Fixed,
    /// 6 backup jobs per 10 minutes.
    pub backup: Fixed,
    /// 120 searches per minute per (ip, subject).
    pub search: Sliding,
    /// 60 academy requests per minute per user.
    pub academy: Sliding,
    /// `AUTH_RATE_LIMIT_MAX` failures per (account, address) per window.
    pub account_per_address: Failures,
    /// `AUTH_RATE_LIMIT_MAX * 5` failures per account per window.
    pub account_ceiling: Failures,
}

impl Limiters {
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        admin_limit: u64,
        admin_window_ms: u64,
        auth_limit: u64,
        auth_window_ms: u64,
        upload_limit: u64,
        upload_window_ms: u64,
        backup_limit: u64,
        redis_url: Option<String>,
        redis_tls: Option<pg_redis::RedisTlsConfig>,
    ) -> Self {
        let auth_window = Duration::from_millis(auth_window_ms);
        let distributed = pg_redis::DistributedFixedWindow::new(redis_url, redis_tls);
        Self {
            admin: Fixed::new(admin_limit, Duration::from_millis(admin_window_ms))
                .with_distributed(distributed.clone(), "admin:admin"),
            auth: DynamicFixed::new(auth_limit, auth_window)
                .with_distributed(distributed.clone(), "admin:auth"),
            upload: Fixed::new(upload_limit, Duration::from_millis(upload_window_ms))
                .with_distributed(distributed.clone(), "admin:upload"),
            backup: Fixed::new(backup_limit, Duration::from_secs(600))
                .with_distributed(distributed.clone(), "admin:backup"),
            search: Sliding::new(120, Duration::from_secs(60))
                .with_distributed(distributed.clone(), "admin:search"),
            academy: Sliding::new(60, Duration::from_secs(60))
                .with_distributed(distributed.clone(), "admin:academy"),
            account_per_address: Failures::new(auth_window)
                .with_distributed(distributed.clone(), "admin:account-per-address"),
            account_ceiling: Failures::new(auth_window)
                .with_distributed(distributed, "admin:account-ceiling"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_auth_policy_can_disable_raise_and_reset() {
        let limiter = DynamicFixed::new(2, Duration::from_millis(40));
        assert!(limiter.check("a").allowed);
        assert!(limiter.check("a").allowed);
        assert!(!limiter.check("a").allowed);

        // Disabling applies immediately and resets the counters.
        limiter.set_policy(false, 2, Duration::from_millis(40));
        for _ in 0..10 {
            assert!(limiter.check("a").allowed);
        }

        // Re-enabling with a higher limit starts from an empty window.
        limiter.set_policy(true, 5, Duration::from_millis(40));
        for _ in 0..5 {
            assert!(limiter.check("a").allowed);
        }
        assert!(!limiter.check("a").allowed);
        assert_eq!(limiter.window_seconds(), 1);
    }

    #[test]
    fn fixed_window_enforces_and_resets() {
        let limiter = Fixed::new(2, Duration::from_millis(20));
        assert!(limiter.check("a").allowed);
        assert!(limiter.check("a").allowed);
        assert!(!limiter.check("a").allowed);
        std::thread::sleep(Duration::from_millis(30));
        assert!(limiter.check("a").allowed);
    }

    #[test]
    fn sliding_window_counts_a_trailing_minute() {
        let limiter = Sliding::new(2, Duration::from_millis(30));
        assert!(limiter.check("u").allowed);
        assert!(limiter.check("u").allowed);
        let denied = limiter.check("u");
        assert!(!denied.allowed);
        assert!(denied.retry_after_seconds >= 1);
        std::thread::sleep(Duration::from_millis(40));
        assert!(limiter.check("u").allowed);
    }

    #[tokio::test]
    async fn shared_failure_fallback_mirrors_every_recorded_failure_locally() {
        let distributed =
            pg_redis::DistributedFixedWindow::new(Some("redis://127.0.0.1:1".to_owned()), None);
        let limiter =
            Failures::new(Duration::from_secs(60)).with_distributed(distributed, "test:failures");
        for _ in 0..3 {
            limiter.record_failure_shared("acct").await;
        }
        // Even though Redis is unavailable, the local mirror observes every failure.
        assert!(!limiter.peek_shared("acct", 3).await.allowed);
        assert!(!limiter.peek("acct", 3).allowed);
    }

    #[tokio::test]
    async fn fixed_and_sliding_shared_limiters_degrade_to_their_local_budget() {
        let distributed =
            pg_redis::DistributedFixedWindow::new(Some("redis://127.0.0.1:1".to_owned()), None);
        let fixed = Fixed::new(2, Duration::from_millis(60))
            .with_distributed(distributed.clone(), "test:fixed");
        assert!(fixed.check_async("k").await.allowed);
        assert!(fixed.check_async("k").await.allowed);
        assert!(!fixed.check_async("k").await.allowed);
        let sliding = Sliding::new(2, Duration::from_millis(60))
            .with_distributed(distributed, "test:sliding");
        assert!(sliding.check_async("k").await.allowed);
        assert!(sliding.check_async("k").await.allowed);
        assert!(!sliding.check_async("k").await.allowed);
    }

    #[test]
    fn failure_limiter_only_counts_failures() {
        let limiter = Failures::new(Duration::from_secs(60));
        for _ in 0..5 {
            assert!(limiter.peek("acct", 3).allowed);
        }
        limiter.record_failure("acct");
        limiter.record_failure("acct");
        assert!(limiter.peek("acct", 3).allowed);
        limiter.record_failure("acct");
        assert!(!limiter.peek("acct", 3).allowed);
    }
}
