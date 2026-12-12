//! SSE v2 per-stream monotonic event IDs and 15-minute `Last-Event-ID` ring buffer (`E-F10`).
//!
//! Avoids 2–3s database polling loops when the Redis realtime bus is healthy and allows a
//! reconnecting checkout or POS stream client to replay missed events deterministically.

#![forbid(unsafe_code)]

use std::collections::VecDeque;

use chrono::{DateTime, Duration, Utc};

/// Maximum retention window for buffered SSE frames (`15 minutes`, `E-F10`).
pub const SSE_RING_RETENTION_SECONDS: i64 = 900;

/// Maximum entries retained per stream to bound memory strictly.
pub const SSE_RING_MAX_EVENTS: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BufferedSseEvent {
    pub id: u64,
    pub event_name: String,
    pub data_json: String,
    pub recorded_at: DateTime<Utc>,
}

impl BufferedSseEvent {
    #[must_use]
    pub fn encode_sse_frame(&self) -> String {
        format!(
            "id: {}\nevent: {}\ndata: {}\n\n",
            self.id, self.event_name, self.data_json
        )
    }
}

/// Per-attempt/stream monotonically increasing event ring buffer (`E-F10`).
#[derive(Debug, Clone)]
pub struct SseRingBuffer {
    next_id: u64,
    max_events: usize,
    retention: Duration,
    frames: VecDeque<BufferedSseEvent>,
}

impl Default for SseRingBuffer {
    fn default() -> Self {
        Self::new(SSE_RING_MAX_EVENTS, SSE_RING_RETENTION_SECONDS)
    }
}

impl SseRingBuffer {
    #[must_use]
    pub fn new(max_events: usize, retention_seconds: i64) -> Self {
        Self {
            next_id: 1,
            max_events: max_events.max(1),
            retention: Duration::seconds(retention_seconds.max(1)),
            frames: VecDeque::new(),
        }
    }

    pub fn push(
        &mut self,
        event_name: impl Into<String>,
        data_json: impl Into<String>,
        now: DateTime<Utc>,
    ) -> BufferedSseEvent {
        self.prune(now);
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let frame = BufferedSseEvent {
            id,
            event_name: event_name.into(),
            data_json: data_json.into(),
            recorded_at: now,
        };
        if self.frames.len() >= self.max_events {
            self.frames.pop_front();
        }
        self.frames.push_back(frame.clone());
        frame
    }

    /// Replay events strictly newer than `Last-Event-ID` still within the 15-minute window.
    pub fn replay_since(
        &mut self,
        last_event_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Vec<BufferedSseEvent> {
        self.prune(now);
        let cutoff_id = last_event_id
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        self.frames
            .iter()
            .filter(|frame| frame.id > cutoff_id)
            .cloned()
            .collect()
    }

    fn prune(&mut self, now: DateTime<Utc>) {
        while let Some(front) = self.frames.front() {
            if now - front.recorded_at > self.retention {
                self.frames.pop_front();
            } else {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_missed_events_after_last_event_id_and_prunes_after_15_min() {
        let t0 = Utc::now();
        let mut ring = SseRingBuffer::default();
        let e1 = ring.push("status", r#"{"status":"PENDING"}"#, t0);
        let e2 = ring.push(
            "status",
            r#"{"status":"AUTHORIZING"}"#,
            t0 + Duration::seconds(5),
        );
        let e3 = ring.push(
            "status",
            r#"{"status":"SUCCEEDED"}"#,
            t0 + Duration::seconds(10),
        );
        assert_eq!((e1.id, e2.id, e3.id), (1, 2, 3));

        let missed = ring.replay_since(Some("1"), t0 + Duration::seconds(12));
        assert_eq!(missed.len(), 2);
        assert_eq!(missed[0].id, 2);
        assert_eq!(missed[1].id, 3);
        assert!(missed[1]
            .encode_sse_frame()
            .starts_with("id: 3\nevent: status\n"));

        // Past 15m TTL removes expired frames.
        let after_ttl = ring.replay_since(Some("0"), t0 + Duration::seconds(901));
        assert_eq!(after_ttl.len(), 2); // t0+5 and t0+10 stay within 900s, while e1 at 901s is evicted
        assert_eq!(after_ttl[0].id, 2);
    }
}
