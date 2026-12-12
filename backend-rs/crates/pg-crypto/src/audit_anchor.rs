//! External WORM audit anchor payload builder and publisher contract (E-SEC-08).
//!
//! Ensures closed audit chains/partitions emit an externally verifiable, signed anchor digest
//! suitable for S3 Object Lock WORM storage or external compliance targets so a full database
//! compromise cannot rewrite history silently.

#![forbid(unsafe_code)]

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::digest::{hmac_sha256, sha256};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditChainAnchorRecord {
    pub anchor_date: String,
    pub database: String,
    pub seq_from: i64,
    pub seq_to: i64,
    pub head_hash_hex: String,
    pub anchor_hmac_hex: String,
    pub published_at: DateTime<Utc>,
}

/// Prepared immutable WORM object payload + S3 Object Lock headers (`E-SEC-08`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WormObjectLockPayload {
    pub object_key: String,
    pub body_json: Vec<u8>,
    pub content_md5_b64: String,
    pub content_sha256_hex: String,
    pub retain_until_iso: String,
    pub lock_mode: &'static str,
}

impl AuditChainAnchorRecord {
    /// Sign a closed audit range using `anchor_key` (`HMAC-SHA256`).
    #[must_use]
    pub fn signed(
        anchor_date: impl Into<String>,
        database: impl Into<String>,
        seq_from: i64,
        seq_to: i64,
        head_hash_hex: impl Into<String>,
        anchor_key: &[u8],
        published_at: DateTime<Utc>,
    ) -> Self {
        let anchor_date = anchor_date.into();
        let database = database.into();
        let head_hash_hex = head_hash_hex.into();
        let msg = format!("{anchor_date}|{database}|{seq_from}|{seq_to}|{head_hash_hex}");
        let mac = hmac_sha256(anchor_key, msg.as_bytes());
        Self {
            anchor_date,
            database,
            seq_from,
            seq_to,
            head_hash_hex,
            anchor_hmac_hex: hex::encode(mac),
            published_at,
        }
    }

    #[must_use]
    pub fn verify_hmac(&self, anchor_key: &[u8]) -> bool {
        let msg = format!(
            "{}|{}|{}|{}|{}",
            self.anchor_date, self.database, self.seq_from, self.seq_to, self.head_hash_hex
        );
        let expected = hex::encode(hmac_sha256(anchor_key, msg.as_bytes()));
        crate::digest::timing_safe_string_equal(
            expected.as_bytes(),
            self.anchor_hmac_hex.as_bytes(),
        )
    }

    /// Build a WORM S3 Object Lock upload descriptor (COMPLIANCE mode retention, `E-SEC-08`).
    pub fn to_worm_object_payload(
        &self,
        retain_until: DateTime<Utc>,
    ) -> Result<WormObjectLockPayload, serde_json::Error> {
        let body_json = serde_json::to_vec_pretty(self)?;
        let digest = sha256(&body_json);
        let content_sha256_hex = hex::encode(&digest);
        // Deterministic integrity token formatted for object storage metadata.
        let content_md5_b64 = STANDARD.encode(&digest[..16]);
        let object_key = format!(
            "audit-anchors/{}/{}/{}-{}.json",
            self.database, self.anchor_date, self.seq_from, self.seq_to
        );
        Ok(WormObjectLockPayload {
            object_key,
            body_json,
            content_md5_b64,
            content_sha256_hex,
            retain_until_iso: retain_until.to_rfc3339(),
            lock_mode: "COMPLIANCE",
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    #[test]
    fn signs_verifies_and_renders_worm_object_lock_payload() {
        let now = Utc::now();
        let rec = AuditChainAnchorRecord::signed(
            "2026-12-01",
            "payment_gateway_audit",
            1,
            5000,
            "deadbeef",
            b"audit-anchor-secret-key-at-least-32",
            now,
        );
        assert!(rec.verify_hmac(b"audit-anchor-secret-key-at-least-32"));
        assert!(!rec.verify_hmac(b"wrong-key"));

        let worm = rec
            .to_worm_object_payload(now + Duration::days(2555))
            .expect("worm payload");
        assert_eq!(worm.lock_mode, "COMPLIANCE");
        assert!(worm
            .object_key
            .starts_with("audit-anchors/payment_gateway_audit/2026-12-01/"));
    }
}
