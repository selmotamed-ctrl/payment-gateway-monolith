//! In-process fixed-window limiters.
//!
//! Port of the `express-rate-limit` v8 configuration of `merchant-back`:
//!
//! * auth 20 / 15 min per verified client address (`AUTH_RATE_LIMIT_*`);
//! * account limiters count **failures only** (`skipSuccessfulRequests`), keyed per account+address
//!   with an account-wide ceiling of five times the budget (`lib/authLimiters.ts`);
//! * API 300 / 60 s per address, onboarding the same budget, uploads 10 / 60 s per address;
//! * external 120 / 60 s per token+address plus a coarse 5x per-address ceiling.
//!
//! One limiter map is shared by every ntex worker (chapter 2 §9), not one per worker.

#![forbid(unsafe_code)]

use std::sync::Mutex as StdMutex;
use std::time::{Duration, Instant};

use dashmap::DashMap;

pub use pg_edge::digest_key_part;

/// The answer of one limiter hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitHit {
    pub allowed: bool,
    pub limit: u64,
    pub remaining: u64,
    /// Seconds until the window resets (at least 1 when refused).
    pub retry_after_seconds: u64,
    /// `true` when the decision came from the shared Redis counter (so `undo_async` releases it
    /// there instead of in the process-local map).
    pub shared: bool,
    /// Redis fixed-window epoch of a shared hit (`0` for local hits); undo only releases the same
    /// window so a late success cannot decrement a newer window's counter.
    pub window_epoch: i64,
}

impl LimitHit {
    /// The shared-window epoch to pass to [`WindowLimiter::undo_async`], when this hit was served
    /// by Redis.
    #[must_use]
    pub fn shared_epoch(&self) -> Option<i64> {
        (self.shared && self.window_epoch > 0).then_some(self.window_epoch)
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    count: u64,
    reset_at: Instant,
}

/// A fixed-window counter with `undo` for `skipSuccessfulRequests`.
#[derive(Debug)]
pub struct WindowLimiter {
    window: Duration,
    limit: u64,
    max_keys: usize,
    entries: DashMap<String, Bucket>,
    last_sweep: StdMutex<Instant>,
    shared: Option<(String, pg_redis::DistributedFixedWindow)>,
}

impl WindowLimiter {
    #[must_use]
    pub fn new(window_ms: u64, limit: u32, max_keys: usize) -> Self {
        Self {
            window: Duration::from_millis(window_ms.max(1)),
            limit: u64::from(limit.max(1)),
            max_keys,
            entries: DashMap::new(),
            last_sweep: StdMutex::new(Instant::now()),
            shared: None,
        }
    }

    /// Attach the shared Redis fixed-window counter with a unique bucket namespace.
    #[must_use]
    pub fn with_distributed(
        mut self,
        distributed: pg_redis::DistributedFixedWindow,
        namespace: &str,
    ) -> Self {
        self.shared = Some((namespace.to_owned(), distributed));
        self
    }

    /// Count one request against the shared Redis window when available, otherwise the bounded
    /// process-local window.
    pub async fn hit_async(&self, key: &str) -> LimitHit {
        if let Some((namespace, distributed)) = &self.shared {
            let shared_key = format!("{namespace}:{key}");
            let window_ms = u64::try_from(self.window.as_millis()).unwrap_or(u64::MAX);
            if let Some(decision) = distributed.hit(&shared_key, window_ms, self.limit).await {
                return LimitHit {
                    allowed: decision.allowed,
                    limit: decision.limit,
                    remaining: decision.remaining,
                    retry_after_seconds: decision.retry_after_seconds,
                    shared: true,
                    window_epoch: decision.window_epoch,
                };
            }
        }
        self.hit(key)
    }

    /// Release one successful request's hit (`skipSuccessfulRequests`).
    pub async fn undo_async(&self, key: &str, shared_epoch: Option<i64>) {
        if let Some(window_epoch) = shared_epoch {
            if let Some((namespace, distributed)) = &self.shared {
                distributed
                    .undo(&format!("{namespace}:{key}"), window_epoch)
                    .await;
            }
            return;
        }
        self.undo(key);
    }

    /// Count one request.
    pub fn hit(&self, key: &str) -> LimitHit {
        self.hit_at(key, Instant::now())
    }

    fn hit_at(&self, key: &str, now: Instant) -> LimitHit {
        self.sweep(now);
        if self.entries.len() >= self.max_keys && !self.entries.contains_key(key) {
            // Bounded memory: expire finished windows first; while the map is still full, refuse
            // new keys rather than evicting active client budgets.
            self.entries.retain(|_, bucket| bucket.reset_at > now);
            if self.entries.len() >= self.max_keys {
                return LimitHit {
                    allowed: false,
                    limit: self.limit,
                    remaining: 0,
                    retry_after_seconds: self.window.as_secs().max(1),
                    shared: false,
                    window_epoch: 0,
                };
            }
        }
        let mut bucket = self.entries.entry(key.to_owned()).or_insert(Bucket {
            count: 0,
            reset_at: now + self.window,
        });
        if now >= bucket.reset_at {
            bucket.count = 0;
            bucket.reset_at = now + self.window;
        }
        bucket.count = bucket.count.saturating_add(1);
        let allowed = bucket.count <= self.limit;
        let remaining = self.limit.saturating_sub(bucket.count);
        let retry_after_seconds = if allowed {
            0
        } else {
            bucket
                .reset_at
                .saturating_duration_since(now)
                .as_secs()
                .max(1)
        };
        LimitHit {
            allowed,
            limit: self.limit,
            remaining,
            retry_after_seconds,
            shared: false,
            window_epoch: 0,
        }
    }

    fn sweep(&self, now: Instant) {
        let mut last = self
            .last_sweep
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if now.duration_since(*last) < self.window.min(Duration::from_secs(30)) {
            return;
        }
        *last = now;
        self.entries.retain(|_, bucket| bucket.reset_at > now);
    }

    /// `skipSuccessfulRequests`: remove the hit of a request that turned out successful.
    pub fn undo(&self, key: &str) {
        if let Some(mut bucket) = self.entries.get_mut(key) {
            bucket.count = bucket.count.saturating_sub(1);
        }
    }

    #[must_use]
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// The window in whole seconds (`express-rate-limit` `ceil(windowMs / 1000)`), the `w=` of
    /// `RateLimit-Policy`.
    #[must_use]
    pub fn window_seconds(&self) -> u64 {
        self.window.as_secs().max(1)
    }

    /// Current count of a key (diagnostics and tests; 0 when absent).
    #[must_use]
    pub fn count(&self, key: &str) -> u64 {
        self.entries.get(key).map_or(0, |bucket| bucket.count)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// `rateLimitKey`: the verified client address, IPv6 grouped by `/56` (`ipKeyGenerator`), plus
/// the optional non-empty key parts.
#[must_use]
pub fn rate_limit_key(client_ip: &str, extra: &[&str]) -> String {
    let ip = ip_key(client_ip);
    let parts: Vec<&str> = extra
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        ip
    } else {
        format!("{ip}|{}", parts.join("|"))
    }
}

/// The `ipKeyGenerator` normalisation (shared with the admin and checkout edges).
#[must_use]
pub fn ip_key(client_ip: &str) -> String {
    pg_edge::rate_limit::ip_key(client_ip)
}

/// The `express-rate-limit` draft-6 headers of a refused limiter.
///
/// `standard` mirrors the TS `standardHeaders` option: `true` emits
/// `RateLimit-Policy`/`-Limit`/`-Remaining`/`-Reset` plus `Retry-After`, `false` emits nothing
/// (the per-account failure limiters and the per-address external ceiling).
#[must_use]
pub fn rate_limit_headers(
    hit: LimitHit,
    window_seconds: u64,
    standard: bool,
) -> Vec<(String, String)> {
    pg_edge::rate_limit::standard_headers(
        standard,
        hit.limit,
        hit.remaining,
        hit.retry_after_seconds,
        window_seconds,
        !hit.allowed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_hits_never_carry_a_shared_undo_epoch() {
        let limiter = WindowLimiter::new(60_000, 2, 100);
        let hit = limiter.hit("a");
        assert_eq!(hit.shared_epoch(), None);
    }

    #[test]
    fn a_window_allows_the_budget_then_refuses() {
        let limiter = WindowLimiter::new(60_000, 2, 100);
        assert!(limiter.hit("a").allowed);
        assert!(limiter.hit("a").allowed);
        let refused = limiter.hit("a");
        assert!(!refused.allowed);
        assert!(refused.retry_after_seconds >= 1);
        assert!(limiter.hit("b").allowed);
    }

    #[test]
    fn undo_releases_a_successful_request() {
        let limiter = WindowLimiter::new(60_000, 1, 100);
        assert!(limiter.hit("a").allowed);
        limiter.undo("a");
        assert!(limiter.hit("a").allowed);
        limiter.undo("missing");
    }

    #[test]
    fn the_key_count_is_bounded() {
        let limiter = WindowLimiter::new(60_000, 1, 1);
        assert!(limiter.hit("a").allowed);
        assert!(!limiter.hit("b").allowed);
    }

    #[test]
    fn ipv4_keys_are_plain_and_ipv6_keys_are_grouped_by_56() {
        assert_eq!(rate_limit_key("203.0.113.9", &[]), "203.0.113.9");
        assert_eq!(
            rate_limit_key("203.0.113.9", &["upload"]),
            "203.0.113.9|upload"
        );
        assert_eq!(
            ip_key("2001:db8:abcd:1234:5678:9abc:def0:1234"),
            "2001:db8:abcd:1200::"
        );
        // Two addresses of the same /56 share the budget.
        assert_eq!(
            ip_key("2001:db8:abcd:1201::1"),
            ip_key("2001:db8:abcd:12ff::9")
        );
        assert_eq!(ip_key("not-an-ip"), "not-an-ip");
    }

    #[test]
    fn limit_headers_match_the_ts_standard_headers_option() {
        // `standardHeaders: true` on a refusal: the four RateLimit-* headers plus Retry-After.
        let refused = rate_limit_headers(
            LimitHit {
                allowed: false,
                limit: 20,
                remaining: 0,
                retry_after_seconds: 42,
                shared: false,
                window_epoch: 0,
            },
            900,
            true,
        );
        assert_eq!(
            refused,
            vec![
                ("ratelimit-policy".to_owned(), "20;w=900".to_owned()),
                ("ratelimit-limit".to_owned(), "20".to_owned()),
                ("ratelimit-remaining".to_owned(), "0".to_owned()),
                ("ratelimit-reset".to_owned(), "42".to_owned()),
                ("retry-after".to_owned(), "42".to_owned()),
            ]
        );
        // An allowed request is not refused, so no Retry-After.
        let allowed = rate_limit_headers(
            LimitHit {
                allowed: true,
                limit: 20,
                remaining: 19,
                retry_after_seconds: 0,
                shared: false,
                window_epoch: 0,
            },
            900,
            true,
        );
        assert_eq!(allowed.len(), 4);
        assert!(!allowed.iter().any(|(name, _)| name == "retry-after"));
        // `standardHeaders: false` emits nothing at all, not even Retry-After.
        assert!(rate_limit_headers(
            LimitHit {
                allowed: false,
                limit: 10,
                remaining: 0,
                retry_after_seconds: 5,
                shared: false,
                window_epoch: 0,
            },
            900,
            false,
        )
        .is_empty());
    }

    #[test]
    fn the_window_in_seconds_is_ceil_of_the_millis() {
        assert_eq!(WindowLimiter::new(60_000, 1, 10).window_seconds(), 60);
        assert_eq!(WindowLimiter::new(900_000, 1, 10).window_seconds(), 900);
        assert_eq!(WindowLimiter::new(1_500, 1, 10).window_seconds(), 1);
    }
}
