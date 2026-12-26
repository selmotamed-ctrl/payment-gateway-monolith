//! Strict inbound callback authentication policy & replay window guard (E-SEC-09).
//!
//! Enforces per-gateway callback signature verification BEFORE processing (`401` fail-closed on
//! missing/invalid signature) together with timestamp freshness and nonce replay protection.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::digest::{hmac_sha256, timing_safe_string_equal};
use crate::webhooks::verify_standard_webhook_at;

/// Per-gateway callback signature enforcement mode (`E-SEC-09`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InboundSignaturePolicy {
    RequiredStandardWebhook,
    RequiredHmacSha256Hex,
    OptionalLegacy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundAuthError {
    MissingSignature,
    InvalidSignature,
    TimestampOutOfWindow,
    ReplayDetected,
    MisconfiguredSecret,
}

impl std::fmt::Display for InboundAuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingSignature => f.write_str("Inbound callback signature header is missing"),
            Self::InvalidSignature => f.write_str("Inbound callback signature is invalid"),
            Self::TimestampOutOfWindow => {
                f.write_str("Inbound callback timestamp is outside the replay tolerance window")
            }
            Self::ReplayDetected => f.write_str("Inbound callback nonce was already seen"),
            Self::MisconfiguredSecret => {
                f.write_str("Inbound callback verification secret is not configured")
            }
        }
    }
}

impl std::error::Error for InboundAuthError {}

/// Parameters for verifying one incoming callback against [`InboundSignaturePolicy`].
#[derive(Debug, Clone, Copy)]
pub struct InboundCallbackInput<'a> {
    pub body: &'a str,
    pub signature_header: Option<&'a str>,
    pub nonce_or_id: Option<&'a str>,
    pub timestamp_seconds: Option<i64>,
    pub tolerance_seconds: i64,
    pub now: DateTime<Utc>,
}

fn is_timestamp_within_window(now_seconds: i64, ts_seconds: i64, tolerance_seconds: i64) -> bool {
    if tolerance_seconds < 0 {
        return false;
    }
    now_seconds.abs_diff(ts_seconds) <= tolerance_seconds.unsigned_abs()
}

/// Verify callback authentication strictly per gateway `policy` (`E-SEC-09`).
pub fn verify_inbound_callback(
    policy: InboundSignaturePolicy,
    secrets: &[String],
    input: InboundCallbackInput<'_>,
) -> Result<(), InboundAuthError> {
    if policy == InboundSignaturePolicy::OptionalLegacy && input.signature_header.is_none() {
        return Ok(());
    }
    if secrets.is_empty() {
        return Err(InboundAuthError::MisconfiguredSecret);
    }
    let sig = input
        .signature_header
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(InboundAuthError::MissingSignature)?;

    match policy {
        InboundSignaturePolicy::RequiredStandardWebhook
        | InboundSignaturePolicy::OptionalLegacy => {
            let id = input
                .nonce_or_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(InboundAuthError::MissingSignature)?;
            let ts = input
                .timestamp_seconds
                .ok_or(InboundAuthError::TimestampOutOfWindow)?;
            if !is_timestamp_within_window(input.now.timestamp(), ts, input.tolerance_seconds) {
                return Err(InboundAuthError::TimestampOutOfWindow);
            }
            let ts_str = ts.to_string();
            if verify_standard_webhook_at(
                Some(id),
                Some(&ts_str),
                Some(sig),
                input.body,
                secrets,
                input.tolerance_seconds,
                input.now.timestamp(),
            ) {
                Ok(())
            } else {
                Err(InboundAuthError::InvalidSignature)
            }
        }
        InboundSignaturePolicy::RequiredHmacSha256Hex => {
            if let Some(ts) = input.timestamp_seconds {
                if !is_timestamp_within_window(input.now.timestamp(), ts, input.tolerance_seconds) {
                    return Err(InboundAuthError::TimestampOutOfWindow);
                }
            }
            let signed_payload = match input.timestamp_seconds {
                Some(ts) => format!("{ts}.{}", input.body),
                None => input.body.to_owned(),
            };
            let normalized_sig = sig.strip_prefix("sha256=").unwrap_or(sig);
            let ok = secrets.iter().any(|secret| {
                let mac = hmac_sha256(secret.as_bytes(), signed_payload.as_bytes());
                timing_safe_string_equal(hex::encode(mac).as_bytes(), normalized_sig.as_bytes())
            });
            if ok {
                Ok(())
            } else {
                Err(InboundAuthError::InvalidSignature)
            }
        }
    }
}

/// Bounded in-memory replay nonce cache (backed durably by Redis/DB `inbound_events` in runtime).
#[derive(Debug, Default)]
pub struct ReplayNonceWindow {
    seen: BTreeMap<String, DateTime<Utc>>,
    ttl: Duration,
}

impl ReplayNonceWindow {
    #[must_use]
    pub fn new(ttl_seconds: i64) -> Self {
        Self {
            seen: BTreeMap::new(),
            ttl: Duration::seconds(ttl_seconds.max(1)),
        }
    }

    pub fn check_and_record(
        &mut self,
        nonce: &str,
        now: DateTime<Utc>,
    ) -> Result<(), InboundAuthError> {
        self.seen.retain(|_, exp| *exp > now);
        if self.seen.contains_key(nonce) {
            return Err(InboundAuthError::ReplayDetected);
        }
        self.seen.insert(nonce.to_owned(), now + self.ttl);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webhooks::{sign_standard_webhook, standard_webhook_secret};

    #[test]
    fn fails_closed_on_missing_bad_or_replayed_signature() {
        let now = Utc::now();
        let ts = now.timestamp();
        let sec = standard_webhook_secret();
        let body = r#"{"tx":"123","status":"PAID"}"#;
        let sig = sign_standard_webhook("msg-1", ts, body, &sec).expect("sign");

        assert_eq!(
            verify_inbound_callback(
                InboundSignaturePolicy::RequiredStandardWebhook,
                std::slice::from_ref(&sec),
                InboundCallbackInput {
                    body,
                    signature_header: None,
                    nonce_or_id: Some("msg-1"),
                    timestamp_seconds: Some(ts),
                    tolerance_seconds: 300,
                    now,
                },
            ),
            Err(InboundAuthError::MissingSignature)
        );
        assert!(verify_inbound_callback(
            InboundSignaturePolicy::RequiredStandardWebhook,
            std::slice::from_ref(&sec),
            InboundCallbackInput {
                body,
                signature_header: Some(&sig),
                nonce_or_id: Some("msg-1"),
                timestamp_seconds: Some(ts),
                tolerance_seconds: 300,
                now,
            },
        )
        .is_ok());

        let mut replay = ReplayNonceWindow::new(300);
        assert!(replay.check_and_record("msg-1", now).is_ok());
        assert_eq!(
            replay.check_and_record("msg-1", now),
            Err(InboundAuthError::ReplayDetected)
        );
    }

    #[test]
    fn rejects_extreme_timestamps_without_overflow() {
        let now = DateTime::<Utc>::from_timestamp(1_700_000_000, 0).expect("now");
        let sec = standard_webhook_secret();
        let body = r#"{"ok":true}"#;
        let wrapping_ts = now.timestamp().wrapping_sub(i64::MIN);

        for policy in [
            InboundSignaturePolicy::RequiredStandardWebhook,
            InboundSignaturePolicy::RequiredHmacSha256Hex,
        ] {
            for ts in [i64::MIN, wrapping_ts, i64::MAX] {
                assert_eq!(
                    verify_inbound_callback(
                        policy,
                        std::slice::from_ref(&sec),
                        InboundCallbackInput {
                            body,
                            signature_header: Some("deadbeef"),
                            nonce_or_id: Some("msg-1"),
                            timestamp_seconds: Some(ts),
                            tolerance_seconds: 300,
                            now,
                        },
                    ),
                    Err(InboundAuthError::TimestampOutOfWindow)
                );
            }
            assert_eq!(
                verify_inbound_callback(
                    policy,
                    std::slice::from_ref(&sec),
                    InboundCallbackInput {
                        body,
                        signature_header: Some("deadbeef"),
                        nonce_or_id: Some("msg-1"),
                        timestamp_seconds: Some(now.timestamp()),
                        tolerance_seconds: -1,
                        now,
                    },
                ),
                Err(InboundAuthError::TimestampOutOfWindow)
            );
        }
    }
}
