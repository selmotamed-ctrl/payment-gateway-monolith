//! Health payloads (chapter 2 §20). Rust adds `impl: "rust"` (additive).

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerHealth {
    pub name: String,
    pub running: bool,
    /// The TS `WorkerHealthView` field is `lastTickAt` (not `lastRunAt`), and it is always present
    /// on the wire as an ISO string or `null`.
    pub last_tick_at: Option<String>,
    pub last_success_at: Option<String>,
    pub last_error: Option<String>,
    #[serde(default)]
    pub leader: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueHealth {
    pub enabled: bool,
    pub queued: u64,
    pub oldest_queued_age_ms: u64,
    pub threshold_ms: u64,
    pub degraded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl QueueHealth {
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            queued: 0,
            oldest_queued_age_ms: 0,
            threshold_ms: 0,
            degraded: false,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreHealth {
    pub msg: String,
    pub status: String,
    pub service: String,
    pub release: String,
    pub commit: String,
    pub leader: bool,
    pub queue: QueueHealth,
    pub workers: Vec<WorkerHealth>,
    /// Additive Rust marker.
    pub implementation: String,
}

impl CoreHealth {
    #[must_use]
    pub fn healthy(release: &str, commit: &str, workers: Vec<WorkerHealth>) -> Self {
        Self {
            msg: "OK".to_owned(),
            status: "ok".to_owned(),
            service: "core-back".to_owned(),
            release: release.to_owned(),
            commit: commit.to_owned(),
            leader: false,
            queue: QueueHealth::disabled(),
            workers,
            implementation: "rust".to_owned(),
        }
    }

    /// Re-evaluate `msg`/`status` like the TS `/health` handler: a disabled worker runtime or a
    /// degraded/unreachable queue is degraded; per-worker errors are informational only.
    pub fn refresh_status(&mut self) {
        let degraded = !self.queue.enabled || self.queue.degraded;
        self.msg = if degraded { "DEGRADED" } else { "OK" }.to_owned();
        self.status = if degraded { "degraded" } else { "ok" }.to_owned();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeHealth {
    pub status: String,
    pub service: String,
    pub release: String,
    pub commit: String,
    pub uptime: u64,
    /// Additive Rust marker.
    pub implementation: String,
}

impl EdgeHealth {
    #[must_use]
    pub fn new(service: &str, release: &str, commit: &str, uptime_seconds: u64) -> Self {
        Self {
            status: "ok".to_owned(),
            service: service.to_owned(),
            release: release.to_owned(),
            commit: commit.to_owned(),
            uptime: uptime_seconds,
            implementation: "rust".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy_queue(enabled: bool) -> QueueHealth {
        QueueHealth {
            enabled,
            queued: 0,
            oldest_queued_age_ms: 0,
            threshold_ms: 300_000,
            degraded: false,
            error: None,
        }
    }

    #[test]
    fn worker_errors_are_informational() {
        // `core-back/index.ts`: "per-worker health (informational; does not change status)".
        let mut health = CoreHealth::healthy(
            "r1",
            "c1",
            vec![WorkerHealth {
                name: "PollWorker".to_owned(),
                running: true,
                last_tick_at: None,
                last_success_at: None,
                last_error: Some("boom".to_owned()),
                leader: false,
            }],
        );
        health.queue = healthy_queue(true);
        health.refresh_status();
        assert_eq!(health.status, "ok");
        assert_eq!(health.msg, "OK");
    }

    #[test]
    fn disabled_workers_or_a_degraded_queue_are_degraded() {
        let mut health = CoreHealth::healthy("r1", "c1", Vec::new());
        health.refresh_status();
        assert_eq!(health.status, "degraded", "queue disabled");

        health.queue = healthy_queue(true);
        health.queue.degraded = true;
        health.refresh_status();
        assert_eq!(health.status, "degraded");
    }

    #[test]
    fn wire_names_are_camel_case_like_the_ts_health_payload() {
        let queue = serde_json::to_value(healthy_queue(true)).expect("queue");
        assert!(queue.get("oldestQueuedAgeMs").is_some());
        assert!(queue.get("oldest_queued_age_ms").is_none());
        assert!(queue.get("thresholdMs").is_some());
        let worker = serde_json::to_value(WorkerHealth {
            name: "PollWorker".to_owned(),
            running: true,
            last_tick_at: None,
            last_success_at: None,
            last_error: None,
            leader: false,
        })
        .expect("worker");
        assert!(worker.get("lastTickAt").is_some());
        assert_eq!(worker["lastTickAt"], serde_json::Value::Null);
        assert!(worker.get("lastError").is_some());
        assert_eq!(worker["lastError"], serde_json::Value::Null);
        assert!(worker.get("lastRunAt").is_none());
    }
}
