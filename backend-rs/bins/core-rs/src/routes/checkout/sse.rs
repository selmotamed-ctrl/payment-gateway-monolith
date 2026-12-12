//! The checkout attempt-status SSE stream.
//!
//! Port of `core-back/api/internal/checkout.ts:1573-1645` (`GET
//! /internal/checkout/pay/:linkKey/logs/:attemptId/status`):
//!
//! - headers `content-type: text/event-stream`, `cache-control: no-cache, no-transform`,
//!   `connection: keep-alive`, `x-accel-buffering: no`;
//! - one frame per status change: `event: status\ndata: {"attemptId","reference","status",
//!   "substatus"}\n\n`;
//! - a realtime subscription (`realtimeBus.subscribeRealtimeAttempt`) emits a frame as soon as the
//!   transition is published, including transitions processed by another core node;
//! - the two-second database poll is the fallback next to the subscription (Redis absent, a lost
//!   event, a slow consumer), reading only the four columns the frame needs;
//! - the stream closes on a terminal status (`SUCCEEDED`, `FAILED`, `EXPIRED`, `CANCELLED`,
//!   `BLOCKED`, `REFUNDED`), after a ten-minute deadline, when the attempt vanishes, or when the
//!   client disconnects.
//!
//! The bus subscription is created before the stream task starts, so a transition published while
//! the handler is still writing headers is not lost. Frames are de-duplicated by status exactly
//! like the TS `if (attempt.status === lastStatus) return`.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::OnceLock;
use std::task::{Context, Poll};

use chrono::Utc;
use ntex::util::{Bytes, Stream};
use parking_lot::Mutex;
use pg_edge::SseRingBuffer;
use pg_redis::{RealtimeAttemptEvent, RealtimeBus, RealtimeSubscription};
use serde_json::json;
use sqlx::{PgPool, Row};
use tokio::sync::mpsc;
use tokio::time::{Duration, Instant};
use uuid::Uuid;

/// The statuses that close the stream (`checkout.ts:1582`).
pub(super) const TERMINAL_STATUSES: [&str; 6] = [
    "SUCCEEDED",
    "FAILED",
    "EXPIRED",
    "CANCELLED",
    "BLOCKED",
    "REFUNDED",
];

/// Poll cadence of the TS fallback (`setTimeout(..., 2000)`).
pub(super) const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Stream deadline (`Date.now() + 10 * 60 * 1000`).
pub(super) const STREAM_DEADLINE: Duration = Duration::from_secs(10 * 60);

/// Frames buffered for one connection before realtime frames start being dropped.
const STREAM_BUFFER: usize = 16;

/// One SSE connection over a bounded channel; the stream task ends when this is dropped.
pub(super) struct StatusStream {
    receiver: mpsc::Receiver<Bytes>,
}

impl Stream for StatusStream {
    type Item = Result<Bytes, io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.receiver.poll_recv(cx).map(|frame| frame.map(Ok))
    }
}

/// The two columns a status poll needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StatusSnapshot {
    pub status: String,
    pub substatus: Option<String>,
}

/// The poll fallback's database read (a test seam: the stream logic does not depend on sqlx).
#[async_trait::async_trait]
trait StatusSource: Send + 'static {
    async fn status(&self, attempt_id: Uuid) -> Option<StatusSnapshot>;
}

#[async_trait::async_trait]
impl StatusSource for PgPool {
    async fn status(&self, attempt_id: Uuid) -> Option<StatusSnapshot> {
        // Only the four columns the frame needs, not the full row (`checkout.ts:1620`).
        let row = match sqlx::query(
            "SELECT status::text AS status, substatus FROM payment_attempts WHERE id = $1",
        )
        .bind(attempt_id)
        .fetch_optional(self)
        .await
        {
            Ok(Some(row)) => row,
            // A missing row or a database error closes the stream like a vanished attempt.
            _ => return None,
        };
        let status: String = row.try_get("status").ok()?;
        let substatus: Option<String> = row.try_get("substatus").ok().flatten();
        Some(StatusSnapshot { status, substatus })
    }
}

/// True when a status closes the stream.
#[must_use]
pub(super) fn is_terminal(status: &str) -> bool {
    TERMINAL_STATUSES.contains(&status)
}

/// One `event: status` frame, byte-for-byte the TS `JSON.stringify` field order.
#[cfg(test)]
#[must_use]
pub(super) fn status_frame(
    attempt_id: Uuid,
    reference: &str,
    status: &str,
    substatus: Option<&str>,
) -> Bytes {
    let data = json!({
        "attemptId": attempt_id.to_string(),
        "reference": reference,
        "status": status,
        "substatus": substatus,
    });
    Bytes::from(format!(
        "event: status\ndata: {data}\n\n",
        data = serde_json::to_string(&data).unwrap_or_else(|_| "{}".to_owned())
    ))
}

/// Per-attempt 15-minute `Last-Event-ID` ring buffers (`E-F10`).
static SSE_RINGS: OnceLock<Mutex<HashMap<Uuid, SseRingBuffer>>> = OnceLock::new();
/// Last touch of every ring; drives the TTL sweep so `SSE_RINGS` cannot grow without bound.
static SSE_RING_TOUCHED: OnceLock<Mutex<HashMap<Uuid, chrono::DateTime<Utc>>>> = OnceLock::new();

fn sse_rings() -> &'static Mutex<HashMap<Uuid, SseRingBuffer>> {
    SSE_RINGS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn sse_touched() -> &'static Mutex<HashMap<Uuid, chrono::DateTime<Utc>>> {
    SSE_RING_TOUCHED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Minimum interval between `sweep_sse_rings` passes.
const SSE_SWEEP_INTERVAL_SECS: i64 = 30;
static SSE_LAST_SWEEP_SECS: AtomicI64 = AtomicI64::new(0);

/// Drop rings whose last frame is older than the 15-minute replay window, throttled to at most
/// once per 30 seconds without per-frame `HashSet` allocations.
fn sweep_sse_rings(now: chrono::DateTime<Utc>) {
    let now_secs = now.timestamp();
    let last = SSE_LAST_SWEEP_SECS.load(Ordering::Relaxed);
    if now_secs - last < SSE_SWEEP_INTERVAL_SECS {
        return;
    }
    if SSE_LAST_SWEEP_SECS
        .compare_exchange(last, now_secs, Ordering::SeqCst, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    let Some(retention) = chrono::Duration::try_seconds(pg_edge::SSE_RING_RETENTION_SECONDS) else {
        return;
    };
    let mut touched = sse_touched().lock();
    touched.retain(|_, last| now - *last <= retention);
    sse_rings()
        .lock()
        .retain(|attempt_id, _| touched.contains_key(attempt_id));
}

/// Remove one terminal attempt's ring after its terminal frame has been delivered. A reconnect
/// receives a fresh initial frame (the attempt log is authoritative); retaining a terminal ring
/// only leaks memory.
fn evict_sse_ring(attempt_id: Uuid) {
    sse_rings().lock().remove(&attempt_id);
    sse_touched().lock().remove(&attempt_id);
}

fn record_sse_frame(
    attempt_id: Uuid,
    reference: &str,
    status: &str,
    substatus: Option<&str>,
) -> Bytes {
    let data = json!({
        "attemptId": attempt_id.to_string(),
        "reference": reference,
        "status": status,
        "substatus": substatus,
    });
    let now = Utc::now();
    sweep_sse_rings(now);
    let json_text = serde_json::to_string(&data).unwrap_or_else(|_| "{}".to_owned());
    let buffered = sse_rings()
        .lock()
        .entry(attempt_id)
        .or_default()
        .push("status", json_text, now);
    sse_touched().lock().insert(attempt_id, now);
    Bytes::from(buffered.encode_sse_frame())
}

/// Start the SSE stream with optional `Last-Event-ID` 15-minute ring-buffer replay (`E-F10`).
pub(super) fn open_with_replay(
    pool: PgPool,
    attempt_id: Uuid,
    reference: String,
    initial_status: String,
    initial_substatus: Option<String>,
    last_event_id: Option<&str>,
) -> StatusStream {
    if let Some(event_id) = last_event_id {
        let now = Utc::now();
        sweep_sse_rings(now);
        let replayed = sse_rings()
            .lock()
            .get_mut(&attempt_id)
            .map(|ring| ring.replay_since(Some(event_id), now))
            .unwrap_or_default();

        if !replayed.is_empty() {
            let (sender, receiver) = mpsc::channel(STREAM_BUFFER);
            for item in &replayed {
                let _ = sender.try_send(Bytes::from(item.encode_sse_frame()));
            }
            if is_terminal(&initial_status) {
                return StatusStream { receiver };
            }
            let subscription = crate::state::realtime_bus().subscribe_attempt();
            tokio::spawn(drive(
                pool,
                subscription,
                attempt_id,
                reference,
                initial_status,
                initial_substatus,
                POLL_INTERVAL,
                sender,
            ));
            return StatusStream { receiver };
        }
    }

    open(
        pool,
        attempt_id,
        reference,
        initial_status,
        initial_substatus,
    )
}

/// Start the stream task and return the response body.
///
/// `initial_status`/`initial_substatus` were read by the handler before the headers were flushed,
/// so the first frame is queued synchronously. `reference` never changes and is not re-read.
pub(super) fn open(
    pool: PgPool,
    attempt_id: Uuid,
    reference: String,
    initial_status: String,
    initial_substatus: Option<String>,
) -> StatusStream {
    open_with(
        pool,
        attempt_id,
        reference,
        initial_status,
        initial_substatus,
        POLL_INTERVAL,
    )
}

/// Test seam: the same stream with a caller-chosen poll cadence (production always calls
/// [`POLL_INTERVAL`]).
pub(super) fn open_with(
    pool: PgPool,
    attempt_id: Uuid,
    reference: String,
    initial_status: String,
    initial_substatus: Option<String>,
    poll_interval: Duration,
) -> StatusStream {
    open_with_bus(
        crate::state::realtime_bus(),
        pool,
        attempt_id,
        reference,
        initial_status,
        initial_substatus,
        poll_interval,
    )
}

fn open_with_bus<S: StatusSource>(
    bus: &RealtimeBus,
    source: S,
    attempt_id: Uuid,
    reference: String,
    initial_status: String,
    initial_substatus: Option<String>,
    poll_interval: Duration,
) -> StatusStream {
    let (sender, receiver) = mpsc::channel(STREAM_BUFFER);
    if is_terminal(&initial_status) {
        let _ = sender.try_send(record_sse_frame(
            attempt_id,
            &reference,
            &initial_status,
            initial_substatus.as_deref(),
        ));
        evict_sse_ring(attempt_id);
        return StatusStream { receiver };
    }
    // Subscribe before the task starts: no transition can slip between the state read and the
    // listener being registered.
    let subscription = bus.subscribe_attempt();
    tokio::spawn(drive(
        source,
        subscription,
        attempt_id,
        reference,
        initial_status,
        initial_substatus,
        poll_interval,
        sender,
    ));
    StatusStream { receiver }
}

#[allow(clippy::too_many_arguments)]
async fn drive<S: StatusSource>(
    source: S,
    subscription: RealtimeSubscription<RealtimeAttemptEvent>,
    attempt_id: Uuid,
    reference: String,
    initial_status: String,
    initial_substatus: Option<String>,
    poll_interval: Duration,
    sender: mpsc::Sender<Bytes>,
) {
    let attempt_key = attempt_id.to_string();
    if sender
        .send(record_sse_frame(
            attempt_id,
            &reference,
            &initial_status,
            initial_substatus.as_deref(),
        ))
        .await
        .is_err()
    {
        return;
    }
    if is_terminal(&initial_status) {
        evict_sse_ring(attempt_id);
        return;
    }
    let deadline = Instant::now() + STREAM_DEADLINE;
    let mut last_status = initial_status;
    let mut next_poll = Instant::now();
    // `None` once the dispatcher is gone; polling continues until the deadline/terminal status.
    let mut subscription = Some(subscription);

    loop {
        if sender.is_closed() || Instant::now() >= deadline {
            break;
        }
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => break,
            event = recv_event(&mut subscription), if subscription.is_some() => {
                let Some(event) = event else {
                    subscription = None;
                    continue;
                };
                if event.transition.attempt_id != attempt_key || event.transition.status == last_status {
                    continue;
                }
                last_status = event.transition.status.clone();
                let frame = record_sse_frame(
                    attempt_id,
                    &reference,
                    &event.transition.status,
                    event.transition.substatus.as_deref(),
                );
                if sender.send(frame).await.is_err() {
                    evict_sse_ring(attempt_id);
                    break;
                }
                if is_terminal(&event.transition.status) {
                    evict_sse_ring(attempt_id);
                    break;
                }
            }
            _ = tokio::time::sleep_until(next_poll) => {
                next_poll = Instant::now() + poll_interval;
                let Some(snapshot) = source.status(attempt_id).await else {
                    break;
                };
                if snapshot.status == last_status {
                    continue;
                }
                last_status = snapshot.status.clone();
                let frame = record_sse_frame(
                    attempt_id,
                    &reference,
                    &snapshot.status,
                    snapshot.substatus.as_deref(),
                );
                if sender.send(frame).await.is_err() {
                    evict_sse_ring(attempt_id);
                    break;
                }
                if is_terminal(&snapshot.status) {
                    evict_sse_ring(attempt_id);
                    break;
                }
            }
        }
    }
}

/// Await the next realtime event, staying pending forever when the subscription is disabled.
async fn recv_event(
    subscription: &mut Option<RealtimeSubscription<RealtimeAttemptEvent>>,
) -> Option<RealtimeAttemptEvent> {
    match subscription.as_mut() {
        Some(subscription) => subscription.recv().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_redis::AttemptTransitionEvent;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    fn attempt_id() -> Uuid {
        Uuid::parse_str("018f0000-0000-7000-8000-000000000001").expect("uuid")
    }

    struct FakeSource {
        statuses: Mutex<VecDeque<Option<StatusSnapshot>>>,
    }

    impl FakeSource {
        fn new(statuses: &[(&str, Option<&str>)]) -> Arc<Self> {
            Arc::new(Self {
                statuses: Mutex::new(
                    statuses
                        .iter()
                        .map(|(status, substatus)| {
                            Some(StatusSnapshot {
                                status: (*status).to_owned(),
                                substatus: substatus.map(str::to_owned),
                            })
                        })
                        .collect(),
                ),
            })
        }

        /// Polls always answer `None`, closing the stream if the poll branch wins.
        fn silent() -> Arc<Self> {
            Arc::new(Self {
                statuses: Mutex::new(VecDeque::new()),
            })
        }
    }

    #[async_trait::async_trait]
    impl StatusSource for Arc<FakeSource> {
        async fn status(&self, _attempt_id: Uuid) -> Option<StatusSnapshot> {
            self.statuses.lock().unwrap().pop_front().flatten()
        }
    }

    async fn next_frame(stream: &mut StatusStream) -> Option<String> {
        tokio::time::timeout(Duration::from_secs(2), stream.receiver.recv())
            .await
            .ok()
            .flatten()
            .map(|frame| String::from_utf8_lossy(&frame).into_owned())
    }

    fn frame(status: &str, substatus: Option<&str>) -> String {
        String::from_utf8_lossy(&status_frame(attempt_id(), "PG-1", status, substatus)).into_owned()
    }

    fn strip_id(raw: &str) -> &str {
        if let Some((first, rest)) = raw.split_once('\n') {
            if first.starts_with("id: ") {
                return rest;
            }
        }
        raw
    }

    #[test]
    fn frame_matches_the_ts_shape_and_key_order() {
        let frame = status_frame(
            Uuid::parse_str("018f0000-0000-7000-8000-000000000001").expect("uuid"),
            "PG-123",
            "AWAITING_CUSTOMER",
            None,
        );
        let text = String::from_utf8_lossy(&frame);
        assert_eq!(
            text,
            "event: status\ndata: {\"attemptId\":\"018f0000-0000-7000-8000-000000000001\",\
             \"reference\":\"PG-123\",\"status\":\"AWAITING_CUSTOMER\",\"substatus\":null}\n\n"
        );
    }

    #[test]
    fn terminal_statuses_close_the_stream() {
        for status in [
            "SUCCEEDED",
            "FAILED",
            "EXPIRED",
            "CANCELLED",
            "BLOCKED",
            "REFUNDED",
        ] {
            assert!(is_terminal(status), "{status}");
        }
        for status in [
            "CREATED",
            "INITIATING",
            "AWAITING_CUSTOMER",
            "AUTHORIZING",
            "VERIFYING",
            "UNKNOWN",
            "PARTIALLY_REFUNDED",
            "DISPUTED",
        ] {
            assert!(!is_terminal(status), "{status}");
        }
    }

    #[tokio::test]
    async fn terminal_initial_status_emits_one_frame_and_closes() {
        let bus = RealtimeBus::local();
        let mut stream = open_with_bus(
            &bus,
            FakeSource::silent(),
            attempt_id(),
            "PG-1".to_owned(),
            "SUCCEEDED".to_owned(),
            None,
            Duration::from_secs(60),
        );
        let emitted = next_frame(&mut stream).await.expect("frame");
        assert!(
            emitted.starts_with("id: "),
            "expected SSE id prefix: {emitted}"
        );
        assert_eq!(strip_id(&emitted), frame("SUCCEEDED", None));
        assert!(next_frame(&mut stream).await.is_none());
    }

    #[tokio::test]
    async fn polling_fallback_emits_each_change_and_closes_on_terminal() {
        let bus = RealtimeBus::local();
        let source = FakeSource::new(&[
            ("AWAITING_CUSTOMER", None),
            ("AUTHORIZING", Some("OTP_SENT")),
            ("SUCCEEDED", None),
        ]);
        let mut stream = open_with_bus(
            &bus,
            source,
            attempt_id(),
            "PG-1".to_owned(),
            "CREATED".to_owned(),
            None,
            Duration::from_millis(5),
        );
        let f0 = next_frame(&mut stream).await.expect("initial");
        assert!(f0.starts_with("id: "));
        assert_eq!(strip_id(&f0), frame("CREATED", None));
        let f1 = next_frame(&mut stream).await.expect("poll 1");
        assert!(f1.starts_with("id: "));
        assert_eq!(strip_id(&f1), frame("AWAITING_CUSTOMER", None));
        let f2 = next_frame(&mut stream).await.expect("poll 2");
        assert!(f2.starts_with("id: "));
        assert_eq!(strip_id(&f2), frame("AUTHORIZING", Some("OTP_SENT")));
        let f3 = next_frame(&mut stream).await.expect("terminal");
        assert!(f3.starts_with("id: "));
        assert_eq!(strip_id(&f3), frame("SUCCEEDED", None));
        assert!(
            next_frame(&mut stream).await.is_none(),
            "stream stayed open"
        );
    }

    #[tokio::test]
    async fn realtime_transition_is_emitted_before_the_next_poll() {
        let bus = RealtimeBus::local();
        let mut stream = open_with_bus(
            &bus,
            FakeSource::silent(),
            attempt_id(),
            "PG-1".to_owned(),
            "CREATED".to_owned(),
            None,
            // A long poll interval: only the bus can produce the next frames.
            Duration::from_secs(60),
        );
        assert_eq!(
            strip_id(&next_frame(&mut stream).await.expect("initial")),
            frame("CREATED", None)
        );

        bus.publish_attempt_transition(AttemptTransitionEvent::new(
            attempt_id().to_string(),
            "AUTHORIZING",
            None,
        ))
        .await;
        assert_eq!(
            strip_id(&next_frame(&mut stream).await.expect("bus frame")),
            frame("AUTHORIZING", None)
        );

        bus.publish_attempt_transition(
            AttemptTransitionEvent::new(attempt_id().to_string(), "SUCCEEDED", None)
                .with_substatus(Some("CAPTURED")),
        )
        .await;
        assert_eq!(
            strip_id(&next_frame(&mut stream).await.expect("terminal bus frame")),
            frame("SUCCEEDED", Some("CAPTURED"))
        );
        assert!(
            next_frame(&mut stream).await.is_none(),
            "terminal did not close the stream"
        );
    }

    #[tokio::test]
    async fn another_attempts_transition_is_ignored() {
        let bus = RealtimeBus::local();
        let mut stream = open_with_bus(
            &bus,
            FakeSource::silent(),
            attempt_id(),
            "PG-1".to_owned(),
            "CREATED".to_owned(),
            None,
            Duration::from_secs(60),
        );
        assert_eq!(
            strip_id(&next_frame(&mut stream).await.expect("initial")),
            frame("CREATED", None)
        );
        bus.publish_attempt_transition(AttemptTransitionEvent::new(
            "018f0000-0000-7000-8000-000000000099",
            "SUCCEEDED",
            None,
        ))
        .await;
        // No frame for the other attempt. The silent source makes the poll branch close the
        // stream without emitting; that is a close, not a frame.
        let outcome =
            tokio::time::timeout(Duration::from_millis(150), stream.receiver.recv()).await;
        assert!(matches!(outcome, Ok(None)), "unexpected frame: {outcome:?}");
    }

    #[tokio::test]
    async fn a_closed_bus_keeps_the_poll_fallback_working() {
        let bus = RealtimeBus::local();
        bus.close().await;
        let source = FakeSource::new(&[("FAILED", None)]);
        let mut stream = open_with_bus(
            &bus,
            source,
            attempt_id(),
            "PG-1".to_owned(),
            "CREATED".to_owned(),
            None,
            Duration::from_millis(5),
        );
        assert_eq!(
            strip_id(&next_frame(&mut stream).await.expect("initial")),
            frame("CREATED", None)
        );
        assert_eq!(
            strip_id(&next_frame(&mut stream).await.expect("poll")),
            frame("FAILED", None)
        );
        assert!(next_frame(&mut stream).await.is_none());
    }

    #[test]
    fn every_recorded_frame_carries_a_monotonic_id_and_terminal_evicts_the_ring() {
        let id = Uuid::now_v7();
        let first = record_sse_frame(id, "PG-EVICT", "AWAITING_CUSTOMER", None);
        let second = record_sse_frame(id, "PG-EVICT", "AUTHORIZING", Some("OTP_SENT"));
        let first_text = String::from_utf8_lossy(&first);
        let second_text = String::from_utf8_lossy(&second);
        let first_id = first_text
            .lines()
            .find_map(|line| line.strip_prefix("id: "))
            .expect("first id");
        let second_id = second_text
            .lines()
            .find_map(|line| line.strip_prefix("id: "))
            .expect("second id");
        assert_eq!(first_id, "1");
        assert_eq!(second_id, "2");
        assert!(sse_rings().lock().contains_key(&id));
        evict_sse_ring(id);
        assert!(!sse_rings().lock().contains_key(&id));
        assert!(!sse_touched().lock().contains_key(&id));
    }

    #[tokio::test]
    async fn open_with_replay_replays_frames_since_last_event_id() {
        let id = Uuid::now_v7();
        let f1 = record_sse_frame(id, "PG-REPLAY", "CREATED", None);
        let first_text = String::from_utf8_lossy(&f1);
        let first_id = first_text
            .lines()
            .find_map(|line| line.strip_prefix("id: "))
            .expect("first event id")
            .to_owned();
        let _f2 = record_sse_frame(id, "PG-REPLAY", "AUTHORIZING", Some("OTP_SENT"));
        let _f3 = record_sse_frame(id, "PG-REPLAY", "SUCCEEDED", None);

        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://postgres:postgres@127.0.0.1:5432/unused")
            .expect("lazy pool");
        let mut stream = open_with_replay(
            pool,
            id,
            "PG-REPLAY".to_owned(),
            "SUCCEEDED".to_owned(),
            None,
            Some(&first_id),
        );

        let r2 = next_frame(&mut stream).await.expect("replayed frame 2");
        assert_eq!(
            strip_id(&r2),
            String::from_utf8_lossy(&status_frame(
                id,
                "PG-REPLAY",
                "AUTHORIZING",
                Some("OTP_SENT")
            ))
        );
        let r3 = next_frame(&mut stream).await.expect("replayed frame 3");
        assert_eq!(
            strip_id(&r3),
            String::from_utf8_lossy(&status_frame(id, "PG-REPLAY", "SUCCEEDED", None))
        );
        assert!(next_frame(&mut stream).await.is_none());
    }

    #[tokio::test]
    async fn open_with_replay_none_skips_ring_preallocation() {
        let id = Uuid::now_v7();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://postgres:postgres@127.0.0.1:5432/unused")
            .expect("lazy pool");
        let mut stream = open_with_replay(
            pool,
            id,
            "PG-NOREPLAY".to_owned(),
            "SUCCEEDED".to_owned(),
            None,
            None,
        );
        let f1 = next_frame(&mut stream).await.expect("terminal frame");
        assert_eq!(
            strip_id(&f1),
            String::from_utf8_lossy(&status_frame(id, "PG-NOREPLAY", "SUCCEEDED", None))
        );
        assert!(next_frame(&mut stream).await.is_none());
        assert!(!sse_rings().lock().contains_key(&id));
    }
}
