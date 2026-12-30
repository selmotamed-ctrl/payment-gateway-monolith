//! Fixed-window rate limiting, shared across ntex workers in one process.
//!
//! The TS edges use `express-rate-limit` v8 fixed windows in memory. Keeping one map per process
//! (not per ntex worker) preserves the configured limits instead of multiplying them by the
//! worker count (chapter 2 §9).

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use dashmap::DashMap;
use parking_lot::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateDecision {
    pub allowed: bool,
    pub limit: u64,
    pub remaining: u64,
    pub retry_after_seconds: u64,
    pub reset_epoch_seconds: u64,
}

#[derive(Debug, Clone, Copy)]
struct Window {
    count: u64,
    reset_at: Instant,
    reset_epoch_seconds: u64,
}

struct SweepState {
    last_sweep: Instant,
    /// Lower bound on the earliest `reset_at` among entries surviving the last sweep.
    /// Avoids O(max_keys) rescans when the map is full of unexpired keys.
    next_expiry: Option<Instant>,
}

/// A fixed-window limiter with a bounded number of keys.
pub struct FixedWindowLimiter {
    window: Duration,
    max_keys: usize,
    entries: DashMap<String, Window>,
    sweep_state: Mutex<SweepState>,
}

impl FixedWindowLimiter {
    #[must_use]
    pub fn new(window: Duration, max_keys: usize) -> Self {
        Self {
            window,
            max_keys,
            entries: DashMap::new(),
            sweep_state: Mutex::new(SweepState {
                last_sweep: Instant::now(),
                next_expiry: None,
            }),
        }
    }

    /// Count one request for `key` against `limit`.
    pub fn check(&self, key: &str, limit: u64) -> RateDecision {
        let now = Instant::now();
        self.sweep(now);
        // Zero-allocation hot path: hit existing key without cloning `key` or reading SystemTime
        // unless the window has actually rolled over. `DashMap` keeps SipHash-1-3 by default so
        // untrusted client keys remain HashDoS-resistant.
        if let Some(mut window) = self.entries.get_mut(key) {
            return record_hit(&mut window, now, self.window, limit);
        }
        let epoch = current_epoch_seconds();
        if self.entries.len() >= self.max_keys && !self.entries.contains_key(key) {
            // Bounded memory: purge expired windows immediately when at least one may have
            // expired; skip rescanning if the last sweep proved all entries are still live.
            self.purge_if_expired(now);
            if self.entries.len() >= self.max_keys {
                return RateDecision {
                    allowed: false,
                    limit,
                    remaining: 0,
                    retry_after_seconds: self.window.as_secs().max(1),
                    reset_epoch_seconds: epoch + self.window.as_secs(),
                };
            }
        }
        let mut window = self.entries.entry(key.to_owned()).or_insert(Window {
            count: 0,
            reset_at: now + self.window,
            reset_epoch_seconds: epoch + self.window.as_secs(),
        });
        record_hit(&mut window, now, self.window, limit)
    }

    fn sweep(&self, now: Instant) {
        let mut state = self.sweep_state.lock();
        if now.duration_since(state.last_sweep) < self.window.min(Duration::from_secs(30)) {
            return;
        }
        self.retain_live(&mut state, now);
    }

    fn purge_if_expired(&self, now: Instant) {
        let mut state = self.sweep_state.lock();
        if state.next_expiry.is_some_and(|earliest| now < earliest) {
            return;
        }
        if self.entries.len() < self.max_keys {
            return;
        }
        self.retain_live(&mut state, now);
    }

    fn retain_live(&self, state: &mut SweepState, now: Instant) {
        let mut earliest: Option<Instant> = None;
        self.entries.retain(|_, window| {
            if window.reset_at > now {
                earliest = Some(earliest.map_or(window.reset_at, |cur| cur.min(window.reset_at)));
                true
            } else {
                false
            }
        });
        state.last_sweep = now;
        state.next_expiry = earliest;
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

#[inline]
fn current_epoch_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[inline]
fn record_hit(window: &mut Window, now: Instant, duration: Duration, limit: u64) -> RateDecision {
    if now >= window.reset_at {
        let epoch = current_epoch_seconds();
        window.count = 0;
        window.reset_at = now + duration;
        window.reset_epoch_seconds = epoch + duration.as_secs();
    }
    window.count = window.count.saturating_add(1);
    let allowed = window.count <= limit;
    let remaining = limit.saturating_sub(window.count);
    let retry_after_seconds = if allowed {
        0
    } else {
        window
            .reset_at
            .saturating_duration_since(now)
            .as_secs()
            .max(1)
    };
    RateDecision {
        allowed,
        limit,
        remaining,
        retry_after_seconds,
        reset_epoch_seconds: window.reset_epoch_seconds,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_the_limit() {
        let limiter = FixedWindowLimiter::new(Duration::from_secs(60), 100);
        assert!(limiter.check("a", 2).allowed);
        assert!(limiter.check("a", 2).allowed);
        let denied = limiter.check("a", 2);
        assert!(!denied.allowed);
        assert!(denied.retry_after_seconds >= 1);
        assert!(limiter.check("b", 2).allowed);
    }

    #[test]
    fn bounds_the_key_count() {
        let limiter = FixedWindowLimiter::new(Duration::from_secs(60), 1);
        assert!(limiter.check("a", 1).allowed);
        assert!(!limiter.check("b", 1).allowed);
    }

    #[test]
    fn purges_expired_entries_before_rejecting_new_keys() {
        let limiter = FixedWindowLimiter::new(Duration::from_secs(60), 1);
        limiter.entries.insert(
            "expired".to_owned(),
            Window {
                count: 1,
                reset_at: Instant::now() - Duration::from_secs(1),
                reset_epoch_seconds: 0,
            },
        );
        // Periodic sweep interval (30s) has not elapsed, yet the expired slot must be reclaimed.
        assert!(limiter.check("new", 1).allowed);
        assert!(!limiter.entries.contains_key("expired"));
        // When the map is full of live entries, a new key is rejected without evicting "new".
        assert!(!limiter.check("other", 1).allowed);
        assert!(limiter.entries.contains_key("new"));
    }

    #[test]
    fn rolls_over_expired_existing_window_without_recreating_entry() {
        let limiter = FixedWindowLimiter::new(Duration::from_secs(60), 10);
        assert!(limiter.check("client-1", 1).allowed);
        assert!(!limiter.check("client-1", 1).allowed);
        limiter.entries.get_mut("client-1").expect("entry").reset_at =
            Instant::now() - Duration::from_secs(1);
        let refreshed = limiter.check("client-1", 1);
        assert!(refreshed.allowed);
        assert_eq!(refreshed.remaining, 0);
        assert!(refreshed.reset_epoch_seconds > 0);
    }
}
