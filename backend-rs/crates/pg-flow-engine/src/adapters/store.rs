//! [`FlowStore`] over PostgreSQL.
//!
//! SQL and transaction boundaries follow `engine/runtime/attemptRepository.ts`,
//! `api/internal/checkout.ts` (`claimAttemptForConfirm`, `cancelAttemptAtomically`) and
//! `lib/storageEngine/outbox.ts`.
//!
//! Every write reads the row back through the same projection as [`FlowStore::load_attempt`], so
//! the engine sees the joined data (gateway kind, route mismatch policy, gateway settings) the
//! TypeScript `AttemptRepository` returns.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use pg_domain_flow::PaymentStatus;
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::{FromRow, PgConnection, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::adapters::{json_object, naive, parse_uuid, utc};
use crate::engine::{AML_VOID_SUBSTATUS, SUSPENSE_SETTLEMENT_SUBSTATUS};
use crate::ports::{
    Attempt, AttemptPatch, CancelOutcome, Environment, FeeBearer, FlowStore, OwnershipMode,
    StepCursor, StepLogRecord, StoreError, VaultPort,
};
use crate::schema::FlowPhase;

/// The `worker_cursors` name prefix the engine cursor is stored under.
///
/// No TypeScript table persists a step cursor (the TS engine re-runs a phase from its context), so
/// the Rust port stores the cursor in the existing worker cursor key/value table instead of asking
/// for a migration.
pub const FLOW_CURSOR_PREFIX: &str = "flow-cursor:";

/// The Vault key id of the sealed `previousResponse` of a flow cursor.
pub const FLOW_CURSOR_KEY: &str = "flow-cursor";

/// A stored cursor is sealed but the process has no cipher to open it.
const CURSOR_CIPHER_MISSING: &str = "FLOW_CURSOR_CIPHER_MISSING: the stored flow cursor is sealed but no context cipher is configured";

/// The substatus marker of an in-flight finalize (`claimFinalize`).
pub const FINALIZING_SUBSTATUS: &str = "FINALIZING";

const LOAD_ATTEMPT_SQL: &str = r#"
SELECT
    pa.id::text                                    AS id,
    pa.reference                                   AS reference,
    pa.gateway_reference                           AS gateway_reference,
    pa.merchant_id::text                           AS merchant_id,
    pa.application_id::text                        AS application_id,
    gv.gateway_id::text                            AS gateway_id,
    pa.gateway_version_id::text                    AS gateway_version_id,
    pa.route_id::text                              AS route_id,
    pa.rail_id::text                               AS rail_id,
    pa.link_id::text                               AS link_id,
    pa.credential_set_id::text                     AS credential_set_id,
    pa.wallet_id::text                             AS wallet_id,
    pa.wallet_gl_account_id::text                  AS wallet_gl_account_id,
    pa.commission_profile_id::text                 AS commission_profile_id,
    pa.sub_mode                                    AS sub_mode,
    pa.settlement_target::text                     AS settlement_target,
    g.kind::text                                   AS gateway_kind,
    pa.fee_bearer::text                            AS fee_bearer,
    CASE
        WHEN (r.cost_model->>'accrue_fee_at_confirm') IN ('true', '1')
          OR (r.cost_model->>'accrueFeeAtConfirm') IN ('true', '1')
        THEN true ELSE false
    END                                            AS fee_accrual,
    pa.status::text                                AS status,
    pa.substatus                                   AS substatus,
    pa.canonical_error                             AS canonical_error,
    trim(pa.currency)                              AS currency,
    pa.env::text                                   AS env,
    pa.requested_amount                            AS requested_amount,
    pa.total_charged_amount                        AS total_charged_amount,
    pa.settled_amount                              AS settled_amount,
    pa.gateway_fee_amount                          AS gateway_fee_amount,
    pa.surcharge_amount                            AS surcharge_amount,
    pa.platform_commission_amount                  AS platform_commission_amount,
    pa.net_merchant_amount                         AS net_merchant_amount,
    NULLIF(
        COALESCE(r.mismatch_policy->>'tolerance_amount', r.mismatch_policy->>'toleranceAmount'),
        ''
    )::numeric                                     AS mismatch_tolerance,
    pa.provider_reference                          AS provider_reference,
    pa.network_reference                           AS network_reference,
    pa.point_of_no_return                          AS point_of_no_return,
    pa.otp_attempts                                AS otp_attempts,
    gs.max_otp_attempts                            AS max_otp_attempts,
    pa.public_outputs                              AS public_outputs,
    pa.customer_fields_masked                      AS context,
    NULLIF(pa.context_ciphertext, '')              AS context_ciphertext,
    pa.ledger_entry_id::text                       AS ledger_entry_id,
    pa.terminal_at                                 AS terminal_at,
    pa.expires_at                                  AS expires_at,
    pa.created_at                                  AS created_at
FROM payment_attempts pa
JOIN gateway_versions gv ON gv.id = pa.gateway_version_id
JOIN gateways g ON g.id = gv.gateway_id
LEFT JOIN gateway_settings gs ON gs.gateway_version_id = pa.gateway_version_id
LEFT JOIN rail_routes r ON r.id = pa.route_id
WHERE pa.id = $1::uuid
"#;

const ATTEMPT_STATUSES_THAT_SET_TERMINAL: [PaymentStatus; 8] = [
    PaymentStatus::Succeeded,
    PaymentStatus::Failed,
    PaymentStatus::Expired,
    PaymentStatus::Cancelled,
    PaymentStatus::Blocked,
    PaymentStatus::PartiallyRefunded,
    PaymentStatus::Refunded,
    PaymentStatus::Disputed,
];

#[derive(Debug, FromRow)]
struct AttemptRow {
    id: String,
    reference: String,
    gateway_reference: Option<String>,
    merchant_id: Option<String>,
    application_id: Option<String>,
    gateway_id: Option<String>,
    gateway_version_id: Option<String>,
    route_id: Option<String>,
    rail_id: Option<String>,
    link_id: Option<String>,
    credential_set_id: Option<String>,
    wallet_id: Option<String>,
    wallet_gl_account_id: Option<String>,
    commission_profile_id: Option<String>,
    sub_mode: Option<String>,
    settlement_target: String,
    gateway_kind: String,
    fee_bearer: String,
    fee_accrual: bool,
    status: String,
    substatus: Option<String>,
    canonical_error: Option<String>,
    currency: String,
    env: String,
    requested_amount: Decimal,
    total_charged_amount: Decimal,
    settled_amount: Option<Decimal>,
    gateway_fee_amount: Option<Decimal>,
    surcharge_amount: Decimal,
    platform_commission_amount: Option<Decimal>,
    net_merchant_amount: Option<Decimal>,
    mismatch_tolerance: Option<Decimal>,
    provider_reference: Option<String>,
    network_reference: Option<String>,
    point_of_no_return: bool,
    otp_attempts: i32,
    max_otp_attempts: Option<i32>,
    public_outputs: Option<Value>,
    context: Value,
    context_ciphertext: Option<String>,
    ledger_entry_id: Option<String>,
    terminal_at: Option<NaiveDateTime>,
    expires_at: Option<NaiveDateTime>,
    created_at: Option<NaiveDateTime>,
}

fn ownership_mode(row: &AttemptRow) -> OwnershipMode {
    if row.gateway_kind == "INTERNAL" {
        OwnershipMode::Internal
    } else if row.settlement_target == "MERCHANT_DIRECT" {
        OwnershipMode::MerchantDirect
    } else {
        OwnershipMode::PlatformClearing
    }
}

impl TryFrom<AttemptRow> for Attempt {
    type Error = StoreError;

    fn try_from(row: AttemptRow) -> Result<Self, Self::Error> {
        let status = PaymentStatus::parse(&row.status).ok_or_else(|| {
            StoreError::Backend(format!(
                "payment_attempts {} has the unknown status '{}'",
                row.id, row.status
            ))
        })?;
        let env = Environment::parse(&row.env).ok_or_else(|| {
            StoreError::Backend(format!(
                "payment_attempts {} has the unknown environment '{}'",
                row.id, row.env
            ))
        })?;
        let fee_bearer = FeeBearer::parse(&row.fee_bearer).ok_or_else(|| {
            StoreError::Backend(format!(
                "payment_attempts {} has the unknown fee bearer '{}'",
                row.id, row.fee_bearer
            ))
        })?;
        let ownership_mode = ownership_mode(&row);
        let otp_attempts = u32::try_from(row.otp_attempts.max(0)).unwrap_or(u32::MAX);
        let max_otp_attempts = row
            .max_otp_attempts
            .and_then(|value| u32::try_from(value).ok());
        Ok(Self {
            id: row.id,
            reference: row.reference,
            gateway_reference: row.gateway_reference,
            merchant_id: row.merchant_id,
            application_id: row.application_id,
            gateway_id: row.gateway_id,
            gateway_version_id: row.gateway_version_id,
            route_id: row.route_id,
            rail_id: row.rail_id,
            link_id: row.link_id,
            credential_set_id: row.credential_set_id,
            wallet_id: row.wallet_id,
            wallet_gl_account_id: row.wallet_gl_account_id,
            commission_profile_id: row.commission_profile_id,
            sub_mode: row.sub_mode,
            customer_fingerprint: None,
            ownership_mode,
            fee_bearer,
            fee_accrual: row.fee_accrual,
            status,
            substatus: row.substatus,
            canonical_error: row.canonical_error,
            currency: row.currency,
            env,
            requested_amount: row.requested_amount,
            total_charged_amount: row.total_charged_amount,
            settled_amount: row.settled_amount,
            gateway_fee_amount: row.gateway_fee_amount,
            surcharge_amount: row.surcharge_amount,
            platform_commission_amount: row.platform_commission_amount,
            net_merchant_amount: row.net_merchant_amount,
            mismatch_tolerance: row.mismatch_tolerance,
            provider_reference: row.provider_reference,
            network_reference: row.network_reference,
            point_of_no_return: row.point_of_no_return,
            otp_attempts,
            max_otp_attempts,
            public_outputs: json_object(row.public_outputs),
            context: json_object(Some(row.context)),
            context_ciphertext: row.context_ciphertext,
            ledger_entry_id: row.ledger_entry_id,
            terminal_at: row.terminal_at.map(utc),
            expires_at: row.expires_at.map(utc),
            created_at: row.created_at.map(utc),
        })
    }
}

fn backend(error: sqlx::Error) -> StoreError {
    StoreError::Backend(format!("database error: {error}"))
}

fn uid(attempt_id: &str) -> Result<Uuid, StoreError> {
    parse_uuid(attempt_id, "attempt id").map_err(StoreError::Backend)
}

/// [`FlowStore`] on the core database.
#[derive(Clone)]
pub struct PgFlowStore {
    pool: PgPool,
    /// Seals the `previousResponse` of a step cursor; without it the response is never persisted.
    context_cipher: Option<Arc<dyn VaultPort>>,
}

impl std::fmt::Debug for PgFlowStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PgFlowStore")
            .field("sealed_cursor", &self.context_cipher.is_some())
            .finish_non_exhaustive()
    }
}

impl PgFlowStore {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            context_cipher: None,
        }
    }

    /// Seals the `previousResponse` of every saved cursor with the attempt-context Vault.
    ///
    /// The TypeScript engine keeps `previousResponse` in memory only; this port persists it so a
    /// phase can resume at the next step, and a gateway response body must never land in
    /// `worker_cursors` in clear.
    #[must_use]
    pub fn with_context_cipher(mut self, cipher: Arc<dyn VaultPort>) -> Self {
        self.context_cipher = Some(cipher);
        self
    }

    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Reads one attempt in the caller's transaction.
    pub async fn load_attempt_on(
        &self,
        conn: &mut PgConnection,
        attempt_id: &str,
    ) -> Result<Option<Attempt>, StoreError> {
        let id = uid(attempt_id)?;
        let row: Option<AttemptRow> = sqlx::query_as(LOAD_ATTEMPT_SQL)
            .bind(id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(backend)?;
        row.map(Attempt::try_from).transpose()
    }

    /// The compare-and-set write, in the caller's transaction.
    ///
    /// `expected_status` becomes `WHERE status = $expected`; zero rows is a
    /// [`StoreError::StateConflict`], exactly like `AttemptStateConflictError` in the TS repository.
    pub async fn update_attempt_on(
        &self,
        conn: &mut PgConnection,
        attempt_id: &str,
        patch: AttemptPatch,
    ) -> Result<Attempt, StoreError> {
        let id = uid(attempt_id)?;
        let expected = patch.expected_status;
        let next_status = patch.status;
        let mut builder =
            QueryBuilder::<Postgres>::new("UPDATE payment_attempts SET updated_at = now()");

        if let Some(status) = next_status {
            builder
                .push(", status = ")
                .push_bind(status.as_str())
                .push("::text::\"AttemptStatus\"");
            if status.is_terminal() {
                builder.push(
                    ", terminal_at = now(), next_check_at = NULL, \
                     first_terminal_at = COALESCE(first_terminal_at, now())",
                );
            } else if status == PaymentStatus::Unknown {
                builder.push(", first_unknown_at = COALESCE(first_unknown_at, now())");
            }
        }
        if let Some(substatus) = patch.substatus.as_deref() {
            builder.push(", substatus = ").push_bind(substatus);
        } else if patch.clear_substatus {
            builder.push(", substatus = NULL");
        }
        if let Some(error) = patch.canonical_error.as_deref() {
            builder.push(", canonical_error = ").push_bind(error);
            if patch.substatus.is_none() && !patch.clear_substatus {
                builder.push(", substatus = ").push_bind(error);
            }
        }
        if let Some(attempts) = patch.otp_attempts {
            builder
                .push(", otp_attempts = ")
                .push_bind(i32::try_from(attempts).unwrap_or(i32::MAX));
        }
        if let Some(flag) = patch.point_of_no_return {
            builder.push(", point_of_no_return = ").push_bind(flag);
        }
        if let Some(entry) = patch.ledger_entry_id.as_deref() {
            let entry = parse_uuid(entry, "ledger entry id").map_err(StoreError::Backend)?;
            builder.push(", ledger_entry_id = ").push_bind(entry);
        }
        if let Some(ciphertext) = patch.context_ciphertext.as_deref() {
            builder
                .push(", context_ciphertext = ")
                .push_bind(ciphertext);
        }
        if let Some(public) = patch.public_outputs.as_ref() {
            builder
                .push(", public_outputs = ")
                .push_bind(Value::Object(public.clone()));
        }
        if let Some(reference) = patch.provider_reference.as_deref() {
            builder.push(", provider_reference = ").push_bind(reference);
        }
        if let Some(reference) = patch.network_reference.as_deref() {
            builder.push(", network_reference = ").push_bind(reference);
        }
        if let Some(amount) = patch.settled_amount {
            builder.push(", settled_amount = ").push_bind(amount);
        }
        if let Some(amount) = patch.gateway_fee_amount {
            builder.push(", gateway_fee_amount = ").push_bind(amount);
        }
        if let Some(route_id) = patch.route_id.as_deref() {
            let route_id = parse_uuid(route_id, "route id").map_err(StoreError::Backend)?;
            builder.push(", route_id = ").push_bind(route_id);
        }
        if let Some(link_id) = patch.link_id.as_deref() {
            let link_id = parse_uuid(link_id, "link id").map_err(StoreError::Backend)?;
            builder.push(", link_id = ").push_bind(link_id);
        }

        builder.push(" WHERE id = ").push_bind(id);
        if let Some(expected) = expected {
            builder
                .push(" AND status = ")
                .push_bind(expected.as_str())
                .push("::text::\"AttemptStatus\"");
        }
        let changed = builder
            .build()
            .execute(&mut *conn)
            .await
            .map_err(backend)?
            .rows_affected();
        if changed == 0 {
            let observed: Option<String> =
                sqlx::query_scalar("SELECT status::text FROM payment_attempts WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(backend)?;
            return match observed {
                Some(observed) => Err(StoreError::StateConflict {
                    expected: expected.map_or_else(|| "row".to_owned(), |s| s.as_str().to_owned()),
                    observed,
                }),
                None => Err(StoreError::NotFound(attempt_id.to_owned())),
            };
        }
        let attempt = self
            .load_attempt_on(&mut *conn, attempt_id)
            .await?
            .ok_or_else(|| StoreError::NotFound(attempt_id.to_owned()))?;
        if next_status.is_some_and(PaymentStatus::is_terminal) {
            insert_transition_outbox(&mut *conn, &attempt).await?;
        }
        Ok(attempt)
    }

    /// `claimAttemptForConfirm` (`checkout.ts:1011-1045`) in the caller's transaction.
    pub async fn claim_authorizing_on(
        &self,
        conn: &mut PgConnection,
        attempt_id: &str,
        idempotency_key_hash: Option<&str>,
    ) -> Result<bool, StoreError> {
        let id = uid(attempt_id)?;
        let changed = match idempotency_key_hash {
            Some(hash) => sqlx::query(
                r#"
UPDATE payment_attempts
   SET status = 'AUTHORIZING'::"AttemptStatus",
       point_of_no_return = true,
       customer_fields_masked = jsonb_set(
           customer_fields_masked,
           '{confirm_idempotency_key_hash}',
           to_jsonb($2::text),
           true
       ),
       updated_at = now()
 WHERE id = $1::uuid
   AND terminal_at IS NULL
   AND status IN ('CREATED', 'INITIATING', 'AWAITING_CUSTOMER', 'VERIFYING', 'UNKNOWN')
   AND NOT (status IN ('UNKNOWN', 'VERIFYING') AND point_of_no_return = true)
   AND (
       (customer_fields_masked #>> '{confirm_idempotency_key_hash}') IS NULL
       OR (customer_fields_masked #>> '{confirm_idempotency_key_hash}') <> $2
   )
"#,
            )
            .bind(id)
            .bind(hash)
            .execute(&mut *conn)
            .await
            .map_err(backend)?
            .rows_affected(),
            None => sqlx::query(
                r#"
UPDATE payment_attempts
   SET status = 'AUTHORIZING'::"AttemptStatus",
       point_of_no_return = true,
       updated_at = now()
 WHERE id = $1::uuid
   AND terminal_at IS NULL
   AND status IN ('CREATED', 'INITIATING', 'AWAITING_CUSTOMER', 'VERIFYING', 'UNKNOWN')
   AND NOT (status IN ('UNKNOWN', 'VERIFYING') AND point_of_no_return = true)
"#,
            )
            .bind(id)
            .execute(&mut *conn)
            .await
            .map_err(backend)?
            .rows_affected(),
        };
        Ok(changed == 1)
    }

    /// `claimFinalize` (`attemptRepository.ts:139-158`) in the caller's transaction.
    ///
    /// `FAILED`/`EXPIRED` are the states a late success recovers from and always carry
    /// `terminal_at`; the status comparison alone is the single-writer guard there.
    ///
    /// The `FINALIZING` marker is itself part of the guard. The TypeScript claim runs inside the
    /// finalize transaction, so the row lock (not the marker) serializes two finalizers; this port
    /// writes the claim in its own transaction, so without the marker a concurrent verified
    /// callback would claim again and the slot would be committed twice. A marker that is still
    /// present therefore means another finalize is in flight (or one was interrupted) and the
    /// caller gets `ATTEMPT_FINALIZE_CONFLICT` instead of a second commit.
    pub async fn claim_finalize_on(
        &self,
        conn: &mut PgConnection,
        attempt_id: &str,
        expected_status: PaymentStatus,
    ) -> Result<bool, StoreError> {
        let id = uid(attempt_id)?;
        let late_success = matches!(
            expected_status,
            PaymentStatus::Failed | PaymentStatus::Expired
        );
        let changed = sqlx::query(
            r#"
UPDATE payment_attempts
   SET substatus = 'FINALIZING', updated_at = now()
 WHERE id = $1::uuid
   AND status = $2::text::"AttemptStatus"
   AND ($3::boolean OR terminal_at IS NULL)
   AND (substatus IS NULL OR substatus <> 'FINALIZING')
"#,
        )
        .bind(id)
        .bind(expected_status.as_str())
        .bind(late_success)
        .execute(&mut *conn)
        .await
        .map_err(backend)?
        .rows_affected();
        Ok(changed == 1)
    }

    /// `cancelAttemptAtomically` (`checkout.ts:1064-1099`) in the caller's transaction.
    ///
    /// The link counter is *not* released here: the engine calls `SlotStore::release` only for the
    /// call that changed the row, so a repeated cancel cannot free another attempt's slot.
    pub async fn cancel_attempt_on(
        &self,
        conn: &mut PgConnection,
        attempt_id: &str,
    ) -> Result<CancelOutcome, StoreError> {
        let id = uid(attempt_id)?;
        let changed = sqlx::query(
            r#"
UPDATE payment_attempts
   SET status = 'CANCELLED'::"AttemptStatus",
       terminal_at = now(),
       next_check_at = NULL,
       first_terminal_at = COALESCE(first_terminal_at, now()),
       updated_at = now()
 WHERE id = $1::uuid
   AND terminal_at IS NULL
   AND point_of_no_return = false
   AND (substatus IS NULL OR substatus <> 'AML_HOLD')
   AND status NOT IN (
       'SUCCEEDED', 'AUTHORIZING', 'REFUNDED', 'PARTIALLY_REFUNDED',
       'FAILED', 'EXPIRED', 'CANCELLED', 'BLOCKED', 'DISPUTED'
   )
"#,
        )
        .bind(id)
        .execute(&mut *conn)
        .await
        .map_err(backend)?
        .rows_affected();
        let status: Option<String> =
            sqlx::query_scalar("SELECT status::text FROM payment_attempts WHERE id = $1")
                .bind(id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(backend)?;
        let status = status.ok_or_else(|| StoreError::NotFound(attempt_id.to_owned()))?;
        let status = PaymentStatus::parse(&status).ok_or_else(|| {
            StoreError::Backend(format!(
                "payment_attempts {attempt_id} has an unknown status"
            ))
        })?;
        if changed > 0 {
            // `cancelAttemptAtomically` decrements the link counter in the same transaction and
            // does not change the substatus or emit a transition event.
            let link_id: Option<Uuid> =
                sqlx::query_scalar("SELECT link_id FROM payment_attempts WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(backend)?;
            if let Some(link_id) = link_id {
                sqlx::query(
                    "UPDATE payment_links SET active_locked_count = GREATEST(0, active_locked_count - 1), updated_at = now() WHERE id = $1::uuid",
                )
                .bind(link_id)
                .execute(&mut *conn)
                .await
                .map_err(backend)?;
            }
        }
        Ok(CancelOutcome {
            status,
            released: changed > 0,
        })
    }

    /// `recordStepLogs` (`DynamicRailEngine.ts:1031-1060`) in the caller's transaction.
    pub async fn record_step_on(
        &self,
        conn: &mut PgConnection,
        record: StepLogRecord,
    ) -> Result<(), StoreError> {
        let attempt_id = uid(&record.attempt_id)?;
        let gateway_version_id = record
            .gateway_version_id
            .as_deref()
            .ok_or_else(|| StoreError::Backend("attempt has no gateway version id".to_owned()))
            .and_then(|value| {
                parse_uuid(value, "gateway version id").map_err(StoreError::Backend)
            })?;
        let step_id = Uuid::parse_str(&record.step_id).ok();
        sqlx::query(
            r#"
INSERT INTO attempt_step_logs
    (id, updated_at, attempt_id, gateway_version_id, phase, step_id, step_order,
     redacted_request_json, redacted_response_text, http_status, duration_ms, outcome, created_at)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
"#,
        )
        .bind(Uuid::now_v7())
        .bind(naive(record.created_at))
        .bind(attempt_id)
        .bind(gateway_version_id)
        .bind(record.phase.as_str())
        .bind(step_id)
        .bind(i32::try_from(record.step_order).unwrap_or(i32::MAX))
        .bind(record.redacted_request.clone())
        .bind(record.redacted_response_text.clone())
        .bind(record.http_status.map(i32::from))
        .bind(i64::try_from(record.duration_ms).unwrap_or(i64::MAX))
        .bind(record.outcome.clone())
        .bind(naive(record.created_at))
        .execute(&mut *conn)
        .await
        .map_err(backend)?;

        if let Some(url) = record
            .redacted_request
            .get("url")
            .and_then(Value::as_str)
            .filter(|u| !u.is_empty())
        {
            let method = record
                .redacted_request
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or("POST");
            let redacted_headers = record
                .redacted_request
                .get("headers")
                .and_then(Value::as_object)
                .map(|map| {
                    let clean: serde_json::Map<String, Value> = map
                        .iter()
                        .map(|(k, v)| {
                            let lower = k.to_ascii_lowercase();
                            if lower.contains("auth")
                                || lower.contains("secret")
                                || lower.contains("token")
                                || lower.contains("cookie")
                                || lower.contains("key")
                            {
                                (k.clone(), Value::String("[REDACTED]".to_owned()))
                            } else {
                                (k.clone(), v.clone())
                            }
                        })
                        .collect();
                    Value::Object(clean)
                })
                .unwrap_or_else(|| serde_json::json!({}));
            let res_snippet: String = record.redacted_response_text.chars().take(2048).collect();
            let err_code = if record.outcome == "SUCCEEDED" {
                None
            } else {
                Some(record.outcome.as_str())
            };
            let wire_log = sqlx::query(
                "INSERT INTO gateway_wire_logs
                     (id, created_at, attempt_id, gateway_id, phase, method, url,
                      request_headers_json, response_status, response_body_redacted, latency_ms, error_code)
                 SELECT $1::uuid, $2, $3::uuid, gv.gateway_id, $4, $5, $6, $7::jsonb, $8, $9, $10, $11
                   FROM gateway_versions gv WHERE gv.id = $12::uuid",
            )
            .bind(Uuid::now_v7())
            .bind(record.created_at)
            .bind(attempt_id)
            .bind(record.phase.as_str())
            .bind(method)
            .bind(url)
            .bind(redacted_headers)
            .bind(record.http_status.map(i32::from))
            .bind(res_snippet)
            .bind(i32::try_from(record.duration_ms).ok())
            .bind(err_code)
            .bind(gateway_version_id)
            .execute(&mut *conn)
            .await;
            if let Err(error) = wire_log {
                // The wire log is observability, not the money path: never fail a completed step
                // because the audit insert failed, but never swallow the error either. This crate
                // deliberately has no `tracing` dependency, so it writes to stderr.
                eprintln!(
                    "gateway_wire_logs insert failed for attempt {attempt_id} phase {}: {error}",
                    record.phase.as_str()
                );
            }
        }
        Ok(())
    }

    fn cursor_key(attempt_id: &str, phase: FlowPhase) -> String {
        let key = format!("{FLOW_CURSOR_PREFIX}{attempt_id}:{}", phase.as_str());
        if key.len() <= 96 {
            key
        } else {
            format!(
                "{FLOW_CURSOR_PREFIX}sha256:{}",
                pg_crypto::sha256_hex(key.as_bytes())
            )
        }
    }
}

/// Encodes one `worker_cursors` row.
///
/// The `previousResponse` is **never** written in clear: it is sealed with the attempt-context
/// cipher when one is configured and omitted otherwise. A missing response only costs a phase
/// restart, while a plaintext gateway body in a key/value table is a permanent leak.
pub fn encode_cursor_value(
    cursor: &StepCursor,
    cipher: Option<&dyn VaultPort>,
) -> Result<Value, StoreError> {
    let mut value = serde_json::json!({
        "attemptId": cursor.attempt_id.clone(),
        "phase": cursor.phase.as_str(),
        "nextIndex": cursor.next_index,
        "completed": cursor.completed,
        "updatedAt": cursor.updated_at.unwrap_or_else(Utc::now)
            .to_rfc3339_opts(SecondsFormat::Millis, true),
    });
    if let (Some(response), Some(cipher)) = (cursor.previous_response.as_ref(), cipher) {
        let plaintext = serde_json::to_string(response).map_err(|error| {
            StoreError::Backend(format!("the flow cursor response is not JSON: {error}"))
        })?;
        let sealed = cipher
            .seal(&plaintext, FLOW_CURSOR_KEY)
            .map_err(|error| StoreError::Backend(format!("FLOW_CURSOR_SEAL_FAILED: {error}")))?;
        value["previousResponseCiphertext"] = Value::String(sealed);
    }
    Ok(value)
}

/// Decodes one `worker_cursors` row written by [`encode_cursor_value`].
///
/// A legacy plaintext `previousResponse` (a row written before the response was sealed) is still
/// read so an in-flight phase survives the upgrade; new rows never contain it.
pub fn decode_cursor_value(
    attempt_id: &str,
    phase: FlowPhase,
    value: &Value,
    cipher: Option<&dyn VaultPort>,
) -> Result<StepCursor, StoreError> {
    let next_index = value
        .get("nextIndex")
        .and_then(Value::as_u64)
        .and_then(|index| usize::try_from(index).ok())
        .unwrap_or(0);
    let previous_response = match value
        .get("previousResponseCiphertext")
        .and_then(Value::as_str)
    {
        Some(sealed) => {
            let cipher =
                cipher.ok_or_else(|| StoreError::Backend(CURSOR_CIPHER_MISSING.to_owned()))?;
            let plaintext = cipher.open(sealed, FLOW_CURSOR_KEY).map_err(|error| {
                StoreError::Backend(format!("FLOW_CURSOR_OPEN_FAILED: {error}"))
            })?;
            serde_json::from_str::<Value>(&plaintext).ok()
        }
        None => value
            .get("previousResponse")
            .cloned()
            .filter(|response| !response.is_null()),
    };
    Ok(StepCursor {
        attempt_id: attempt_id.to_owned(),
        phase,
        next_index,
        previous_response,
        completed: value
            .get("completed")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        updated_at: value
            .get("updatedAt")
            .and_then(Value::as_str)
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .map(|value| value.with_timezone(&Utc)),
    })
}

async fn insert_transition_outbox(
    conn: &mut PgConnection,
    attempt: &Attempt,
) -> Result<(), StoreError> {
    let payload = serde_json::json!({
        "event": "terminal",
        "attemptId": attempt.id,
        "merchantId": attempt.merchant_id,
        "routeId": attempt.route_id,
        "currency": attempt.currency,
        "status": attempt.status.as_str(),
        "substatus": attempt.substatus,
        "totalChargedAmount": attempt.total_charged_amount.to_string(),
        "netMerchantAmount": attempt.net_merchant_amount.map(|value| value.to_string()),
        "occurredAt": Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    });
    let merchant_id = attempt
        .merchant_id
        .as_deref()
        .map(|value| parse_uuid(value, "merchant id").map_err(StoreError::Backend))
        .transpose()?;
    sqlx::query(
        r#"
INSERT INTO outbox_events (topic, aggregate_type, aggregate_id, merchant_id, payload_json)
VALUES ('attempt.transitioned', 'PAYMENT_ATTEMPT', $1, $2, $3)
"#,
    )
    .bind(&attempt.id)
    .bind(merchant_id)
    .bind(payload)
    .execute(&mut *conn)
    .await
    .map_err(backend)?;
    Ok(())
}

#[async_trait]
impl FlowStore for PgFlowStore {
    async fn load_attempt(&self, attempt_id: &str) -> Result<Option<Attempt>, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        self.load_attempt_on(&mut conn, attempt_id).await
    }

    async fn update_attempt(
        &self,
        attempt_id: &str,
        patch: AttemptPatch,
    ) -> Result<Attempt, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let attempt = self.update_attempt_on(&mut tx, attempt_id, patch).await?;
        tx.commit().await.map_err(backend)?;
        Ok(attempt)
    }

    async fn claim_finalize(
        &self,
        attempt_id: &str,
        expected_status: PaymentStatus,
    ) -> Result<bool, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let claimed = self
            .claim_finalize_on(&mut tx, attempt_id, expected_status)
            .await?;
        tx.commit().await.map_err(backend)?;
        Ok(claimed)
    }

    async fn claim_authorizing(
        &self,
        attempt_id: &str,
        idempotency_key_hash: Option<&str>,
    ) -> Result<bool, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let claimed = self
            .claim_authorizing_on(&mut tx, attempt_id, idempotency_key_hash)
            .await?;
        tx.commit().await.map_err(backend)?;
        Ok(claimed)
    }

    async fn cancel_attempt(&self, attempt_id: &str) -> Result<CancelOutcome, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let outcome = self.cancel_attempt_on(&mut tx, attempt_id).await?;
        tx.commit().await.map_err(backend)?;
        Ok(outcome)
    }

    async fn otp_counts_toward_lockout(
        &self,
        gateway_version_id: Option<&str>,
        canonical_error: Option<&str>,
        substatus: Option<&str>,
    ) -> Result<bool, StoreError> {
        let Some(version_uuid) = gateway_version_id.and_then(|s| Uuid::parse_str(s).ok()) else {
            return Ok(true);
        };
        let err_key = canonical_error.unwrap_or("RETRYABLE_OTP");
        let sub_key = substatus.unwrap_or(err_key);
        let row: Option<bool> = sqlx::query_scalar(
            "SELECT counts_toward_lockout
               FROM error_maps
              WHERE gateway_version_id = $1::uuid
                AND (canonical_error = $2 OR gateway_code = $2 OR canonical_error = $3 OR gateway_code = $3)
              ORDER BY updated_at DESC
              LIMIT 1",
        )
        .bind(version_uuid)
        .bind(err_key)
        .bind(sub_key)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)?;
        Ok(row.unwrap_or(true))
    }

    async fn load_cursor(
        &self,
        attempt_id: &str,
        phase: FlowPhase,
    ) -> Result<Option<StepCursor>, StoreError> {
        let key = Self::cursor_key(attempt_id, phase);
        let row: Option<(Option<String>,)> =
            sqlx::query_as("SELECT cursor_value FROM worker_cursors WHERE name = $1")
                .bind(&key)
                .fetch_optional(&self.pool)
                .await
                .map_err(backend)?;
        let Some((Some(raw),)) = row else {
            return Ok(None);
        };
        let value: Value = serde_json::from_str(&raw).map_err(|error| {
            StoreError::Backend(format!("the stored flow cursor is not JSON: {error}"))
        })?;
        decode_cursor_value(attempt_id, phase, &value, self.context_cipher.as_deref()).map(Some)
    }

    async fn save_cursor(&self, cursor: &StepCursor) -> Result<(), StoreError> {
        let key = Self::cursor_key(&cursor.attempt_id, cursor.phase);
        let value = encode_cursor_value(cursor, self.context_cipher.as_deref())?;
        sqlx::query(
            r#"
INSERT INTO worker_cursors (name, cursor_value, updated_at)
VALUES ($1, $2, now())
ON CONFLICT (name) DO UPDATE SET cursor_value = EXCLUDED.cursor_value, updated_at = now()
"#,
        )
        .bind(&key)
        .bind(value.to_string())
        .execute(&self.pool)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn record_step(&self, record: StepLogRecord) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        self.record_step_on(&mut tx, record).await?;
        tx.commit().await.map_err(backend)?;
        Ok(())
    }
}

/// The statuses `finalize_guard` treats as idempotent/refused (`DynamicRailEngine.ts:330`).
///
/// Exposed for the adapter tests and any caller that needs the same partition without importing the
/// engine internals.
#[must_use]
pub fn is_terminal_status(status: PaymentStatus) -> bool {
    ATTEMPT_STATUSES_THAT_SET_TERMINAL.contains(&status)
}

/// The two substatus markers the adapters must keep meaningful.
#[must_use]
pub fn recognized_substatuses() -> [&'static str; 2] {
    [AML_VOID_SUBSTATUS, SUSPENSE_SETTLEMENT_SUBSTATUS]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::str::FromStr;

    /// A reversible test cipher whose output never contains the plaintext in order.
    struct ReverseCipher {
        fail: bool,
    }

    impl VaultPort for ReverseCipher {
        fn seal(&self, plaintext: &str, key_id: &str) -> Result<String, String> {
            if self.fail {
                return Err("vault unavailable".to_owned());
            }
            Ok(format!(
                "{key_id}:{}",
                plaintext.chars().rev().collect::<String>()
            ))
        }

        fn open(&self, sealed: &str, key_id: &str) -> Result<String, String> {
            let payload = sealed
                .strip_prefix(&format!("{key_id}:"))
                .ok_or_else(|| "wrong key id".to_owned())?;
            Ok(payload.chars().rev().collect())
        }
    }

    fn cursor_with_response() -> StepCursor {
        StepCursor {
            attempt_id: "attempt-1".to_owned(),
            phase: FlowPhase::Submit,
            next_index: 2,
            previous_response: Some(json!({"otpSecret": "secret-otp"})),
            completed: false,
            updated_at: None,
        }
    }

    #[test]
    fn a_cursor_response_is_sealed_and_never_written_in_clear() {
        let cipher = ReverseCipher { fail: false };
        let encoded = encode_cursor_value(&cursor_with_response(), Some(&cipher)).expect("encode");
        let text = encoded.to_string();
        assert!(!text.contains("secret-otp"), "{text}");
        assert!(encoded.get("previousResponse").is_none());
        assert!(encoded
            .get("previousResponseCiphertext")
            .and_then(Value::as_str)
            .is_some_and(|sealed| sealed.starts_with(FLOW_CURSOR_KEY)));

        let decoded = decode_cursor_value("attempt-1", FlowPhase::Submit, &encoded, Some(&cipher))
            .expect("decode");
        assert_eq!(
            decoded.previous_response,
            cursor_with_response().previous_response
        );
        assert_eq!(decoded.next_index, 2);
        assert!(!decoded.completed);
        assert!(decoded.updated_at.is_some());
    }

    #[test]
    fn without_a_cipher_the_response_is_dropped_not_stored_in_clear() {
        let encoded = encode_cursor_value(&cursor_with_response(), None).expect("encode");
        let text = encoded.to_string();
        assert!(!text.contains("secret-otp"), "{text}");
        let decoded =
            decode_cursor_value("attempt-1", FlowPhase::Submit, &encoded, None).expect("decode");
        assert_eq!(decoded.previous_response, None);
        // The resume position survives; only the response body is lost.
        assert_eq!(decoded.next_index, 2);
    }

    #[test]
    fn a_sealed_cursor_without_a_cipher_is_refused_instead_of_ignored() {
        let cipher = ReverseCipher { fail: false };
        let encoded = encode_cursor_value(&cursor_with_response(), Some(&cipher)).expect("encode");
        let error = decode_cursor_value("attempt-1", FlowPhase::Submit, &encoded, None)
            .expect_err("no cipher");
        assert!(matches!(
            error,
            StoreError::Backend(message) if message.contains("FLOW_CURSOR_CIPHER_MISSING")
        ));
    }

    #[test]
    fn a_seal_failure_keeps_the_plaintext_out_of_the_cursor() {
        let cipher = ReverseCipher { fail: true };
        let encoded = encode_cursor_value(&cursor_with_response(), Some(&cipher));
        let error = encoded.expect_err("seal");
        assert!(matches!(
            error,
            StoreError::Backend(message) if message.contains("FLOW_CURSOR_SEAL_FAILED")
        ));
    }

    #[test]
    fn a_legacy_plaintext_cursor_is_still_read() {
        let legacy = json!({
            "attemptId": "attempt-1",
            "phase": "SUBMIT",
            "nextIndex": 1,
            "previousResponse": {"legacy": true},
            "completed": true,
        });
        let decoded =
            decode_cursor_value("attempt-1", FlowPhase::Submit, &legacy, None).expect("decode");
        assert_eq!(decoded.previous_response, Some(json!({"legacy": true})));
        assert!(decoded.completed);
    }

    #[test]
    fn cursor_key_is_bounded_and_distinct() {
        let short = PgFlowStore::cursor_key("a1", FlowPhase::Initiate);
        assert!(short.starts_with(FLOW_CURSOR_PREFIX));
        assert!(short.len() <= 96);
        let long_attempt = "x".repeat(120);
        let long = PgFlowStore::cursor_key(&long_attempt, FlowPhase::Submit);
        assert!(long.len() <= 96);
        assert!(long.contains("sha256:"));
        assert_ne!(
            PgFlowStore::cursor_key("a1", FlowPhase::Initiate),
            PgFlowStore::cursor_key("a1", FlowPhase::Submit)
        );
    }

    #[test]
    fn terminal_partition_matches_the_ts_guard() {
        for status in [
            PaymentStatus::Succeeded,
            PaymentStatus::Failed,
            PaymentStatus::Expired,
            PaymentStatus::Cancelled,
            PaymentStatus::Blocked,
            PaymentStatus::PartiallyRefunded,
            PaymentStatus::Refunded,
            PaymentStatus::Disputed,
        ] {
            assert!(is_terminal_status(status), "{status:?}");
        }
        assert!(!is_terminal_status(PaymentStatus::Unknown));
        assert_eq!(recognized_substatuses().len(), 2);
    }

    #[test]
    fn amount_binding_keeps_four_places() {
        let value = Decimal::from_str("100.0000").expect("decimal");
        assert_eq!(value.to_string(), "100.0000");
    }
}
