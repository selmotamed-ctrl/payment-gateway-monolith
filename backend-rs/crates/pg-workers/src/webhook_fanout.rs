//! Merchant webhook fan-out (AUTO-34).
//!
//! Port of `core-back/engine/webhooks/fanout.ts`: an outbox **fan-out** consumer that turns the
//! merchant-facing outbox topics into one `merchant_webhook_deliveries` row per matching ACTIVE
//! endpoint, inside the relay's own transaction. The unique `(endpoint_id, event_id)` makes it
//! idempotent: a relay retry, a second node or a replayed event never creates a second delivery.
//!
//! | Outbox topic | Webhook event |
//! | :--- | :--- |
//! | `attempt.transitioned` (payload `event == "terminal"`) | `payment.succeeded` / `payment.failed` / `payment.expired` / `payment.refunded` |
//! | `link.expired` | `link.expired` |
//! | `dispute.opened` / `dispute.closed` | the same name |
//! | `cashout.paid` / `cashout.failed` | the same name |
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

/// The status → event mapping of `ATTEMPT_STATUS_EVENT`.
#[must_use]
pub fn attempt_status_event(status: &str) -> Option<&'static str> {
    match status {
        "SUCCEEDED" => Some("payment.succeeded"),
        "FAILED" => Some("payment.failed"),
        "EXPIRED" => Some("payment.expired"),
        "REFUNDED" => Some("payment.refunded"),
        _ => None,
    }
}

/// `webhookEventTypeOf`: the webhook event an outbox event stands for, or `None`.
#[must_use]
pub fn webhook_event_type_of(topic: &str, payload: &Value) -> Option<&'static str> {
    match topic {
        "attempt.transitioned" => {
            if payload.get("event").and_then(Value::as_str) != Some("terminal") {
                return None;
            }
            payload
                .get("status")
                .and_then(Value::as_str)
                .and_then(attempt_status_event)
        }
        "link.expired" => Some("link.expired"),
        "dispute.opened" => Some("dispute.opened"),
        "dispute.closed" => Some("dispute.closed"),
        "cashout.paid" => Some("cashout.paid"),
        "cashout.failed" => Some("cashout.failed"),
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
        Self { now: None }
    }

    /// A deterministic fan-out for tests.
    #[must_use]
    pub fn with_now(now: DateTime<Utc>) -> Self {
        Self { now: Some(now) }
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
        let envelope = json!({
            "id": event_id,
            "type": event_type,
            "created": created,
            "data": {
                "paymentId": row.id.to_string(),
                "reference": row.reference,
                "status": row.status,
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
        row: &LinkRow,
        created: &str,
        merchant_id: Uuid,
    ) -> WebhookCandidate {
        let event_id = webhook_event_id(&Self::outbox_event_id(event));
        let expired_at = event
            .payload
            .get("expiredAt")
            .and_then(Value::as_str)
            .unwrap_or(created);
        let envelope = json!({
            "id": event_id,
            "type": "link.expired",
            "created": created,
            "data": {
                "linkId": row.id.to_string(),
                "linkKey": row.key,
                "expiredAt": expired_at,
            },
        });
        WebhookCandidate {
            event_id,
            event_type: "link.expired".to_owned(),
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
            match entry.event.topic.as_str() {
                "attempt.transitioned" => {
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
                }
                "link.expired" => {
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
                _ => {}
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
            match entry.event.topic.as_str() {
                "attempt.transitioned" => {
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
                }
                "link.expired" => {
                    let link_id = entry
                        .event
                        .payload
                        .get("linkId")
                        .and_then(Value::as_str)
                        .and_then(|value| Uuid::parse_str(value).ok())
                        .or_else(|| Uuid::parse_str(&entry.event.aggregate_id).ok());
                    let (Some(link_id), Some(merchant_id)) = (link_id, entry.event.merchant_id)
                    else {
                        continue;
                    };
                    let Some(row) = links.get(&link_id) else {
                        continue;
                    };
                    candidates.push(Self::link_candidate(
                        entry.event,
                        row,
                        &created,
                        merchant_id,
                    ));
                }
                _ => {
                    if let Some(candidate) =
                        Self::merchant_candidate(entry.event, entry.event_type, &created)
                    {
                        candidates.push(candidate);
                    }
                }
            }
        }
        if candidates.is_empty() {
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
        let now = self.now.unwrap_or_else(Utc::now);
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
            None
        );
        assert_eq!(webhook_event_type_of("outbox.created", &json!({})), None);
    }

    #[test]
    fn merchant_topics_are_the_same_names() {
        for topic in [
            "link.expired",
            "dispute.opened",
            "dispute.closed",
            "cashout.paid",
            "cashout.failed",
        ] {
            assert_eq!(webhook_event_type_of(topic, &json!({})), Some(topic));
        }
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
