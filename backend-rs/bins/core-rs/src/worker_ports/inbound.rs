//! The stored-callback retry handler (`InboundInboxWorker`).
//!
//! The checkout ingress verifies and applies a callback inline; when the failure is transient it
//! leaves `processed_at` NULL for the inbox. This adapter hands the persisted row back to the real
//! checkout verifier (`retry_stored_inbound`) instead of re-implementing signature verification.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use pg_workers::inbox::{
    InboundError, InboundEventHandler, InboundEventRow, InboundEventV2Row, InboundOutcome,
};
use sqlx::{PgPool, Row};

use crate::routes::checkout::inbound_writes::{
    retry_stored_inbound, StoredInboundEvent, StoredInboundResult,
};
use crate::routes::checkout::service::CheckoutPorts;

/// Re-verifies and applies one persisted `inbound_events` row.
pub struct StoredInboundHandler {
    checkout: Arc<CheckoutPorts>,
    pool: PgPool,
}

impl StoredInboundHandler {
    #[must_use]
    pub fn new(checkout: Arc<CheckoutPorts>, pool: PgPool) -> Self {
        Self { checkout, pool }
    }

    fn headers(event: &InboundEventRow) -> BTreeMap<String, String> {
        event
            .redacted_headers_json
            .as_object()
            .map(|object| {
                object
                    .iter()
                    .filter_map(|(name, value)| {
                        value
                            .as_str()
                            .map(|value| (name.to_ascii_lowercase(), value.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[async_trait]
impl InboundEventHandler for StoredInboundHandler {
    async fn handle(&self, event: &InboundEventRow) -> Result<InboundOutcome, InboundError> {
        let stored = StoredInboundEvent {
            event_id: event.id,
            channel_id: event.channel_id,
            environment: event.env.clone(),
            raw_body: event.raw_body_bytes.clone(),
            headers: Self::headers(event),
            source_ip: event
                .source_ip
                .clone()
                .unwrap_or_else(|| "0.0.0.0".to_owned()),
            attempt_id: event.attempt_id,
        };
        match retry_stored_inbound(&self.checkout, &self.pool, &stored).await {
            StoredInboundResult::Processed(result) => Ok(InboundOutcome {
                processed: true,
                result: Some(result),
                signature_verified: Some(true),
                channel_id: Some(event.channel_id),
                attempt_id: event.attempt_id,
            }),
            StoredInboundResult::Retryable(reason) => Err(InboundError::retryable(reason)),
            StoredInboundResult::Failed(reason) => Err(InboundError::terminal(reason)),
        }
    }

    async fn handle_v2(&self, event: &InboundEventV2Row) -> Result<InboundOutcome, InboundError> {
        let environment = event
            .headers_json
            .get("_pg_environment")
            .and_then(|v| v.as_str())
            .unwrap_or("LIVE")
            .to_owned();
        let meta_channel_id = event
            .headers_json
            .get("_pg_channel_id")
            .and_then(|v| v.as_str())
            .and_then(|s| uuid::Uuid::parse_str(s).ok());
        let channel_id = match meta_channel_id {
            Some(id) => id,
            None => {
                // Resolve the channel inside the event's environment and execution plane; a
                // gateway code alone is not enough when a gateway has both LIVE and SANDBOX
                // channels (multi-gateway/multi-plane attribution, A14 F9/edge safety).
                let row = sqlx::query(
                    "SELECT cc.id
                       FROM confirmation_channels cc
                       JOIN gateway_versions gv ON gv.id = cc.gateway_version_id
                       JOIN gateways g ON g.id = gv.gateway_id
                       JOIN gateway_environments ge
                         ON ge.gateway_version_id = cc.gateway_version_id
                      WHERE g.code = $1
                        AND ge.env::text = $2
                        AND ge.enabled = true
                        AND cc.execution_plane::text = $2
                      ORDER BY cc.created_at DESC, cc.id DESC
                      LIMIT 1",
                )
                .bind(event.gateway_code.as_str())
                .bind(&environment)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| InboundError::retryable(format!("channel lookup failed: {e}")))?
                .ok_or_else(|| InboundError::terminal("INBOUND_CHANNEL_UNKNOWN"))?;
                row.try_get("id")
                    .map_err(|e| InboundError::terminal(format!("channel id read: {e}")))?
            }
        };
        let source_ip = event
            .headers_json
            .get("_pg_source_ip")
            .and_then(|v| v.as_str())
            .unwrap_or("0.0.0.0")
            .to_owned();
        let meta_attempt_id = event
            .headers_json
            .get("_pg_attempt_id")
            .and_then(|v| v.as_str())
            .and_then(|value| uuid::Uuid::parse_str(value).ok());
        let mut headers: BTreeMap<String, String> = event
            .headers_json
            .as_object()
            .map(|object| {
                object
                    .iter()
                    .filter(|(k, _)| !k.starts_with("_pg_"))
                    .filter_map(|(name, value)| {
                        value
                            .as_str()
                            .map(|value| (name.to_ascii_lowercase(), value.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        // The evidence anchor is the real partitioned row, not a random UUID. The result,
        // signature verdict, channel and attempt are persisted on the v2 row itself by
        // `InboundInboxWorker` (`_pg_evidence` in `headers_json`); the synthetic UUID below is
        // only a correlation token in the headers for the verifier trace (route code should
        // update `inbound_events_v2` directly for post-verify evidence).
        let evidence_id = v2_evidence_id(event.id);
        headers.insert(
            "x-pg-v2-event-id".to_owned(),
            format!("{}:{}", event.id, event.created_at),
        );
        let stored = StoredInboundEvent {
            event_id: evidence_id,
            channel_id,
            environment,
            raw_body: event.raw_body.clone(),
            headers,
            source_ip,
            attempt_id: None,
        };
        match retry_stored_inbound(&self.checkout, &self.pool, &stored).await {
            StoredInboundResult::Processed(result) => {
                // `retry_stored_inbound` only returns `Processed` after `verify_callback` accepted
                // the signature; record the verified verdict, result, channel and attempt on the
                // v2 row (inbox evidence metadata).
                Ok(InboundOutcome::processed_verified(Some(result))
                    .with_channel_id(channel_id)
                    .with_attempt_id(meta_attempt_id))
            }
            StoredInboundResult::Retryable(reason) => {
                // The handler did not establish a verified state; the queue keeps its stored flag
                // (a post-verification retry must not be marked false).
                Err(InboundError::retryable(reason))
            }
            StoredInboundResult::Failed(reason) => Err(InboundError::terminal(reason)),
        }
    }
}

/// The stable evidence UUID of one partitioned `inbound_events_v2` row (`id`).
///
/// The v2 queue has a `BIGINT` identity key; the verification evidence table is keyed by UUID, so
/// the id is mapped deterministically instead of inventing a random one. The high 64 bits carry the
/// marker `0x0000_0000_0002_0000` so a v2 evidence id can never collide with a UUIDv7 v1 event.
#[must_use]
pub fn v2_evidence_id(id: i64) -> uuid::Uuid {
    uuid::Uuid::from_u128((0x0000_0000_0002_0000_u128 << 64) | u128::from(id.max(0) as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stored_headers_are_lowercased_and_non_strings_are_ignored() {
        let event = InboundEventRow {
            id: uuid::Uuid::nil(),
            channel_id: uuid::Uuid::nil(),
            gateway_id: uuid::Uuid::nil(),
            env: "LIVE".to_owned(),
            raw_body_bytes: Vec::new(),
            redacted_headers_json: json!({
                "X-Signature": "abc",
                "content-length": 12,
            }),
            source_ip: None,
            verified: false,
            verification_error: None,
            dedupe_key: "k".to_owned(),
            attempt_id: None,
            received_at: chrono::Utc::now().naive_utc(),
            processed_at: None,
            processing_result: None,
            claimed_at: None,
            claimed_by: None,
        };
        let headers = StoredInboundHandler::headers(&event);
        assert_eq!(headers.get("x-signature").map(String::as_str), Some("abc"));
        assert!(!headers.contains_key("content-length"));
    }

    #[test]
    fn the_v2_evidence_id_is_stable_and_distinct_from_a_v1_event() {
        let id = v2_evidence_id(42);
        assert_eq!(id, v2_evidence_id(42), "the mapping is deterministic");
        assert_ne!(id, v2_evidence_id(43));
        assert_eq!(
            id.to_string(),
            "00000000-0002-0000-0000-00000000002a",
            "the high marker plus the BIGINT row id"
        );
        // A v1 UUIDv7 has version 7 in the third group; the marker is 0002.
        let v1 = uuid::Uuid::now_v7();
        assert_ne!(v1, v2_evidence_id(42));
        assert_eq!(
            v2_evidence_id(-1),
            v2_evidence_id(0),
            "negative ids clamp to zero"
        );
    }
}
