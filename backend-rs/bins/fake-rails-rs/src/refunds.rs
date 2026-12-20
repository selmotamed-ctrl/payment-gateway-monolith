//! Durable provider refund records.
//!
//! Every logical refund against an emulated provider is persisted once with a stable, globally
//! unique `provider_refund_ref`. Replays carrying the same request identity (the core's
//! `adjustment_id`, or `Idempotency-Key` for direct provider API callers) return the stored
//! response and reference, even after a process restart or after the HTTP idempotency cache TTL
//! has elapsed. The unique constraints on `(execution_plane, gateway_code, transaction_id,
//! request_identity)` and `provider_refund_ref` are the database-level guarantee.

#![forbid(unsafe_code)]

use crate::db::{int, now_iso, text};
use crate::error::{ApiError, ApiResult};
use crate::sql_compat::Connection;

/// Immutable idempotency identity computed for one refund request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundRequestIdentity {
    /// Canonical key persisted on the refund row (`adjustment:<id>`, `idempotency:<key>`, or a
    /// fresh `request:<uuid>` for an identity-less request).
    pub identity: String,
    /// Fingerprint of method/path/query/body used to reject a reused identity with different
    /// parameters.
    pub request_hash: String,
}

impl RefundRequestIdentity {
    #[must_use]
    pub fn new(identity_source: &str, identity_value: &str, fingerprint_material: &str) -> Self {
        Self {
            identity: format!("{identity_source}:{identity_value}"),
            request_hash: crate::crypto::sha256_hex(fingerprint_material.as_bytes()),
        }
    }
}

/// The stored response of an existing logical refund.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRefund {
    pub request_hash: String,
    pub response_status: i64,
    pub response_json: String,
    pub provider_refund_ref: String,
}

/// Serializes refund mutations of one transaction row across PostgreSQL writer connections.
/// The row lock is acquired before the durable-refund replay check so the second of two
/// concurrent identical refunds observes the first committed `fake_refunds` row and replays it
/// instead of racing the status CAS (`409 INVALID_STATE`) or the unique refund identity index.
pub fn lock_transaction_for_refund(connection: &Connection, transaction_id: &str) -> ApiResult<()> {
    if !connection.is_postgres() {
        return Ok(());
    }
    let mut statement =
        connection.prepare_cached("SELECT id FROM fake_transactions WHERE id = ? FOR UPDATE")?;
    let mut rows = statement.query(crate::params![text(transaction_id)])?;
    let _ = rows.next()?;
    Ok(())
}

/// Looks up one refund by its durable identity within the caller's transaction/connection.
pub fn find_refund_conn(
    connection: &Connection,
    execution_plane: &str,
    gateway_code: &str,
    transaction_id: &str,
    request_identity: &str,
) -> ApiResult<Option<StoredRefund>> {
    let mut statement = connection.prepare_cached(
        "SELECT request_hash, response_status, response_json, provider_refund_ref
           FROM fake_refunds
          WHERE execution_plane = ? AND gateway_code = ? AND transaction_id = ?
            AND request_identity = ?",
    )?;
    let mut rows = statement.query(crate::params![
        text(execution_plane),
        text(gateway_code),
        text(transaction_id),
        text(request_identity),
    ])?;
    match rows.next()? {
        Some(row) => Ok(Some(StoredRefund {
            request_hash: row.get("request_hash")?,
            response_status: row.get("response_status")?,
            response_json: row.get("response_json")?,
            provider_refund_ref: row.get("provider_refund_ref")?,
        })),
        None => Ok(None),
    }
}

/// Resolves a replay/conflict decision for a refund request. Returns `Ok(Some(stored))` when the
/// exact same request completed earlier; a reused identity with a different fingerprint is a
/// `409 IDEMPOTENCY_CONFLICT`.
pub fn replay_or_conflict_conn(
    connection: &Connection,
    execution_plane: &str,
    gateway_code: &str,
    transaction_id: &str,
    request: &RefundRequestIdentity,
) -> ApiResult<Option<StoredRefund>> {
    let Some(stored) = find_refund_conn(
        connection,
        execution_plane,
        gateway_code,
        transaction_id,
        &request.identity,
    )?
    else {
        return Ok(None);
    };
    if stored.request_hash != request.request_hash {
        return Err(ApiError::new(
            409,
            "IDEMPOTENCY_CONFLICT",
            "The refund identity was already used with a different request",
        )
        .with_details(serde_json::json!({
            "providerRefundRef": stored.provider_refund_ref,
        })));
    }
    Ok(Some(stored))
}

/// Immutable refund scope + request identity, cloned into async transaction closures.
#[derive(Debug, Clone)]
pub struct RefundScope {
    pub transaction_id: String,
    pub execution_plane: String,
    pub gateway_code: String,
    pub rail_code: String,
    pub our_reference: String,
    pub provider_reference: String,
    pub currency: String,
    pub request: RefundRequestIdentity,
}

impl RefundScope {
    pub fn replay(&self, connection: &Connection) -> ApiResult<Option<StoredRefund>> {
        replay_or_conflict_conn(
            connection,
            &self.execution_plane,
            &self.gateway_code,
            &self.transaction_id,
            &self.request,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn persist(
        &self,
        connection: &Connection,
        provider_refund_ref: &str,
        amount_lyd: &str,
        status: &str,
        response_status: i64,
        response_json: &str,
    ) -> ApiResult<()> {
        let id = crate::db::uuid_v7();
        insert_refund_conn(
            connection,
            &NewRefund {
                id: &id,
                transaction_id: &self.transaction_id,
                execution_plane: &self.execution_plane,
                gateway_code: &self.gateway_code,
                rail_code: &self.rail_code,
                our_reference: &self.our_reference,
                provider_reference: &self.provider_reference,
                provider_refund_ref,
                request: &self.request,
                amount_lyd,
                currency: &self.currency,
                status,
                response_status,
                response_json,
            },
        )
    }
}

/// Fields of one newly completed logical refund.
#[derive(Clone, Copy)]
pub struct NewRefund<'a> {
    pub id: &'a str,
    pub transaction_id: &'a str,
    pub execution_plane: &'a str,
    pub gateway_code: &'a str,
    pub rail_code: &'a str,
    pub our_reference: &'a str,
    pub provider_reference: &'a str,
    pub provider_refund_ref: &'a str,
    pub request: &'a RefundRequestIdentity,
    pub amount_lyd: &'a str,
    pub currency: &'a str,
    pub status: &'a str,
    pub response_status: i64,
    pub response_json: &'a str,
}

/// Persists one newly completed refund. The caller must run this in the same transaction as the
/// transaction/account mutation and webhook enqueue so a crash cannot split them.
pub fn insert_refund_conn(connection: &Connection, refund: &NewRefund<'_>) -> ApiResult<()> {
    let now = now_iso();
    connection.execute(
        "INSERT INTO fake_refunds
           (id, transaction_id, execution_plane, gateway_code, rail_code, our_reference,
            provider_reference, provider_refund_ref, request_identity, request_hash, amount_lyd,
            currency, status, response_status, response_json, created_at, updated_at)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        crate::params![
            text(refund.id),
            text(refund.transaction_id),
            text(refund.execution_plane),
            text(refund.gateway_code),
            text(refund.rail_code),
            text(refund.our_reference),
            text(refund.provider_reference),
            text(refund.provider_refund_ref),
            text(refund.request.identity.clone()),
            text(refund.request.request_hash.clone()),
            text(refund.amount_lyd),
            text(refund.currency),
            text(refund.status),
            int(refund.response_status),
            text(refund.response_json),
            text(now.clone()),
            text(now),
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn refund_identity_and_unique_reference_constraints_are_durable() {
        let db = Db::open_with_zone(":memory:", crate::clock::BusinessZone::TRIPOLI).expect("db");
        let now = now_iso();
        db.execute(
            "INSERT INTO fake_transactions (id, gateway_code, rail_code, execution_plane, env,
                our_reference, provider_reference, requested_amount_wire, normalized_amount_lyd,
                gateway_fee_lyd, currency, collection_mode, status, created_at, updated_at)
             VALUES ('tx-1','edfali','edfali','SANDBOX','SANDBOX','REF-1','PR-1','10.00','10.0000',
                '0.0000','LYD','OTP_PULL','PAID',?,?)",
            vec![text(now.clone()), text(now)],
        )
        .expect("tx");
        let request = RefundRequestIdentity::new("adjustment", "adj-1", "POST /refund");
        let new_refund = NewRefund {
            id: "rf-1",
            transaction_id: "tx-1",
            execution_plane: "SANDBOX",
            gateway_code: "edfali",
            rail_code: "edfali",
            our_reference: "REF-1",
            provider_reference: "PR-1",
            provider_refund_ref: "RF-PR-1-abc",
            request: &request,
            amount_lyd: "4.0000",
            currency: "LYD",
            status: "PARTIALLY_REFUNDED",
            response_status: 200,
            response_json: r#"{"status":"PARTIALLY_REFUNDED"}"#,
        };
        db.transaction(|connection| {
            insert_refund_conn(connection, &new_refund)?;
            let replay =
                replay_or_conflict_conn(connection, "SANDBOX", "edfali", "tx-1", &request)?
                    .expect("stored");
            assert_eq!(replay.provider_refund_ref, "RF-PR-1-abc");
            // Same identity with a different fingerprint conflicts.
            let changed = RefundRequestIdentity::new("adjustment", "adj-1", "POST /other");
            let error = replay_or_conflict_conn(connection, "SANDBOX", "edfali", "tx-1", &changed)
                .expect_err("conflict");
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
            // A second row with the same provider_refund_ref violates the unique constraint.
            let other_request = RefundRequestIdentity::new("adjustment", "adj-2", "x");
            let mut duplicate = new_refund;
            duplicate.request = &other_request;
            duplicate.id = "rf-2";
            duplicate.provider_refund_ref = "RF-PR-1-abc";
            assert!(insert_refund_conn(connection, &duplicate).is_err());
            Ok(())
        })
        .expect("transaction");
    }
}
