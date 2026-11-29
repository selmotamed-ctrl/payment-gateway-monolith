//! The stored-callback retry handler (`InboundInboxWorker`).
//!
//! The checkout ingress verifies and applies a callback inline; when the failure is transient it
//! leaves `processed_at` NULL for the inbox. This adapter hands the persisted row back to the real
//! checkout verifier (`retry_stored_inbound`) instead of re-implementing signature verification.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use pg_workers::inbox::{InboundError, InboundEventHandler, InboundEventRow, InboundOutcome};
use sqlx::PgPool;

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
            }),
            StoredInboundResult::Retryable(reason) => Err(InboundError::retryable(reason)),
            StoredInboundResult::Failed(reason) => Err(InboundError::terminal(reason)),
        }
    }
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
}
