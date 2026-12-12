//! Post-deploy watch window and auto-rollback decision (chapter 7 §12, D3-T03).
//!
//! `pgctl` does not invent metrics: the caller feeds samples (health, 5xx rate, p95 latency and
//! worker errors). The decision is pure and deterministic for a given `now`:
//!
//! - only samples inside the window count;
//! - a breach with `auto_rollback = true` recommends `Rollback`;
//! - a breach without auto-rollback reports `Continue` with reasons (alert, do not act);
//! - a clean window recommends `Healthy` once it covers the whole window, otherwise `Continue`.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

/// Sampling policy, copied from `[deployment.watch]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchPolicy {
    /// Window length in seconds.
    pub window_seconds: u64,
    /// Maximum error rate in basis points.
    pub max_error_bps: u32,
    /// Maximum p95 latency in ms.
    pub max_p95_ms: u32,
    /// Maximum worker errors in the window.
    pub max_worker_errors: u32,
    /// Whether a breach rolls back automatically.
    pub auto_rollback: bool,
}

impl WatchPolicy {
    /// From the TOML watch settings.
    #[must_use]
    pub fn from_settings(watch: &pg_deploy_config::Watch) -> Self {
        Self {
            window_seconds: u64::from(watch.window_minutes) * 60,
            max_error_bps: watch.max_error_bps,
            max_p95_ms: watch.max_p95_ms,
            max_worker_errors: watch.max_worker_errors,
            auto_rollback: watch.auto_rollback,
        }
    }
}

/// One metrics sample.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchSample {
    /// Unix seconds.
    pub at_unix: u64,
    /// Requests observed in the interval.
    pub requests: u64,
    /// 5xx/error responses in the interval.
    pub errors: u64,
    /// p95 latency in ms.
    pub p95_ms: u64,
    /// Worker errors in the interval.
    pub worker_errors: u64,
}

/// What the operator (or the automation) should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WatchDecision {
    /// Keep watching (window not complete, or a breach without auto-rollback).
    Continue,
    /// The window completed without a breach.
    Healthy,
    /// Roll back the services changed by this deploy.
    Rollback,
}

/// Evaluation output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WatchReport {
    /// Decision.
    pub decision: WatchDecision,
    /// Samples inside the window.
    pub samples: usize,
    /// Requests inside the window.
    pub requests: u64,
    /// Errors inside the window.
    pub errors: u64,
    /// Error rate in basis points.
    pub error_bps: u32,
    /// Highest p95 inside the window.
    pub max_p95_ms: u64,
    /// Sum of worker errors inside the window.
    pub worker_errors: u64,
    /// Why a rollback is recommended (empty when healthy).
    pub reasons: Vec<String>,
    /// True when a threshold was breached.
    pub breached: bool,
}

/// Evaluate the window.
#[must_use]
pub fn evaluate(policy: &WatchPolicy, now_unix: u64, samples: &[WatchSample]) -> WatchReport {
    let window_start = now_unix.saturating_sub(policy.window_seconds);
    let in_window: Vec<&WatchSample> = samples
        .iter()
        .filter(|sample| sample.at_unix >= window_start && sample.at_unix <= now_unix)
        .collect();
    let requests: u64 = in_window.iter().map(|sample| sample.requests).sum();
    let errors: u64 = in_window.iter().map(|sample| sample.errors).sum();
    let max_p95_ms = in_window
        .iter()
        .map(|sample| sample.p95_ms)
        .max()
        .unwrap_or(0);
    let worker_errors: u64 = in_window.iter().map(|sample| sample.worker_errors).sum();
    let error_bps = errors
        .saturating_mul(10_000)
        .checked_div(requests)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(0);

    let mut reasons = Vec::new();
    if error_bps > policy.max_error_bps {
        reasons.push(format!(
            "error rate {error_bps} bps exceeds {} bps",
            policy.max_error_bps
        ));
    }
    if max_p95_ms > u64::from(policy.max_p95_ms) {
        reasons.push(format!(
            "p95 {max_p95_ms} ms exceeds {} ms",
            policy.max_p95_ms
        ));
    }
    if worker_errors > u64::from(policy.max_worker_errors) {
        reasons.push(format!(
            "worker errors {worker_errors} exceed {}",
            policy.max_worker_errors
        ));
    }
    let breached = !reasons.is_empty();
    let decision = if breached && policy.auto_rollback {
        WatchDecision::Rollback
    } else if breached {
        WatchDecision::Continue
    } else {
        let oldest = in_window.iter().map(|sample| sample.at_unix).min();
        let covered = oldest.is_some_and(|oldest| oldest <= window_start.saturating_add(1));
        if covered && !in_window.is_empty() {
            WatchDecision::Healthy
        } else {
            WatchDecision::Continue
        }
    };
    WatchReport {
        decision,
        samples: in_window.len(),
        requests,
        errors,
        error_bps,
        max_p95_ms,
        worker_errors,
        reasons,
        breached,
    }
}

/// Cumulative counters extracted from a Prometheus `/metrics` scrape.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetricsCounterSnapshot {
    pub requests: u64,
    pub errors: u64,
    pub p95_ms: u64,
    pub worker_errors: u64,
}

/// Parse cumulative request, 5xx, histogram p95 latency, and worker error counters from
/// Prometheus text exposition output.
#[must_use]
pub fn parse_prometheus_metrics(text: &str) -> MetricsCounterSnapshot {
    let mut snap = MetricsCounterSnapshot::default();
    let mut bucket_counts: Vec<(u64, u64)> = Vec::new();
    let mut total_count = 0u64;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((metric_and_labels, value_str)) = line.rsplit_once(char::is_whitespace) else {
            continue;
        };
        let Ok(value_f) = value_str.trim().parse::<f64>() else {
            continue;
        };
        let value = if value_f.is_sign_negative() {
            0
        } else {
            value_f as u64
        };
        let metric_name = metric_and_labels
            .split('{')
            .next()
            .unwrap_or(metric_and_labels)
            .trim();

        if metric_name == "http_requests_total" || metric_name == "pg_http_requests_total" {
            snap.requests = snap.requests.saturating_add(value);
            if metric_and_labels.contains("status=\"5") || metric_and_labels.contains("code=\"5") {
                snap.errors = snap.errors.saturating_add(value);
            }
        } else if metric_name == "worker_errors_total" || metric_name == "pg_worker_errors_total" {
            snap.worker_errors = snap.worker_errors.saturating_add(value);
        } else if metric_name == "http_request_duration_seconds_bucket"
            || metric_name == "pg_http_request_duration_seconds_bucket"
        {
            if let Some(le_pos) = metric_and_labels.find("le=\"") {
                let rest = &metric_and_labels[le_pos + 4..];
                if let Some(end) = rest.find('"') {
                    let le = &rest[..end];
                    if le == "+Inf" {
                        total_count = total_count.max(value);
                    } else if let Ok(sec) = le.parse::<f64>() {
                        let ms = (sec * 1000.0).round() as u64;
                        bucket_counts.push((ms, value));
                    }
                }
            }
        }
    }

    if total_count > 0 && !bucket_counts.is_empty() {
        bucket_counts.sort_by_key(|(ms, _)| *ms);
        let target = total_count.saturating_mul(95).div_ceil(100);
        for (ms, cum) in &bucket_counts {
            if *cum >= target {
                snap.p95_ms = *ms;
                break;
            }
        }
        if snap.p95_ms == 0 {
            snap.p95_ms = bucket_counts.last().map_or(0, |(ms, _)| *ms);
        }
    }

    snap
}

/// Convert two consecutive [`MetricsCounterSnapshot`] scrapes into a delta [`WatchSample`].
#[must_use]
pub fn sample_from_snapshots(
    at_unix: u64,
    prev: Option<&MetricsCounterSnapshot>,
    curr: &MetricsCounterSnapshot,
) -> WatchSample {
    match prev {
        Some(p) => WatchSample {
            at_unix,
            requests: curr.requests.saturating_sub(p.requests),
            errors: curr.errors.saturating_sub(p.errors),
            p95_ms: curr.p95_ms,
            worker_errors: curr.worker_errors.saturating_sub(p.worker_errors),
        },
        None => WatchSample {
            at_unix,
            requests: 0,
            errors: 0,
            p95_ms: curr.p95_ms,
            worker_errors: 0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> WatchPolicy {
        WatchPolicy {
            window_seconds: 600,
            max_error_bps: 500,
            max_p95_ms: 1_500,
            max_worker_errors: 10,
            auto_rollback: true,
        }
    }

    fn sample(at: u64, requests: u64, errors: u64, p95: u64, worker_errors: u64) -> WatchSample {
        WatchSample {
            at_unix: at,
            requests,
            errors,
            p95_ms: p95,
            worker_errors,
        }
    }

    #[test]
    fn an_empty_window_keeps_watching() {
        let report = evaluate(&policy(), 1_000, &[]);
        assert_eq!(report.decision, WatchDecision::Continue);
        assert_eq!(report.samples, 0);
    }

    #[test]
    fn a_complete_clean_window_is_healthy() {
        let samples = vec![
            sample(400, 100, 1, 100, 0),
            sample(700, 100, 0, 120, 1),
            sample(990, 100, 0, 90, 0),
        ];
        let report = evaluate(&policy(), 1_000, &samples);
        assert_eq!(report.decision, WatchDecision::Healthy);
        assert!(!report.breached);
        assert_eq!(report.requests, 300);
        assert_eq!(report.error_bps, 33);
    }

    #[test]
    fn breaches_roll_back_when_enabled() {
        let samples = vec![sample(400, 100, 0, 100, 0), sample(990, 100, 20, 50, 0)];
        let report = evaluate(&policy(), 1_000, &samples);
        assert_eq!(report.decision, WatchDecision::Rollback);
        assert!(report.breached);
        assert!(report
            .reasons
            .iter()
            .any(|reason| reason.contains("error rate")));

        let samples = vec![sample(990, 100, 0, 2_000, 0)];
        assert_eq!(
            evaluate(&policy(), 1_000, &samples).decision,
            WatchDecision::Rollback
        );
        let samples = vec![sample(990, 100, 0, 100, 50)];
        assert_eq!(
            evaluate(&policy(), 1_000, &samples).decision,
            WatchDecision::Rollback
        );
    }

    #[test]
    fn without_auto_rollback_a_breach_only_alerts() {
        let mut policy = policy();
        policy.auto_rollback = false;
        let samples = vec![sample(990, 100, 20, 100, 0)];
        let report = evaluate(&policy, 1_000, &samples);
        assert_eq!(report.decision, WatchDecision::Continue);
        assert!(report.breached);
        assert!(!report.reasons.is_empty());
    }

    #[test]
    fn old_samples_are_ignored() {
        let samples = vec![
            sample(100, 10_000, 10_000, 9_999, 999),
            sample(990, 100, 0, 100, 0),
        ];
        let report = evaluate(&policy(), 1_000, &samples);
        assert_eq!(report.samples, 1);
        assert_eq!(report.requests, 100);
        assert_eq!(
            report.decision,
            WatchDecision::Continue,
            "the window is not covered yet, so it cannot be declared healthy"
        );
    }

    #[test]
    fn settings_map_to_the_policy() {
        let watch = pg_deploy_config::Watch::default();
        let policy = WatchPolicy::from_settings(&watch);
        assert_eq!(policy.window_seconds, 600);
        assert_eq!(policy.max_error_bps, 500);
        assert!(policy.auto_rollback);
    }

    #[test]
    fn parses_prometheus_counters_and_computes_delta_samples() {
        let sample1 = "\
# HELP http_requests_total Requests
http_requests_total{status=\"200\"} 100
http_requests_total{status=\"500\"} 2
worker_errors_total{worker=\"outbox\"} 1
http_request_duration_seconds_bucket{le=\"0.05\"} 80
http_request_duration_seconds_bucket{le=\"0.2\"} 98
http_request_duration_seconds_bucket{le=\"+Inf\"} 102
";
        let sample2 = "\
http_requests_total{status=\"200\"} 200
http_requests_total{status=\"500\"} 5
worker_errors_total{worker=\"outbox\"} 3
http_request_duration_seconds_bucket{le=\"0.05\"} 150
http_request_duration_seconds_bucket{le=\"0.2\"} 196
http_request_duration_seconds_bucket{le=\"+Inf\"} 205
";
        let s1 = parse_prometheus_metrics(sample1);
        let s2 = parse_prometheus_metrics(sample2);
        assert_eq!(s1.requests, 102);
        assert_eq!(s1.errors, 2);
        assert_eq!(s1.worker_errors, 1);
        assert_eq!(s1.p95_ms, 200);

        let delta = sample_from_snapshots(1_010, Some(&s1), &s2);
        assert_eq!(delta.requests, 103);
        assert_eq!(delta.errors, 3);
        assert_eq!(delta.worker_errors, 2);
        assert_eq!(delta.p95_ms, 200);
    }
}
