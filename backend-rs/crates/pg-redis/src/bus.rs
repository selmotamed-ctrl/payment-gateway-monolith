//! The Redis pub/sub transport behind the realtime fan-out.
//!
//! Port of `core-back/lib/realtimeBus.ts` on top of the `InvalidationBus` transport in
//! `core-back/lib/invalidationBus/index.ts`:
//!
//! - every message is the TS envelope
//!   `{"id","namespace":"payment-gateway","topic","payload","publishedAt"}` published on
//!   `<namespace>:invalidation:<topic>`;
//! - `publishAttemptTransition` publishes `attempt:transition` (the bare transition payload, what
//!   the TS engine publishes) **and** `realtime:attempt` (the same event plus `emittedAt`, what the
//!   TS bridge and `publishRealtimeAttempt` put on the wire). `publishPos` publishes
//!   `realtime:pos` with `emittedAt`;
//! - subscribers see the payload only (`RealtimeAttemptEvent` / `RealtimePosEvent`), exactly the
//!   TS `subscribeRealtimeAttempt` / `subscribeRealtimePos` listener signatures;
//! - a foreign namespace and an already-seen envelope id are dropped (2048-entry de-duplicator),
//!   so a node that publishes an event does not deliver its own Redis echo twice;
//! - fan-out is best-effort: a slow consumer loses frames on its bounded channel and the SSE
//!   handler keeps its database-poll fallback. Nothing here is allowed to block a request or a
//!   payment transition.
//!
//! Transport design (Rust side):
//!
//! - one `ConnectionManager` for `PUBLISH` (shared with the session-revocation path in
//!   `core-rs`), so a publish is a single multiplexed command with a one-second timeout;
//! - one RESP3 `ConnectionManager` for the subscription, with a bounded push channel and a
//!   supervisor task that reconnects with capped exponential backoff. The connection manager's
//!   push sender is the only way to read pub/sub messages without an extra futures dependency;
//! - exactly one subscription task per process, one bounded channel per open stream. There is no
//!   unbounded queue and no task per topic.
//!
//! When `REDIS_URL` is absent the bus is **local-only**: local publishes still reach local
//! subscribers, so an SSE stream on the same node stays realtime and the database poll only covers
//! the cross-node gap. This matches the TS `emitLocal` behaviour of a bus without a transport, and
//! is why a Redis outage never fails a stream. A `PUBLISH` connection whose first attempt fails is
//! repaired by the subscription supervisor as soon as Redis answers again, so a node that booted
//! during an outage does not stay silent for its lifetime.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::{PushInfo, PushKind};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use crate::invalidation::{parse_envelope, InvalidationEnvelope, LruDedupe};
use crate::realtime::{
    AttemptTransitionEvent, RealtimeAttemptEvent, RealtimePosEvent, ATTEMPT_TRANSITION_TOPIC,
    REALTIME_ATTEMPT_TOPIC, REALTIME_POS_TOPIC,
};
use crate::timestamp::iso_now;

/// Pattern the single subscription task listens on: every bus topic of this namespace.
pub const SUBSCRIPTION_PATTERN: &str = "payment-gateway:invalidation:*";

/// Frames buffered for one SSE stream before the slow consumer starts losing them.
pub const DEFAULT_SUBSCRIBER_CAPACITY: usize = 64;

/// Push frames buffered between the RESP3 connection and the dispatcher.
pub const PUSH_BUFFER_CAPACITY: usize = 256;

/// First reconnect delay; doubled up to [`RECONNECT_MAX`].
pub const RECONNECT_BASE: Duration = Duration::from_millis(250);
/// Cap of the reconnect backoff (the TS redis client also retries forever, with a cap).
pub const RECONNECT_MAX: Duration = Duration::from_secs(30);
/// `PUBLISH` timeout; a stalled Redis must not hold a request or a transition.
pub const PUBLISH_TIMEOUT: Duration = Duration::from_secs(1);
/// Initial Redis connection timeout (the TS client uses the same order of magnitude).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

const STATUS_LOCAL_ONLY: u8 = 0;
const STATUS_CONNECTED: u8 = 1;
const STATUS_RECONNECTING: u8 = 2;
const STATUS_CLOSED: u8 = 3;

/// Transport state reported by [`RealtimeBus::status`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusStatus {
    /// No Redis endpoint (or no publisher): local delivery only.
    LocalOnly,
    /// The RESP3 subscription is established.
    Connected,
    /// The subscription is down and the supervisor is backing off.
    Reconnecting,
    /// [`RealtimeBus::close`] was called.
    Closed,
}

impl BusStatus {
    fn from_code(code: u8) -> Self {
        match code {
            STATUS_CONNECTED => Self::Connected,
            STATUS_RECONNECTING => Self::Reconnecting,
            STATUS_CLOSED => Self::Closed,
            _ => Self::LocalOnly,
        }
    }
}

struct AttemptEntry {
    id: u64,
    tx: mpsc::Sender<RealtimeAttemptEvent>,
}

struct PosEntry {
    id: u64,
    tx: mpsc::Sender<RealtimePosEvent>,
}

struct Inner {
    /// `PUBLISH` connection. A `Mutex` so the subscription supervisor can install one after a
    /// failed initial connect (a transient outage at boot must not silence this node forever).
    publisher: Mutex<Option<ConnectionManager>>,
    attempts: Mutex<Vec<AttemptEntry>>,
    pos: Mutex<Vec<PosEntry>>,
    dedupe: Mutex<LruDedupe>,
    status: AtomicU8,
    delivered: AtomicU64,
    dropped: AtomicU64,
    publish_failures: AtomicU64,
    next_subscription: AtomicU64,
    shutdown: watch::Sender<bool>,
    closed: tokio::sync::Notify,
    task: Mutex<Option<JoinHandle<()>>>,
}

/// A cloneable handle to the process realtime bus.
#[derive(Clone)]
pub struct RealtimeBus {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for RealtimeBus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RealtimeBus")
            .field("status", &self.status())
            .field("delivered", &self.delivered())
            .field("dropped", &self.dropped())
            .finish()
    }
}

impl Default for RealtimeBus {
    fn default() -> Self {
        Self::local()
    }
}

impl RealtimeBus {
    /// A bus without Redis: local publish/subscribe only.
    #[must_use]
    pub fn local() -> Self {
        Self::with_publisher(None, None)
    }

    /// Connect a publisher and start the subscription supervisor.
    ///
    /// A connection failure is not an error: the bus stays usable (local-only) and the supervisor
    /// keeps retrying with capped backoff.
    pub async fn connect(url: Option<&str>) -> Self {
        Self::connect_with_tls(url, None).await
    }

    /// Connect a publisher and start the subscription supervisor with optional TLS material.
    pub async fn connect_with_tls(url: Option<&str>, tls: Option<&crate::RedisTlsConfig>) -> Self {
        let url = url.map(str::trim).filter(|value| !value.is_empty());
        let publisher = match url {
            Some(url) => connect_publisher(url, tls).await,
            None => None,
        };
        Self::with_publisher_and_tls(url, publisher, tls.cloned())
    }

    /// Build the bus from an already-connected publisher (the core reuses its revocation manager)
    /// and start the RESP3 subscription supervisor for `url`.
    ///
    /// Must be called inside a Tokio runtime for the supervisor to start; outside one the bus is
    /// local-only and the reason is logged at debug level.
    #[must_use]
    pub fn with_publisher(url: Option<&str>, publisher: Option<ConnectionManager>) -> Self {
        Self::with_publisher_and_tls(url, publisher, None)
    }

    /// Build the bus from an already-connected publisher and optional TLS configuration.
    #[must_use]
    pub fn with_publisher_and_tls(
        url: Option<&str>,
        publisher: Option<ConnectionManager>,
        tls: Option<crate::RedisTlsConfig>,
    ) -> Self {
        let url = url.map(str::trim).filter(|value| !value.is_empty());
        let (shutdown, _receiver) = watch::channel(false);
        let inner = Arc::new(Inner {
            publisher: Mutex::new(publisher),
            attempts: Mutex::new(Vec::new()),
            pos: Mutex::new(Vec::new()),
            dedupe: Mutex::new(LruDedupe::default()),
            status: AtomicU8::new(if url.is_some() {
                STATUS_RECONNECTING
            } else {
                STATUS_LOCAL_ONLY
            }),
            delivered: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            publish_failures: AtomicU64::new(0),
            next_subscription: AtomicU64::new(1),
            shutdown,
            closed: tokio::sync::Notify::new(),
            task: Mutex::new(None),
        });

        if let Some(url) = url {
            match tokio::runtime::Handle::try_current() {
                Ok(handle) => {
                    let weak = Arc::downgrade(&inner);
                    let url = url.to_owned();
                    let task = handle.spawn(async move { supervisor(weak, url, tls).await });
                    *lock(&inner.task) = Some(task);
                }
                Err(_) => {
                    debug!("realtime bus created outside a Tokio runtime; local-only");
                    inner.status.store(STATUS_LOCAL_ONLY, Ordering::Relaxed);
                }
            }
        }

        Self { inner }
    }

    /// Publish a payload on a topic. Best-effort: the local fan-out always happens and a Redis
    /// failure only increments [`Self::publish_failures`].
    pub async fn publish<T: serde::Serialize>(&self, topic: &str, payload: T) {
        let Ok(payload) = serde_json::to_value(payload) else {
            return;
        };
        self.publish_envelope(InvalidationEnvelope::new(topic, payload), true)
            .await;
    }

    /// Publish one attempt transition on both TS channels.
    ///
    /// `attempt:transition` carries the bare engine event (exactly what
    /// `DynamicRailEngine` publishes); `realtime:attempt` carries the same event plus `emittedAt`
    /// (exactly what `publishRealtimeAttempt`/the invalidation-bus bridge puts on the wire). Local
    /// subscribers are served once, from the realtime envelope.
    pub async fn publish_attempt_transition(&self, event: AttemptTransitionEvent) {
        if let Some(envelope) = attempt_transition_envelope(&event) {
            self.publish_envelope(envelope, false).await;
        }
        let realtime = RealtimeAttemptEvent::now(event);
        if let Ok(payload) = serde_json::to_value(&realtime) {
            self.publish_envelope(
                InvalidationEnvelope::new(REALTIME_ATTEMPT_TOPIC, payload),
                true,
            )
            .await;
        }
    }

    /// Publish a POS event (the payload already carries `emittedAt`).
    pub async fn publish_pos(&self, event: RealtimePosEvent) {
        if let Ok(payload) = serde_json::to_value(&event) {
            self.publish_envelope(InvalidationEnvelope::new(REALTIME_POS_TOPIC, payload), true)
                .await;
        }
    }

    /// Subscribe to attempt transitions. The channel is bounded; a stream that falls behind loses
    /// frames and the SSE handler's database poll catches it up.
    #[must_use]
    pub fn subscribe_attempt(&self) -> RealtimeSubscription<RealtimeAttemptEvent> {
        self.subscribe_attempt_with_capacity(DEFAULT_SUBSCRIBER_CAPACITY)
    }

    /// [`Self::subscribe_attempt`] with an explicit bound (tests, tiny POS streams).
    #[must_use]
    pub fn subscribe_attempt_with_capacity(
        &self,
        capacity: usize,
    ) -> RealtimeSubscription<RealtimeAttemptEvent> {
        let (tx, rx) = mpsc::channel(capacity.max(1));
        let id = self.inner.next_subscription.fetch_add(1, Ordering::Relaxed);
        lock(&self.inner.attempts).push(AttemptEntry { id, tx });
        RealtimeSubscription {
            bus: Arc::clone(&self.inner),
            id,
            kind: SubscriptionKind::Attempt,
            receiver: rx,
        }
    }

    /// Subscribe to POS events.
    #[must_use]
    pub fn subscribe_pos(&self) -> RealtimeSubscription<RealtimePosEvent> {
        self.subscribe_pos_with_capacity(DEFAULT_SUBSCRIBER_CAPACITY)
    }

    /// [`Self::subscribe_pos`] with an explicit bound.
    #[must_use]
    pub fn subscribe_pos_with_capacity(
        &self,
        capacity: usize,
    ) -> RealtimeSubscription<RealtimePosEvent> {
        let (tx, rx) = mpsc::channel(capacity.max(1));
        let id = self.inner.next_subscription.fetch_add(1, Ordering::Relaxed);
        lock(&self.inner.pos).push(PosEntry { id, tx });
        RealtimeSubscription {
            bus: Arc::clone(&self.inner),
            id,
            kind: SubscriptionKind::Pos,
            receiver: rx,
        }
    }

    #[must_use]
    pub fn status(&self) -> BusStatus {
        BusStatus::from_code(self.inner.status.load(Ordering::Relaxed))
    }

    #[must_use]
    pub fn delivered(&self) -> u64 {
        self.inner.delivered.load(Ordering::Relaxed)
    }

    /// Frames dropped because a subscriber channel was full.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.inner.dropped.load(Ordering::Relaxed)
    }

    /// `PUBLISH`/connection failures (best-effort, the poll fallback covers them).
    #[must_use]
    pub fn publish_failures(&self) -> u64 {
        self.inner.publish_failures.load(Ordering::Relaxed)
    }

    /// Resolves once [`Self::close`] has been called (and immediately when it already was).
    pub async fn closed(&self) {
        let notified = self.inner.closed.notified();
        if self.status() == BusStatus::Closed {
            return;
        }
        notified.await;
    }

    /// Stop the subscription supervisor. Open streams observe no further realtime events and keep
    /// polling until their own deadline.
    pub async fn close(&self) {
        self.inner.status.store(STATUS_CLOSED, Ordering::Relaxed);
        let _ = self.inner.shutdown.send(true);
        self.inner.closed.notify_waiters();
        let task = lock(&self.inner.task).take();
        if let Some(task) = task {
            let _ = tokio::time::timeout(Duration::from_secs(1), task).await;
        }
    }

    async fn publish_envelope(&self, envelope: InvalidationEnvelope<Value>, deliver_local: bool) {
        if self.status() == BusStatus::Closed {
            return;
        }
        let Ok(channel) = envelope.channel() else {
            return;
        };
        let Ok(body) = serde_json::to_string(&envelope) else {
            return;
        };
        // Remember our own id before the Redis round-trip: the echo is then dropped on receipt
        // instead of being delivered to local subscribers a second time (TS `remember` +
        // `emitLocal` order).
        lock(&self.inner.dedupe).remember(&envelope.id);
        if deliver_local {
            deliver(
                &self.inner,
                &envelope.topic,
                &envelope.payload,
                &envelope.published_at,
            );
        }
        let Some(mut connection) = lock(&self.inner.publisher).clone() else {
            return;
        };
        let result = tokio::time::timeout(
            PUBLISH_TIMEOUT,
            redis::cmd("PUBLISH")
                .arg(&channel)
                .arg(&body)
                .query_async::<i64>(&mut connection),
        )
        .await;
        match result {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => {
                self.inner.publish_failures.fetch_add(1, Ordering::Relaxed);
                debug!(error = %error, "realtime publish failed; poll fallback remains");
            }
            Err(_) => {
                self.inner.publish_failures.fetch_add(1, Ordering::Relaxed);
                debug!("realtime publish timed out; poll fallback remains");
            }
        }
    }
}

enum SubscriptionKind {
    Attempt,
    Pos,
}

/// A bounded stream of realtime events; dropping it unregisters the local subscriber.
pub struct RealtimeSubscription<T> {
    bus: Arc<Inner>,
    id: u64,
    kind: SubscriptionKind,
    receiver: mpsc::Receiver<T>,
}

impl<T> RealtimeSubscription<T> {
    /// Next event, or `None` once the bus dispatcher is gone (the SSE poll fallback takes over).
    pub async fn recv(&mut self) -> Option<T> {
        self.receiver.recv().await
    }

    /// Non-blocking receive (tests, opportunistic drains).
    pub fn try_recv(&mut self) -> Option<T> {
        self.receiver.try_recv().ok()
    }

    /// Poll the channel from an SSE stream implementation.
    pub fn poll_recv(
        &mut self,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<T>> {
        self.receiver.poll_recv(context)
    }
}

impl<T> Unpin for RealtimeSubscription<T> {}

impl<T> Drop for RealtimeSubscription<T> {
    fn drop(&mut self) {
        match self.kind {
            SubscriptionKind::Attempt => {
                lock(&self.bus.attempts).retain(|entry| entry.id != self.id);
            }
            SubscriptionKind::Pos => {
                lock(&self.bus.pos).retain(|entry| entry.id != self.id);
            }
        }
    }
}

/// The exact `attempt:transition` envelope the TS engine publishes.
#[must_use]
pub fn attempt_transition_envelope(
    event: &AttemptTransitionEvent,
) -> Option<InvalidationEnvelope<Value>> {
    // `InvalidationEnvelope::new` stamps `publishedAt`; nothing else is added (the TS engine
    // publishes the bare transition on this topic).
    let payload = serde_json::to_value(event).ok()?;
    Some(InvalidationEnvelope::new(ATTEMPT_TRANSITION_TOPIC, payload))
}

/// `RealtimeAttemptEvent` from a wire payload. A payload published by the TS
/// `attempt:transition` bridge has no `emittedAt`; `publishedAt` then stands in, so Rust and TS
/// consumers always see a timestamp.
#[must_use]
pub fn attempt_event_from_payload(
    payload: &Value,
    published_at: &str,
) -> Option<RealtimeAttemptEvent> {
    #[derive(Deserialize)]
    struct Wire {
        #[serde(rename = "attemptId")]
        attempt_id: String,
        status: String,
        #[serde(default)]
        substatus: Option<String>,
        #[serde(rename = "merchantId", default)]
        merchant_id: Option<String>,
        #[serde(rename = "emittedAt", default)]
        emitted_at: Option<String>,
    }

    let wire: Wire = serde_json::from_value(payload.clone()).ok()?;
    if wire.attempt_id.is_empty() || wire.status.is_empty() {
        return None;
    }
    let emitted_at = wire
        .emitted_at
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| timestamp_or_now(published_at));
    Some(RealtimeAttemptEvent::from_transition(
        AttemptTransitionEvent {
            attempt_id: wire.attempt_id,
            status: wire.status,
            substatus: wire.substatus,
            merchant_id: wire.merchant_id,
        },
        emitted_at,
    ))
}

/// `RealtimePosEvent` from a wire payload; a missing `emittedAt` falls back to `publishedAt`.
#[must_use]
pub fn pos_event_from_payload(payload: &Value, published_at: &str) -> Option<RealtimePosEvent> {
    #[derive(Deserialize)]
    struct Wire {
        #[serde(rename = "merchantId")]
        merchant_id: String,
        #[serde(rename = "applicationId", default)]
        application_id: Option<String>,
        #[serde(rename = "terminalId", default)]
        terminal_id: Option<String>,
        #[serde(rename = "screenCode", default)]
        screen_code: Option<String>,
        #[serde(rename = "linkId", default)]
        link_id: Option<String>,
        #[serde(rename = "linkKey", default)]
        link_key: Option<String>,
        #[serde(rename = "emittedAt", default)]
        emitted_at: Option<String>,
    }

    let wire: Wire = serde_json::from_value(payload.clone()).ok()?;
    if wire.merchant_id.is_empty() {
        return None;
    }
    Some(RealtimePosEvent {
        merchant_id: wire.merchant_id,
        application_id: wire.application_id,
        terminal_id: wire.terminal_id,
        screen_code: wire.screen_code,
        link_id: wire.link_id,
        link_key: wire.link_key,
        emitted_at: wire
            .emitted_at
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| timestamp_or_now(published_at)),
    })
}

/// Next reconnect delay: double, capped at [`RECONNECT_MAX`].
#[must_use]
pub fn next_backoff(current: Duration) -> Duration {
    current.saturating_mul(2).min(RECONNECT_MAX)
}

/// The subscriber URL with RESP3 enabled (the push-sender transport requires it).
#[must_use]
pub fn resp3_url(url: &str) -> String {
    let rewritten = url.replace("protocol=resp2", "protocol=resp3");
    if rewritten.contains("protocol=resp3") {
        rewritten
    } else if rewritten.contains('?') {
        format!("{rewritten}&protocol=resp3")
    } else {
        format!("{rewritten}?protocol=resp3")
    }
}

/// A log-safe endpoint (`host:port`), never credentials or the query string.
#[must_use]
pub fn redacted_endpoint(url: &str) -> String {
    let authority = url.split('@').next_back().unwrap_or(url);
    let authority = authority.split('?').next().unwrap_or(authority);
    let authority = authority
        .strip_prefix("redis://")
        .or_else(|| authority.strip_prefix("rediss://"))
        .or_else(|| authority.strip_prefix("unix://"))
        .unwrap_or(authority);
    if authority.is_empty() {
        "redis".to_owned()
    } else {
        authority.to_owned()
    }
}

fn timestamp_or_now(published_at: &str) -> String {
    let trimmed = published_at.trim();
    if trimmed.is_empty() {
        iso_now()
    } else {
        trimmed.to_owned()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn deliver(inner: &Inner, topic: &str, payload: &Value, published_at: &str) {
    match topic {
        REALTIME_ATTEMPT_TOPIC => {
            if let Some(event) = attempt_event_from_payload(payload, published_at) {
                fan_out_attempt(inner, event);
            }
        }
        REALTIME_POS_TOPIC => {
            if let Some(event) = pos_event_from_payload(payload, published_at) {
                fan_out_pos(inner, event);
            }
        }
        // `attempt:transition` is published for TS parity but is not bridged again on receive:
        // the publisher (this bus or the TS invalidation bus) also publishes `realtime:attempt`,
        // and bridging both would hand every stream the same transition twice.
        _ => {}
    }
}

fn fan_out_attempt(inner: &Inner, event: RealtimeAttemptEvent) {
    let mut delivered = 0u64;
    let mut dropped = 0u64;
    lock(&inner.attempts).retain(|entry| match entry.tx.try_send(event.clone()) {
        Ok(()) => {
            delivered += 1;
            true
        }
        Err(mpsc::error::TrySendError::Full(_)) => {
            dropped += 1;
            true
        }
        Err(mpsc::error::TrySendError::Closed(_)) => false,
    });
    inner.delivered.fetch_add(delivered, Ordering::Relaxed);
    inner.dropped.fetch_add(dropped, Ordering::Relaxed);
}

fn fan_out_pos(inner: &Inner, event: RealtimePosEvent) {
    let mut delivered = 0u64;
    let mut dropped = 0u64;
    lock(&inner.pos).retain(|entry| match entry.tx.try_send(event.clone()) {
        Ok(()) => {
            delivered += 1;
            true
        }
        Err(mpsc::error::TrySendError::Full(_)) => {
            dropped += 1;
            true
        }
        Err(mpsc::error::TrySendError::Closed(_)) => false,
    });
    inner.delivered.fetch_add(delivered, Ordering::Relaxed);
    inner.dropped.fetch_add(dropped, Ordering::Relaxed);
}

async fn connect_publisher(
    url: &str,
    tls: Option<&crate::RedisTlsConfig>,
) -> Option<ConnectionManager> {
    let client = match crate::build_redis_client(url, tls) {
        Ok(client) => client,
        Err(error) => {
            warn!(error = %error, endpoint = %redacted_endpoint(url), "realtime publisher URL/TLS is invalid; local-only");
            return None;
        }
    };
    match tokio::time::timeout(CONNECT_TIMEOUT, client.get_connection_manager()).await {
        Ok(Ok(manager)) => Some(manager),
        Ok(Err(error)) => {
            warn!(error = %error, endpoint = %redacted_endpoint(url), "realtime publisher unavailable; local-only until Redis returns");
            None
        }
        Err(_) => {
            warn!(endpoint = %redacted_endpoint(url), "realtime publisher connect timed out; local-only");
            None
        }
    }
}

async fn supervisor(inner: Weak<Inner>, url: String, tls: Option<crate::RedisTlsConfig>) {
    let mut backoff = RECONNECT_BASE;
    loop {
        let Some(bus) = inner.upgrade() else {
            return;
        };
        if bus.status.load(Ordering::Relaxed) == STATUS_CLOSED {
            return;
        }
        let mut shutdown = bus.shutdown.subscribe();
        let outcome = run_subscriber(&bus, &url, tls.as_ref(), &mut shutdown).await;
        match outcome {
            SubscriberOutcome::Shutdown => return,
            SubscriberOutcome::Disconnected { was_connected } => {
                bus.status.store(STATUS_RECONNECTING, Ordering::Relaxed);
                if was_connected {
                    backoff = RECONNECT_BASE;
                }
                warn!(
                    endpoint = %redacted_endpoint(&url),
                    retry_in_ms = backoff.as_millis(),
                    "realtime subscription lost; reconnecting"
                );
            }
        }
        drop(bus);

        if wait_backoff(&inner, backoff).await {
            return;
        }
        backoff = next_backoff(backoff);
    }
}

/// Wait for the backoff, returning `true` when shutdown was requested.
async fn wait_backoff(inner: &Weak<Inner>, backoff: Duration) -> bool {
    let Some(bus) = inner.upgrade() else {
        return true;
    };
    if bus.status.load(Ordering::Relaxed) == STATUS_CLOSED {
        return true;
    }
    let mut shutdown = bus.shutdown.subscribe();
    tokio::select! {
        _ = tokio::time::sleep(backoff) => false,
        _ = shutdown_requested(&mut shutdown) => true,
    }
}

async fn shutdown_requested(shutdown: &mut watch::Receiver<bool>) -> bool {
    if *shutdown.borrow() {
        return true;
    }
    let _ = shutdown.changed().await;
    *shutdown.borrow()
}

enum SubscriberOutcome {
    Shutdown,
    Disconnected { was_connected: bool },
}

async fn run_subscriber(
    bus: &Inner,
    url: &str,
    tls: Option<&crate::RedisTlsConfig>,
    shutdown: &mut watch::Receiver<bool>,
) -> SubscriberOutcome {
    let client = match crate::build_redis_client(&resp3_url(url), tls) {
        Ok(client) => client,
        Err(error) => {
            warn!(error = %error, endpoint = %redacted_endpoint(url), "realtime subscriber URL/TLS is invalid");
            return SubscriberOutcome::Disconnected {
                was_connected: false,
            };
        }
    };

    // Bounded push buffer: a full buffer drops a frame on the Redis connection task rather than
    // growing without limit. The streams keep polling.
    let (push_tx, mut push_rx) = mpsc::channel::<PushInfo>(PUSH_BUFFER_CAPACITY);
    let config = ConnectionManagerConfig::new()
        .set_push_sender(move |info: PushInfo| push_tx.try_send(info).map_err(|_| ()))
        .set_automatic_resubscription()
        .set_connection_timeout(Some(CONNECT_TIMEOUT))
        .set_response_timeout(Some(CONNECT_TIMEOUT))
        .set_number_of_retries(2)
        .set_min_delay(Duration::from_millis(100))
        .set_max_delay(Duration::from_secs(2));
    let mut manager = match tokio::time::timeout(
        CONNECT_TIMEOUT * 2,
        client.get_connection_manager_with_config(config),
    )
    .await
    {
        Ok(Ok(manager)) => manager,
        Ok(Err(error)) => {
            debug!(error = %error, endpoint = %redacted_endpoint(url), "realtime subscriber connect failed");
            return SubscriberOutcome::Disconnected {
                was_connected: false,
            };
        }
        Err(_) => {
            debug!(endpoint = %redacted_endpoint(url), "realtime subscriber connect timed out");
            return SubscriberOutcome::Disconnected {
                was_connected: false,
            };
        }
    };

    if let Err(error) = manager.psubscribe(SUBSCRIPTION_PATTERN).await {
        debug!(error = %error, "realtime PSUBSCRIBE failed");
        return SubscriberOutcome::Disconnected {
            was_connected: false,
        };
    }
    // A failed connect at boot left the bus local-only for publishing. The subscription is the
    // only thing that retries, so install the `PUBLISH` connection here: after a transient
    // outage the node can emit realtime events again instead of staying silent for its lifetime.
    install_publisher_if_missing(bus, url, tls).await;
    bus.status.store(STATUS_CONNECTED, Ordering::Relaxed);
    info!(
        endpoint = %redacted_endpoint(url),
        pattern = SUBSCRIPTION_PATTERN,
        "realtime bus subscribed"
    );

    loop {
        tokio::select! {
            _ = shutdown_requested(shutdown) => return SubscriberOutcome::Shutdown,
            info = push_rx.recv() => {
                let Some(info) = info else {
                    return SubscriberOutcome::Disconnected { was_connected: true };
                };
                if info.kind == PushKind::Disconnection {
                    return SubscriberOutcome::Disconnected { was_connected: true };
                }
                let Some(message) = redis::Msg::from_push_info(info) else {
                    continue;
                };
                let Ok(payload) = message.get_payload::<String>() else {
                    continue;
                };
                receive_on(bus, &payload);
            }
        }
    }
}

/// Install a `PUBLISH` connection when the initial one could not be created.
///
/// The supervisor is the only component that retries, so it also repairs the publisher. The lock
/// is released before awaiting the connect (the future must stay `Send`).
async fn install_publisher_if_missing(bus: &Inner, url: &str, tls: Option<&crate::RedisTlsConfig>) {
    let missing = lock(&bus.publisher).is_none();
    if !missing {
        return;
    }
    if let Some(manager) = connect_publisher(url, tls).await {
        let mut slot = lock(&bus.publisher);
        if slot.is_none() {
            *slot = Some(manager);
            drop(slot);
            info!(
                endpoint = %redacted_endpoint(url),
                "realtime publisher reconnected"
            );
        }
    }
}

fn receive_on(bus: &Inner, raw: &str) {
    let Some(envelope) = parse_envelope::<Value>(raw) else {
        return;
    };
    if !envelope.belongs_to_namespace() {
        return;
    }
    if !lock(&bus.dedupe).accept(&envelope.id) {
        return;
    }
    deliver(
        bus,
        &envelope.topic,
        &envelope.payload,
        &envelope.published_at,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invalidation::NAMESPACE;
    use crate::keys::INVALIDATION_CHANNEL_PREFIX;
    use serde_json::json;
    use std::time::Instant;

    const TEST_REDIS_URL: &str = "redis://127.0.0.1:56379";

    /// One live-Redis test at a time: every test bus shares the real channels, so parallel tests
    /// would observe each other's publishes.
    static LIVE_REDIS_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn attempt_event() -> AttemptTransitionEvent {
        AttemptTransitionEvent::new(
            "018f0000-0000-7000-8000-000000000001",
            "SUCCEEDED",
            Some("m-1"),
        )
        .with_substatus(Some("CAPTURED"))
    }

    /// A unique event for the process-shared live channels (nextest may run binaries in parallel).
    fn live_attempt_event() -> AttemptTransitionEvent {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        AttemptTransitionEvent::new(
            format!("live-{}-{nanos}", std::process::id()),
            "SUCCEEDED",
            Some("m-1"),
        )
        .with_substatus(Some("CAPTURED"))
    }

    /// Receives until the event belongs to this process, ignoring other live test binaries.
    async fn recv_attempt(
        subscription: &mut RealtimeSubscription<RealtimeAttemptEvent>,
        attempt_id: &str,
    ) -> Option<RealtimeAttemptEvent> {
        while let Some(event) = subscription.recv().await {
            if event.transition.attempt_id == attempt_id {
                return Some(event);
            }
        }
        None
    }

    #[test]
    fn channels_and_envelopes_match_the_typescript_wire_format() {
        let envelope = attempt_transition_envelope(&attempt_event()).expect("envelope");
        assert_eq!(envelope.topic, ATTEMPT_TRANSITION_TOPIC);
        assert_eq!(envelope.namespace, NAMESPACE);
        assert_eq!(
            envelope.channel().expect("channel"),
            format!("{INVALIDATION_CHANNEL_PREFIX}attempt:transition")
        );
        let value = serde_json::to_value(&envelope).expect("serialises");
        assert_eq!(value["namespace"], "payment-gateway");
        assert_eq!(value["topic"], "attempt:transition");
        assert_eq!(
            value["payload"]["attemptId"],
            "018f0000-0000-7000-8000-000000000001"
        );
        assert_eq!(value["payload"]["status"], "SUCCEEDED");
        assert_eq!(value["payload"]["substatus"], "CAPTURED");
        assert_eq!(value["payload"]["merchantId"], "m-1");
        assert!(value["payload"].get("emittedAt").is_none());
        assert!(value["publishedAt"].as_str().is_some());
        assert!(value["id"].as_str().is_some());
    }

    #[test]
    fn realtime_payload_carries_emitted_at_and_the_realtime_channel() {
        let event =
            RealtimeAttemptEvent::from_transition(attempt_event(), "2026-11-29T09:00:00.000Z");
        let envelope = InvalidationEnvelope::new(
            REALTIME_ATTEMPT_TOPIC,
            serde_json::to_value(&event).expect("value"),
        );
        assert_eq!(
            envelope.channel().expect("channel"),
            "payment-gateway:invalidation:realtime:attempt"
        );
        let value = serde_json::to_value(&envelope).expect("serialises");
        assert_eq!(value["payload"]["emittedAt"], "2026-11-29T09:00:00.000Z");
        assert_eq!(value["topic"], "realtime:attempt");
    }

    #[test]
    fn pos_payload_matches_the_typescript_interface() {
        let event = RealtimePosEvent {
            terminal_id: Some("t-1".to_owned()),
            screen_code: Some("SCREEN-1".to_owned()),
            link_id: Some("l-1".to_owned()),
            link_key: Some("pl_1".to_owned()),
            ..RealtimePosEvent::new("m-1")
        };
        let value = serde_json::to_value(&event).expect("serialises");
        for key in [
            "merchantId",
            "terminalId",
            "screenCode",
            "linkId",
            "linkKey",
            "emittedAt",
        ] {
            assert!(value.get(key).is_some(), "missing {key}");
        }
        assert!(value.get("applicationId").is_none());
        let envelope = InvalidationEnvelope::new(REALTIME_POS_TOPIC, value);
        assert_eq!(
            envelope.channel().expect("channel"),
            "payment-gateway:invalidation:realtime:pos"
        );
    }

    #[test]
    fn a_typescript_transition_without_emitted_at_uses_published_at() {
        let payload = json!({
            "attemptId": "a-1",
            "status": "FAILED",
            "substatus": null,
            "merchantId": "m-1"
        });
        let event =
            attempt_event_from_payload(&payload, "2026-11-29T10:00:00.000Z").expect("parses");
        assert_eq!(event.emitted_at, "2026-11-29T10:00:00.000Z");
        assert_eq!(event.transition.attempt_id, "a-1");
        assert!(attempt_event_from_payload(&json!({}), "x").is_none());
        assert!(attempt_event_from_payload(&json!({"attemptId": "a"}), "x").is_none());
    }

    #[test]
    fn foreign_namespace_and_duplicate_ids_are_dropped() {
        let bus = RealtimeBus::local();
        let mut subscription = bus.subscribe_attempt();
        let foreign = json!({
            "id": "foreign-1",
            "namespace": "another-service",
            "topic": "realtime:attempt",
            "payload": {"attemptId": "a-1", "status": "SUCCEEDED"},
            "publishedAt": "2026-11-29T10:00:00.000Z"
        })
        .to_string();
        receive_on(&bus.inner, &foreign);
        assert!(subscription.try_recv().is_none());

        let own = json!({
            "id": "id-1",
            "namespace": "payment-gateway",
            "topic": "realtime:attempt",
            "payload": {"attemptId": "a-1", "status": "SUCCEEDED"},
            "publishedAt": "2026-11-29T10:00:00.000Z"
        })
        .to_string();
        receive_on(&bus.inner, &own);
        let event = subscription.try_recv().expect("first delivery");
        assert_eq!(event.transition.attempt_id, "a-1");
        assert_eq!(event.emitted_at, "2026-11-29T10:00:00.000Z");
        receive_on(&bus.inner, &own);
        assert!(subscription.try_recv().is_none(), "duplicate id delivered");
    }

    #[tokio::test]
    async fn local_bus_delivers_without_redis() {
        let bus = RealtimeBus::local();
        assert_eq!(bus.status(), BusStatus::LocalOnly);
        let mut attempts = bus.subscribe_attempt();
        let mut pos = bus.subscribe_pos();
        bus.publish_attempt_transition(attempt_event()).await;
        bus.publish_pos(RealtimePosEvent::new("m-1")).await;

        let event = attempts.recv().await.expect("attempt event");
        assert_eq!(event.transition.status, "SUCCEEDED");
        assert!(event.emitted_at.contains('T'));
        let pos_event = pos.recv().await.expect("pos event");
        assert_eq!(pos_event.merchant_id, "m-1");
        assert!(!pos_event.emitted_at.is_empty());
        assert_eq!(bus.delivered(), 2);
    }

    #[tokio::test]
    async fn dropping_a_subscription_unregisters_it() {
        let bus = RealtimeBus::local();
        let subscription = bus.subscribe_attempt();
        assert_eq!(lock(&bus.inner.attempts).len(), 1);
        drop(subscription);
        assert!(lock(&bus.inner.attempts).is_empty());
    }

    #[tokio::test]
    async fn a_full_subscriber_channel_drops_frames_instead_of_blocking() {
        let bus = RealtimeBus::local();
        let _slow = bus.subscribe_attempt_with_capacity(1);
        for status in ["CREATED", "AUTHORIZING", "SUCCEEDED"] {
            let event = AttemptTransitionEvent::new("a-1", status, None);
            bus.publish_attempt_transition(event).await;
        }
        assert!(bus.dropped() >= 2, "dropped={}", bus.dropped());
        assert_eq!(bus.delivered(), 1);
    }

    #[tokio::test]
    async fn closed_bus_stops_publishing() {
        let bus = RealtimeBus::local();
        let mut subscription = bus.subscribe_attempt();
        bus.close().await;
        assert_eq!(bus.status(), BusStatus::Closed);
        bus.publish_attempt_transition(attempt_event()).await;
        assert!(subscription.try_recv().is_none());
        bus.closed().await; // resolves immediately
    }

    #[test]
    fn backoff_doubles_and_is_capped() {
        let mut delay = RECONNECT_BASE;
        let mut seen = Vec::new();
        for _ in 0..12 {
            seen.push(delay);
            delay = next_backoff(delay);
        }
        assert_eq!(seen[0], Duration::from_millis(250));
        assert_eq!(seen[1], Duration::from_millis(500));
        assert_eq!(*seen.last().expect("history"), RECONNECT_MAX);
        assert_eq!(next_backoff(RECONNECT_MAX), RECONNECT_MAX);
    }

    #[test]
    fn subscriber_url_forces_resp3_without_breaking_query_parameters() {
        assert_eq!(
            resp3_url("redis://127.0.0.1:6379"),
            "redis://127.0.0.1:6379?protocol=resp3"
        );
        assert_eq!(
            resp3_url("redis://:secret@cache:6380/1?timeout=5"),
            "redis://:secret@cache:6380/1?timeout=5&protocol=resp3"
        );
        assert_eq!(
            resp3_url("redis://cache:6380?protocol=resp2"),
            "redis://cache:6380?protocol=resp3"
        );
        assert_eq!(
            resp3_url("redis://cache:6380?protocol=resp3"),
            "redis://cache:6380?protocol=resp3"
        );
    }

    #[test]
    fn logging_never_prints_credentials() {
        assert_eq!(
            redacted_endpoint("redis://user:secret@cache:6380/0?timeout=5"),
            "cache:6380/0"
        );
        assert_eq!(redacted_endpoint("rediss://cache:6380"), "cache:6380");
        assert_eq!(
            redacted_endpoint("unix:///run/redis.sock"),
            "/run/redis.sock"
        );
        assert_eq!(redacted_endpoint("redis://"), "redis");
    }

    /// Real-Redis round trip; prints `SKIP:` and returns when no Redis listens on 56379.
    async fn live_bus(context: &str) -> Option<RealtimeBus> {
        let bus = RealtimeBus::connect(Some(TEST_REDIS_URL)).await;
        let started = Instant::now();
        while bus.status() != BusStatus::Connected && started.elapsed() < Duration::from_secs(3) {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        if bus.status() != BusStatus::Connected {
            eprintln!(
                "SKIP: {context}: no Redis at {TEST_REDIS_URL} (status {:?})",
                bus.status()
            );
            return None;
        }
        Some(bus)
    }

    #[tokio::test]
    async fn real_redis_round_trip_inside_one_node() {
        let _guard = LIVE_REDIS_LOCK.lock().await;
        let Some(bus) = live_bus("realtime round trip").await else {
            return;
        };
        let mut subscription = bus.subscribe_attempt();
        let own = live_attempt_event();
        let own_id = own.attempt_id.clone();
        bus.publish_attempt_transition(own).await;
        let event = tokio::time::timeout(
            Duration::from_secs(2),
            recv_attempt(&mut subscription, &own_id),
        )
        .await
        .expect("one event within 2s")
        .expect("event");
        assert_eq!(event.transition.attempt_id, own_id);
        assert_eq!(event.transition.status, "SUCCEEDED");
        assert!(event.emitted_at.contains('T'));
        // The Redis echo of our own message is de-duplicated by envelope id.
        let second = tokio::time::timeout(
            Duration::from_millis(300),
            recv_attempt(&mut subscription, &own_id),
        )
        .await;
        assert!(second.is_err(), "own echo delivered twice");
        bus.close().await;
    }

    #[tokio::test]
    async fn real_redis_fans_out_across_two_nodes() {
        let _guard = LIVE_REDIS_LOCK.lock().await;
        let Some(node_a) = live_bus("realtime cross-node A").await else {
            return;
        };
        let Some(node_b) = live_bus("realtime cross-node B").await else {
            return;
        };
        let mut subscription_b = node_b.subscribe_attempt();
        let mut pos_b = node_b.subscribe_pos();

        let own = live_attempt_event();
        let own_id = own.attempt_id.clone();
        node_a.publish_attempt_transition(own).await;
        let event = tokio::time::timeout(
            Duration::from_secs(2),
            recv_attempt(&mut subscription_b, &own_id),
        )
        .await
        .expect("transition within 2s")
        .expect("transition");
        assert_eq!(event.transition.status, "SUCCEEDED");
        assert!(event.emitted_at.contains('T'));

        let merchant_id = format!(
            "m-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos())
        );
        let pos_event = RealtimePosEvent {
            screen_code: Some("SCREEN-9".to_owned()),
            ..RealtimePosEvent::new(merchant_id.as_str())
        };
        node_a.publish_pos(pos_event).await;
        let received = tokio::time::timeout(Duration::from_secs(2), async {
            while let Some(event) = pos_b.recv().await {
                if event.merchant_id == merchant_id {
                    return Some(event);
                }
            }
            None
        })
        .await
        .expect("pos event within 2s")
        .expect("pos event");
        assert_eq!(received.merchant_id, merchant_id);
        assert_eq!(received.screen_code.as_deref(), Some("SCREEN-9"));

        let duplicate = tokio::time::timeout(
            Duration::from_millis(300),
            recv_attempt(&mut subscription_b, &own_id),
        )
        .await;
        assert!(duplicate.is_err(), "cross-node duplicate transition");

        node_a.close().await;
        node_b.close().await;
    }

    #[tokio::test]
    async fn a_dead_endpoint_degrades_to_local_delivery() {
        let bus = RealtimeBus::connect(Some("redis://127.0.0.1:1")).await;
        assert!(matches!(
            bus.status(),
            BusStatus::Reconnecting | BusStatus::LocalOnly
        ));
        let mut subscription = bus.subscribe_attempt();
        bus.publish_attempt_transition(attempt_event()).await;
        let event = tokio::time::timeout(Duration::from_secs(2), subscription.recv())
            .await
            .expect("local delivery")
            .expect("event");
        assert_eq!(event.transition.status, "SUCCEEDED");
        bus.close().await;
    }

    #[tokio::test]
    async fn a_publisher_is_not_installed_while_redis_is_down() {
        // The supervisor retries the publisher; a still-unreachable endpoint must leave the slot
        // empty instead of storing a broken connection.
        let bus = RealtimeBus::with_publisher(Some("redis://127.0.0.1:1"), None);
        install_publisher_if_missing(&bus.inner, "redis://127.0.0.1:1", None).await;
        assert!(lock(&bus.inner.publisher).is_none());
        // Publishing still fans out locally, and the missing connection is not counted as a
        // failure (there is nothing to fail).
        let mut subscription = bus.subscribe_attempt();
        bus.publish_attempt_transition(attempt_event()).await;
        assert!(subscription.try_recv().is_some());
        assert_eq!(bus.publish_failures(), 0);
        bus.close().await;
    }
}
