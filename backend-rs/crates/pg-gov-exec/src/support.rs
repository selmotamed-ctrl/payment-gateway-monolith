//! Shared SQL helpers of the governance executors: audit rows, operator cases, wallet resolution,
//! outbox rows and the merchant lifecycle notification.
//!
//! Port of the private helpers at the top of `core-back/engine/governance/GovernanceExecution.ts`
//! (`writeAudit`, `openOperatorCase`, `resolveMerchantWalletGlAccountId`,
//! `resolveNegativeBalanceCeiling`, `resolveMerchantWalletBalance`, `enqueueAttemptTerminalOutbox`)
//! and `core-back/lib/merchantOps.ts` (`queueMerchantLifecycleNotification`).
//!
//! Everything here joins the caller's transaction: the subject mutation, the ledger posting, the
//! audit row and the approval state change commit together (design chapter 2 §17).
//!
//! Two shape differences from the TypeScript, both noted in historical compatibility notes:
//!
//! - the audit row is written by this crate because `pg-gov-exec` cannot depend on the route
//!   module that owns `write_audit_with_approval_on`; the column list, the optional
//!   `audit_outbox` copy and the id are identical;
//! - a keyed operator case stores the case taxonomy columns only when they are known (the TS
//!   `metaForNewCase` derives a title/summary from the case catalogue, which is a UI concern).

#![forbid(unsafe_code)]

use chrono::{DateTime, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::common::{
    money_fixed_4, ApprovalSubjectLike, AuditContext, ExecutionInput, GovExecError,
};

/// The lifecycle notification templates `queueMerchantLifecycleNotification` inserts.
const LIFECYCLE_TEMPLATES: &[(&str, &str, &str)] = &[
    (
        "MERCHANT_SUSPENDED",
        "Merchant account suspended",
        "Your merchant account is suspended. Please contact support for the next steps.",
    ),
    (
        "MERCHANT_REINSTATED",
        "Merchant account reinstated",
        "Your merchant account has been reinstated and is active again.",
    ),
    (
        "MERCHANT_CLOSED",
        "Merchant account closed",
        "Your merchant account has been closed. Please contact support if you need assistance.",
    ),
];

/// The open operator-case states (`{ not: "RESOLVED" }` in TS).
pub const UNRESOLVED_CASE_STATES: &[&str] = &["OPEN", "IN_PROGRESS", "PENDING_CHECKER"];

/// Port of `writeAudit` + `AuditOutbox` in one helper.
///
/// `approval_request_id` binds every governance row to the approval that authorised it.
#[allow(clippy::too_many_arguments)]
pub async fn write_audit(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before_json: Value,
    after_json: Value,
    approval_request_id: Option<Uuid>,
) -> Result<Uuid, GovExecError> {
    let actor_id = input.checker_uuid()?;
    let id = pg_types::new_v7();
    let now = input.now;
    sqlx::query(
        "INSERT INTO audit_log (id, created_at, updated_at, actor_id, role, action, entity_type,
                                entity_id, before_json, after_json, approval_request_id)
         VALUES ($1::uuid, $2, $3, $4::uuid, $5, $6, $7, $8, $9::jsonb, $10::jsonb, $11::uuid)",
    )
    .bind(id)
    .bind(now.naive_utc())
    .bind(now.naive_utc())
    .bind(actor_id)
    .bind(input.checker_role)
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(before_json.clone())
    .bind(after_json.clone())
    .bind(approval_request_id)
    .execute(&mut *connection)
    .await?;

    if input.audit.audit_outbox_enabled {
        write_audit_outbox(
            connection,
            id,
            actor_id,
            input.checker_role,
            &input.audit,
            action,
            entity_type,
            entity_id,
            before_json,
            after_json,
            approval_request_id,
            now,
        )
        .await?;
    }
    Ok(id)
}

/// The `audit_outbox` copy of a governance audit row (a dedicated audit database exists).
#[allow(clippy::too_many_arguments)]
pub async fn write_audit_outbox(
    connection: &mut PgConnection,
    id: Uuid,
    actor_id: Uuid,
    role: &str,
    audit: &AuditContext,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before_json: Value,
    after_json: Value,
    approval_request_id: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<(), GovExecError> {
    sqlx::query(
        "INSERT INTO audit_outbox (id, actor_id, actor_email, role, action, entity_type, entity_id,
                                   merchant_id, approval_request_id, request_id, client_ip,
                                   user_agent, before_json, after_json, created_at)
         VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6, $7, $8::uuid, $9::uuid, $10, $11, $12,
                 $13::jsonb, $14::jsonb, $15)",
    )
    .bind(id)
    .bind(actor_id)
    .bind(audit.email.as_deref())
    .bind(role)
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(audit.merchant_id)
    .bind(approval_request_id)
    .bind(audit.request_id.as_deref())
    .bind(audit.client_ip.as_deref())
    .bind(audit.user_agent.as_deref())
    .bind(before_json)
    .bind(after_json)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// The actor id of an audit row written with an explicit actor (a system drafter or a checker).
#[allow(clippy::too_many_arguments)]
pub async fn write_audit_for_actor(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    actor_id: Uuid,
    role: &str,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before_json: Value,
    after_json: Value,
    approval_request_id: Option<Uuid>,
) -> Result<Uuid, GovExecError> {
    let id = pg_types::new_v7();
    let now = input.now;
    sqlx::query(
        "INSERT INTO audit_log (id, created_at, updated_at, actor_id, role, action, entity_type,
                                entity_id, before_json, after_json, approval_request_id)
         VALUES ($1::uuid, $2, $3, $4::uuid, $5, $6, $7, $8, $9::jsonb, $10::jsonb, $11::uuid)",
    )
    .bind(id)
    .bind(now.naive_utc())
    .bind(now.naive_utc())
    .bind(actor_id)
    .bind(role)
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(before_json.clone())
    .bind(after_json.clone())
    .bind(approval_request_id)
    .execute(&mut *connection)
    .await?;
    if input.audit.audit_outbox_enabled {
        write_audit_outbox(
            connection,
            id,
            actor_id,
            role,
            &input.audit,
            action,
            entity_type,
            entity_id,
            before_json,
            after_json,
            approval_request_id,
            now,
        )
        .await?;
    }
    Ok(id)
}

/// `openOperatorCase`: de-duplicated on `(kind, attempt, open state)`.
#[allow(clippy::too_many_arguments)]
pub async fn open_operator_case(
    connection: &mut PgConnection,
    kind: &str,
    priority: &str,
    attempt_id: Option<Uuid>,
    approval_request_id: Option<Uuid>,
    notes: &str,
    sla_hours: i64,
    now: DateTime<Utc>,
) -> Result<Option<Uuid>, GovExecError> {
    let states: Vec<String> = UNRESOLVED_CASE_STATES
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM operator_cases
          WHERE kind = $1::\"OperatorCaseKind\"
            AND ($2::uuid IS NULL OR attempt_id = $2::uuid)
            AND state::text = ANY($3::text[])
          ORDER BY created_at
          LIMIT 1",
    )
    .bind(kind)
    .bind(attempt_id)
    .bind(&states)
    .fetch_optional(&mut *connection)
    .await?;
    if existing.is_some() {
        return Ok(existing);
    }
    let id = pg_types::new_v7();
    let sla_due_at = now + chrono::Duration::hours(sla_hours);
    let bounded_notes = truncate_chars(notes, 1000);
    sqlx::query(
        "INSERT INTO operator_cases (id, created_at, updated_at, kind, priority, state, sla_due_at,
                                     resolution_notes, approval_request_id, attempt_id)
         VALUES ($1::uuid, $2, $3, $4::\"OperatorCaseKind\", $5::\"OperatorCasePriority\",
                 'OPEN', $6, $7, $8::uuid, $9::uuid)",
    )
    .bind(id)
    .bind(now.naive_utc())
    .bind(now.naive_utc())
    .bind(kind)
    .bind(priority)
    .bind(sla_due_at.naive_utc())
    .bind(bounded_notes)
    .bind(approval_request_id)
    .bind(attempt_id)
    .execute(&mut *connection)
    .await?;
    append_case_event(
        connection,
        id,
        "OPENED",
        &format!("{kind} case opened"),
        "SYSTEM",
        None,
        json!({ "kind": kind, "priority": priority }),
        now,
    )
    .await?;
    Ok(Some(id))
}

/// `openKeyedOperatorCase`: de-duplicated on `(kind, subjectKey, open state)`.
pub async fn open_keyed_case(
    connection: &mut PgConnection,
    kind: &str,
    subject_key: &str,
    priority: &str,
    sla_hours: i64,
    notes: &str,
    now: DateTime<Utc>,
) -> Result<Option<Uuid>, GovExecError> {
    let states: Vec<String> = UNRESOLVED_CASE_STATES
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM operator_cases
          WHERE kind = $1::\"OperatorCaseKind\" AND subject_key = $2 AND state::text = ANY($3::text[])
          ORDER BY created_at
          LIMIT 1",
    )
    .bind(kind)
    .bind(subject_key)
    .bind(&states)
    .fetch_optional(&mut *connection)
    .await?;
    if existing.is_some() {
        return Ok(existing);
    }
    let id = pg_types::new_v7();
    let sla_due_at = now + chrono::Duration::hours(sla_hours);
    let bounded_notes = truncate_chars(notes, 1000);
    sqlx::query(
        "INSERT INTO operator_cases (id, created_at, updated_at, kind, priority, state, sla_due_at,
                                     resolution_notes, subject_key)
         VALUES ($1::uuid, $2, $3, $4::\"OperatorCaseKind\", $5::\"OperatorCasePriority\",
                 'OPEN', $6, $7, $8)",
    )
    .bind(id)
    .bind(now.naive_utc())
    .bind(now.naive_utc())
    .bind(kind)
    .bind(priority)
    .bind(sla_due_at.naive_utc())
    .bind(bounded_notes)
    .bind(subject_key)
    .execute(&mut *connection)
    .await?;
    append_case_event(
        connection,
        id,
        "OPENED",
        &format!("{kind} case opened"),
        "SYSTEM",
        None,
        json!({ "kind": kind, "priority": priority, "subjectKey": subject_key }),
        now,
    )
    .await?;
    Ok(Some(id))
}

/// `clearKeyedCase`: resolves the open case and appends the `SOURCE_CLEARED` event.
pub async fn clear_keyed_case(
    connection: &mut PgConnection,
    kind: &str,
    subject_key: &str,
    detail: &str,
    now: DateTime<Utc>,
    actor_user_id: Option<Uuid>,
) -> Result<bool, GovExecError> {
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM operator_cases
          WHERE kind = $1::\"OperatorCaseKind\" AND subject_key = $2 AND state::text <> 'RESOLVED'
          ORDER BY created_at
          LIMIT 1",
    )
    .bind(kind)
    .bind(subject_key)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(case_id) = existing else {
        return Ok(false);
    };
    let summary = truncate_chars(detail, 2000);
    sqlx::query(
        "UPDATE operator_cases
            SET state = 'RESOLVED', resolved_at = $2, resolved_by_user_id = $3::uuid,
                resolution_code = 'SOURCE_CLEARED', resolution_summary = $4, updated_at = $2
          WHERE id = $1::uuid",
    )
    .bind(case_id)
    .bind(now.naive_utc())
    .bind(actor_user_id)
    .bind(&summary)
    .execute(&mut *connection)
    .await?;
    append_case_event(
        connection,
        case_id,
        "SOURCE_CLEARED",
        &summary,
        if actor_user_id.is_some() {
            "USER"
        } else {
            "SYSTEM"
        },
        actor_user_id,
        Value::Null,
        now,
    )
    .await?;
    Ok(true)
}

/// `appendCaseEvent`.
#[allow(clippy::too_many_arguments)]
pub async fn append_case_event(
    connection: &mut PgConnection,
    case_id: Uuid,
    event_type: &str,
    summary: &str,
    actor_type: &str,
    actor_user_id: Option<Uuid>,
    details_json: Value,
    now: DateTime<Utc>,
) -> Result<(), GovExecError> {
    sqlx::query(
        "INSERT INTO operator_case_events (id, case_id, created_at, event_type, actor_type,
                                           actor_user_id, summary, details_json)
         VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6::uuid, $7, $8::jsonb)",
    )
    .bind(pg_types::new_v7())
    .bind(case_id)
    .bind(now.naive_utc())
    .bind(event_type)
    .bind(actor_type)
    .bind(actor_user_id)
    .bind(summary)
    .bind(if details_json.is_null() {
        Value::Null
    } else {
        details_json
    })
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// `resolveMerchantWalletGlAccountId`: attempt target wallet → merchant wallet → owner-scoped GL account (`E-F13`).
pub async fn resolve_merchant_wallet_gl_account(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    attempt_id: Option<Uuid>,
    currency: Option<&str>,
) -> Result<Uuid, GovExecError> {
    if let Some(attempt_id) = attempt_id {
        let linked: Option<Uuid> = sqlx::query_scalar(
            "SELECT COALESCE(a.wallet_gl_account_id, w.gl_account_id)
               FROM payment_attempts a
               LEFT JOIN payment_links l ON l.id = a.link_id
               LEFT JOIN wallets w ON w.id = l.wallet_id AND w.merchant_id = $2::uuid
              WHERE a.id = $1::uuid AND a.merchant_id = $2::uuid
                AND ($3::text IS NULL OR a.currency::text = $3)",
        )
        .bind(attempt_id)
        .bind(merchant_id)
        .bind(currency)
        .fetch_optional(&mut *connection)
        .await?
        .flatten();
        if let Some(account) = linked {
            return Ok(account);
        }
        return Err(GovExecError::conflict(
            "MERCHANT_WALLET_NOT_FOUND",
            "The payment attempt has no bound merchant wallet GL account",
        ));
    }
    // Without an attempt pin, resolve ONLY when the merchant has a single unambiguous active
    // wallet in the requested currency — never pick an oldest wallet or an orphan GL account.
    let active_wallets: Vec<Uuid> = sqlx::query_scalar(
        "SELECT w.gl_account_id FROM wallets w
           JOIN gl_accounts g ON g.id = w.gl_account_id
          WHERE w.merchant_id = $1::uuid
            AND w.status <> 'CLOSED'
            AND g.lifecycle_status = 'ACTIVE'
            AND ($2::text IS NULL OR w.currency::text = $2)
          ORDER BY w.gl_account_id
          LIMIT 2",
    )
    .bind(merchant_id)
    .bind(currency)
    .fetch_all(&mut *connection)
    .await?;
    match active_wallets.as_slice() {
        [only] => Ok(*only),
        [] => Err(GovExecError::conflict(
            "MERCHANT_WALLET_NOT_FOUND",
            "The merchant has no active wallet to post against",
        )),
        _ => Err(GovExecError::conflict(
            "GL_ACCOUNT_AMBIGUOUS",
            "The merchant has multiple active wallets in this currency; an explicit wallet GL account is required",
        )),
    }
}

/// One posted line read back from an immutable original journal entry.
#[derive(Debug, Clone)]
pub struct OriginalJournalLine {
    pub gl_account_id: Uuid,
    pub account_type: String,
    pub direction: String,
    pub amount: Decimal,
    pub currency: String,
    pub owner_id: Option<String>,
}

/// Reads the posted lines of an original journal entry within its `created_at ± 5m` partition
/// window so reversals, refunds, AML releases, and corrections reference the exact original
/// accounts rather than recomputing from mutable configuration.
pub async fn resolve_original_entry_lines(
    connection: &mut PgConnection,
    entry_id: Uuid,
) -> Result<Vec<OriginalJournalLine>, GovExecError> {
    let created_at: Option<chrono::NaiveDateTime> =
        sqlx::query_scalar("SELECT created_at FROM journal_entries WHERE id = $1::uuid")
            .bind(entry_id)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(created_at) = created_at else {
        return Ok(Vec::new());
    };
    let margin = chrono::Duration::minutes(pg_ledger::ENTRY_LINE_MARGIN_MINUTES);
    let rows = sqlx::query(
        "SELECT jl.gl_account_id, g.account_type::text AS account_type,
                jl.direction::text AS direction, jl.amount,
                trim(g.currency::text) AS currency, g.owner_id
           FROM journal_lines jl
           JOIN gl_accounts g ON g.id = jl.gl_account_id
          WHERE jl.entry_id = $1::uuid
            AND jl.created_at >= $2 AND jl.created_at <= $3
          ORDER BY jl.id",
    )
    .bind(entry_id)
    .bind(created_at - margin)
    .bind(created_at + margin)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| OriginalJournalLine {
            gl_account_id: row.get("gl_account_id"),
            account_type: row.get("account_type"),
            direction: row.get("direction"),
            amount: row.get("amount"),
            currency: row.get("currency"),
            owner_id: row.get("owner_id"),
        })
        .collect())
}

/// `resolveNegativeBalanceCeiling`.
pub async fn negative_balance_ceiling(
    connection: &mut PgConnection,
    merchant_id: Uuid,
) -> Result<Decimal, GovExecError> {
    let ceiling: Option<Decimal> =
        sqlx::query_scalar("SELECT negative_balance_ceiling FROM merchants WHERE id = $1::uuid")
            .bind(merchant_id)
            .fetch_optional(&mut *connection)
            .await?;
    Ok(ceiling.unwrap_or_default())
}

/// `resolveMerchantWalletBalance`: the shard sum of every **active bound wallet** of the merchant
/// (excluding archived pre-reset orphan GL accounts), each read under its debit lock in sorted
/// order.
pub async fn merchant_wallet_balance(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    currency: Option<&str>,
) -> Result<Decimal, GovExecError> {
    let accounts: Vec<Uuid> = sqlx::query_scalar(
        "SELECT w.gl_account_id FROM wallets w
           JOIN gl_accounts g ON g.id = w.gl_account_id
          WHERE w.merchant_id = $1::uuid
            AND g.account_type = 'MERCHANT_WALLET'
            AND g.lifecycle_status = 'ACTIVE'
            AND ($2::text IS NULL OR w.currency::text = $2)
          ORDER BY w.gl_account_id",
    )
    .bind(merchant_id)
    .bind(currency)
    .fetch_all(&mut *connection)
    .await?;
    let mut balance = Decimal::ZERO;
    for account in accounts {
        balance += pg_ledger::lock_wallet_ledger_balance(connection, account).await?;
    }
    Ok(balance)
}

/// `enqueueOutboxEvent`.
pub async fn enqueue_outbox(
    connection: &mut PgConnection,
    topic: &str,
    aggregate_type: &str,
    aggregate_id: &str,
    merchant_id: Option<Uuid>,
    payload: Value,
) -> Result<i64, GovExecError> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO outbox_events (topic, aggregate_type, aggregate_id, merchant_id, payload_json)
         VALUES ($1, $2, $3, $4::uuid, $5::jsonb)
         RETURNING id",
    )
    .bind(topic)
    .bind(aggregate_type)
    .bind(aggregate_id)
    .bind(merchant_id)
    .bind(payload)
    .fetch_one(&mut *connection)
    .await?;
    Ok(id)
}

/// A loaded `payment_attempts` row with the gateway kind and route cost model the ownership mode
/// and fee accrual need (`attemptRowToDynamicAttempt`, `engine/runtime/attemptRepository.ts`).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AttemptSnapshot {
    pub id: Uuid,
    pub status: String,
    pub substatus: Option<String>,
    pub merchant_id: Uuid,
    pub link_id: Uuid,
    pub currency: String,
    pub total_charged_amount: Decimal,
    pub requested_amount: Decimal,
    pub platform_commission_amount: Decimal,
    pub net_merchant_amount: Decimal,
    pub surcharge_amount: Decimal,
    pub gateway_fee_amount: Option<Decimal>,
    pub settled_amount: Option<Decimal>,
    pub fee_bearer: String,
    pub settlement_target: String,
    pub credential_set_id: Uuid,
    pub env: String,
    pub rail_id: Uuid,
    pub route_id: Uuid,
    pub wallet_gl_account_id: Option<Uuid>,
    pub ledger_entry_id: Option<Uuid>,
    pub gateway_id: Option<Uuid>,
    pub gateway_kind: Option<String>,
    pub route_cost_model: Option<Value>,
    pub terminal_at: Option<NaiveDateTime>,
}

impl AttemptSnapshot {
    /// `ownershipModeOf`: an INTERNAL gateway never books a clearing leg.
    #[must_use]
    pub fn ownership_mode(&self) -> &'static str {
        if self.gateway_kind.as_deref() == Some("INTERNAL") {
            "INTERNAL"
        } else if self.settlement_target == "MERCHANT_DIRECT" {
            "MERCHANT_DIRECT"
        } else {
            "PLATFORM_CLEARING"
        }
    }

    /// `feeAccrualOf`: the route accrues the gateway fee until settlement.
    #[must_use]
    pub fn fee_accrual(&self) -> bool {
        let Some(model) = self.route_cost_model.as_ref().and_then(Value::as_object) else {
            return false;
        };
        match model
            .get("accrue_fee_at_confirm")
            .or_else(|| model.get("accrueFeeAtConfirm"))
        {
            Some(Value::Bool(value)) => *value,
            Some(Value::String(value)) => value == "true",
            Some(Value::Number(value)) => value.as_i64() == Some(1),
            _ => false,
        }
    }

    /// The posting currency (always present on the column).
    #[must_use]
    pub fn currency(&self) -> &str {
        self.currency.as_str()
    }
}

/// Load one attempt with the joins the ownership mode needs.
pub async fn load_attempt(
    connection: &mut PgConnection,
    attempt_id: Uuid,
) -> Result<Option<AttemptSnapshot>, GovExecError> {
    let row = sqlx::query_as::<_, AttemptSnapshot>(
        "SELECT a.id, a.status::text AS status, a.substatus, a.merchant_id, a.link_id,
                a.currency::text AS currency, a.total_charged_amount, a.requested_amount,
                a.platform_commission_amount, a.net_merchant_amount, a.surcharge_amount,
                a.gateway_fee_amount, a.settled_amount, a.fee_bearer::text AS fee_bearer,
                a.settlement_target::text AS settlement_target, a.credential_set_id,
                a.env::text AS env, a.rail_id, a.route_id, a.wallet_gl_account_id,
                a.ledger_entry_id,
                gv.gateway_id, g.kind::text AS gateway_kind,
                r.cost_model AS route_cost_model, a.terminal_at
           FROM payment_attempts a
           LEFT JOIN gateway_versions gv ON gv.id = a.gateway_version_id
           LEFT JOIN gateways g ON g.id = gv.gateway_id
           LEFT JOIN rail_routes r ON r.id = a.route_id
          WHERE a.id = $1::uuid",
    )
    .bind(attempt_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row)
}

/// `enqueueAttemptTerminalOutbox`: the `attempt.transitioned` terminal event.
pub async fn enqueue_attempt_terminal_outbox(
    connection: &mut PgConnection,
    attempt: &AttemptSnapshot,
    status: &str,
    substatus: &str,
    now: DateTime<Utc>,
) -> Result<(), GovExecError> {
    let merchant_id = Some(attempt.merchant_id).map(|id| id.to_string());
    enqueue_outbox(
        connection,
        "attempt.transitioned",
        "PAYMENT_ATTEMPT",
        &attempt.id.to_string(),
        Some(attempt.merchant_id),
        json!({
            "event": "terminal",
            "attemptId": attempt.id.to_string(),
            "merchantId": merchant_id,
            "routeId": attempt.route_id.to_string(),
            "currency": attempt.currency,
            "status": status,
            "substatus": substatus,
            "totalChargedAmount": crate::common::money_string(attempt.total_charged_amount),
            "netMerchantAmount": crate::common::money_string(attempt.net_merchant_amount),
            "occurredAt": iso_millis(now),
        }),
    )
    .await?;
    Ok(())
}

/// Ensure the three lifecycle templates (in-app and e-mail, English) in one statement.
async fn ensure_lifecycle_templates(
    connection: &mut PgConnection,
    now: DateTime<Utc>,
) -> Result<(), GovExecError> {
    // Every lifecycle template row travels as JSON through one `jsonb_to_recordset` insert (a
    // statement per row before); the conflict clause is unchanged.
    let rows: Vec<Value> = LIFECYCLE_TEMPLATES
        .iter()
        .flat_map(|(code, subject, body)| {
            ["IN_APP", "EMAIL"].map(move |channel| {
                serde_json::json!({
                    "id": pg_types::new_v7().to_string(),
                    "code": code,
                    "channel": channel,
                    "subject": if channel == "EMAIL" { Some(*subject) } else { None },
                    "body": body,
                })
            })
        })
        .collect();
    sqlx::query(
        "INSERT INTO notification_templates (id, created_at, updated_at, code, channel, lang,
                                             subject_template, body_template,
                                             confidentiality_class, version, active)
         SELECT r.id, $2, $2, r.code, r.channel::\"NotificationChannel\", 'EN', r.subject, r.body,
                'MERCHANT'::\"ConfidentialityClass\", 1, true
           FROM jsonb_to_recordset($1::jsonb) AS r(
                id uuid, code text, channel text, subject text, body text)
         ON CONFLICT (code, channel, lang, version) DO NOTHING",
    )
    .bind(Value::Array(rows))
    .bind(now.naive_utc())
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// `queueMerchantLifecycleNotification` (`lib/merchantOps.ts:218-280`).
pub async fn queue_merchant_lifecycle_notification(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    code: &str,
    payload: &Value,
    event_key: &str,
    now: DateTime<Utc>,
) -> Result<(), GovExecError> {
    // The TypeScript helper inserts every lifecycle template regardless of the requested code, so
    // the parameter only names the notification this call is about.
    let _ = code;
    let merchant =
        sqlx::query("SELECT contact_email, contact_phone FROM merchants WHERE id = $1::uuid")
            .bind(merchant_id)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(merchant) = merchant else {
        return Ok(());
    };
    let merchant_email: Option<String> = merchant.try_get("contact_email")?;
    let merchant_phone: Option<String> = merchant.try_get("contact_phone")?;
    let recipient = sqlx::query(
        "SELECT id, email, phone FROM users
          WHERE merchant_id = $1::uuid AND role = 'MERCHANT_ADMIN' AND status = 'ACTIVE'
          ORDER BY created_at
          LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(&mut *connection)
    .await?;
    let (recipient_id, recipient_email, recipient_phone) = match recipient {
        Some(row) => (
            Some(row.try_get::<Uuid, _>("id")?),
            row.try_get::<Option<String>, _>("email")?,
            row.try_get::<Option<String>, _>("phone")?,
        ),
        None => (None, None, None),
    };
    let address = recipient_email
        .clone()
        .or_else(|| recipient_phone.clone())
        .or(merchant_email.clone())
        .or(merchant_phone.clone());
    let email = recipient_email
        .clone()
        .filter(|value| is_real_email(value))
        .or_else(|| merchant_email.clone().filter(|value| is_real_email(value)));

    ensure_lifecycle_templates(connection, now).await?;

    for (template_code, _subject, _body) in LIFECYCLE_TEMPLATES {
        for channel in ["IN_APP", "EMAIL"] {
            if channel == "EMAIL" && email.is_none() {
                continue;
            }
            let address_masked = address
                .as_deref()
                .map(mask_address)
                .unwrap_or_else(|| "merchant-contact".to_owned());
            let address_ciphertext = if channel == "EMAIL" {
                match email.as_deref() {
                    Some(value) => seal_notification_address(value)?,
                    None => String::new(),
                }
            } else {
                String::new()
            };
            sqlx::query(
                "INSERT INTO notifications (id, created_at, updated_at, event_id, recipient_user_id,
                                            recipient_merchant_id, template_code, channel, lang,
                                            payload_json, status, attempts, address_masked,
                                            address_ciphertext)
                 VALUES ($1::uuid, $2, $3, $4, $5::uuid, $6::uuid, $7,
                         $8::\"NotificationChannel\", 'EN', $9::jsonb, 'QUEUED', 0, $10, $11)
                 ON CONFLICT (event_id) DO NOTHING",
            )
            .bind(pg_types::new_v7())
            .bind(now.naive_utc())
            .bind(now.naive_utc())
            .bind(format!("merchant:{event_key}:{channel}"))
            .bind(recipient_id)
            .bind(merchant_id)
            .bind(template_code)
            .bind(channel)
            .bind(payload)
            .bind(address_masked)
            .bind(address_ciphertext)
            .execute(&mut *connection)
            .await?;
        }
    }
    Ok(())
}

/// Insert one `detail_change_logs` row (a merchant field change).
#[allow(clippy::too_many_arguments)]
pub async fn insert_detail_change(
    connection: &mut PgConnection,
    actor_id: Uuid,
    merchant_id: Uuid,
    entity_type: &str,
    entity_id: &str,
    field_name: &str,
    old_value: Option<String>,
    new_value: Option<String>,
    approval_request_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), GovExecError> {
    sqlx::query(
        "INSERT INTO detail_change_logs (id, created_at, updated_at, actor_id, merchant_id,
                                        entity_type, entity_id, field_name, old_value, new_value,
                                        approval_request_id, source, request_id)
         VALUES ($1::uuid, $2, $3, $4::uuid, $5::uuid, $6, $7, $8, $9, $10, $11::uuid, 'ADMIN', $12)",
    )
    .bind(pg_types::new_v7())
    .bind(now.naive_utc())
    .bind(now.naive_utc())
    .bind(actor_id)
    .bind(merchant_id)
    .bind(entity_type)
    .bind(entity_id)
    .bind(field_name)
    .bind(old_value)
    .bind(new_value)
    .bind(approval_request_id)
    .bind(approval_request_id.to_string())
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// The approval subject as the response/audit helpers need it.
#[must_use]
pub fn subject_id_of(approval: &ApprovalSubjectLike) -> &str {
    approval.subject_id.as_str()
}

/// Seal a notification e-mail with the `notification-address` Vault key.
fn seal_notification_address(address: &str) -> Result<String, GovExecError> {
    let vault = pg_crypto::Vault::new(pg_crypto::vault::EnvironmentKeyResolver::from_process_env());
    vault
        .encrypt_secret(address, "notification-address")
        .map_err(|error| {
            GovExecError::new(
                500,
                "NOTIFICATION_ADDRESS_SEAL_FAILED",
                format!("The notification address could not be sealed: {error}"),
            )
        })
}

/// `hasRealEmail` from `lib/merchantOps.ts` (a placeholder is never a destination).
#[must_use]
pub fn is_real_email(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.contains('@')
        && !trimmed.ends_with("@pending.payment-gateway.local")
        && !trimmed.ends_with("@invited.payment-gateway.local")
}

/// The masked address of a notification row (never the plaintext).
#[must_use]
pub fn mask_address(value: &str) -> String {
    match value.split_once('@') {
        Some((local, domain)) => {
            let prefix: String = local.chars().take(2).collect();
            format!("{prefix}***@{domain}")
        }
        None => {
            let suffix: String = value
                .chars()
                .rev()
                .take(4)
                .collect::<Vec<char>>()
                .into_iter()
                .rev()
                .collect();
            format!("*******{suffix}")
        }
    }
}

/// `truncate` a string to a maximum number of characters (`slice(0, n)`).
#[must_use]
pub fn truncate_chars(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_owned();
    }
    value.chars().take(max).collect()
}

/// `Date.prototype.toISOString()`: three fraction digits, `Z`.
#[must_use]
pub fn iso_millis(value: DateTime<Utc>) -> String {
    value.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// Read a `numeric` column that must not be null.
pub fn decimal_of(row: &sqlx::postgres::PgRow, column: &str) -> Result<Decimal, GovExecError> {
    row.try_get::<Decimal, _>(column)
        .map_err(GovExecError::from)
}

/// The status text of an enum column (cast to `::text` in the query).
pub fn row_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, GovExecError> {
    row.try_get::<String, _>(column).map_err(GovExecError::from)
}

/// An optional text column.
pub fn row_opt_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, GovExecError> {
    row.try_get::<Option<String>, _>(column)
        .map(|value| value.map(|text| text.to_owned()))
        .map_err(GovExecError::from)
}

/// The money formatter of the outbox payloads (`amount.toFixed(4)`).
#[must_use]
pub fn fixed4(value: Decimal) -> String {
    money_fixed_4(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masking_never_reveals_the_address() {
        assert_eq!(mask_address("finance@example.com"), "fi***@example.com");
        assert_eq!(mask_address("0912345678"), "*******5678");
        assert!(is_real_email("ops@merchant.ly"));
        assert!(!is_real_email("merchant@pending.payment-gateway.local"));
        assert!(!is_real_email(""));
    }

    #[test]
    fn truncation_counts_characters_not_bytes() {
        assert_eq!(truncate_chars("abc", 5), "abc");
        assert_eq!(truncate_chars("abcdef", 3), "abc");
        assert_eq!(truncate_chars("مصرف", 2), "مص");
    }

    #[test]
    fn iso_has_three_fraction_digits() {
        let value = "2026-11-28T10:11:12.123456Z"
            .parse::<DateTime<Utc>>()
            .expect("date");
        assert_eq!(iso_millis(value), "2026-11-28T10:11:12.123Z");
    }

    #[test]
    fn ownership_mode_and_fee_accrual_follow_the_route() {
        let base = AttemptSnapshot {
            id: Uuid::nil(),
            status: "SUCCEEDED".to_owned(),
            substatus: None,
            merchant_id: Uuid::nil(),
            link_id: Uuid::nil(),
            currency: "LYD".to_owned(),
            total_charged_amount: Decimal::ZERO,
            requested_amount: Decimal::ZERO,
            platform_commission_amount: Decimal::ZERO,
            net_merchant_amount: Decimal::ZERO,
            surcharge_amount: Decimal::ZERO,
            gateway_fee_amount: None,
            settled_amount: None,
            fee_bearer: "MERCHANT_ABSORBS".to_owned(),
            settlement_target: "PLATFORM_CLEARING".to_owned(),
            credential_set_id: Uuid::nil(),
            env: "LIVE".to_owned(),
            rail_id: Uuid::nil(),
            route_id: Uuid::nil(),
            wallet_gl_account_id: None,
            ledger_entry_id: None,
            gateway_id: None,
            gateway_kind: None,
            route_cost_model: None,
            terminal_at: None,
        };
        assert_eq!(base.ownership_mode(), "PLATFORM_CLEARING");
        let mut internal = base.clone();
        internal.gateway_kind = Some("INTERNAL".to_owned());
        assert_eq!(internal.ownership_mode(), "INTERNAL");
        let mut direct = base.clone();
        direct.settlement_target = "MERCHANT_DIRECT".to_owned();
        assert_eq!(direct.ownership_mode(), "MERCHANT_DIRECT");
        assert!(!base.fee_accrual());
        let mut accrual = base;
        accrual.route_cost_model = Some(json!({ "accrue_fee_at_confirm": true }));
        assert!(accrual.fee_accrual());
    }
}
