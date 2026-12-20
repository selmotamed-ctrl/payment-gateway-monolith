//! Golden vectors for the transactional-outbox envelopes (`outbox-payloads.json`).
//!
//! The TypeScript payloads are written inside the transactions that change the aggregate, so the
//! generator captures the `outboxEvent.create` data through the real `enqueueOutboxEvent` writer and
//! verifies every payload key against the producer source.
//!
//! Covered on the Rust side:
//! - `OutboxEnvelope::attempt_transitioned` for every terminal `attempt.transitioned` case with a
//!   string `netMerchantAmount` (the builder cannot represent the AML-void null; the vector records
//!   that gap);
//! - `aggregate_attempt_transitions` against the TypeScript projector output for a mixed batch;
//! - the envelope/payload contract (topic, aggregate type/id, merchant, key order, ISO millis,
//!   money scale) for dispute, cash-out and link-expiry payloads, which are written as inline JSON
//!   or SQL by their producers and have no `pg-workers` builder yet;
//! - the merchant-webhook mapping through `pg_workers::webhook_fanout`, cross-checked with the
//!   TypeScript `webhookEventTypeOf` output in the vector and the `pg-egress` constants.

use std::collections::BTreeSet;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use pg_workers::outbox::{
    aggregate_attempt_transitions, AttemptTransition, OutboxEnvelope, DEFAULT_KNOWN_TOPICS,
};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/outbox-payloads.json"
));

const ATTEMPT_KEYS: [&str; 10] = [
    "event",
    "attemptId",
    "merchantId",
    "routeId",
    "currency",
    "status",
    "substatus",
    "totalChargedAmount",
    "netMerchantAmount",
    "occurredAt",
];
const DISPUTE_OPENED_GOVERNANCE_KEYS: [&str; 8] = [
    "disputeId",
    "paymentId",
    "externalReference",
    "amount",
    "currency",
    "reasonCode",
    "evidenceDueAt",
    "occurredAt",
];
const DISPUTE_OPENED_SANDBOX_KEYS: [&str; 6] = [
    "disputeId",
    "attemptId",
    "reference",
    "amount",
    "currency",
    "occurredAt",
];
const DISPUTE_CLOSED_KEYS: [&str; 4] = ["disputeId", "outcome", "amount", "occurredAt"];
const DISPUTE_CLOSED_DEADLINE_KEYS: [&str; 5] =
    ["disputeId", "outcome", "reason", "amount", "occurredAt"];
const CASHOUT_KEYS: [&str; 4] = ["cashoutId", "amount", "currency", "occurredAt"];
const LINK_EXPIRED_KEYS: [&str; 3] = ["linkId", "linkKey", "expiredAt"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    cases: Vec<Case>,
    webhook_event_types: Vec<String>,
    webhook_test_event: String,
    webhook_retry_delays_ms: Vec<u64>,
    webhook_max_attempts: u32,
    producers: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    kind: String,
    #[serde(default)]
    producer: String,
    #[serde(default)]
    topic: String,
    #[serde(default)]
    aggregate_type: String,
    #[serde(default)]
    aggregate_id: String,
    #[serde(default)]
    merchant_id: Option<String>,
    #[serde(default)]
    payload: Option<Value>,
    #[serde(default)]
    webhook_event_type: Option<String>,
    #[serde(default)]
    row: Option<Row>,
    #[serde(default)]
    events: Vec<BatchEvent>,
    #[serde(default)]
    expected_deltas: Option<Deltas>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    topic: String,
    aggregate_type: String,
    aggregate_id: String,
    merchant_id: Option<String>,
    payload_json: Value,
    created_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchEvent {
    topic: String,
    aggregate_type: String,
    aggregate_id: String,
    merchant_id: Option<String>,
    payload: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Deltas {
    merchants: Vec<MerchantDelta>,
    routes: Vec<RouteDelta>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MerchantDelta {
    merchant_id: String,
    day: String,
    currency: String,
    attempt_count: i32,
    success_count: i32,
    failure_count: i32,
    gross_amount: String,
    net_amount: String,
    success_amount: String,
    success_net_amount: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RouteDelta {
    route_id: String,
    day: String,
    currency: String,
    attempt_count: i32,
    success_count: i32,
    volume_amount: String,
}

fn load() -> File {
    serde_json::from_str(VECTOR).expect("outbox payload vectors")
}

fn bytes_keys(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .expect("a payload object")
        .keys()
        .map(String::as_str)
        .collect()
}

fn decimal(raw: &str, label: &str) -> Decimal {
    Decimal::from_str(raw).unwrap_or_else(|error| panic!("{label}: bad decimal {raw:?}: {error}"))
}

fn parse_time(raw: &str, label: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .unwrap_or_else(|error| panic!("{label}: bad timestamp {raw:?}: {error}"))
        .with_timezone(&Utc)
}

fn assert_iso_millis(raw: &str, label: &str) {
    assert!(
        raw.ends_with('Z'),
        "{label}: {raw:?} is not a UTC ISO timestamp"
    );
    let (_, fraction) = raw
        .trim_end_matches('Z')
        .rsplit_once('.')
        .unwrap_or_else(|| panic!("{label}: {raw:?} has no millisecond fraction"));
    assert_eq!(
        fraction.len(),
        3,
        "{label}: {raw:?} must carry exactly three fraction digits"
    );
    let _ = parse_time(raw, label);
}

fn parse_uuid(raw: &str, label: &str) -> Uuid {
    Uuid::parse_str(raw).unwrap_or_else(|error| panic!("{label}: bad uuid {raw:?}: {error}"))
}

fn expected_aggregate_type(topic: &str) -> &'static str {
    match topic {
        "attempt.transitioned" => "PAYMENT_ATTEMPT",
        "link.expired" => "payment_link",
        "dispute.opened" | "dispute.closed" => "DISPUTE",
        "cashout.paid" | "cashout.failed" => "CASHOUT_REQUEST",
        other => panic!("unexpected topic {other:?}"),
    }
}

fn expected_payload_keys(case_id: &str) -> &'static [&'static str] {
    match case_id {
        "outbox-01-attempt-created"
        | "outbox-02-attempt-terminal-succeeded"
        | "outbox-03-attempt-terminal-failed"
        | "outbox-04-attempt-terminal-expired"
        | "outbox-05-attempt-terminal-refunded"
        | "outbox-06-attempt-terminal-aml-release"
        | "outbox-07-attempt-terminal-aml-void" => &ATTEMPT_KEYS,
        "outbox-08-dispute-opened-governance" => &DISPUTE_OPENED_GOVERNANCE_KEYS,
        "outbox-09-dispute-opened-sandbox" => &DISPUTE_OPENED_SANDBOX_KEYS,
        "outbox-10-dispute-closed-won" | "outbox-11-dispute-closed-lost" => &DISPUTE_CLOSED_KEYS,
        "outbox-12-dispute-closed-deadline" => &DISPUTE_CLOSED_DEADLINE_KEYS,
        "outbox-13-cashout-paid" | "outbox-14-cashout-failed" => &CASHOUT_KEYS,
        "outbox-15-link-expired" => &LINK_EXPIRED_KEYS,
        other => panic!("unexpected envelope case id {other:?}"),
    }
}

#[test]
fn envelope_contract_matches_the_typescript_producers() {
    let file = load();
    assert_eq!(
        file.cases
            .iter()
            .filter(|case| case.kind == "envelope")
            .count(),
        15,
        "every producer case must be present"
    );
    assert!(
        !file.producers.is_empty(),
        "the vector must list the producer sites"
    );
    let mut covered_topics: BTreeSet<&str> = BTreeSet::new();

    for case in &file.cases {
        if case.kind != "envelope" {
            continue;
        }
        let payload = case
            .payload
            .as_ref()
            .unwrap_or_else(|| panic!("{}: envelope case has no payload", case.id));
        covered_topics.insert(case.topic.as_str());
        assert!(
            DEFAULT_KNOWN_TOPICS.contains(&case.topic.as_str()),
            "{}: {} is not a DEFAULT_KNOWN_TOPICS entry",
            case.id,
            case.topic
        );
        assert_eq!(
            case.aggregate_type,
            expected_aggregate_type(&case.topic),
            "{}: aggregateType for {}",
            case.id,
            case.topic
        );
        assert!(
            file.producers.contains(&case.producer),
            "{}: producer {:?} is missing from extras.producers",
            case.id,
            case.producer
        );

        let id_field = match case.topic.as_str() {
            "attempt.transitioned" => "attemptId",
            "link.expired" => "linkId",
            "dispute.opened" | "dispute.closed" => "disputeId",
            "cashout.paid" | "cashout.failed" => "cashoutId",
            other => panic!("{}: unexpected topic {other}", case.id),
        };
        assert_eq!(
            payload.get(id_field).and_then(Value::as_str),
            Some(case.aggregate_id.as_str()),
            "{}: payload.{id_field} must equal aggregateId",
            case.id
        );

        if case.topic == "attempt.transitioned" {
            let payload_merchant = payload.get("merchantId").and_then(Value::as_str);
            assert_eq!(
                case.merchant_id.as_deref(),
                payload_merchant,
                "{}: envelope merchantId must mirror payload.merchantId",
                case.id
            );
            let total = payload
                .get("totalChargedAmount")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{}: no totalChargedAmount", case.id));
            let total = decimal(total, &case.id);
            assert!(
                total.scale() <= 4,
                "{}: totalChargedAmount {} has more than 4 dp",
                case.id,
                total
            );
            match payload.get("netMerchantAmount") {
                Some(Value::String(raw)) => {
                    let net = decimal(raw, &case.id);
                    assert!(
                        net.scale() <= 4,
                        "{}: netMerchantAmount {raw} has more than 4 dp",
                        case.id
                    );
                }
                Some(Value::Null) => assert_eq!(
                    case.id, "outbox-07-attempt-terminal-aml-void",
                    "{}: only the AML void may carry a null netMerchantAmount",
                    case.id
                ),
                other => panic!("{}: bad netMerchantAmount {other:?}", case.id),
            }
            let occurred_at = payload
                .get("occurredAt")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{}: no occurredAt", case.id));
            assert_iso_millis(occurred_at, &case.id);
        } else if case.topic == "link.expired" {
            assert!(
                case.merchant_id.is_some(),
                "{}: a link event must carry a merchant for the fan-out",
                case.id
            );
            let expired_at = payload
                .get("expiredAt")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{}: no expiredAt", case.id));
            assert_iso_millis(expired_at, &case.id);
        } else {
            assert!(
                case.merchant_id.is_some(),
                "{}: merchant-level events need a merchant",
                case.id
            );
            let occurred_at = payload
                .get("occurredAt")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{}: no occurredAt", case.id));
            assert_iso_millis(occurred_at, &case.id);
            let amount = payload
                .get("amount")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{}: no amount", case.id));
            let (_, fraction) = amount
                .rsplit_once('.')
                .unwrap_or_else(|| panic!("{}: amount {amount:?} has no fraction", case.id));
            assert_eq!(
                fraction.len(),
                4,
                "{}: amount {amount:?} must be toFixed(4)",
                case.id
            );
            let _ = decimal(amount, &case.id);
        }

        let keys = bytes_keys(payload);
        assert_eq!(
            keys,
            expected_payload_keys(&case.id).to_vec(),
            "{}: payload key order drifted from the TypeScript producer",
            case.id
        );
        assert_eq!(
            case.webhook_event_type.as_deref(),
            pg_workers::webhook_event_type_of(&case.topic, payload),
            "{}: webhook event type (pg_workers::webhook_fanout)",
            case.id
        );

        let row = case
            .row
            .as_ref()
            .unwrap_or_else(|| panic!("{}: no captured enqueueOutboxEvent row", case.id));
        assert_eq!(row.topic, case.topic, "{}: row.topic", case.id);
        assert_eq!(
            row.aggregate_type, case.aggregate_type,
            "{}: row.aggregateType",
            case.id
        );
        assert_eq!(
            row.aggregate_id, case.aggregate_id,
            "{}: row.aggregateId",
            case.id
        );
        assert_eq!(
            row.merchant_id, case.merchant_id,
            "{}: row.merchantId",
            case.id
        );
        assert_eq!(
            row.payload_json, *payload,
            "{}: the writer must persist the payload unchanged",
            case.id
        );
        assert_eq!(
            row.created_at, "2026-11-29T10:00:05.000Z",
            "{}: the writer createdAt must be the fixed clock",
            case.id
        );
    }

    // The six merchant-webhook topics are covered; the other five known topics are internal.
    const INTERNAL_TOPICS: [&str; 6] = [
        "ledger.entry_posted",
        "merchant.updated",
        "kyb.document_uploaded",
        "reconciliation.completed",
        "config.invalidated",
        // Rust-side chargeback reversal topic (no TypeScript producer vector).
        "payment.reversed",
    ];
    for topic in DEFAULT_KNOWN_TOPICS {
        assert!(
            covered_topics.contains(topic) || INTERNAL_TOPICS.contains(topic),
            "known topic {topic} has no vector case and is not listed as internal"
        );
    }
}

#[test]
fn attempt_transitioned_terminal_payloads_match_the_rust_builder() {
    let file = load();
    let mut built_cases = 0;
    for case in &file.cases {
        if case.kind != "envelope" || case.topic != "attempt.transitioned" {
            continue;
        }
        let payload = case.payload.as_ref().expect("payload");
        if payload.get("event").and_then(Value::as_str) != Some("terminal") {
            assert_eq!(
                payload.get("event").and_then(Value::as_str),
                Some("created"),
                "{}: unexpected attempt event",
                case.id
            );
            assert_eq!(
                case.id, "outbox-01-attempt-created",
                "{}: only the repository creator writes a created event",
                case.id
            );
            continue;
        }

        let net = match payload.get("netMerchantAmount") {
            Some(Value::String(raw)) => raw.as_str(),
            Some(Value::Null) => {
                // The builder takes &str and cannot write null; the vector records the AML-void gap.
                assert_eq!(
                    case.id, "outbox-07-attempt-terminal-aml-void",
                    "{}: only the AML void may carry a null netMerchantAmount",
                    case.id
                );
                continue;
            }
            other => panic!("{}: bad netMerchantAmount {other:?}", case.id),
        };
        let attempt_id = payload
            .get("attemptId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("{}: no attemptId", case.id));
        let merchant_id = case
            .merchant_id
            .as_deref()
            .map(|raw| parse_uuid(raw, &case.id));
        let route_id = payload
            .get("routeId")
            .and_then(Value::as_str)
            .map(|raw| parse_uuid(raw, &case.id));
        let occurred_at = payload
            .get("occurredAt")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("{}: no occurredAt", case.id));

        let built = OutboxEnvelope::attempt_transitioned(AttemptTransition {
            attempt_id: parse_uuid(attempt_id, &case.id),
            merchant_id,
            route_id,
            currency: payload
                .get("currency")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{}: no currency", case.id)),
            status: payload
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{}: no status", case.id)),
            substatus: payload.get("substatus").and_then(Value::as_str),
            total_charged_amount: payload
                .get("totalChargedAmount")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{}: no totalChargedAmount", case.id)),
            net_merchant_amount: net,
            occurred_at: parse_time(occurred_at, &case.id),
        });

        assert_eq!(
            built.topic, case.topic,
            "{}: builder topic must be attempt.transitioned",
            case.id
        );
        assert_eq!(
            built.aggregate_type, case.aggregate_type,
            "{}: builder aggregateType",
            case.id
        );
        assert_eq!(
            built.aggregate_id, case.aggregate_id,
            "{}: builder aggregateId",
            case.id
        );
        assert_eq!(
            built.merchant_id.map(|id| id.to_string()),
            case.merchant_id,
            "{}: builder merchantId",
            case.id
        );
        assert_eq!(
            &built.payload, payload,
            "{}: builder payload differs from the TypeScript producer",
            case.id
        );
        assert_eq!(
            bytes_keys(&built.payload),
            expected_payload_keys(&case.id).to_vec(),
            "{}: builder payload key order",
            case.id
        );
        built_cases += 1;
    }
    assert_eq!(
        built_cases, 5,
        "terminal attempt payloads with a string netMerchantAmount must all use the builder"
    );
}

#[test]
fn attempt_read_model_batch_matches_the_typescript_aggregator() {
    let file = load();
    let batch = file
        .cases
        .iter()
        .find(|case| case.id == "outbox-90-attempt-read-model-batch")
        .expect("the read-model batch case");
    assert_eq!(batch.kind, "read-model-batch");
    assert_eq!(batch.events.len(), 6, "batch event count");
    let expected = batch.expected_deltas.as_ref().expect("expectedDeltas");

    let events: Vec<OutboxEnvelope> = batch
        .events
        .iter()
        .map(|event| OutboxEnvelope {
            id: String::new(),
            topic: event.topic.clone(),
            aggregate_type: event.aggregate_type.clone(),
            aggregate_id: event.aggregate_id.clone(),
            merchant_id: event
                .merchant_id
                .as_deref()
                .map(|raw| parse_uuid(raw, "batch event merchantId")),
            payload: event.payload.clone(),
        })
        .collect();
    let deltas = aggregate_attempt_transitions(&events);

    assert_eq!(
        deltas.merchants.len(),
        expected.merchants.len(),
        "merchant delta row count"
    );
    for (actual, vector) in deltas.merchants.iter().zip(&expected.merchants) {
        assert_eq!(
            actual.merchant_id.to_string(),
            vector.merchant_id,
            "merchant delta order/identity"
        );
        assert_eq!(
            actual.day.format("%Y-%m-%d").to_string(),
            vector.day,
            "{}: merchant day",
            vector.merchant_id
        );
        assert_eq!(actual.currency, vector.currency, "currency");
        assert_eq!(
            actual.attempt_count, vector.attempt_count,
            "{}: merchant attemptCount",
            vector.day
        );
        assert_eq!(
            actual.success_count, vector.success_count,
            "{}: merchant successCount",
            vector.day
        );
        assert_eq!(
            actual.failure_count, vector.failure_count,
            "{}: merchant failureCount",
            vector.day
        );
        assert_eq!(
            actual.gross_amount,
            decimal(&vector.gross_amount, "grossAmount"),
            "{}: merchant grossAmount",
            vector.day
        );
        assert_eq!(
            actual.net_amount,
            decimal(&vector.net_amount, "netAmount"),
            "{}: merchant netAmount",
            vector.day
        );
        assert_eq!(
            actual.success_amount,
            decimal(&vector.success_amount, "successAmount"),
            "{}: merchant successAmount",
            vector.day
        );
        assert_eq!(
            actual.success_net_amount,
            decimal(&vector.success_net_amount, "successNetAmount"),
            "{}: merchant successNetAmount",
            vector.day
        );
    }

    assert_eq!(
        deltas.routes.len(),
        expected.routes.len(),
        "route delta row count"
    );
    for (actual, vector) in deltas.routes.iter().zip(&expected.routes) {
        assert_eq!(
            actual.route_id.to_string(),
            vector.route_id,
            "route delta order/identity"
        );
        assert_eq!(
            actual.day.format("%Y-%m-%d").to_string(),
            vector.day,
            "{}: route day",
            vector.route_id
        );
        assert_eq!(actual.currency, vector.currency, "currency");
        assert_eq!(
            actual.attempt_count, vector.attempt_count,
            "{}: route attemptCount",
            vector.day
        );
        assert_eq!(
            actual.success_count, vector.success_count,
            "{}: route successCount",
            vector.day
        );
        assert_eq!(
            actual.volume_amount,
            decimal(&vector.volume_amount, "volumeAmount"),
            "{}: route volumeAmount",
            vector.day
        );
    }

    // The batch includes one event whose payload merchant is null and whose envelope supplies it.
    let fallback = expected
        .merchants
        .iter()
        .find(|row| row.failure_count > 0)
        .expect("a failure delta");
    assert_eq!(
        fallback.failure_count, 1,
        "the null-payload-merchant event must fold through the envelope merchant"
    );
}

#[test]
fn webhook_constants_match_pg_egress() {
    let file = load();
    let types: Vec<&str> = pg_egress::WebhookEventType::subscribable()
        .iter()
        .map(|event| event.as_str())
        .collect();
    assert_eq!(
        file.webhook_event_types, types,
        "WEBHOOK_EVENT_TYPES drifted from pg-egress"
    );
    assert_eq!(
        file.webhook_event_types,
        pg_workers::WEBHOOK_EVENT_TYPES.to_vec(),
        "WEBHOOK_EVENT_TYPES drifted from pg_workers::webhook_fanout"
    );
    assert_eq!(
        file.webhook_test_event,
        pg_egress::WEBHOOK_TEST_EVENT,
        "WEBHOOK_TEST_EVENT"
    );
    assert_eq!(
        file.webhook_retry_delays_ms,
        pg_egress::WEBHOOK_RETRY_DELAYS_MS.to_vec(),
        "WEBHOOK_RETRY_DELAYS_MS"
    );
    assert_eq!(
        file.webhook_max_attempts,
        pg_egress::WEBHOOK_MAX_ATTEMPTS,
        "WEBHOOK_MAX_ATTEMPTS"
    );
}
