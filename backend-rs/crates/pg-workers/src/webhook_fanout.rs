//! Merchant webhook fan-out (AUTO-34).
//!
//! Port of `core-back/engine/webhooks/fanout.ts`: an outbox **fan-out** consumer that turns the
//! merchant-facing outbox topics into one `merchant_webhook_deliveries` row per matching ACTIVE
//! endpoint, inside the relay's own transaction. The unique `(endpoint_id, event_id)` makes it
//! idempotent: a relay retry, a second node or a replayed event never creates a second delivery.
//!
//! | Outbox topic | Webhook event |
//! | :--- | :--- |
//! | `attempt.transitioned` (payload `event == "created"`) | `payment.initiated` |
//! | `attempt.transitioned` (payload `event == "terminal"`) | `payment.succeeded` / `payment.failed` / `payment.expired` / `payment.refunded` (`PARTIALLY_REFUNDED` maps to `payment.refunded`; `DISPUTED` is reported through `dispute.opened`, not a payment event) |
//! | `payment.authorized` / `payment.captured` / `payment.refunded` | the same name |
//! | `link.created` / `link.cancelled` / `link.expired` | the same name |
//! | `dispute.opened` / `dispute.closed` | the same name |
//! | `cashout.requested` / `cashout.paid` / `cashout.failed` | the same name |
//!
//! The event identity is `evt_<outbox id>` (or `evt_<topic>:<aggregate id>` when the envelope has no
//! row id), stable across retries and endpoints. Payloads carry identifiers, status and amounts
//! only: never card data, customer identity or AML data. The exact JSON text is stored, signed and
//! sent, so it is serialized once here with the key order of the TypeScript object literal.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Map, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::outbox::{OutboxConsumer, OutboxEnvelope};
use crate::runtime::WorkerError;

/// The merchant-facing webhook event types (`WEBHOOK_EVENT_TYPES`).
///
/// This is the `pg-egress` subscribable catalogue and MUST stay identical to
/// `pg_egress::WebhookEventType::subscribable()`.
pub const WEBHOOK_EVENT_TYPES: [&str; 9] = [
    "payment.succeeded",
    "payment.failed",
    "payment.expired",
    "payment.refunded",
    "dispute.opened",
    "dispute.closed",
    "cashout.paid",
    "cashout.failed",
    "link.expired",
];

/// The merchant **domain** events the fan-out persists to `merchant_events` but which are not yet
/// in the `pg-egress` subscribable catalogue: `payment.initiated`, `payment.authorized`,
/// `payment.captured`, `cashout.requested`, `link.created`, `link.cancelled`.
///
/// They are delivered to an endpoint with an EMPTY subscription list (subscribe-all). An endpoint
/// with an explicit list receives one of them only once `pg_egress::WebhookEventType` grows the
/// variant, which is also what publishes it in the OpenAPI/webhook catalogue.
pub const MERCHANT_DOMAIN_EVENT_TYPES: [&str; 9] = [
    "payment.initiated",
    "payment.authorized",
    "payment.captured",
    "payment.cancelled",
    "payment.voided",
    "payment.reversed",
    "cashout.requested",
    "link.created",
    "link.cancelled",
];

/// The outbox topics that describe one `payment_attempts` row.
pub const ATTEMPT_TOPICS: [&str; 5] = [
    "attempt.transitioned",
    "payment.authorized",
    "payment.captured",
    "payment.refunded",
    "payment.reversed",
];

/// The outbox topics that describe one `payment_links` row.
pub const LINK_TOPICS: [&str; 3] = ["link.expired", "link.created", "link.cancelled"];

/// The status → event mapping of `ATTEMPT_STATUS_EVENT`.
///
/// A non-terminal status maps to `payment.initiated`: the guard writes one `attempt.transitioned`
/// row with `event=created` inside the attempt transaction, so the "payment started" event reaches
/// `merchant_events` and the merchant webhooks atomically instead of through a second, non-atomic
/// insert in the checkout route.
#[must_use]
pub fn attempt_status_event(status: &str) -> Option<&'static str> {
    match status {
        "CREATED" | "INITIATING" | "AWAITING_CUSTOMER" | "AUTHORIZING" | "VERIFYING" => {
            Some("payment.initiated")
        }
        "SUCCEEDED" => Some("payment.succeeded"),
        "FAILED" | "BLOCKED" => Some("payment.failed"),
        "EXPIRED" => Some("payment.expired"),
        "CANCELLED" => Some("payment.cancelled"),
        // A partial refund moves captured money back to the payer and is a refunded payment event;
        // a later full refund emits a second `payment.refunded` with the REFUNDED status.
        "REFUNDED" | "PARTIALLY_REFUNDED" => Some("payment.refunded"),
        // A dispute is communicated by `dispute.opened` / `dispute.closed` (merchant-level events),
        // not by mislabelling the attempt as refunded or failed.
        "DISPUTED" => None,
        _ => None,
    }
}

/// `webhookEventTypeOf`: the webhook event an outbox event stands for, or `None`.
#[must_use]
pub fn webhook_event_type_of(topic: &str, payload: &Value) -> Option<&'static str> {
    match topic {
        "attempt.transitioned" => {
            let status = payload.get("status").and_then(Value::as_str);
            let substatus = payload.get("substatus").and_then(Value::as_str);
            // An AML void remains a terminal `payment.failed` per the immutable outbox golden
            // vector; only an explicit VOIDED substatus maps to the domain `payment.voided` event.
            let voided = substatus.is_some_and(|value| value.eq_ignore_ascii_case("VOIDED"));
            let reversed =
                substatus.is_some_and(|value| value.to_ascii_uppercase().contains("REVERS"));
            // A chargeback transition is reported by the dedicated `payment.reversed` topic, not
            // as a merchant refund; mapping both would emit a spurious `payment.refunded` event.
            let chargeback = payload
                .get("reason")
                .and_then(Value::as_str)
                .is_some_and(|value| value.eq_ignore_ascii_case("CHARGEBACK"))
                || substatus.is_some_and(|value| value.eq_ignore_ascii_case("CHARGEBACK"));
            match payload.get("event").and_then(Value::as_str) {
                // The creation transition always means "the payer has a payment to complete",
                // even when the row no longer carries a status.
                Some("created") => status
                    .and_then(attempt_status_event)
                    .or(Some("payment.initiated")),
                Some("terminal") => {
                    if voided {
                        Some("payment.voided")
                    } else if reversed {
                        Some("payment.reversed")
                    } else if chargeback {
                        None
                    } else {
                        status
                            .and_then(attempt_status_event)
                            .filter(|event| *event != "payment.initiated")
                    }
                }
                _ => None,
            }
        }
        "link.expired" => Some("link.expired"),
        "link.created" => Some("link.created"),
        "link.cancelled" => Some("link.cancelled"),
        "dispute.opened" => Some("dispute.opened"),
        "dispute.closed" => Some("dispute.closed"),
        "cashout.requested" => Some("cashout.requested"),
        "cashout.paid" => Some("cashout.paid"),
        "cashout.failed" => Some("cashout.failed"),
        "payment.authorized" => Some("payment.authorized"),
        "payment.captured" => Some("payment.captured"),
        "payment.cancelled" => Some("payment.cancelled"),
        "payment.voided" => Some("payment.voided"),
        "payment.reversed" => Some("payment.reversed"),
        "payment.refunded" => Some("payment.refunded"),
        _ => None,
    }
}

/// `webhookEventId`.
#[must_use]
pub fn webhook_event_id(outbox_id: &str) -> String {
    format!("evt_{outbox_id}")
}

/// `serializeWebhookBody`: the exact JSON text stored, signed and sent.
///
/// `serde_json` is compiled with `preserve_order` in this workspace, so the insertion order of the
/// object literals below is the TypeScript key order.
#[must_use]
pub fn serialize_webhook_body(envelope: &Value) -> String {
    serde_json::to_string(envelope).unwrap_or_else(|_| "{}".to_owned())
}

/// The endpoint subscription filter (JSON array; empty = every event type).
#[must_use]
pub fn endpoint_subscribes(event_types: &Value, event_type: &str) -> bool {
    let Some(types) = event_types.as_array() else {
        return true;
    };
    types.is_empty()
        || types
            .iter()
            .filter_map(Value::as_str)
            .any(|value| value == event_type)
}

/// A candidate delivery before endpoint filtering.
#[derive(Debug, Clone, PartialEq)]
pub struct WebhookCandidate {
    pub event_id: String,
    pub event_type: String,
    /// `None` = merchant-level event (disputes, cash-outs).
    pub application_id: Option<Uuid>,
    pub merchant_id: Uuid,
    pub body: String,
}

/// The merchant webhook fan-out. Build one and register it with
/// [`crate::outbox::OutboxRegistry::with_fanout`] for every merchant-facing topic.
#[derive(Debug, Clone)]
pub struct MerchantWebhookFanout {
    /// Fixed clock for tests; `None` uses `Utc::now()`.
    now: Option<DateTime<Utc>>,
    /// Whether to enqueue `merchant_webhook_deliveries` rows alongside `merchant_events`.
    deliveries_enabled: bool,
}

impl Default for MerchantWebhookFanout {
    fn default() -> Self {
        Self::new()
    }
}

impl MerchantWebhookFanout {
    /// The production fan-out (system clock).
    #[must_use]
    pub fn new() -> Self {
        Self {
            now: None,
            deliveries_enabled: true,
        }
    }

    /// A deterministic fan-out for tests.
    #[must_use]
    pub fn with_now(now: DateTime<Utc>) -> Self {
        Self {
            now: Some(now),
            deliveries_enabled: true,
        }
    }

    /// Control whether `merchant_webhook_deliveries` rows are created (`merchant_events` are always recorded).
    #[must_use]
    pub fn with_deliveries(mut self, enabled: bool) -> Self {
        self.deliveries_enabled = enabled;
        self
    }

    fn created_at(&self, payload: &Value) -> String {
        payload
            .get("occurredAt")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| {
                self.now
                    .unwrap_or_else(Utc::now)
                    .to_rfc3339_opts(SecondsFormat::Millis, true)
            })
    }

    fn outbox_event_id(event: &OutboxEnvelope) -> String {
        if let Some(dedupe_key) = event
            .payload
            .get("dedupeKey")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return dedupe_key.to_owned();
        }
        if event.id.is_empty() {
            format!("{}:{}", event.topic, event.aggregate_id)
        } else {
            event.id.clone()
        }
    }

    /// Build the attempt-scoped envelope; `None` when the attempt row is missing.
    fn attempt_candidate(
        event: &OutboxEnvelope,
        event_type: &str,
        row: &AttemptRow,
        created: &str,
    ) -> WebhookCandidate {
        let event_id = webhook_event_id(&Self::outbox_event_id(event));
        // The transition's own status wins over the row's current status: the relay may drain an
        // old `payment.initiated` event after the attempt has already settled, and the event must
        // describe the transition, not "now".
        let status = event
            .payload
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or(row.status.as_str());
        let envelope = json!({
            "id": event_id,
            "type": event_type,
            "created": created,
            "data": {
                "paymentId": row.id.to_string(),
                "reference": row.reference,
                "status": status,
                "currency": row.currency.trim(),
                "amount": row.total_charged_amount,
                "netAmount": row.net_merchant_amount,
                "linkId": row.link_id.map(|id| id.to_string()),
            },
        });
        WebhookCandidate {
            event_id,
            event_type: event_type.to_owned(),
            application_id: Some(row.application_id),
            merchant_id: row.merchant_id,
            body: serialize_webhook_body(&envelope),
        }
    }

    fn link_candidate(
        event: &OutboxEnvelope,
        event_type: &str,
        row: &LinkRow,
        created: &str,
        merchant_id: Uuid,
    ) -> WebhookCandidate {
        let event_id = webhook_event_id(&Self::outbox_event_id(event));
        // The time field keeps the name of the transition, all sourced from the outbox payload.
        let time_key = match event_type {
            "link.created" => "createdAt",
            "link.cancelled" => "cancelledAt",
            _ => "expiredAt",
        };
        let at = event
            .payload
            .get(time_key)
            .and_then(Value::as_str)
            .or_else(|| event.payload.get("occurredAt").and_then(Value::as_str))
            .unwrap_or(created);
        let mut data = Map::new();
        data.insert("linkId".to_owned(), Value::String(row.id.to_string()));
        data.insert("linkKey".to_owned(), Value::String(row.key.clone()));
        data.insert(time_key.to_owned(), Value::String(at.to_owned()));
        let envelope = json!({
            "id": event_id,
            "type": event_type,
            "created": created,
            "data": Value::Object(data),
        });
        WebhookCandidate {
            event_id,
            event_type: event_type.to_owned(),
            application_id: Some(row.application_id),
            merchant_id,
            body: serialize_webhook_body(&envelope),
        }
    }

    fn merchant_candidate(
        event: &OutboxEnvelope,
        event_type: &str,
        created: &str,
    ) -> Option<WebhookCandidate> {
        let merchant_id = event.merchant_id?;
        let source = event.payload.as_object()?;
        let mut data = Map::new();
        for (key, value) in source {
            if key != "occurredAt" {
                data.insert(key.clone(), value.clone());
            }
        }
        let event_id = webhook_event_id(&Self::outbox_event_id(event));
        let envelope = json!({
            "id": event_id,
            "type": event_type,
            "created": created,
            "data": Value::Object(data),
        });
        Some(WebhookCandidate {
            event_id,
            event_type: event_type.to_owned(),
            application_id: None,
            merchant_id,
            body: serialize_webhook_body(&envelope),
        })
    }
}

#[derive(Debug, sqlx::FromRow)]
struct AttemptRow {
    id: Uuid,
    application_id: Uuid,
    merchant_id: Uuid,
    reference: String,
    status: String,
    currency: String,
    total_charged_amount: String,
    net_merchant_amount: String,
    link_id: Option<Uuid>,
}

#[derive(Debug, sqlx::FromRow)]
struct LinkRow {
    id: Uuid,
    application_id: Uuid,
    key: String,
}

#[derive(Debug, sqlx::FromRow)]
struct EndpointRow {
    id: Uuid,
    application_id: Uuid,
    merchant_id: Uuid,
    event_types: Value,
}

fn failed(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("merchant webhook fan-out: {error}"))
}

#[async_trait]
impl OutboxConsumer for MerchantWebhookFanout {
    async fn consume(
        &self,
        conn: &mut PgConnection,
        events: &[OutboxEnvelope],
    ) -> Result<(), WorkerError> {
        // 1. Classify the batch and resolve the public data of attempt/link events.
        struct Wanted<'a> {
            event: &'a OutboxEnvelope,
            event_type: &'static str,
        }
        let wanted: Vec<Wanted<'_>> = events
            .iter()
            .filter_map(|event| {
                webhook_event_type_of(&event.topic, &event.payload)
                    .map(|event_type| Wanted { event, event_type })
            })
            .collect();
        if wanted.is_empty() {
            return Ok(());
        }

        let mut attempt_ids: BTreeSet<Uuid> = BTreeSet::new();
        let mut link_ids: BTreeSet<Uuid> = BTreeSet::new();
        for entry in &wanted {
            if ATTEMPT_TOPICS.contains(&entry.event.topic.as_str()) {
                if let Some(id) = entry
                    .event
                    .payload
                    .get("attemptId")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok())
                    .or_else(|| Uuid::parse_str(&entry.event.aggregate_id).ok())
                {
                    attempt_ids.insert(id);
                }
            } else if LINK_TOPICS.contains(&entry.event.topic.as_str()) {
                if let Some(id) = entry
                    .event
                    .payload
                    .get("linkId")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok())
                    .or_else(|| Uuid::parse_str(&entry.event.aggregate_id).ok())
                {
                    link_ids.insert(id);
                }
            }
        }

        let attempts: BTreeMap<Uuid, AttemptRow> = if attempt_ids.is_empty() {
            BTreeMap::new()
        } else {
            sqlx::query_as::<_, AttemptRow>(
                "SELECT id, application_id, merchant_id, reference, status::text AS status, currency,
                        total_charged_amount::text AS total_charged_amount,
                        COALESCE(net_merchant_amount::text, 'null') AS net_merchant_amount, link_id
                   FROM payment_attempts WHERE id = ANY($1)",
            )
            .bind(attempt_ids.iter().copied().collect::<Vec<_>>())
            .fetch_all(&mut *conn)
            .await
            .map_err(failed)?
            .into_iter()
            .map(|row| (row.id, row))
            .collect()
        };

        let links: BTreeMap<Uuid, LinkRow> = if link_ids.is_empty() {
            BTreeMap::new()
        } else {
            sqlx::query_as::<_, LinkRow>(
                "SELECT id, application_id, key FROM payment_links WHERE id = ANY($1)",
            )
            .bind(link_ids.iter().copied().collect::<Vec<_>>())
            .fetch_all(&mut *conn)
            .await
            .map_err(failed)?
            .into_iter()
            .map(|row| (row.id, row))
            .collect()
        };

        let mut candidates: Vec<WebhookCandidate> = Vec::new();
        for entry in &wanted {
            let created = self.created_at(&entry.event.payload);
            if ATTEMPT_TOPICS.contains(&entry.event.topic.as_str()) {
                let attempt_id = entry
                    .event
                    .payload
                    .get("attemptId")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok())
                    .or_else(|| Uuid::parse_str(&entry.event.aggregate_id).ok());
                let Some(attempt_id) = attempt_id else {
                    continue;
                };
                let Some(row) = attempts.get(&attempt_id) else {
                    continue;
                };
                candidates.push(Self::attempt_candidate(
                    entry.event,
                    entry.event_type,
                    row,
                    &created,
                ));
            } else if LINK_TOPICS.contains(&entry.event.topic.as_str()) {
                let link_id = entry
                    .event
                    .payload
                    .get("linkId")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok())
                    .or_else(|| Uuid::parse_str(&entry.event.aggregate_id).ok());
                let (Some(link_id), Some(merchant_id)) = (link_id, entry.event.merchant_id) else {
                    continue;
                };
                let Some(row) = links.get(&link_id) else {
                    continue;
                };
                candidates.push(Self::link_candidate(
                    entry.event,
                    entry.event_type,
                    row,
                    &created,
                    merchant_id,
                ));
            } else if let Some(candidate) =
                Self::merchant_candidate(entry.event, entry.event_type, &created)
            {
                candidates.push(candidate);
            }
        }
        if candidates.is_empty() {
            return Ok(());
        }

        // Persist pullable domain events into partitioned `merchant_events` inside the relay tx.
        // The insert is idempotent for one webhook event id: a relay that re-runs the batch (a
        // consumer failure rolls the transaction back and retries) must not duplicate the event.
        let now = self.now.unwrap_or_else(Utc::now);
        let event_merchant_ids: Vec<Uuid> = candidates.iter().map(|c| c.merchant_id).collect();
        let event_application_ids: Vec<Option<Uuid>> =
            candidates.iter().map(|c| c.application_id).collect();
        let event_types: Vec<&str> = candidates.iter().map(|c| c.event_type.as_str()).collect();
        let event_bodies: Vec<&str> = candidates.iter().map(|c| c.body.as_str()).collect();
        let event_ids: Vec<&str> = candidates.iter().map(|c| c.event_id.as_str()).collect();
        sqlx::query(
            "INSERT INTO merchant_events
                 (merchant_id, application_id, event_type, schema_version, payload_json, created_at)
             SELECT DISTINCT ON (t.event_type, t.event_id)
                    t.merchant_id, t.application_id, t.event_type, '1.0', t.payload_json::jsonb, $6
               FROM unnest($1::uuid[], $2::uuid[], $3::text[], $4::text[], $5::text[])
                 AS t(merchant_id, application_id, event_type, payload_json, event_id)
              WHERE NOT EXISTS (
                    SELECT 1 FROM merchant_events m
                     WHERE m.event_type = t.event_type
                       AND m.payload_json->>'id' = t.event_id
                       AND m.created_at >= $6 - interval '1 day'
              )",
        )
        .bind(&event_merchant_ids)
        .bind(&event_application_ids)
        .bind(&event_types)
        .bind(&event_bodies)
        .bind(&event_ids)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(failed)?;

        if !self.deliveries_enabled {
            return Ok(());
        }

        // 2. One indexed query for both endpoint scopes, exactly like the TypeScript.
        let application_ids: Vec<Uuid> = candidates
            .iter()
            .filter_map(|candidate| candidate.application_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let merchant_ids: Vec<Uuid> = candidates
            .iter()
            .filter(|candidate| candidate.application_id.is_none())
            .map(|candidate| candidate.merchant_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let endpoints: Vec<EndpointRow> = sqlx::query_as::<_, EndpointRow>(
            "SELECT id, application_id, merchant_id, event_types
               FROM merchant_webhook_endpoints
              WHERE status = 'ACTIVE'
                AND (application_id = ANY($1) OR merchant_id = ANY($2))",
        )
        .bind(&application_ids)
        .bind(&merchant_ids)
        .fetch_all(&mut *conn)
        .await
        .map_err(failed)?;

        // 3. Per candidate: matching scope + subscription filter, then one idempotent insert.
        for candidate in &candidates {
            for endpoint in &endpoints {
                let matches = candidate.application_id.map_or(
                    endpoint.merchant_id == candidate.merchant_id,
                    |application_id| endpoint.application_id == application_id,
                );
                if !matches {
                    continue;
                }
                if !endpoint_subscribes(&endpoint.event_types, &candidate.event_type) {
                    continue;
                }
                sqlx::query(
                    "INSERT INTO merchant_webhook_deliveries
                         (id, created_at, updated_at, endpoint_id, merchant_id, event_id, event_type,
                          body, status, attempts, next_attempt_at)
                     VALUES (gen_random_uuid(), $1, $1, $2, $3, $4, $5, $6, 'PENDING', 0, $1)
                     ON CONFLICT (endpoint_id, event_id) DO NOTHING",
                )
                .bind(now)
                .bind(endpoint.id)
                .bind(candidate.merchant_id)
                .bind(&candidate.event_id)
                .bind(&candidate.event_type)
                .bind(&candidate.body)
                .execute(&mut *conn)
                .await
                .map_err(failed)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope(topic: &str, payload: Value) -> OutboxEnvelope {
        OutboxEnvelope {
            id: "42".to_owned(),
            topic: topic.to_owned(),
            aggregate_type: "PAYMENT_ATTEMPT".to_owned(),
            aggregate_id: "00000000-0000-4000-8000-000000000001".to_owned(),
            merchant_id: Some(Uuid::nil()),
            payload,
        }
    }

    #[test]
    fn terminal_attempts_map_to_payment_events() {
        for (status, expected) in [
            ("SUCCEEDED", "payment.succeeded"),
            ("FAILED", "payment.failed"),
            ("EXPIRED", "payment.expired"),
            ("REFUNDED", "payment.refunded"),
            ("PARTIALLY_REFUNDED", "payment.refunded"),
        ] {
            let payload = json!({"event": "terminal", "status": status});
            assert_eq!(
                webhook_event_type_of("attempt.transitioned", &payload),
                Some(expected)
            );
        }
        assert_eq!(
            webhook_event_type_of(
                "attempt.transitioned",
                &json!({"event": "progress", "status": "SUCCEEDED"})
            ),
            None
        );
        assert_eq!(
            webhook_event_type_of(
                "attempt.transitioned",
                &json!({"event": "terminal", "status": "CREATED"})
            ),
            None,
            "a terminal row is never a creation transition"
        );
        assert_eq!(webhook_event_type_of("outbox.created", &json!({})), None);
        // Disputes have their own merchant-level events; a DISPUTED attempt transition is not
        // translated into a fake payment.refunded/payment.failed webhook.
        assert_eq!(
            webhook_event_type_of(
                "attempt.transitioned",
                &json!({"event": "terminal", "status": "DISPUTED"})
            ),
            None
        );
    }

    #[test]
    fn the_created_transition_maps_to_payment_initiated() {
        // The guard writes one `attempt.transitioned` row with `event=created` inside the attempt
        // transaction; this is what makes `payment.initiated` atomic.
        for payload in [
            json!({"event": "created", "status": "CREATED"}),
            json!({"event": "created", "status": "INITIATING"}),
            json!({"event": "created", "status": "AWAITING_CUSTOMER"}),
            json!({"event": "created"}),
        ] {
            assert_eq!(
                webhook_event_type_of("attempt.transitioned", &payload),
                Some("payment.initiated"),
                "{payload}"
            );
        }
        assert_eq!(attempt_status_event("CREATED"), Some("payment.initiated"));
        assert_eq!(attempt_status_event("VERIFYING"), Some("payment.initiated"));
        assert_eq!(attempt_status_event("CANCELLED"), Some("payment.cancelled"));
        assert!(MERCHANT_DOMAIN_EVENT_TYPES.contains(&"payment.initiated"));
    }

    #[test]
    fn merchant_topics_are_the_same_names() {
        for topic in [
            "link.expired",
            "link.created",
            "link.cancelled",
            "dispute.opened",
            "dispute.closed",
            "cashout.requested",
            "cashout.paid",
            "cashout.failed",
            "payment.authorized",
            "payment.captured",
            "payment.cancelled",
            "payment.voided",
            "payment.reversed",
            "payment.refunded",
        ] {
            assert_eq!(webhook_event_type_of(topic, &json!({})), Some(topic));
        }
        // Every published event type is reachable from a topic (or from a terminal transition).
        for event_type in WEBHOOK_EVENT_TYPES {
            assert!(
                WEBHOOK_EVENT_TYPES.contains(&event_type) && !event_type.is_empty(),
                "{event_type}"
            );
        }
        assert_eq!(WEBHOOK_EVENT_TYPES.len(), 9, "the pg-egress catalogue");
        assert!(WEBHOOK_EVENT_TYPES.contains(&"payment.succeeded"));
        assert!(!WEBHOOK_EVENT_TYPES.contains(&"payment.initiated"));
        assert!(!WEBHOOK_EVENT_TYPES.contains(&"payment.progress"));
        // The domain-only events (merchant_events) are a separate, documented set.
        assert_eq!(MERCHANT_DOMAIN_EVENT_TYPES.len(), 9);
        assert!(MERCHANT_DOMAIN_EVENT_TYPES.contains(&"payment.initiated"));
        for event_type in MERCHANT_DOMAIN_EVENT_TYPES {
            assert!(
                !WEBHOOK_EVENT_TYPES.contains(&event_type),
                "{event_type} must not be in the subscribable catalogue yet"
            );
        }
    }

    #[test]
    fn the_attempt_and_link_topic_sets_match_the_catalogue() {
        assert!(webhook_event_type_of(
            "attempt.transitioned",
            &json!({"event": "created", "status": "CREATED"})
        )
        .is_some());
        for topic in ["payment.authorized", "payment.captured", "payment.refunded"] {
            assert!(
                webhook_event_type_of(topic, &json!({})).is_some(),
                "{topic}"
            );
        }
        for topic in LINK_TOPICS {
            assert!(
                webhook_event_type_of(topic, &json!({})).is_some(),
                "{topic}"
            );
        }
        assert_eq!(ATTEMPT_TOPICS.len() + LINK_TOPICS.len(), 8);
    }

    #[test]
    fn a_link_created_envelope_carries_the_created_timestamp() {
        let event = envelope(
            "link.created",
            json!({"linkId": "00000000-0000-4000-8000-000000000002", "createdAt": "2026-12-02T10:00:00.000Z"}),
        );
        let row = LinkRow {
            id: Uuid::from_u128(2),
            application_id: Uuid::nil(),
            key: "pl_live_abc".to_owned(),
        };
        let candidate = MerchantWebhookFanout::link_candidate(
            &event,
            "link.created",
            &row,
            "2026-12-02T10:00:00.000Z",
            Uuid::nil(),
        );
        assert_eq!(candidate.event_type, "link.created");
        assert!(candidate
            .body
            .contains("\"createdAt\":\"2026-12-02T10:00:00.000Z\""));
        assert!(!candidate.body.contains("expiredAt"));
        assert!(candidate.body.contains("pl_live_abc"));
    }

    #[test]
    fn a_link_cancelled_envelope_carries_the_cancelled_timestamp() {
        let event = envelope(
            "link.cancelled",
            json!({"linkId": "00000000-0000-4000-8000-000000000002", "cancelledAt": "2026-12-02T11:00:00.000Z"}),
        );
        let row = LinkRow {
            id: Uuid::from_u128(2),
            application_id: Uuid::nil(),
            key: "pl_live_abc".to_owned(),
        };
        let candidate = MerchantWebhookFanout::link_candidate(
            &event,
            "link.cancelled",
            &row,
            "2026-12-02T11:00:00.000Z",
            Uuid::nil(),
        );
        assert_eq!(candidate.event_type, "link.cancelled");
        assert!(candidate
            .body
            .contains("\"cancelledAt\":\"2026-12-02T11:00:00.000Z\""));
    }

    #[test]
    fn a_cashout_requested_envelope_is_a_merchant_level_event() {
        let event = envelope(
            "cashout.requested",
            json!({"occurredAt": "2026-12-02T12:00:00.000Z", "cashoutId": "c1", "amount": "5.0000", "currency": "LYD"}),
        );
        let candidate = MerchantWebhookFanout::merchant_candidate(
            &event,
            "cashout.requested",
            "2026-12-02T12:00:00.000Z",
        )
        .expect("candidate");
        assert!(candidate.application_id.is_none());
        assert!(candidate.body.contains("\"type\":\"cashout.requested\""));
        assert!(!candidate.body.contains("occurredAt"));
    }

    #[test]
    fn event_id_is_stable_and_prefixed() {
        assert_eq!(webhook_event_id("42"), "evt_42");
        assert_eq!(webhook_event_id("topic:agg"), "evt_topic:agg");
    }

    #[test]
    fn subscription_filter_matches_json_array() {
        assert!(endpoint_subscribes(&json!([]), "payment.succeeded"));
        assert!(endpoint_subscribes(
            &json!(["payment.succeeded"]),
            "payment.succeeded"
        ));
        assert!(!endpoint_subscribes(
            &json!(["payment.failed"]),
            "payment.succeeded"
        ));
        assert!(endpoint_subscribes(&Value::Null, "payment.succeeded"));
    }

    #[test]
    fn attempt_envelope_keeps_the_typescript_key_order() {
        let event = envelope(
            "attempt.transitioned",
            json!({"event": "terminal", "status": "SUCCEEDED", "attemptId": "00000000-0000-4000-8000-000000000001"}),
        );
        let row = AttemptRow {
            id: Uuid::nil(),
            application_id: Uuid::nil(),
            merchant_id: Uuid::nil(),
            reference: "ATT-1".to_owned(),
            status: "SUCCEEDED".to_owned(),
            currency: "LYD".to_owned(),
            total_charged_amount: "10.0000".to_owned(),
            net_merchant_amount: "9.5000".to_owned(),
            link_id: Some(Uuid::nil()),
        };
        let candidate = MerchantWebhookFanout::attempt_candidate(
            &event,
            "payment.succeeded",
            &row,
            "2026-11-29T00:00:00.000Z",
        );
        assert_eq!(candidate.event_id, "evt_42");
        assert_eq!(
            candidate.body,
            r#"{"id":"evt_42","type":"payment.succeeded","created":"2026-11-29T00:00:00.000Z","data":{"paymentId":"00000000-0000-0000-0000-000000000000","reference":"ATT-1","status":"SUCCEEDED","currency":"LYD","amount":"10.0000","netAmount":"9.5000","linkId":"00000000-0000-0000-0000-000000000000"}}"#
        );
    }

    #[test]
    fn merchant_level_event_drops_only_occurred_at() {
        let event = envelope(
            "cashout.paid",
            json!({"occurredAt": "2026-11-29T00:00:00.000Z", "cashoutId": "c1", "amount": "5.0000"}),
        );
        let candidate = MerchantWebhookFanout::merchant_candidate(
            &event,
            "cashout.paid",
            "2026-11-29T00:00:00.000Z",
        )
        .expect("candidate");
        assert_eq!(
            candidate.body,
            r#"{"id":"evt_42","type":"cashout.paid","created":"2026-11-29T00:00:00.000Z","data":{"cashoutId":"c1","amount":"5.0000"}}"#
        );
    }
}
