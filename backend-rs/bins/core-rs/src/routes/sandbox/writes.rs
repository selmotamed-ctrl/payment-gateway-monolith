//! Sandbox control writes (P7-T05 / P8-T05): wallet balance, seeding, reset, refunds, disputes,
//! Fake Rails accounts/clearing/scenarios/webhooks/statements and the reconciliation import.
//!
//! Port of the thirty write handlers of `core-back/api/internal/sandboxControl.ts` listed in
//! [`routes`]. The router in TS is mounted on `/internal/sandbox` with, in order:
//!
//! 1. `requireAuthentication` → [`pg_http::Authn::Session`] on every policy;
//! 2. `isSandboxPlane()` → [`support::ensure_plane`] answers `403 SANDBOX_PLANE_REQUIRED` on the Live
//!    core;
//! 3. `assertSandboxControlAccess` → [`support::assert_control_access`] (staff pass; a merchant
//!    principal needs `merchant:write` for every state change, because every route here is a write);
//! 4. the handler, which applies its own `requireStaff`, merchant scope and body validation.
//!
//! ## Money
//!
//! Every amount is a [`rust_decimal::Decimal`] parsed from the exact TS regex
//! (`^\d{1,14}(\.\d{1,4})?$`, signed for the Fake Rails delta), never a float. Wallet adjustments,
//! refunds, chargebacks and simulated cash-outs post real journal entries through
//! [`pg_ledger::post_entry`] in the caller's transaction, keyed exactly like TS
//! (`PAYMENT_ATTEMPT` for seeded history, `ADJUSTMENT` for wallet top-ups/refunds/cash-outs,
//! `COMMISSION_NETTING` for the merchant-direct commission netting and `DISPUTE_OUTCOME` for a lost
//! chargeback).
//!
//! ## Deliberate deviations (historical compatibility notes)
//!
//! - **DEV-SANDBOX-11:** the module posts through `pg-ledger` and selects account types with
//!   `pg-domain-ledger`; both are declared in `bins/core-rs/Cargo.toml` (P5 money-path wave), so no
//!   dependency change belongs to this file.
//! - **DEV-SANDBOX-12:** a wallet `DEBIT`/negative `SET_EXACT` posts the absolute amount. The TS
//!   `postWalletAdjustment` passes the signed delta to the ledger, whose `requirePositive` rejects
//!   every debit line (`INVALID_LEDGER_AMOUNT`), so the Sandbox "debit balance" control fails in TS;
//!   the intended ledger movement (and the route's own negative-balance guard) is the absolute
//!   amount.
//! - **DEV-SANDBOX-13:** the Sandbox reset deletes `access_tokens` before `applications` and clears
//!   `gl_accounts.credential_set_id` before deleting merchant credential sets. The TS order deletes
//!   applications first, which the `access_tokens.application_id` RESTRICT foreign key refuses, and
//!   credential-set GL accounts would refuse the credential-set delete.
//! - **DEV-SANDBOX-14:** a lost dispute is closed with `disputes.outcome_at`, not the TS
//!   `closedAt` field (the Prisma model has no `closed_at` on `disputes`, so the TS update argues an
//!   unknown field and answers 500).
//! - **Refunds:** the sandbox refund runs in one transaction. It locks the attempt `FOR UPDATE`,
//!   sums every `PENDING_REVIEW`/`APPROVED`/`EXECUTING`/`EXECUTED` refund adjustment against the
//!   exact `Decimal` refundable cap, invokes the pinned provider `REFUND`/`VOID` flow through the
//!   shared `PgFlowProvider`, `PgEgressAdapter` and `StepExecutor` with the same reference, amount
//!   and a deterministic per-slot `adjustmentId` idempotency key, then posts the
//!   proportional-commission journal, updates the adjustment/attempt, writes the outbox/audit rows
//!   and stores the idempotency response in that same transaction. The deterministic adjustment id
//!   means a database rollback after a successful provider call retries under the same provider
//!   idempotency key (replay or request-hash conflict) instead of issuing a second refund; a
//!   failed provider call before any money moves rolls back without an orphan adjustment.
//! - **DEV-SANDBOX-17:** malformed `:walletId`/`:attemptId`/`:disputeId` path ids answer the
//!   route's 404 (same rule as DEV-SANDBOX-04); Prisma answers 500 for an invalid UUID bind.
//! - **DEV-SANDBOX-18:** a non-canonical `cashout_requests.idempotency_key` is not re-validated;
//!   the TS route accepts any 8..128 characters here and the unique index is the guard.
//! - **Reconciliation import:** the Sandbox clearing import stages the generated CSV in the shared
//!   object vault (`RECON_STATEMENTS`) and runs the shared `ReconciliationJobHandler` synchronously
//!   for a gateway/environment/currency-scoped statement source. Matching, ambiguity cases,
//!   settlement sweeps, fee-variance postings, follow-up cases and the run marker are therefore the
//!   worker's one path; the route only filters the merchant-visible result, updates the job row and
//!   marks the Fake Rails clearing entries included after the worker succeeds.
//!
//! ## Commission netting and held chargebacks (parity, no deviation)
//!
//! A simulated cash-out routes through the shared `net_commission_before_cashout` helper
//! (`pg-gov-exec`), which is the same netting the daily `CommissionNettingWorker` and
//! `executeCashout` use: the merchant-direct commission receivable of the wallet's currency is
//! netted from `max(0, balance - open cash-outs)` before the payout, keyed
//! `netting:<merchantId>:cashout:<cashoutId>:<receivableAccount>` so a retry never nets twice.
//! `COMMISSION_NETTING_AT_CASHOUT` and `COMMISSION_NETTING_DRY_RUN` keep their TypeScript defaults
//! (`true` and `true`); with the dry run on, only `COMMISSION_NETTING_PROPOSED` is audited.
//!
//! A lost chargeback that would take the wallet below its negative-balance ceiling returns `HELD`
//! and opens the same P1 `HELD` operator case as `executeAdjustment` (4 h SLA, de-duplicated on
//! `(kind, attempt, open state)`, the adjustment linked to the case), with the
//! `ADJUSTMENT_HELD_FOR_REVIEW` audit row; the adjustment stays `APPROVED` and nothing is posted.
//!
//! Tokens, PANs and gateway secrets are never logged or echoed: the `pg_test_` token is returned
//! once (the TS `testTokenWarning` contract) and the Fake Rails control token is only sent in a
//! header.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::sync::Arc;

use chrono::{DateTime, Duration, NaiveDateTime, SecondsFormat, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_domain_auth::{generate_api_token, hash_access_token, ExecutionPlane, Principal};
use pg_domain_gov::{transition_cashout, CashoutDecision, CashoutState, CashoutTransition};
use pg_domain_ledger::{AccountType, LedgerScenario, LedgerScenarioStage};
use pg_flow_engine::ports::Attempt as FlowAttempt;
use pg_flow_engine::{
    CanonicalStepStatus, CredentialResolver, FlowPhase, SideEffect, StepContext, StepExecutor,
};
use pg_gov_exec::finance::{
    net_commission_before_cashout, proportional_refund_commission, CashoutNettingInput,
};
use pg_gov_exec::support::open_operator_case;
use pg_gov_exec::templates::{build_ledger_template, refund_scenario_for, TemplateInput};
use pg_ledger::{
    acquire_wallet_advisory_lock, post_entry, wallet_ledger_balance, AccountSelector,
    JournalTemplate, LedgerLineTemplate, PostContext, PostOptions,
};
use pg_objstore::{
    build_storage_key, seal_pgos1, BlobStore, BucketTier, KekKeyring, StorageNamespace,
};
use pg_workers::lifecycle_workers::{
    BackgroundJobHandler, BackgroundJobRow, ReconciliationHandlerConfig, ReconciliationJobHandler,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};

use crate::routes::common::{json_body, json_ok, json_response};
use crate::routes::fake_rails_control::ControlEndpoint;
use crate::routes::sandbox::control::{encode_component, ControlClient};
use crate::routes::sandbox::support::{
    assert_control_access_for, ensure_merchant_envelope, ensure_plane, header_value, money,
    parse_decimal, payout_details_json, principal, query_scalar, require_staff_for,
    resolve_merchant_id, wallet_amounts, WalletRef,
};
use crate::routes::write_support::{self, AuditActor};
use crate::routes::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// The JSON parser limit of the core (`1 MB` outside the report-engine prefix).
const JSON_LIMIT: u64 = 1_048_576;

/// The scopes of the sandbox demo token (`access_tokens.scopes`).
const SANDBOX_TOKEN_SCOPE: [&str; 3] = ["link:write", "link:read", "payment:read"];

/// `SEED_HISTORY_CHECKLIST`.
const SEED_HISTORY_CHECKLIST: [&str; 3] = [
    "MERCHANT_SCOPE_VERIFIED",
    "DEMO_DATA_UNDERSTOOD",
    "NO_LIVE_IMPACT_CONFIRMED",
];

/// `RESET_CHECKLIST`.
const RESET_CHECKLIST: [&str; 4] = [
    "MERCHANT_SCOPE_VERIFIED",
    "LIVE_ISOLATION_CONFIRMED",
    "RESET_IMPACT_ACKNOWLEDGED",
    "AUTHORITY_CONFIRMED",
];

/// `ACCOUNTS_RESET_CHECKLIST`.
const ACCOUNTS_RESET_CHECKLIST: [&str; 3] = [
    "ACCOUNT_SCOPE_VERIFIED",
    "RESET_IMPACT_ACKNOWLEDGED",
    "SANDBOX_ONLY_CONFIRMED",
];

/// `SCENARIO_CHECKLIST`.
const SCENARIO_CHECKLIST: [&str; 3] = [
    "SCENARIO_SCOPE_VERIFIED",
    "CHAOS_IMPACT_ACKNOWLEDGED",
    "SANDBOX_ONLY_CONFIRMED",
];

/// `TRANSACTION_ACTION_CHECKLIST`.
const TRANSACTION_ACTION_CHECKLIST: [&str; 3] = [
    "TRANSACTION_SCOPE_VERIFIED",
    "ACTION_IMPACT_ACKNOWLEDGED",
    "SANDBOX_ONLY_CONFIRMED",
];

/// `GLOBAL_RESET_CHECKLIST`.
const GLOBAL_RESET_CHECKLIST: [&str; 4] = [
    "SANDBOX_SCOPE_VERIFIED",
    "LIVE_ISOLATION_CONFIRMED",
    "RESET_IMPACT_ACKNOWLEDGED",
    "AUTHORITY_CONFIRMED",
];

// ---------------------------------------------------------------------------------------------
// Route table
// ---------------------------------------------------------------------------------------------

/// A Sandbox write route: `Channel::Sandbox`, session auth, a 1 MB JSON body and no static
/// authority list (the handler applies the router-level `assertSandboxControlAccess` check).
fn write_route(
    method: &str,
    path: &str,
    origin: &str,
    handler: crate::routes::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Sandbox, Authn::Session, origin)
            .body(BodyRule::Json { limit: JSON_LIMIT }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::None,
    }
}

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        write_route(
            "POST",
            "/internal/sandbox/merchant/wallets/:walletId/balance",
            "core-back/api/internal/sandboxControl.ts:294",
            wallet_balance,
        ),
        write_route(
            "POST",
            "/internal/sandbox/merchant/seed-history",
            "core-back/api/internal/sandboxControl.ts:342",
            seed_history,
        ),
        write_route(
            "POST",
            "/internal/sandbox/merchant/seed-demo",
            "core-back/api/internal/sandboxControl.ts:481",
            seed_demo,
        ),
        write_route(
            "POST",
            "/internal/sandbox/merchant/reset",
            "core-back/api/internal/sandboxControl.ts:695",
            merchant_reset,
        ),
        write_route(
            "POST",
            "/internal/sandbox/merchant/wallets/:walletId/simulate-cashout",
            "core-back/api/internal/sandboxControl.ts:776",
            simulate_cashout,
        ),
        write_route(
            "POST",
            "/internal/sandbox/merchant/payments/:attemptId/refund",
            "core-back/api/internal/sandboxControl.ts:891",
            refund_payment,
        ),
        write_route(
            "POST",
            "/internal/sandbox/merchant/payments/:attemptId/simulate-dispute",
            "core-back/api/internal/sandboxControl.ts:957",
            simulate_dispute,
        ),
        write_route(
            "POST",
            "/internal/sandbox/merchant/disputes/:disputeId/resolve",
            "core-back/api/internal/sandboxControl.ts:1014",
            resolve_dispute,
        ),
        write_route(
            "PATCH",
            "/internal/sandbox/merchant/wallets/:walletId/status",
            "core-back/api/internal/sandboxControl.ts:1766",
            wallet_status,
        ),
        write_route(
            "POST",
            "/internal/sandbox/merchant/webhooks/test-ping",
            "core-back/api/internal/sandboxControl.ts:1322",
            webhook_test_ping,
        ),
        write_route(
            "POST",
            "/internal/sandbox/merchant/reconciliation/import-fake-rails",
            "core-back/api/internal/sandboxControl.ts:1391",
            import_fake_rails,
        ),
        write_route(
            "POST",
            "/internal/sandbox/fake-rails/accounts/:accountId/restore",
            "core-back/api/internal/sandboxControl.ts:1201",
            restore_fake_account,
        ),
        write_route(
            "POST",
            "/internal/sandbox/fake-rails/accounts",
            "core-back/api/internal/sandboxControl.ts:1211",
            create_fake_account,
        ),
        write_route(
            "PATCH",
            "/internal/sandbox/fake-rails/accounts/:accountId",
            "core-back/api/internal/sandboxControl.ts:1231",
            patch_fake_account,
        ),
        write_route(
            "PATCH",
            "/internal/sandbox/fake-rails/accounts/:accountId/balance",
            "core-back/api/internal/sandboxControl.ts:1242",
            fake_account_balance,
        ),
        write_route(
            "PATCH",
            "/internal/sandbox/fake-rails/accounts/:accountId/state",
            "core-back/api/internal/sandboxControl.ts:1272",
            fake_account_state,
        ),
        write_route(
            "POST",
            "/internal/sandbox/fake-rails/accounts/reset",
            "core-back/api/internal/sandboxControl.ts:1299",
            reset_fake_accounts,
        ),
        write_route(
            "POST",
            "/internal/sandbox/fake-rails/clearing/generate-statement",
            "core-back/api/internal/sandboxControl.ts:1361",
            generate_clearing_statement,
        ),
        write_route(
            "POST",
            "/internal/sandbox/fake-rails/clearing/settle",
            "core-back/api/internal/sandboxControl.ts:1380",
            settle_clearing,
        ),
        write_route(
            "PUT",
            "/internal/sandbox/admin/fake-rails/scenarios/:railCode",
            "core-back/api/internal/sandboxControl.ts:2140",
            update_scenario,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/fake-rails/scenarios/preset/:railCode/:preset",
            "core-back/api/internal/sandboxControl.ts:2160",
            scenario_preset,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/fake-rails/scenarios/global/:preset",
            "core-back/api/internal/sandboxControl.ts:2165",
            scenario_global_preset,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/fake-rails/scenarios/reset",
            "core-back/api/internal/sandboxControl.ts:2170",
            scenario_reset,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/fake-rails/transactions/:transactionId/action",
            "core-back/api/internal/sandboxControl.ts:2207",
            transaction_action,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/fake-rails/webhooks/:transactionId/fire",
            "core-back/api/internal/sandboxControl.ts:2247",
            webhook_fire,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/fake-rails/webhooks/deliveries/:deliveryId/replay",
            "core-back/api/internal/sandboxControl.ts:2252",
            webhook_replay,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/fake-rails/webhooks/deliveries/:deliveryId/send-now",
            "core-back/api/internal/sandboxControl.ts:2257",
            webhook_send_now,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/fake-rails/webhooks/:transactionId/dispute",
            "core-back/api/internal/sandboxControl.ts:2262",
            webhook_dispute,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/fake-rails/statements/generate",
            "core-back/api/internal/sandboxControl.ts:2272",
            generate_tester_statement,
        ),
        write_route(
            "POST",
            "/internal/sandbox/admin/reset",
            "core-back/api/internal/sandboxControl.ts:2286",
            admin_reset,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------
// Fake Rails v2 control-plane write client
// ---------------------------------------------------------------------------------------------

/// The write half of `FakeRailsControlClient`: POST/PUT/PATCH with a JSON body.
///
/// The shared [`ControlEndpoint`] owns the transport (plain HTTP for a co-located emulator, or
/// internal-TLS HTTPS for a remote one), the token, the 10 s timeout, the response cap and the TS
/// error mapping; this wrapper only adds the write methods. No `Debug` implementation: the struct
/// carries the control token.
struct FakeRailsWriteClient {
    endpoint: ControlEndpoint,
}

impl FakeRailsWriteClient {
    fn from_env() -> Self {
        Self {
            endpoint: ControlEndpoint::from_env(),
        }
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, ApiError> {
        self.endpoint.request_json(method, path, body).await
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value, ApiError> {
        self.request("POST", path, Some(body)).await
    }

    async fn put(&self, path: &str, body: &Value) -> Result<Value, ApiError> {
        self.request("PUT", path, Some(body)).await
    }

    async fn patch(&self, path: &str, body: &Value) -> Result<Value, ApiError> {
        self.request("PATCH", path, Some(body)).await
    }
}

// ---------------------------------------------------------------------------------------------
// Request context and path helpers
// ---------------------------------------------------------------------------------------------

/// The `:segment` at `index` of the request path (0 is the empty string before the leading `/`).
fn path_segment(request: &HttpRequest, index: usize) -> String {
    request
        .path()
        .split('/')
        .nth(index)
        .unwrap_or_default()
        .to_owned()
}

/// The router-level guard: plane, authenticated principal, sandbox control access.
///
/// The method is always the current request method; every route here is a write, so a merchant
/// principal needs `merchant:write` (`assertSandboxControlAccess`).
fn context(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
) -> Result<Principal, ApiError> {
    ensure_plane(state)?;
    let principal = principal(principal_ref)?.clone();
    assert_control_access_for(&principal, request.method().as_str(), request.path())?;
    Ok(principal)
}

/// `principal.userId ?? fallback` as a UUID.
fn actor_uuid(principal: &Principal, fallback: Uuid) -> Uuid {
    principal
        .user_id
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok())
        .unwrap_or(fallback)
}

/// `isStaffPrincipal(principal) ? "ADMIN" : "MERCHANT"`.
fn actor_role(principal: &Principal) -> &'static str {
    if principal.is_staff() {
        "ADMIN"
    } else {
        "MERCHANT"
    }
}

/// The audit actor of a write, or `None` when the principal has no human user id (the audit table
/// has a `users` foreign key; a sandbox session mirror always carries one).
fn audit_actor(
    principal: &Principal,
    merchant_id: Uuid,
    request: &HttpRequest,
) -> Option<AuditActor> {
    let id = principal
        .user_id
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok())?;
    Some(AuditActor {
        id,
        role: principal
            .role
            .clone()
            .unwrap_or_else(|| "UNKNOWN".to_owned()),
        email: None,
        merchant_id: Some(merchant_id),
        request_id: crate::http::request_id(request),
        client_ip: write_support::client_ip(request),
        user_agent: request
            .headers()
            .get("x-client-user-agent")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
    })
}

/// The audit actor for an explicit human id (the finance checker of a chargeback).
fn audit_actor_id(id: Uuid, role: &str, merchant_id: Uuid, request: &HttpRequest) -> AuditActor {
    AuditActor {
        id,
        role: role.to_owned(),
        email: None,
        merchant_id: Some(merchant_id),
        request_id: crate::http::request_id(request),
        client_ip: write_support::client_ip(request),
        user_agent: request
            .headers()
            .get("x-client-user-agent")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
    }
}

/// Resolves the disabled system-automation user for background recovery audit rows, creating it
/// on first use (the audit table references a real `users` row via its actor id).
async fn system_audit_actor(connection: &mut PgConnection) -> Result<AuditActor, ApiError> {
    let email = pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL;
    if let Some(id) = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = $1 LIMIT 1")
        .bind(email)
        .fetch_optional(&mut *connection)
        .await
        .map_err(database)?
    {
        return Ok(AuditActor {
            id,
            role: "SYSTEM".to_owned(),
            email: Some(email.to_owned()),
            merchant_id: None,
            request_id: None,
            client_ip: None,
            user_agent: None,
        });
    }
    sqlx::query(
        "INSERT INTO users (id, created_at, updated_at, email, role, authorities_map, app_scope_ids,
                            is_maker, is_checker, mfa_required, status)
         VALUES ($1, now(), now(), $2, 'OPERATOR', '{}'::jsonb, '[]'::jsonb,
                 false, false, false, 'DISABLED')
         ON CONFLICT (email) DO NOTHING",
    )
    .bind(pg_types::new_v7())
    .bind(email)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    let id = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = $1 LIMIT 1")
        .bind(email)
        .fetch_one(&mut *connection)
        .await
        .map_err(database)?;
    Ok(AuditActor {
        id,
        role: "SYSTEM".to_owned(),
        email: Some(email.to_owned()),
        merchant_id: None,
        request_id: None,
        client_ip: None,
        user_agent: None,
    })
}

/// `now` as the JS `toISOString()` text.
fn iso_now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// A JS ISO timestamp from a `timestamp(3)` value.
fn iso_naive(value: NaiveDateTime) -> String {
    value.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn now_naive() -> NaiveDateTime {
    Utc::now().naive_utc()
}

// ---------------------------------------------------------------------------------------------
// Body validation (zod shape)
// ---------------------------------------------------------------------------------------------

fn issue(path: &str, code: &str, message: impl Into<String>) -> Value {
    let path_value = if path.is_empty() {
        json!([])
    } else {
        json!([path])
    };
    json!({
        "path": path_value,
        "code": code,
        "message": message.into(),
    })
}

fn invalid_body(issues: Vec<Value>) -> ApiError {
    ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(Value::Array(issues))
}

fn js_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// `z.object({…}).strict()`: an object with only the allowed keys.
fn strict_object(
    body: &Value,
    allowed: &[&str],
    optional: bool,
) -> Result<Map<String, Value>, ApiError> {
    match body {
        Value::Null if optional => Ok(Map::new()),
        Value::Object(map) => {
            let mut unknown: Vec<String> = map
                .keys()
                .filter(|key| !allowed.contains(&key.as_str()))
                .cloned()
                .collect();
            unknown.sort();
            if !unknown.is_empty() {
                return Err(invalid_body(vec![json!({
                    "path": [],
                    "code": "unrecognized_keys",
                    "message": format!(
                        "Unrecognized key(s) in object: {}",
                        unknown
                            .iter()
                            .map(|key| format!("'{key}'"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    "keys": unknown,
                })]));
            }
            Ok(map.clone())
        }
        other => Err(invalid_body(vec![issue(
            "",
            "invalid_type",
            format!("Expected object, received {}", js_type(other)),
        )])),
    }
}

/// The raw value of a map key (an explicit `null` is present and must be type-checked).
fn field_value<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    map.get(key)
}

fn required_issue(key: &str, expected: &str) -> ApiError {
    invalid_body(vec![issue(
        key,
        "invalid_type",
        format!("Invalid input: expected {expected}, received undefined"),
    )])
}

/// `z.string().min(..).max(..)`.
fn field_string(
    map: &Map<String, Value>,
    key: &str,
    required: bool,
    min: usize,
    max: usize,
) -> Result<Option<String>, ApiError> {
    let Some(value) = field_value(map, key) else {
        if required {
            return Err(required_issue(key, "string"));
        }
        return Ok(None);
    };
    let Value::String(text) = value else {
        return Err(invalid_body(vec![issue(
            key,
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                js_type(value)
            ),
        )]));
    };
    let length = text.encode_utf16().count();
    if length < min {
        return Err(invalid_body(vec![issue(
            key,
            "too_small",
            format!("Too small: expected string to have >= {min} characters"),
        )]));
    }
    if length > max {
        return Err(invalid_body(vec![issue(
            key,
            "too_big",
            format!("Too big: expected string to have <= {max} characters"),
        )]));
    }
    Ok(Some(text.clone()))
}

/// `z.string().nullable().optional()`.
fn field_nullable_string(
    map: &Map<String, Value>,
    key: &str,
    max: usize,
) -> Result<Option<Option<String>>, ApiError> {
    let Some(value) = map.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(None));
    }
    let Some(text) = value.as_str() else {
        return Err(invalid_body(vec![issue(
            key,
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                js_type(value)
            ),
        )]));
    };
    if text.encode_utf16().count() > max {
        return Err(invalid_body(vec![issue(
            key,
            "too_big",
            format!("Too big: expected string to have <= {max} characters"),
        )]));
    }
    Ok(Some(Some(text.to_owned())))
}

/// A decimal literal check of `^\d{1,14}(\.\d{1,4})?$` (a leading `-` when `signed`).
fn is_amount_literal(raw: &str, signed: bool) -> bool {
    let body = if signed {
        raw.strip_prefix('-').unwrap_or(raw)
    } else {
        raw
    };
    let (integer, fraction) = match body.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (body, None),
    };
    let integer_ok = !integer.is_empty()
        && integer.len() <= 14
        && integer.bytes().all(|byte| byte.is_ascii_digit());
    let fraction_ok = match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.len() <= 4
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    };
    integer_ok && fraction_ok
}

/// `z.string().regex(/^\d{1,14}(\.\d{1,4})?$/)` (signed variant for `deltaLyd`).
fn field_money(
    map: &Map<String, Value>,
    key: &str,
    required: bool,
    signed: bool,
) -> Result<Option<Decimal>, ApiError> {
    let Some(value) = field_value(map, key) else {
        if required {
            return Err(required_issue(key, "string"));
        }
        return Ok(None);
    };
    let Value::String(text) = value else {
        return Err(invalid_body(vec![issue(
            key,
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                js_type(value)
            ),
        )]));
    };
    if !is_amount_literal(text, signed) {
        return Err(invalid_body(vec![issue(
            key,
            "invalid_format",
            "Invalid string: must match the monetary amount pattern",
        )]));
    }
    use std::str::FromStr;
    Decimal::from_str(text).map(Some).map_err(|_| {
        invalid_body(vec![issue(
            key,
            "invalid_format",
            "Invalid monetary amount",
        )])
    })
}

/// `z.string().regex(/^\d{4,8}$/).nullable().optional()`.
fn field_static_otp(
    map: &Map<String, Value>,
    key: &str,
) -> Result<Option<Option<String>>, ApiError> {
    let Some(value) = map.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(None));
    }
    let Some(text) = value.as_str() else {
        return Err(invalid_body(vec![issue(
            key,
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                js_type(value)
            ),
        )]));
    };
    let valid = (4..=8).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit());
    if !valid {
        return Err(invalid_body(vec![issue(
            key,
            "invalid_format",
            "Invalid string: must match /^\\d{4,8}$/",
        )]));
    }
    Ok(Some(Some(text.to_owned())))
}

/// `z.boolean()`.
fn field_bool(
    map: &Map<String, Value>,
    key: &str,
    required: bool,
) -> Result<Option<bool>, ApiError> {
    let Some(value) = field_value(map, key) else {
        if required {
            return Err(required_issue(key, "boolean"));
        }
        return Ok(None);
    };
    value.as_bool().map(Some).ok_or_else(|| {
        invalid_body(vec![issue(
            key,
            "invalid_type",
            format!(
                "Invalid input: expected boolean, received {}",
                js_type(value)
            ),
        )])
    })
}

/// `z.enum([...])`.
fn field_enum(
    map: &Map<String, Value>,
    key: &str,
    required: bool,
    allowed: &[&str],
) -> Result<Option<String>, ApiError> {
    let Some(value) = field_value(map, key) else {
        if required {
            return Err(required_issue(key, "string"));
        }
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(invalid_body(vec![issue(
            key,
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                js_type(value)
            ),
        )]));
    };
    if allowed.contains(&text) {
        return Ok(Some(text.to_owned()));
    }
    Err(invalid_body(vec![json!({
        "path": [key],
        "code": "invalid_value",
        "message": format!("Invalid option: expected one of {}", allowed.join("|")),
        "values": allowed,
    })]))
}

/// `z.coerce.number().int()` (accepts a JSON number or a numeric string, like JS `Number`).
fn field_int(map: &Map<String, Value>, key: &str) -> Result<Option<i64>, ApiError> {
    let Some(value) = field_value(map, key) else {
        return Ok(None);
    };
    match value {
        Value::Number(number) => number
            .as_i64()
            .map(Some)
            .ok_or_else(|| invalid_body(vec![issue(key, "invalid_type", "Expected an integer")])),
        Value::String(text) => {
            use std::str::FromStr;
            let parsed = Decimal::from_str(text.trim())
                .map_err(|_| invalid_body(vec![issue(key, "invalid_type", "Expected a number")]))?;
            if !parsed.fract().is_zero() {
                return Err(invalid_body(vec![issue(
                    key,
                    "invalid_type",
                    "Expected an integer",
                )]));
            }
            parsed.to_i64().map(Some).ok_or_else(|| {
                invalid_body(vec![issue(key, "invalid_type", "Expected an integer")])
            })
        }
        other => Err(invalid_body(vec![issue(
            key,
            "invalid_type",
            format!("Expected a number, received {}", js_type(other)),
        )])),
    }
}

/// `z.array(z.string().max(max_len)).max(max_items)`.
fn field_string_array(
    map: &Map<String, Value>,
    key: &str,
    max_items: usize,
    max_len: usize,
) -> Result<Vec<String>, ApiError> {
    let Some(value) = map.get(key) else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(invalid_body(vec![issue(
            key,
            "invalid_type",
            format!("Invalid input: expected array, received {}", js_type(value)),
        )]));
    };
    if items.len() > max_items {
        return Err(invalid_body(vec![issue(
            key,
            "too_big",
            format!("Too big: expected array to have <= {max_items} items"),
        )]));
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(invalid_body(vec![issue(
                key,
                "invalid_type",
                format!("Invalid input: expected string, received {}", js_type(item)),
            )]));
        };
        if text.encode_utf16().count() > max_len {
            return Err(invalid_body(vec![issue(
                key,
                "too_big",
                format!("Too big: expected string to have <= {max_len} characters"),
            )]));
        }
        out.push(text.to_owned());
    }
    Ok(out)
}

/// `checklist.filter((entry) => allowed.has(entry))`.
fn filtered_checklist(
    map: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<Vec<String>, ApiError> {
    let raw = field_string_array(map, key, 10, 64)?;
    Ok(raw
        .into_iter()
        .filter(|entry| allowed.contains(&entry.as_str()))
        .collect())
}

/// `z.record(z.string(), z.unknown())`: an object, defaulting to `{}`.
fn field_record(map: &Map<String, Value>, key: &str) -> Result<Value, ApiError> {
    let Some(value) = field_value(map, key) else {
        return Ok(json!({}));
    };
    if value.is_object() {
        return Ok(value.clone());
    }
    Err(invalid_body(vec![issue(
        key,
        "invalid_type",
        format!(
            "Invalid input: expected record, received {}",
            js_type(value)
        ),
    )]))
}

// ---------------------------------------------------------------------------------------------
// Money and database helpers
// ---------------------------------------------------------------------------------------------

fn money_text(value: Decimal) -> String {
    money(Some(value))
}

fn decimal_from_micros(micros: i128) -> Decimal {
    Decimal::from_i128_with_scale(micros, 4)
}

fn micros_from_decimal(value: Decimal) -> Result<i128, ApiError> {
    value
        .checked_mul(Decimal::from(10_000_i64))
        .and_then(|scaled| scaled.trunc().to_i128())
        .ok_or_else(|| {
            ApiError::new(
                400,
                "INVALID_BODY",
                "The monetary amount is out of the supported range",
            )
        })
}

fn micros_from_text(value: &str) -> Result<i128, ApiError> {
    micros_from_decimal(parse_decimal(value))
}

/// A `Decimal` rendered like `Prisma.Decimal#toString` (trailing zeros removed).
#[cfg(test)]
fn js_decimal_text(value: Decimal) -> String {
    let normalized = value.normalize();
    let text = normalized.to_string();
    if text == "-0" {
        "0".to_owned()
    } else {
        text
    }
}

fn database(error: sqlx::Error) -> ApiError {
    crate::routes::common::database_error(error)
}

/// Map a ledger failure: database errors keep the 500 envelope, validation errors stay 400.
fn ledger_error(error: pg_ledger::LedgerError) -> ApiError {
    match error {
        pg_ledger::LedgerError::Db(inner) => database(inner),
        other => {
            let status = if other.code() == "DATABASE_ERROR" {
                500
            } else {
                400
            };
            ApiError::new(status, other.code(), other.to_string())
        }
    }
}

/// Map a governance failure onto the API envelope.
fn gov_error(error: pg_gov_exec::GovExecError) -> ApiError {
    let mut mapped = ApiError::new(error.status, error.code, error.message);
    if let Some(details) = error.details {
        mapped = mapped.with_details(details);
    }
    mapped
}

/// Post one template on the caller's transaction (no-op for a template with no line, which the TS
/// `MERCHANT_DIRECT` zero-commission refund allows).
async fn post_journal(
    connection: &mut PgConnection,
    template: &JournalTemplate,
    context: PostContext,
) -> Result<Option<Uuid>, ApiError> {
    if template.lines.is_empty() {
        return Ok(None);
    }
    let options = PostOptions::from_env(context).map_err(ledger_error)?;
    let posted = post_entry(&mut *connection, template, &options)
        .await
        .map_err(ledger_error)?;
    Ok(Some(posted.entry.id))
}

/// `walletLedgerContext` for a wallet-scoped posting.
fn wallet_context(merchant_id: Uuid, wallet_gl_account_id: Uuid, currency: &str) -> PostContext {
    PostContext::new()
        .with_merchant(merchant_id.to_string())
        .with_env("SANDBOX")
        .with_currency(currency)
        .with_account(AccountType::MerchantWallet, wallet_gl_account_id)
}

/// `COMMISSION_NETTING_AT_CASHOUT` (TypeScript default `true`).
fn netting_at_cashout_enabled() -> bool {
    env_flag("COMMISSION_NETTING_AT_CASHOUT", true)
}

/// `COMMISSION_NETTING_DRY_RUN` (TypeScript default `true`: the staged rollout only audits the
/// proposal; an operator turns it off to collect).
fn netting_dry_run() -> bool {
    env_flag("COMMISSION_NETTING_DRY_RUN", true)
}

/// A boolean environment flag with the TS `booleanFromEnvironment` spellings.
fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => true,
            "false" | "0" | "no" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

#[derive(Debug, Clone)]
struct SandboxWallet {
    id: Uuid,
    merchant_id: Uuid,
    gl_account_id: Uuid,
    currency: String,
}

fn wallet_not_found() -> ApiError {
    ApiError::new(
        404,
        "SANDBOX_WALLET_NOT_FOUND",
        "The sandbox wallet does not exist",
    )
}

async fn load_wallet(
    pool: &PgPool,
    wallet_id: Uuid,
    merchant_id: Uuid,
) -> Result<SandboxWallet, ApiError> {
    let row = sqlx::query(
        "SELECT id, merchant_id, gl_account_id, currency
           FROM wallets WHERE id = $1 AND merchant_id = $2",
    )
    .bind(wallet_id)
    .bind(merchant_id)
    .fetch_optional(pool)
    .await
    .map_err(database)?
    .ok_or_else(wallet_not_found)?;
    Ok(SandboxWallet {
        id: row.try_get("id").map_err(database)?,
        merchant_id: row.try_get("merchant_id").map_err(database)?,
        gl_account_id: row.try_get("gl_account_id").map_err(database)?,
        currency: row.try_get("currency").map_err(database)?,
    })
}

async fn wallet_available(pool: &PgPool, wallet: &SandboxWallet) -> Result<String, ApiError> {
    let amounts = wallet_amounts(
        pool,
        &[WalletRef {
            id: wallet.id,
            gl_account_id: wallet.gl_account_id,
            currency: wallet.currency.clone(),
        }],
    )
    .await?;
    Ok(amounts
        .first()
        .map(|amount| amount.available_balance.clone())
        .unwrap_or_else(|| "0.0000".to_owned()))
}

/// One Sandbox sync-audit row (`sandbox_sync_audits`).
async fn sync_audit(
    connection: &mut PgConnection,
    sync_type: &str,
    merchant_id: Option<Uuid>,
    actor_id: Option<Uuid>,
    role: &str,
    summary: Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO sandbox_sync_audits (id, sync_type, merchant_id, actor_id, actor_role,
                                          summary_json)
         VALUES ($1, $2, $3::uuid, $4::uuid, $5, $6::jsonb)",
    )
    .bind(pg_types::cuid())
    .bind(sync_type)
    .bind(merchant_id)
    .bind(actor_id)
    .bind(role)
    .bind(summary)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    Ok(())
}

/// [`sync_audit`] on its own pooled connection (the routes whose money write already committed).
async fn sync_audit_pool(
    pool: &PgPool,
    sync_type: &str,
    merchant_id: Option<Uuid>,
    actor_id: Option<Uuid>,
    role: &str,
    summary: Value,
) -> Result<(), ApiError> {
    let mut connection = pool.acquire().await.map_err(database)?;
    sync_audit(
        &mut connection,
        sync_type,
        merchant_id,
        actor_id,
        role,
        summary,
    )
    .await
}

/// A `sqlx` row count as `i64`.
async fn count_rows(
    connection: &mut PgConnection,
    sql: &'static str,
    merchant_id: Uuid,
) -> Result<i64, ApiError> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(merchant_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(database)
}

// ---------------------------------------------------------------------------------------------
// Merchant wallet balance
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WalletMode {
    Credit,
    Debit,
    SetExact,
}

impl WalletMode {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "CREDIT" => Some(Self::Credit),
            "DEBIT" => Some(Self::Debit),
            "SET_EXACT" => Some(Self::SetExact),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Credit => "CREDIT",
            Self::Debit => "DEBIT",
            Self::SetExact => "SET_EXACT",
        }
    }
}

/// The signed wallet delta of a balance edit (`POST …/balance`).
fn wallet_delta_micros(mode: WalletMode, requested: i128, current: i128) -> i128 {
    match mode {
        WalletMode::Credit => requested,
        WalletMode::Debit => -requested,
        WalletMode::SetExact => requested.saturating_sub(current),
    }
}

/// The route's negative-balance guard (`currentMicros + delta < 0n`).
fn wallet_balance_allows(current: i128, delta: i128) -> bool {
    current.saturating_add(delta) >= 0
}

/// `postWalletAdjustment`: one balanced `ADJUSTMENT` entry plus the sandbox sync audit.
///
/// DEV-SANDBOX-12 posts the absolute amount; the negative-balance guard above has already refused
/// a result below zero, and the ledger's `requirePositive` cannot carry a signed line.
async fn post_wallet_adjustment_mode(
    state: &AppState,
    wallet: &SandboxWallet,
    mode: WalletMode,
    requested_micros: i128,
    reason: &str,
    actor_id: Uuid,
    role: &str,
) -> Result<String, ApiError> {
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    acquire_wallet_advisory_lock(&mut tx, wallet.gl_account_id)
        .await
        .map_err(ledger_error)?;
    let current_dec = wallet_ledger_balance(&mut tx, wallet.gl_account_id)
        .await
        .map_err(ledger_error)?;
    let current = micros_from_decimal(current_dec)?;
    let delta_micros = wallet_delta_micros(mode, requested_micros, current);
    if !wallet_balance_allows(current, delta_micros) {
        return Err(ApiError::new(
            409,
            "NEGATIVE_SANDBOX_WALLET_BALANCE",
            "The resulting sandbox wallet balance cannot be negative",
        ));
    }
    if delta_micros == 0 {
        tx.commit().await.map_err(database)?;
        return Ok(money_text(current_dec));
    }
    let signed = decimal_from_micros(delta_micros);
    let amount = signed.abs();
    let amount_text = money_text(amount);
    let credit = delta_micros > 0;
    let description = format!(
        "Sandbox wallet {} ({amount_text} {})",
        if credit { "top-up" } else { "debit" },
        wallet.currency
    );
    let template = {
        let mut template = JournalTemplate::new(
            "ADJUSTMENT",
            format!("SANDBOX_WALLET:{}:{}", wallet.id, Uuid::new_v4()),
            description,
            wallet.currency.clone(),
        );
        let wallet_selector =
            AccountSelector::new(AccountType::MerchantWallet).with_account_id(wallet.gl_account_id);
        let treasury = AccountSelector::new(AccountType::Treasury);
        if credit {
            template = template
                .with_line(LedgerLineTemplate::debit(amount, treasury))
                .with_line(LedgerLineTemplate::credit(amount, wallet_selector));
        } else {
            template = template
                .with_line(LedgerLineTemplate::debit(amount, wallet_selector))
                .with_line(LedgerLineTemplate::credit(amount, treasury));
        }
        template
    };
    let context = wallet_context(wallet.merchant_id, wallet.gl_account_id, &wallet.currency);
    post_journal(&mut tx, &template, context).await?;
    sync_audit(
        &mut tx,
        "WALLET_TOPUP",
        Some(wallet.merchant_id),
        Some(actor_id),
        role,
        json!({
            "walletId": wallet.id,
            "delta": amount_text,
            "direction": if credit { "CREDIT" } else { "DEBIT" },
            "reason": reason,
        }),
    )
    .await?;
    let updated = wallet_ledger_balance(&mut tx, wallet.gl_account_id)
        .await
        .map_err(ledger_error)?;
    tx.commit().await.map_err(database)?;
    Ok(money_text(updated))
}

/// `POST /internal/sandbox/merchant/wallets/:walletId/balance`.
pub fn wallet_balance<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match wallet_balance_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn wallet_balance_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(
        &body,
        &["mode", "amountMinor", "amountLyd", "reason"],
        false,
    )?;
    let mode_text = field_enum(&map, "mode", true, &["CREDIT", "DEBIT", "SET_EXACT"])?
        .unwrap_or_else(|| "SET_EXACT".to_owned());
    let mode = WalletMode::parse(&mode_text)
        .ok_or_else(|| invalid_body(vec![issue("mode", "invalid_value", "Invalid mode")]))?;
    let amount_minor = field_int(&map, "amountMinor")?.unwrap_or(0);
    if amount_minor < 0 {
        return Err(invalid_body(vec![issue(
            "amountMinor",
            "too_small",
            "Too small: expected number to be >=0",
        )]));
    }
    let amount_lyd = field_money(&map, "amountLyd", false, false)?;
    let reason = field_string(&map, "reason", false, 0, 255)?;

    let wallet_id = Uuid::parse_str(&path_segment(request, 5)).map_err(|_| wallet_not_found())?;
    let wallet = load_wallet(&state.pools.main, wallet_id, merchant_id).await?;
    let requested = match amount_lyd {
        Some(value) => micros_from_decimal(value)?,
        None => i128::from(amount_minor).saturating_mul(10),
    };
    let actor = actor_uuid(&principal, merchant_id);
    let reason = reason.unwrap_or_else(|| format!("Sandbox wallet {}", mode.as_str()));
    let balance = post_wallet_adjustment_mode(
        state,
        &wallet,
        mode,
        requested,
        &reason,
        actor,
        actor_role(&principal),
    )
    .await?;
    Ok(json_ok(&json!({
        "ok": true,
        "walletId": wallet.id,
        "availableBalance": balance,
    })))
}

// ---------------------------------------------------------------------------------------------
// Seed history
// ---------------------------------------------------------------------------------------------

/// Base-36 of a millisecond timestamp (`Date.now().toString(36)`).
fn base36(mut value: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".to_owned();
    }
    let mut out = Vec::new();
    while value > 0 {
        out.push(DIGITS[(value % 36) as usize]);
        value /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_else(|_| "0".to_owned())
}

/// Three random bytes as lowercase hex (`randomBytes(3).toString("hex")`).
fn random_hex3() -> String {
    let bytes = Uuid::new_v4();
    let raw = bytes.as_bytes();
    format!("{:02x}{:02x}{:02x}", raw[0], raw[1], raw[2])
}

/// `randomBytes(12).toString("base64url")` for the Sandbox link key.
fn random_base64url12() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let bytes = Uuid::new_v4();
    let raw = &bytes.as_bytes()[..12];
    let mut out = String::with_capacity(16);
    let mut index = 0;
    while index < raw.len() {
        let b0 = u32::from(raw[index]);
        let b1 = if index + 1 < raw.len() {
            u32::from(raw[index + 1])
        } else {
            0
        };
        let b2 = if index + 2 < raw.len() {
            u32::from(raw[index + 2])
        } else {
            0
        };
        let chunk = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(ALPHABET[((chunk >> 18) & 63) as usize]));
        out.push(char::from(ALPHABET[((chunk >> 12) & 63) as usize]));
        if index + 1 < raw.len() {
            out.push(char::from(ALPHABET[((chunk >> 6) & 63) as usize]));
        }
        if index + 2 < raw.len() {
            out.push(char::from(ALPHABET[(chunk & 63) as usize]));
        }
        index += 3;
    }
    out
}

struct SeedRoute {
    route_id: Uuid,
    rail_id: Uuid,
    rail_code: String,
    gateway_code: String,
    gateway_id: Uuid,
}

/// `POST /internal/sandbox/merchant/seed-history`.
pub fn seed_history<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match seed_history_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn seed_history_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["count", "amountLyd", "checklist"], true)?;
    let count = field_int(&map, "count")?.unwrap_or(20);
    if count < 1 {
        return Err(invalid_body(vec![issue(
            "count",
            "too_small",
            "Too small: expected number to be >=1",
        )]));
    }
    if count > 100 {
        return Err(invalid_body(vec![issue(
            "count",
            "too_big",
            "Too big: expected number to be <=100",
        )]));
    }
    let count = usize::try_from(count).unwrap_or(20);
    let amount_lyd = field_money(&map, "amountLyd", false, false)?;
    let checklist = filtered_checklist(&map, "checklist", &SEED_HISTORY_CHECKLIST)?;

    ensure_merchant_envelope(
        &state.pools.main,
        merchant_id,
        header_value(request, "x-merchant-name").as_deref(),
        header_value(request, "x-merchant-email").as_deref(),
    )
    .await?;

    let link = sqlx::query(
        "SELECT l.id, l.application_id, l.amount, l.currency, l.fee_bearer::text AS fee_bearer,
                w.gl_account_id
           FROM payment_links l
           JOIN applications a ON a.id = l.application_id
           JOIN wallets w ON w.id = l.wallet_id
          WHERE a.merchant_id = $1
          ORDER BY l.created_at ASC, l.id ASC
          LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?
    .ok_or_else(|| {
        ApiError::new(
            409,
            "SANDBOX_LINK_REQUIRED",
            "Seed the demo workspace before generating payment history",
        )
    })?;
    let link_id: Uuid = link.try_get("id").map_err(database)?;
    let application_id: Uuid = link.try_get("application_id").map_err(database)?;
    let link_amount: Decimal = link.try_get("amount").map_err(database)?;
    let link_currency: String = link.try_get("currency").map_err(database)?;
    let link_fee_bearer: String = link.try_get("fee_bearer").map_err(database)?;
    let link_gl_account_id: Uuid = link.try_get("gl_account_id").map_err(database)?;

    let route_row = sqlx::query(
        "SELECT rr.id AS route_id, rr.rail_id, rr.gateway_id, r.code AS rail_code,
                g.code AS gateway_code
           FROM rail_routes rr
           JOIN rails r ON r.id = rr.rail_id
           JOIN gateways g ON g.id = rr.gateway_id
          WHERE rr.status = 'ACTIVE' AND g.status = 'LIVE'
          ORDER BY rr.priority DESC, rr.id ASC
          LIMIT 1",
    )
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?
    .ok_or_else(|| {
        ApiError::new(
            503,
            "SANDBOX_ROUTE_MISSING",
            "No active sandbox route is available",
        )
    })?;
    let route = SeedRoute {
        route_id: route_row.try_get("route_id").map_err(database)?,
        rail_id: route_row.try_get("rail_id").map_err(database)?,
        gateway_id: route_row.try_get("gateway_id").map_err(database)?,
        rail_code: route_row.try_get("rail_code").map_err(database)?,
        gateway_code: route_row.try_get("gateway_code").map_err(database)?,
    };

    let gateway_version_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM gateway_versions WHERE gateway_id = $1
          ORDER BY version_number DESC, id ASC LIMIT 1",
    )
    .bind(route.gateway_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?;
    let credential_set_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM credential_sets
          WHERE gateway_id = $1 AND env = 'SANDBOX' AND owner_merchant_id IS NULL
          ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(route.gateway_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?;
    let credential_set_id = match credential_set_id {
        Some(value) => Some(value),
        None => sqlx::query_scalar(
            "SELECT id FROM credential_sets
                  WHERE gateway_id = $1 AND env = 'SANDBOX' AND owner_merchant_id = $2
                  ORDER BY created_at ASC, id ASC LIMIT 1",
        )
        .bind(route.gateway_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database)?,
    };
    let (Some(gateway_version_id), Some(credential_set_id)) =
        (gateway_version_id, credential_set_id)
    else {
        return Err(ApiError::new(
            503,
            "SANDBOX_REFERENCE_INCOMPLETE",
            "The sandbox gateway version or credential set is missing",
        ));
    };

    let commission_profile_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM commission_profiles
          WHERE (merchant_id = $1 AND application_id IS NULL)
             OR (merchant_id IS NULL AND application_id IS NULL)
          ORDER BY merchant_id DESC NULLS LAST, created_at ASC, id ASC
          LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?;
    let commission_profile_id = match commission_profile_id {
        Some(value) => value,
        None => {
            let id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO commission_profiles
                   (id, created_at, updated_at, merchant_id, application_id, rail_code, calc_type,
                    flat_fee, percentage_rate, min_fee, fee_bearer_default, rounding_mode,
                    effective_from, seed_key)
                 VALUES ($1, now(), now(), NULL, NULL, $2, 'FLAT'::\"CommissionCalcType\",
                         0, 0, 0, $3::\"FeeBearer\", 'HALF_UP', $4, $5)
                 ON CONFLICT (seed_key) DO UPDATE SET updated_at = now()
                 RETURNING id",
            )
            .bind(id)
            .bind(&route.rail_code)
            .bind(&link_fee_bearer)
            .bind(
                DateTime::from_timestamp(0, 0)
                    .map(|value| value.naive_utc())
                    .unwrap_or_else(now_naive),
            )
            .bind(format!(
                "sandbox-history:{}:{}",
                merchant_id, route.rail_code
            ))
            .fetch_one(&state.pools.main)
            .await
            .map_err(database)?
            .try_get::<Uuid, _>("id")
            .map_err(database)?
        }
    };

    let amount = amount_lyd.unwrap_or(link_amount);
    let actor = actor_uuid(&principal, merchant_id);
    let role = actor_role(&principal);
    let mut created: Vec<Uuid> = Vec::with_capacity(count);
    for index in 0..count {
        let millis = u64::try_from(Utc::now().timestamp_millis()).unwrap_or(0);
        let reference = format!("sbx_hist_{}_{}_{}", base36(millis), index, random_hex3());
        let occurred_at = Utc::now() - Duration::days(i64::try_from(index + 1).unwrap_or(1));
        let occurred_naive = occurred_at.naive_utc();
        let mut tx = state.pools.main.begin().await.map_err(database)?;
        let group_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO attempt_groups
               (id, created_at, updated_at, link_id, customer_fingerprint, success_count)
             VALUES ($1, now(), now(), $2, $3, 1)",
        )
        .bind(group_id)
        .bind(link_id)
        .bind(format!("sandbox-history:{reference}"))
        .execute(&mut *tx)
        .await
        .map_err(database)?;

        let attempt_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO payment_attempts
               (id, created_at, updated_at, reference, link_id, attempt_group_id, application_id,
                merchant_id, rail_id, route_id, credential_set_id, gateway_version_id,
                commission_profile_id, env, mode, status, requested_amount, surcharge_amount,
                total_charged_amount, settled_amount, gateway_fee_amount,
                platform_commission_amount, net_merchant_amount, fee_bearer, currency,
                customer_fields_masked, context_ciphertext, expires_at, grace_expires_at,
                terminal_at, provider_reference)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
                     'SANDBOX'::\"GatewayEnvironmentType\", 'SANDBOX_HISTORY',
                     'SUCCEEDED'::\"AttemptStatus\", $14, 0, $14, $14, 0, 0, $14,
                     $15::\"FeeBearer\", $16, '{}'::jsonb, '', $2, $2, $2, $17)",
        )
        .bind(attempt_id)
        .bind(occurred_naive)
        .bind(now_naive())
        .bind(&reference)
        .bind(link_id)
        .bind(group_id)
        .bind(application_id)
        .bind(merchant_id)
        .bind(route.rail_id)
        .bind(route.route_id)
        .bind(credential_set_id)
        .bind(gateway_version_id)
        .bind(commission_profile_id)
        .bind(amount)
        .bind(&link_fee_bearer)
        .bind(&link_currency)
        .bind(format!("FAKE-{reference}"))
        .execute(&mut *tx)
        .await
        .map_err(database)?;

        let template = {
            let mut template = JournalTemplate::new(
                "PAYMENT_ATTEMPT",
                attempt_id.to_string(),
                format!("Sandbox historical payment {reference}"),
                link_currency.clone(),
            );
            template = template
                .with_line(LedgerLineTemplate::debit(
                    amount,
                    AccountSelector::new(AccountType::Treasury),
                ))
                .with_line(LedgerLineTemplate::credit(
                    amount,
                    AccountSelector::new(AccountType::MerchantWallet)
                        .with_account_id(link_gl_account_id),
                ));
            template
        };
        let posted = post_journal(
            &mut tx,
            &template,
            wallet_context(merchant_id, link_gl_account_id, &link_currency),
        )
        .await?;
        if let Some(entry_id) = posted {
            sqlx::query("UPDATE payment_attempts SET ledger_entry_id = $2 WHERE id = $1")
                .bind(attempt_id)
                .bind(entry_id)
                .execute(&mut *tx)
                .await
                .map_err(database)?;
        }
        tx.commit().await.map_err(database)?;
        created.push(attempt_id);
    }

    sync_audit_pool(
        &state.pools.main,
        "MERCHANT_HISTORY_SEED",
        Some(merchant_id),
        Some(actor),
        role,
        json!({
            "attempts": created.len(),
            "railCode": route.rail_code,
            "gatewayCode": route.gateway_code,
            "checklist": checklist,
        }),
    )
    .await?;
    Ok(json_response(
        StatusCode::CREATED,
        &json!({ "ok": true, "created": created.len(), "attemptIds": created }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Seed demo workspace
// ---------------------------------------------------------------------------------------------

/// `POST /internal/sandbox/merchant/seed-demo`.
pub fn seed_demo<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match seed_demo_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn seed_demo_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["checklist"], true)?;
    let checklist = filtered_checklist(&map, "checklist", &SEED_HISTORY_CHECKLIST)?;
    ensure_merchant_envelope(
        &state.pools.main,
        merchant_id,
        header_value(request, "x-merchant-name").as_deref(),
        header_value(request, "x-merchant-email").as_deref(),
    )
    .await?;
    let actor = actor_uuid(&principal, merchant_id);

    let mut tx = state.pools.main.begin().await.map_err(database)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("sandbox-seed:{merchant_id}"))
        .execute(&mut *tx)
        .await
        .map_err(database)?;

    let existing_wallet: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT id, gl_account_id, status::text AS status FROM wallets
          WHERE merchant_id = $1 ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?;
    let (wallet_id, wallet_gl_account_id) = match existing_wallet {
        Some((id, gl_account_id, status)) => {
            if status != "ACTIVE" {
                sqlx::query(
                    "UPDATE wallets SET status = 'ACTIVE', updated_at = now() WHERE id = $1",
                )
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(database)?;
            }
            (id, gl_account_id)
        }
        None => {
            let gl_account_id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO gl_accounts
                   (id, created_at, updated_at, account_type, owner_id, currency, shard_count)
                 VALUES ($1, now(), now(), 'MERCHANT_WALLET'::\"GlAccountType\", $2, 'LYD', 64)",
            )
            .bind(gl_account_id)
            .bind(merchant_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(database)?;
            let id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO wallets
                   (id, created_at, updated_at, merchant_id, gl_account_id, currency, name, status)
                 VALUES ($1, now(), now(), $2, $3, 'LYD', 'Sandbox Primary LYD Wallet',
                         'ACTIVE'::\"WalletStatus\")",
            )
            .bind(id)
            .bind(merchant_id)
            .bind(gl_account_id)
            .execute(&mut *tx)
            .await
            .map_err(database)?;
            (id, gl_account_id)
        }
    };

    let existing_application: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, status::text AS status FROM applications
          WHERE merchant_id = $1 AND assigned_wallet_id = $2
          ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(merchant_id)
    .bind(wallet_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?;
    let application_id = match existing_application {
        Some((id, status)) => {
            if status != "ACTIVE" {
                sqlx::query(
                    "UPDATE applications SET status = 'ACTIVE', updated_at = now() WHERE id = $1",
                )
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(database)?;
            }
            id
        }
        None => {
            let id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO applications
                   (id, created_at, updated_at, merchant_id, name, business_use_description,
                    assigned_wallet_id, status)
                 VALUES ($1, now(), now(), $2, 'Sandbox Store & Employee Training',
                         'Sandbox integration testing and employee training', $3,
                         'ACTIVE'::\"ApplicationStatus\")",
            )
            .bind(id)
            .bind(merchant_id)
            .bind(wallet_id)
            .execute(&mut *tx)
            .await
            .map_err(database)?;
            id
        }
    };

    let mut links: Vec<(Uuid, String)> = Vec::with_capacity(3);
    for (title, amount_text) in [
        ("Sandbox test checkout — 125.000 LYD", "125.0000"),
        ("Sandbox test checkout — 1,500.000 LYD", "1500.0000"),
        ("Sandbox test checkout — 25,000.000 LYD", "25000.0000"),
    ] {
        let amount = parse_decimal(amount_text);
        let existing: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id, key FROM payment_links
              WHERE application_id = $1 AND amount = $2 ORDER BY created_at ASC, id ASC LIMIT 1",
        )
        .bind(application_id)
        .bind(amount)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database)?;
        let link = match existing {
            Some(link) => link,
            None => {
                let id = pg_types::new_v7();
                let key = format!("sbx_{}", random_base64url12());
                sqlx::query(
                    "INSERT INTO payment_links
                       (id, created_at, updated_at, key, title, description, application_id,
                        wallet_id, amount, currency, fee_bearer, infinite_use, use_count, env,
                        state)
                     VALUES ($1, now(), now(), $2, $3,
                             'Use the Sandbox Test Assistant on Checkout to test OTPs, balances and disputes',
                             $4, $5, $6, 'LYD', 'MERCHANT_ABSORBS'::\"FeeBearer\", true,
                             1000000, 'SANDBOX'::\"GatewayEnvironmentType\",
                             'PENDING'::\"PaymentLinkState\")",
                )
                .bind(id)
                .bind(&key)
                .bind(title)
                .bind(application_id)
                .bind(wallet_id)
                .bind(amount)
                .execute(&mut *tx)
                .await
                .map_err(database)?;
                (id, key)
            }
        };
        links.push(link);
    }

    let terminal_exists: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM pos_terminals WHERE application_id = $1 LIMIT 1")
            .bind(application_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database)?;
    if terminal_exists.is_none() {
        sqlx::query(
            "INSERT INTO pos_terminals
               (id, created_at, updated_at, application_id, name, location, status)
             VALUES ($1, now(), now(), $2, 'SBX-POS-001 Employee Training Terminal',
                     'Sandbox training room', 'ACTIVE'::\"PosStatus\")",
        )
        .bind(pg_types::new_v7())
        .bind(application_id)
        .execute(&mut *tx)
        .await
        .map_err(database)?;
    }

    let wallet = SandboxWallet {
        id: wallet_id,
        merchant_id,
        gl_account_id: wallet_gl_account_id,
        currency: "LYD".to_owned(),
    };
    tx.commit().await.map_err(database)?;

    let current = wallet_available(&state.pools.main, &wallet).await?;
    if parse_decimal(&current) < Decimal::from(5_000_i64) {
        let current_micros = micros_from_text(&current)?;
        let delta = 5_000_000_i128.saturating_sub(current_micros);
        post_wallet_adjustment_mode(
            state,
            &wallet,
            WalletMode::Credit,
            delta,
            "Sandbox demo workspace starting balance",
            actor,
            "SYSTEM",
        )
        .await?;
    }

    let existing_token: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM access_tokens
          WHERE merchant_id = $1 AND env = 'SANDBOX' AND revoked_at IS NULL
          ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?;
    let mut test_token: Option<String> = None;
    if existing_token.is_none() {
        let plaintext = generate_api_token(ExecutionPlane::Sandbox);
        let last_four: String = plaintext
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        sqlx::query(
            "INSERT INTO access_tokens
               (id, created_at, updated_at, merchant_id, application_id, name, token_hash,
                last_four, scopes, env)
             VALUES ($1, now(), now(), $2, $3, 'Sandbox demo token', $4, $5, $6::jsonb,
                     'SANDBOX'::\"GatewayEnvironmentType\")",
        )
        .bind(pg_types::new_v7())
        .bind(merchant_id)
        .bind(application_id)
        .bind(hash_access_token(&plaintext))
        .bind(last_four)
        .bind(Value::Array(
            SANDBOX_TOKEN_SCOPE
                .iter()
                .map(|scope| Value::String((*scope).to_owned()))
                .collect(),
        ))
        .execute(&state.pools.main)
        .await
        .map_err(database)?;
        test_token = Some(plaintext);
    }

    let link_keys: Vec<String> = links.iter().map(|(_, key)| key.clone()).collect();
    let checkout_urls: Vec<String> = link_keys.iter().map(|key| format!("/pay/{key}")).collect();
    sync_audit_pool(
        &state.pools.main,
        "MERCHANT_DEMO_SEED",
        Some(merchant_id),
        Some(merchant_id),
        "MERCHANT",
        json!({
            "walletId": wallet_id,
            "applicationId": application_id,
            "linkKeys": link_keys,
            "checklist": checklist,
        }),
    )
    .await?;
    let warning = if test_token.is_some() {
        "This pg_test_ token is shown once"
    } else {
        "An active sandbox token already exists"
    };
    Ok(json_response(
        StatusCode::CREATED,
        &json!({
            "ok": true,
            "walletId": wallet_id,
            "applicationId": application_id,
            "linkKey": link_keys.first(),
            "linkKeys": link_keys,
            "checkoutUrl": checkout_urls.first(),
            "checkoutUrls": checkout_urls,
            "testToken": test_token,
            "testTokenWarning": warning,
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Reset
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct ResetSummary {
    attempts: i64,
    applications: i64,
    links: i64,
    disputes: i64,
}

// ---------------------------------------------------------------------------------------------
// Sandbox object-storage cleanup (D-27)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct StorageCleanupSummary {
    objects_purged: i64,
    locks_released: i64,
    blobs_trashed: i64,
    skipped: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct SandboxStorageCandidate {
    id: Uuid,
    bucket: String,
    storage_key: String,
}

#[derive(Debug, Clone)]
struct SandboxBlobMove {
    object_id: Uuid,
    bucket: pg_objstore::BucketTier,
    storage_key: String,
    day: String,
}

/// The two-phase sandbox storage cleanup plan.
///
/// Phase 1 (`cleanup_sandbox_storage`) releases dangling locks, claims the eligible objects and
/// marks them `PURGED` inside the reset transaction. The blob files are moved to the sandbox trash
/// only after that transaction commits (`finish`), so a rollback can never leave an active row
/// pointing at a missing blob. Moving a blob is retried and checks existence first, so a retry
/// after a crash is idempotent.
struct SandboxStorageCleanup {
    summary: StorageCleanupSummary,
    store: Option<Arc<dyn pg_objstore::BlobStore>>,
    moves: Vec<SandboxBlobMove>,
}

impl SandboxStorageCleanup {
    fn empty() -> Self {
        Self {
            summary: StorageCleanupSummary::default(),
            store: None,
            moves: Vec::new(),
        }
    }

    fn planned_blob_moves(&self) -> i64 {
        self.moves.len() as i64
    }

    /// Moves the already-committed purged blobs to trash (post-commit). A failure leaves a
    /// `PURGED` row and an orphaned blob (never an ACTIVE row pointing at a missing blob) and is
    /// logged so a later maintenance pass can collect it.
    async fn finish(mut self) -> StorageCleanupSummary {
        let Some(store) = self.store.take() else {
            self.summary.blobs_trashed = 0;
            return self.summary;
        };
        let mut trashed = 0_i64;
        for pending in &self.moves {
            let mut moved = false;
            for attempt in 0..3u8 {
                match store.stat(pending.bucket, &pending.storage_key).await {
                    Ok((false, _)) => {
                        // A previous attempt/crash already moved it.
                        moved = true;
                        break;
                    }
                    Ok((true, _)) => {}
                    Err(error) => {
                        tracing::warn!(
                            object_id = %pending.object_id,
                            error = %error,
                            attempt,
                            "sandbox storage cleanup: stat failed before trash"
                        );
                    }
                }
                match store
                    .move_to_trash(pending.bucket, &pending.storage_key, Some(&pending.day))
                    .await
                {
                    Ok(()) => {
                        moved = true;
                        break;
                    }
                    Err(error) => {
                        tracing::warn!(
                            object_id = %pending.object_id,
                            error = %error,
                            attempt,
                            "sandbox storage cleanup: post-commit trash move failed"
                        );
                        if attempt < 2 {
                            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                        }
                    }
                }
            }
            if moved {
                trashed += 1;
            }
        }
        self.summary.blobs_trashed = trashed;
        self.summary
    }
}

async fn sandbox_storage_candidates(
    connection: &mut PgConnection,
    merchant_filter: Option<Uuid>,
) -> Result<Vec<SandboxStorageCandidate>, ApiError> {
    sqlx::query_as::<_, SandboxStorageCandidate>(
        "SELECT id, bucket::text AS bucket, storage_key
           FROM storage_objects
          WHERE execution_plane = 'SANDBOX'
            AND status <> 'PURGED'
            AND legal_hold = false
            AND ($1::uuid IS NULL OR owner_merchant_id = $1)
          ORDER BY created_at ASC",
    )
    .bind(merchant_filter)
    .fetch_all(&mut *connection)
    .await
    .map_err(database)
}

async fn sandbox_holder_row_exists(
    connection: &mut PgConnection,
    holder_type: &str,
    holder_id: &str,
    object_id: Uuid,
) -> Result<bool, ApiError> {
    let Ok(holder_uuid) = Uuid::parse_str(holder_id) else {
        return Ok(false);
    };
    let exists: bool = match holder_type {
        "RAIL_LOGO" => sqlx::query_scalar(
            "SELECT EXISTS(
               SELECT 1 FROM rails r JOIN assets a ON a.id = r.logo_asset_id
                WHERE r.id = $1 AND a.storage_object_id = $2)",
        )
        .bind(holder_uuid)
        .bind(object_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(database)?,
        "KYB_DOCUMENT" => {
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM kyb_documents WHERE id = $1)")
                .bind(holder_uuid)
                .fetch_one(&mut *connection)
                .await
                .map_err(database)?
        }
        "RECON_RUN" => {
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM reconciliation_runs WHERE id = $1)")
                .bind(holder_uuid)
                .fetch_one(&mut *connection)
                .await
                .map_err(database)?
        }
        "REG_REPORT_SCHEMA" => sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM regulatory_report_schemas WHERE id = $1)",
        )
        .bind(holder_uuid)
        .fetch_one(&mut *connection)
        .await
        .map_err(database)?,
        "REG_REPORT_OUTPUT" => sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM regulatory_report_outputs WHERE id = $1)",
        )
        .bind(holder_uuid)
        .fetch_one(&mut *connection)
        .await
        .map_err(database)?,
        "REPORT_ASSET_ENTRY" => sqlx::query_scalar(
            "SELECT EXISTS(
               SELECT 1 FROM report_asset_bundles WHERE id = $1
               UNION ALL SELECT 1 FROM merchant_report_asset_bundles WHERE id = $1
               UNION ALL SELECT 1 FROM report_asset_bundle_entries WHERE id = $1)",
        )
        .bind(holder_uuid)
        .fetch_one(&mut *connection)
        .await
        .map_err(database)?,
        "CATALOG_ASSET" => sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM assets WHERE id = $1)")
            .bind(holder_uuid)
            .fetch_one(&mut *connection)
            .await
            .map_err(database)?,
        "DISPUTE_ATTACHMENT" => {
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM dispute_attachments WHERE id = $1)")
                .bind(holder_uuid)
                .fetch_one(&mut *connection)
                .await
                .map_err(database)?
        }
        "AML_CASE_EVIDENCE" => {
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM aml_case_evidence WHERE id = $1)")
                .bind(holder_uuid)
                .fetch_one(&mut *connection)
                .await
                .map_err(database)?
        }
        // An unknown holder type is treated as still holding: never purge evidence just because
        // the reset does not recognise its lock type.
        _ => true,
    };
    Ok(exists)
}

/// Phase 1 (inside the reset transaction): release dangling holder locks, claim and mark eligible
/// sandbox objects `PURGED`, and return the blobs that must be trashed after commit. No filesystem
/// mutation happens while the transaction can still roll back.
async fn mark_sandbox_storage_purged(
    connection: &mut PgConnection,
    candidates: &[SandboxStorageCandidate],
    now: DateTime<Utc>,
) -> Result<(StorageCleanupSummary, Vec<SandboxBlobMove>), ApiError> {
    let day = now.format("%Y-%m-%d").to_string();
    let mut summary = StorageCleanupSummary::default();
    let mut moves = Vec::new();
    for candidate in candidates {
        let locks: Vec<(String, String)> = sqlx::query_as(
            "SELECT holder_type, holder_id FROM storage_object_locks
              WHERE object_id = $1 AND released_at IS NULL AND execution_plane = 'SANDBOX'",
        )
        .bind(candidate.id)
        .fetch_all(&mut *connection)
        .await
        .map_err(database)?;

        let mut surviving_locks = 0_i64;
        for (holder_type, holder_id) in &locks {
            if sandbox_holder_row_exists(connection, holder_type, holder_id, candidate.id).await? {
                surviving_locks += 1;
                continue;
            }
            let released = sqlx::query(
                "UPDATE storage_object_locks
                    SET released_at = now(), released_by_actor_id = 'sandbox-reset',
                        release_reason = 'SANDBOX_RESET_HOLDER_REMOVED'
                  WHERE object_id = $1 AND holder_type = $2 AND holder_id = $3
                    AND released_at IS NULL AND execution_plane = 'SANDBOX'",
            )
            .bind(candidate.id)
            .bind(holder_type)
            .bind(holder_id)
            .execute(&mut *connection)
            .await
            .map_err(database)?
            .rows_affected();
            summary.locks_released += i64::try_from(released).unwrap_or(0);
        }
        if surviving_locks > 0 {
            continue;
        }

        let Some(bucket) = pg_objstore::BucketTier::parse(&candidate.bucket) else {
            continue;
        };
        let claim = Uuid::new_v4();
        let claimed = sqlx::query(
            "UPDATE storage_objects
                SET gc_claim_token = $2, gc_claimed_at = $3, updated_at = now()
              WHERE id = $1 AND execution_plane = 'SANDBOX'
                AND legal_hold = false AND status <> 'PURGED'::\"StorageObjectStatus\"",
        )
        .bind(candidate.id)
        .bind(claim)
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(database)?
        .rows_affected();
        if claimed != 1 {
            continue;
        }
        let purged = sqlx::query(
            "UPDATE storage_objects
                SET status = 'PURGED'::\"StorageObjectStatus\", purged_at = $2,
                    gc_claim_token = NULL, gc_claimed_at = NULL, updated_at = now()
              WHERE id = $1 AND gc_claim_token = $3 AND execution_plane = 'SANDBOX'",
        )
        .bind(candidate.id)
        .bind(now)
        .bind(claim)
        .execute(&mut *connection)
        .await
        .map_err(database)?
        .rows_affected();
        if purged == 1 {
            summary.objects_purged += 1;
            moves.push(SandboxBlobMove {
                object_id: candidate.id,
                bucket,
                storage_key: candidate.storage_key.clone(),
                day: day.clone(),
            });
        } else {
            let _ = sqlx::query(
                "UPDATE storage_objects
                    SET gc_claim_token = NULL, gc_claimed_at = NULL, updated_at = now()
                  WHERE id = $1 AND gc_claim_token = $2 AND execution_plane = 'SANDBOX'",
            )
            .bind(candidate.id)
            .bind(claim)
            .execute(&mut *connection)
            .await;
        }
    }
    summary.blobs_trashed = i64::try_from(moves.len()).unwrap_or(0);
    Ok((summary, moves))
}

/// Phase 1 planner called by the reset routes: releases dangling locks and marks the SANDBOX
/// plane's storage objects `PURGED` inside the caller's transaction (blob moves are deferred until
/// after commit in [`SandboxStorageCleanup::finish`]). Never touches LIVE rows.
async fn cleanup_sandbox_storage(
    state: &AppState,
    connection: &mut PgConnection,
    merchant_filter: Option<Uuid>,
) -> Result<SandboxStorageCleanup, ApiError> {
    if state.config.execution_plane != pg_domain_auth::ExecutionPlane::Sandbox {
        return Ok(SandboxStorageCleanup::empty());
    }
    let candidates = sandbox_storage_candidates(connection, merchant_filter).await?;
    if candidates.is_empty() {
        return Ok(SandboxStorageCleanup::empty());
    }
    let settings = crate::routes::object_store::BlobStoreSettings::from_process_env();
    let store = match crate::routes::object_store::open_with_plane(
        &settings,
        pg_objstore::ExecutionPlane::Sandbox,
    )
    .await
    {
        Ok(store) => store.into_arc(),
        Err(error) => {
            tracing::warn!(
                error = %error,
                "sandbox reset: object vault is unavailable; SANDBOX storage cleanup skipped"
            );
            return Ok(SandboxStorageCleanup {
                summary: StorageCleanupSummary {
                    skipped: true,
                    ..StorageCleanupSummary::default()
                },
                store: None,
                moves: Vec::new(),
            });
        }
    };
    // Phase 1 is DB-only; blobs are moved only after the caller commits the reset transaction.
    let (summary, moves) = mark_sandbox_storage_purged(connection, &candidates, Utc::now()).await?;
    Ok(SandboxStorageCleanup {
        summary,
        store: Some(store),
        moves,
    })
}

/// The delete/update order of `resetMerchantSandbox` (chapter 2 foreign keys).
///
/// Operator cases and their append-only event/link history are deliberately absent: the
/// `payment_attempts` delete detaches them (`attempt_id` is ON DELETE SET NULL), while an explicit
/// `DELETE FROM operator_cases` would cascade into the guarded `operator_case_events` table and
/// abort the whole reset with "append-only table ... DELETE is not allowed"
/// (migration `20261124120000_append_only_case_and_storage_guards`, GAP-075).
const RESET_MERCHANT_STATEMENTS: &[&str] = &[
    "DELETE FROM dispute_attachments WHERE dispute_id IN (
       SELECT d.id FROM disputes d
         JOIN payment_attempts pa ON pa.id = d.attempt_id
        WHERE pa.merchant_id = $1)",
    "DELETE FROM disputes WHERE attempt_id IN (SELECT id FROM payment_attempts WHERE merchant_id = $1)",
    "DELETE FROM adjustments WHERE source_attempt_id IN (SELECT id FROM payment_attempts WHERE merchant_id = $1)",
    "DELETE FROM gateway_inquiry_schedules WHERE attempt_id IN (SELECT id FROM payment_attempts WHERE merchant_id = $1)",
    "DELETE FROM reconciliation_items WHERE attempt_id IN (SELECT id FROM payment_attempts WHERE merchant_id = $1)",
    "DELETE FROM attempt_step_logs WHERE attempt_id IN (SELECT id FROM payment_attempts WHERE merchant_id = $1)",
    "DELETE FROM merchant_webhook_deliveries WHERE merchant_id = $1",
    "DELETE FROM merchant_webhook_endpoints WHERE merchant_id = $1",
    "DELETE FROM cashout_requests WHERE merchant_id = $1",
    "DELETE FROM payment_attempts WHERE merchant_id = $1",
    "DELETE FROM attempt_groups WHERE link_id IN (
       SELECT id FROM payment_links
        WHERE application_id IN (SELECT id FROM applications WHERE merchant_id = $1))",
    "DELETE FROM pos_screens WHERE pos_id IN (
       SELECT id FROM pos_terminals
        WHERE application_id IN (SELECT id FROM applications WHERE merchant_id = $1))",
    "DELETE FROM pos_terminals WHERE application_id IN (SELECT id FROM applications WHERE merchant_id = $1)",
    "DELETE FROM commission_profiles WHERE application_id IN (SELECT id FROM applications WHERE merchant_id = $1)",
    "DELETE FROM approval_requests WHERE subject_type = 'APPLICATION' AND subject_id IN (
       SELECT id::text FROM applications WHERE merchant_id = $1)",
    "DELETE FROM commission_profiles WHERE merchant_id = $1",
    "UPDATE gl_accounts SET credential_set_id = NULL, updated_at = now()
      WHERE credential_set_id IN (SELECT id FROM credential_sets WHERE owner_merchant_id = $1)",
    "DELETE FROM credential_sets WHERE owner_merchant_id = $1",
    "DELETE FROM payment_links WHERE application_id IN (SELECT id FROM applications WHERE merchant_id = $1)",
    "DELETE FROM access_tokens WHERE merchant_id = $1",
    "DELETE FROM applications WHERE merchant_id = $1",
    "UPDATE gl_accounts SET lifecycle_status = 'ARCHIVED', updated_at = now()
      WHERE id IN (SELECT gl_account_id FROM wallets WHERE merchant_id = $1)
        AND account_type = 'MERCHANT_WALLET'",
    "DELETE FROM wallets WHERE merchant_id = $1",
];

/// `resetMerchantSandbox`: delete the merchant's sandbox workspace, keeping the journal.
async fn reset_merchant_sandbox(
    connection: &mut PgConnection,
    merchant_id: Uuid,
) -> Result<ResetSummary, ApiError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("sandbox-reset:{merchant_id}"))
        .execute(&mut *connection)
        .await
        .map_err(database)?;
    let attempts: i64 = count_rows(
        connection,
        "SELECT count(*)::bigint FROM payment_attempts WHERE merchant_id = $1",
        merchant_id,
    )
    .await?;
    let applications: i64 = count_rows(
        connection,
        "SELECT count(*)::bigint FROM applications WHERE merchant_id = $1",
        merchant_id,
    )
    .await?;
    let links: i64 = count_rows(
        connection,
        "SELECT count(*)::bigint FROM payment_links
          WHERE application_id IN (SELECT id FROM applications WHERE merchant_id = $1)",
        merchant_id,
    )
    .await?;
    let disputes: i64 = count_rows(
        connection,
        "SELECT count(*)::bigint FROM disputes
          WHERE attempt_id IN (SELECT id FROM payment_attempts WHERE merchant_id = $1)",
        merchant_id,
    )
    .await?;

    for statement in RESET_MERCHANT_STATEMENTS {
        sqlx::query(sqlx::AssertSqlSafe((*statement).to_owned()))
            .bind(merchant_id)
            .execute(&mut *connection)
            .await
            .map_err(database)?;
    }
    Ok(ResetSummary {
        attempts,
        applications,
        links,
        disputes,
    })
}

/// `POST /internal/sandbox/merchant/reset`.
pub fn merchant_reset<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match merchant_reset_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn merchant_reset_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["confirm", "checklist"], true)?;
    let confirm = field_string(&map, "confirm", false, 0, 32)?;
    if confirm.as_deref() != Some("RESET") {
        return Err(ApiError::new(
            400,
            "SANDBOX_RESET_CONFIRMATION_REQUIRED",
            "Type RESET to confirm the sandbox reset",
        ));
    }
    let checklist = filtered_checklist(&map, "checklist", &RESET_CHECKLIST)?;
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    let summary = reset_merchant_sandbox(&mut tx, merchant_id).await?;
    let cleanup = cleanup_sandbox_storage(state, &mut tx, Some(merchant_id)).await?;
    sync_audit(
        &mut tx,
        "MERCHANT_RESET",
        Some(merchant_id),
        Some(actor_uuid(&principal, merchant_id)),
        actor_role(&principal),
        json!({
            "resetAt": iso_now(),
            "checklist": checklist,
            "attempts": summary.attempts,
            "applications": summary.applications,
            "links": summary.links,
            "disputes": summary.disputes,
            "storageObjectsPurged": cleanup.summary.objects_purged,
            "storageLocksReleased": cleanup.summary.locks_released,
            "storageBlobsTrashed": cleanup.planned_blob_moves(),
            "storageCleanupSkipped": cleanup.summary.skipped,
        }),
    )
    .await?;
    tx.commit().await.map_err(database)?;
    let storage = cleanup.finish().await;

    let mut removed = 0_i64;
    if let Ok(result) = FakeRailsWriteClient::from_env()
        .post("/accounts/reset", &json!({ "merchantId": merchant_id }))
        .await
    {
        removed = result.get("removed").and_then(Value::as_i64).unwrap_or(0);
    }
    Ok(json_ok(&json!({
        "ok": true,
        "merchantId": merchant_id,
        "attempts": summary.attempts,
        "applications": summary.applications,
        "links": summary.links,
        "disputes": summary.disputes,
        "storageObjectsPurged": storage.objects_purged,
        "storageLocksReleased": storage.locks_released,
        "storageBlobsTrashed": storage.blobs_trashed,
        "storageCleanupSkipped": storage.skipped,
        "fakeCustomerAccountsRemoved": removed,
        "message": "Sandbox wallets, applications, links, payments, sandbox object storage and test customer accounts reset. Journal history is retained.",
    })))
}

// ---------------------------------------------------------------------------------------------
// Simulated cash-out
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct CashExecution {
    status: &'static str,
    journal_entry_id: Option<Uuid>,
}

fn cashout_state_of(value: &str) -> Option<CashoutState> {
    match value {
        "PENDING" => Some(CashoutState::Pending),
        "PROCESSING" => Some(CashoutState::Processing),
        "REJECTED" => Some(CashoutState::Rejected),
        "COMPLETE" => Some(CashoutState::Complete),
        "SUBTRACTED" => Some(CashoutState::Subtracted),
        _ => None,
    }
}

fn conflict_cashout(state: &str) -> ApiError {
    ApiError::new(
        409,
        "CASHOUT_STATE_INVALID",
        format!("The cash-out is '{state}' and cannot be approved"),
    )
}

/// `executeCashout(..., { decision: "APPROVE" })` on the caller's transaction.
async fn execute_cashout_on(
    state: &AppState,
    request: &HttpRequest,
    principal: &Principal,
    connection: &mut PgConnection,
    cashout_id: Uuid,
) -> Result<CashExecution, ApiError> {
    let cashout = sqlx::query(
        "SELECT id, merchant_id, wallet_id, amount, state::text AS state
           FROM cashout_requests WHERE id = $1",
    )
    .bind(cashout_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "CASHOUT_NOT_FOUND",
            "The cash-out request does not exist",
        )
    })?;
    let merchant_id: Uuid = cashout.try_get("merchant_id").map_err(database)?;
    let wallet_id: Uuid = cashout.try_get("wallet_id").map_err(database)?;
    let amount: Decimal = cashout.try_get("amount").map_err(database)?;
    let state_text: String = cashout.try_get("state").map_err(database)?;
    if amount <= Decimal::ZERO {
        return Err(ApiError::new(
            400,
            "CASHOUT_AMOUNT_INVALID",
            "The cash-out amount must be greater than zero",
        ));
    }
    let wallet_row = sqlx::query(
        "SELECT id, gl_account_id, currency, status::text AS status FROM wallets WHERE id = $1",
    )
    .bind(wallet_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?
    .ok_or_else(|| ApiError::new(404, "WALLET_NOT_FOUND", "The wallet does not exist"))?;
    let wallet_gl_account_id: Uuid = wallet_row.try_get("gl_account_id").map_err(database)?;
    let currency: String = wallet_row.try_get("currency").map_err(database)?;
    let wallet_status: String = wallet_row.try_get("status").map_err(database)?;

    let Some(state_value) = cashout_state_of(&state_text) else {
        return Err(conflict_cashout(&state_text));
    };
    match transition_cashout(state_value, CashoutDecision::Approve) {
        CashoutTransition::Idempotent { .. } => {
            return Ok(CashExecution {
                status: "SKIPPED",
                journal_entry_id: None,
            });
        }
        CashoutTransition::Conflict { .. } => return Err(conflict_cashout(&state_text)),
        CashoutTransition::Applied { .. } => {}
    }
    if wallet_status != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "WALLET_NOT_ACTIVE",
            "Cash-outs can only be paid from an active wallet",
        ));
    }
    let merchant_status: Option<String> =
        sqlx::query_scalar("SELECT status::text FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(database)?;
    if merchant_status.as_deref() != Some("ACTIVE") {
        return Err(ApiError::new(
            409,
            "MERCHANT_NOT_ACTIVE",
            "Cash-outs can only be paid to an active merchant",
        ));
    }
    let open_aml: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM aml_cases
          WHERE subject_type = 'MERCHANT' AND subject_id = $1
            AND status IN ('OPEN','IN_REVIEW','PENDING_CHECKER','FROZEN','ESCALATED_STR')
          LIMIT 1",
    )
    .bind(merchant_id.to_string())
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?;
    if let Some(case_id) = open_aml {
        return Err(ApiError::new(
            409,
            "CASHOUT_AML_HOLD",
            "Cash-outs are blocked while an AML case is open",
        )
        .with_details(json!({ "cashoutId": cashout_id, "amlCaseId": case_id })));
    }

    let claimed = sqlx::query(
        "UPDATE cashout_requests SET state = 'PROCESSING', updated_at = now()
          WHERE id = $1 AND state IN ('PENDING','PROCESSING')",
    )
    .bind(cashout_id)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    if claimed.rows_affected() != 1 {
        return Err(conflict_cashout(&state_text));
    }

    // `buildLedgerTemplate("CASHOUT", { amount })`, the reference being the cash-out id (a stable
    // idempotency key the ledger itself enforces).
    let mut journal = build_ledger_template(
        LedgerScenario::Cashout,
        &TemplateInput::amount(amount),
        &currency,
    )
    .map_err(gov_error)?;
    journal.ref_id = cashout_id.to_string();
    let context = wallet_context(merchant_id, wallet_gl_account_id, &currency);
    // AUTO-21 / decision D8 (`executeCashout`): before the payout, the merchant-direct commission
    // receivable of this currency is netted from the part of the balance no open cash-out reserves.
    // The shared helper takes the wallet debit lock, locks the cash-out and netting shard rows in
    // one statement, reads the balance and nets. This request is already PROCESSING, so it is one
    // of the open cash-outs and netting can never take the amount it needs. Dry run (the TypeScript
    // default) only audits the proposal.
    let netting = net_commission_before_cashout(
        &mut *connection,
        (&journal, &context),
        &CashoutNettingInput {
            merchant_id,
            wallet_id,
            wallet_gl_account_id,
            currency: currency.clone(),
            cashout_id,
        },
        netting_at_cashout_enabled(),
        netting_dry_run(),
        state.pools.audit.is_some(),
    )
    .await
    .map_err(gov_error)?;
    if netting.wallet_balance < amount {
        return Err(ApiError::new(
            409,
            "CASHOUT_INSUFFICIENT_BALANCE",
            "The wallet balance does not cover this cash-out",
        )
        .with_details(json!({
            "cashoutId": cashout_id,
            "balance": money_text(netting.wallet_balance),
            "amount": money_text(amount),
        })));
    }
    // Netting leaves at least the open cash-outs (this one included) in the wallet; refuse if
    // that ever stops holding.
    if netting.available_after_netting() < amount {
        return Err(ApiError::new(
            409,
            "CASHOUT_INSUFFICIENT_BALANCE",
            "The wallet balance does not cover this cash-out after commission netting",
        )
        .with_details(json!({
            "cashoutId": cashout_id,
            "balance": money_text(netting.available_after_netting()),
            "amount": money_text(amount),
        })));
    }

    let adjustment_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO adjustments
           (id, created_at, updated_at, type, target_gl_account_id, amount, reason, state)
         VALUES ($1, now(), now(), 'CASHOUT_SUBTRACTION'::\"AdjustmentType\", $2, $3, $4,
                 'PENDING_REVIEW'::\"AdjustmentState\")",
    )
    .bind(adjustment_id)
    .bind(wallet_gl_account_id)
    .bind(amount)
    .bind(format!("Cash-out execution for request {cashout_id}"))
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    let journal_entry_id = post_journal(&mut *connection, &journal, context).await?;
    sqlx::query(
        "UPDATE adjustments SET state = 'EXECUTED', journal_entry_id = $2, updated_at = now()
          WHERE id = $1",
    )
    .bind(adjustment_id)
    .bind(journal_entry_id)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    sqlx::query(
        "UPDATE cashout_requests SET state = 'COMPLETE', adjustment_id = $2, updated_at = now()
          WHERE id = $1",
    )
    .bind(cashout_id)
    .bind(adjustment_id)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    write_support::enqueue_outbox_on(
        connection,
        "cashout.paid",
        "CASHOUT_REQUEST",
        &cashout_id.to_string(),
        Some(merchant_id),
        json!({
            "cashoutId": cashout_id,
            "amount": money_text(amount),
            "currency": currency,
            "occurredAt": iso_now(),
        }),
    )
    .await?;
    if let Some(actor) = audit_actor(principal, merchant_id, request) {
        write_support::write_audit_on(
            connection,
            &actor,
            state.pools.audit.is_some(),
            "CASHOUT_EXECUTED",
            "CASHOUT_REQUEST",
            &cashout_id.to_string(),
            json!({ "state": state_text }),
            json!({
                "state": "COMPLETE",
                "amount": money_text(amount),
                "adjustmentId": adjustment_id,
                "journalEntryId": journal_entry_id,
            }),
        )
        .await?;
    }
    Ok(CashExecution {
        status: "EXECUTED",
        journal_entry_id,
    })
}

/// `POST /internal/sandbox/merchant/wallets/:walletId/simulate-cashout`.
pub fn simulate_cashout<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match simulate_cashout_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn simulate_cashout_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["amountLyd", "idempotencyKey", "reason"], true)?;
    let amount = field_money(&map, "amountLyd", true, false)?.unwrap_or_default();
    let idempotency_key = field_string(&map, "idempotencyKey", false, 8, 128)?;
    let _reason = field_string(&map, "reason", false, 0, 255)?;
    let wallet_id = Uuid::parse_str(&path_segment(request, 5)).map_err(|_| wallet_not_found())?;
    let wallet = load_wallet(&state.pools.main, wallet_id, merchant_id).await?;
    let merchant = sqlx::query("SELECT id, payout_bank_details_json FROM merchants WHERE id = $1")
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database)?
        .ok_or_else(|| ApiError::new(404, "MERCHANT_NOT_FOUND", "The merchant does not exist"))?;
    let payout_json: Option<Value> = merchant
        .try_get("payout_bank_details_json")
        .map_err(database)?;
    let envelope = ensure_merchant_envelope(&state.pools.main, merchant_id, None, None).await?;
    let payout = payout_json.unwrap_or_else(|| envelope.payout_bank_details.clone());
    let destination = match payout {
        Value::Object(mut map) => {
            map.insert("payoutVerified".to_owned(), Value::Bool(true));
            Value::Object(map)
        }
        _ => {
            let mut map = match payout_details_json() {
                Value::Object(map) => map,
                _ => Map::new(),
            };
            map.insert("payoutVerified".to_owned(), Value::Bool(true));
            Value::Object(map)
        }
    };
    let idempotency_key =
        idempotency_key.unwrap_or_else(|| format!("sandbox-cashout:{}", Uuid::new_v4()));

    let mut create_tx = state.pools.main.begin().await.map_err(database)?;
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM cashout_requests WHERE merchant_id = $1 AND idempotency_key = $2 LIMIT 1",
    )
    .bind(merchant_id)
    .bind(&idempotency_key)
    .fetch_optional(&mut *create_tx)
    .await
    .map_err(database)?;
    let cashout_id = match existing {
        Some(id) => id,
        None => {
            let id = pg_types::new_v7();
            let requested_by = principal
                .user_id
                .as_deref()
                .and_then(|value| Uuid::parse_str(value).ok());
            sqlx::query(
                "INSERT INTO cashout_requests
                   (id, created_at, updated_at, merchant_id, wallet_id, amount,
                    destination_bank_json, state, idempotency_key, requested_by_user_id)
                 VALUES ($1, now(), now(), $2, $3, $4, $5::jsonb, 'PENDING'::\"CashoutState\",
                         $6, $7)",
            )
            .bind(id)
            .bind(merchant_id)
            .bind(wallet.id)
            .bind(amount)
            .bind(destination)
            .bind(&idempotency_key)
            .bind(requested_by)
            .execute(&mut *create_tx)
            .await
            .map_err(database)?;
            id
        }
    };
    create_tx.commit().await.map_err(database)?;

    let mut tx = state.pools.main.begin().await.map_err(database)?;
    let execution = execute_cashout_on(state, request, &principal, &mut tx, cashout_id).await?;
    tx.commit().await.map_err(database)?;
    let state_text: Option<String> =
        sqlx::query_scalar("SELECT state::text FROM cashout_requests WHERE id = $1")
            .bind(cashout_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database)?;
    Ok(json_response(
        StatusCode::CREATED,
        &json!({
            "ok": true,
            "cashoutId": cashout_id,
            "state": state_text.unwrap_or_else(|| "PENDING".to_owned()),
            "status": execution.status,
            "journalEntryId": execution.journal_entry_id,
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Refund
// ---------------------------------------------------------------------------------------------

/// `assertRefundAllowedByRail`: the pinned rail must support the refund and its window must not have
/// expired (`GovernanceExecution.ts:790-900`).
async fn refund_rail_guard(
    connection: &mut PgConnection,
    rail_id: Uuid,
    route_id: Uuid,
    amount: Decimal,
    refundable_amount: Decimal,
    terminal_at: Option<NaiveDateTime>,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let row = sqlx::query(
        "SELECT r.capabilities, r.refund_window_days, rr.scope
           FROM rails r
           LEFT JOIN rail_routes rr ON rr.id = $2::uuid
          WHERE r.id = $1::uuid",
    )
    .bind(rail_id)
    .bind(route_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?;
    let Some(row) = row else {
        return Ok(());
    };
    let capabilities: Value = row
        .try_get::<Option<Value>, _>("capabilities")
        .map_err(database)?
        .unwrap_or(Value::Null);
    let refund_supported = capabilities
        .get("refund")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let partial_supported = capabilities
        .get("partial_refund")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if amount < refundable_amount && !partial_supported {
        return Err(ApiError::new(
            409,
            "PARTIAL_REFUND_NOT_SUPPORTED",
            "The pinned rail does not support partial refunds",
        )
        .with_details(json!({ "railId": rail_id })));
    }
    if amount >= refundable_amount && !refund_supported {
        return Err(ApiError::new(
            409,
            "REFUND_NOT_SUPPORTED",
            "The pinned rail does not support refunds",
        )
        .with_details(json!({ "railId": rail_id })));
    }
    let from_rail: Option<i32> = row.try_get("refund_window_days").map_err(database)?;
    let window_days = match from_rail {
        Some(days) if days >= 0 => Some(i64::from(days)),
        _ => {
            let scope: Value = row
                .try_get::<Option<Value>, _>("scope")
                .map_err(database)?
                .unwrap_or(Value::Null);
            scope
                .get("refund_window_days")
                .or_else(|| scope.get("refundWindowDays"))
                .and_then(|value| {
                    value
                        .as_i64()
                        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
                })
                .filter(|days| *days >= 0)
        }
    };
    let (Some(window_days), Some(base)) = (window_days, terminal_at) else {
        return Ok(());
    };
    let deadline = base + Duration::days(window_days);
    if now.naive_utc() > deadline {
        return Err(ApiError::new(
            409,
            "REFUND_WINDOW_EXPIRED",
            format!("The {window_days}-day refund window of the pinned rail has expired"),
        )
        .with_details(json!({
            "railId": rail_id,
            "windowDays": window_days,
            "deadline": iso_naive(deadline),
        })));
    }
    Ok(())
}

/// `resolveMerchantWalletBalance`: the sum of every wallet of the merchant in one currency,
/// with the wallet-balance advisory locks taken in account-id order.
async fn merchant_wallet_balance(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    currency: &str,
) -> Result<Decimal, ApiError> {
    let accounts: Vec<Uuid> = sqlx::query_scalar(
        "SELECT w.gl_account_id FROM wallets w
           JOIN gl_accounts g ON g.id = w.gl_account_id
          WHERE w.merchant_id = $1
            AND g.account_type = 'MERCHANT_WALLET'
            AND g.lifecycle_status = 'ACTIVE'
            AND w.currency = $2
          ORDER BY w.gl_account_id ASC",
    )
    .bind(merchant_id)
    .bind(currency)
    .fetch_all(&mut *connection)
    .await
    .map_err(database)?;
    let mut total = Decimal::ZERO;
    for account_id in accounts {
        acquire_wallet_advisory_lock(&mut *connection, account_id)
            .await
            .map_err(ledger_error)?;
        total += wallet_ledger_balance(&mut *connection, account_id)
            .await
            .map_err(ledger_error)?;
    }
    Ok(total)
}

/// A refund request's idempotency scope (one attempt per merchant).
fn refund_scope_key(merchant_id: Uuid, attempt_id: Uuid) -> String {
    format!("sandbox-refund:{merchant_id}:{attempt_id}")
}

/// Load the decrypted attempt flow context for a refund phase.
fn attempt_flow_state(
    state: &AppState,
    attempt: &FlowAttempt,
) -> Result<Map<String, Value>, ApiError> {
    if let Some(ciphertext) = attempt
        .context_ciphertext
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        let plaintext = state
            .checkout
            .vault
            .open_with(ciphertext, "attempt-context")
            .map_err(|error| {
                ApiError::new(
                    500,
                    "CONTEXT_OPEN_FAILED",
                    format!("The attempt context could not be opened: {error}"),
                )
            })?;
        return Ok(serde_json::from_str::<Value>(&plaintext)
            .ok()
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default());
    }
    Ok(attempt.context.clone())
}

/// Outcome of one outbound provider refund dispatch (outside every database transaction).
#[derive(Debug, Clone)]
enum ProviderRefundOutcome {
    /// The provider confirmed the refund (or no provider flow exists). `provider_refund_ref` is
    /// the provider's stable refund reference when the flow exposes one.
    Confirmed {
        provider_refund_ref: Option<String>,
        response_json: Option<Value>,
    },
    /// The provider definitively rejected the refund (no money moved).
    Rejected { error_code: String, message: String },
    /// The provider call timed out, failed ambiguously, or returned an unknown state. The caller
    /// must not book a refund or treat it as failed; the operation stays durable for recovery.
    Ambiguous { error_code: String, message: String },
}

/// Durable refund-operation row (one Sandbox refund intent/adjustment).
#[derive(Debug, Clone)]
struct RefundOperation {
    id: Uuid,
    state: String,
    provider_operation_state: Option<String>,
    client_idempotency_key: Option<String>,
    client_request_hash: Option<String>,
    provider_refund_ref: Option<String>,
    amount: Decimal,
    source_attempt_id: Option<Uuid>,
    target_gl_account_id: Uuid,
    journal_entry_id: Option<Uuid>,
    operation_attempts: i32,
    next_reconcile_at: Option<DateTime<Utc>>,
}

fn refund_operation_from_row(row: &sqlx::postgres::PgRow) -> Result<RefundOperation, ApiError> {
    Ok(RefundOperation {
        id: row.try_get("id").map_err(database)?,
        state: row.try_get("state").map_err(database)?,
        provider_operation_state: row.try_get("provider_operation_state").map_err(database)?,
        client_idempotency_key: row.try_get("client_idempotency_key").map_err(database)?,
        client_request_hash: row.try_get("client_request_hash").map_err(database)?,
        provider_refund_ref: row.try_get("provider_refund_ref").map_err(database)?,
        amount: row.try_get("amount").map_err(database)?,
        source_attempt_id: row.try_get("source_attempt_id").map_err(database)?,
        target_gl_account_id: row.try_get("target_gl_account_id").map_err(database)?,
        journal_entry_id: row.try_get("journal_entry_id").map_err(database)?,
        operation_attempts: row.try_get("operation_attempts").map_err(database)?,
        next_reconcile_at: row.try_get("next_reconcile_at").map_err(database)?,
    })
}

async fn load_refund_operation(
    connection: &mut PgConnection,
    id: Uuid,
    for_update: bool,
) -> Result<Option<RefundOperation>, ApiError> {
    let row = if for_update {
        sqlx::query(
            "SELECT id, state::text AS state, provider_operation_state,
                    client_idempotency_key, client_request_hash,
                    provider_refund_ref, amount, source_attempt_id, target_gl_account_id,
                    journal_entry_id,
                    operation_attempts, next_reconcile_at
               FROM adjustments WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(database)?
    } else {
        sqlx::query(
            "SELECT id, state::text AS state, provider_operation_state,
                    client_idempotency_key, client_request_hash,
                    provider_refund_ref, amount, source_attempt_id, target_gl_account_id,
                    journal_entry_id,
                    operation_attempts, next_reconcile_at
               FROM adjustments WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(database)?
    };
    row.as_ref().map(refund_operation_from_row).transpose()
}

async fn find_refund_operation_by_client_key(
    connection: &mut PgConnection,
    attempt_id: Uuid,
    key: &str,
) -> Result<Option<RefundOperation>, ApiError> {
    let row = sqlx::query(
        "SELECT id, state::text AS state, provider_operation_state,
                client_idempotency_key, client_request_hash,
                provider_refund_ref, amount, source_attempt_id, target_gl_account_id,
                journal_entry_id,
                operation_attempts, next_reconcile_at
           FROM adjustments
          WHERE source_attempt_id = $1 AND client_idempotency_key = $2
            AND type = 'REFUND'::\"AdjustmentType\"
          FOR UPDATE",
    )
    .bind(attempt_id)
    .bind(key)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?;
    row.as_ref().map(refund_operation_from_row).transpose()
}

/// Deterministic UUIDv5-style identity derived from a logical client idempotency key; a retry of
/// the same key addresses the same durable reservation row.
fn deterministic_refund_uuid(name: &str) -> Uuid {
    let digest = pg_crypto::sha256_hex(name.as_bytes());
    let bytes_hex = digest.as_bytes();
    let nibble = |byte: u8| -> u8 {
        match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => 0,
        }
    };
    let mut bytes = [0_u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        let high = bytes_hex.get(index * 2).copied().unwrap_or(b'0');
        let low = bytes_hex.get(index * 2 + 1).copied().unwrap_or(b'0');
        *byte = (nibble(high) << 4) | nibble(low);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

fn refund_adjustment_id(
    merchant_id: Uuid,
    attempt_id: Uuid,
    idempotency_key: Option<&str>,
) -> Uuid {
    match idempotency_key {
        Some(key) => deterministic_refund_uuid(&format!(
            "pgw:sandbox-refund-intent:{merchant_id}:{attempt_id}:{key}"
        )),
        None => Uuid::now_v7(),
    }
}

fn refund_request_hash(amount: Option<Decimal>, reason: &str) -> String {
    let amount_key = amount
        .map(|value| format!("{value:.4}"))
        .unwrap_or_else(|| "REMAINING".to_owned());
    pg_crypto::sha256_hex(format!("amount={amount_key}\nreason={reason}").as_bytes())
}

/// Decision returned by the short reservation transaction.
#[derive(Debug)]
enum RefundDecision {
    /// New (or safely resumable) intent: dispatch the provider call outside any transaction.
    Dispatch {
        adjustment_id: Uuid,
        client_idempotency_key: Option<String>,
        request_hash: String,
        amount: Decimal,
    },
    /// A stale/ambiguous existing intent may be re-dispatched only after claiming its lease and
    /// verifying provider idempotency support.
    Resume {
        adjustment_id: Uuid,
        client_idempotency_key: Option<String>,
        request_hash: String,
        previous_state: String,
    },
    /// The provider already confirmed; only the local accounting finalization remains.
    Finalize {
        adjustment_id: Uuid,
        client_idempotency_key: Option<String>,
        request_hash: String,
    },
    /// A previously completed/rejected operation: return the stored response (idempotent replay).
    Replay { status: u16, body: Value },
    /// A concurrent dispatch is in progress or an ambiguous operation cannot be replayed safely.
    InFlight { adjustment_id: Uuid, state: String },
    /// Provider outcome unknown; durable operation persisted for recovery/reconciliation.
    Ambiguous {
        adjustment_id: Uuid,
        attempt_id: Uuid,
        error_code: String,
        message: String,
    },
    /// A resumed dispatch returned a rejection that cannot safely release the reservation because
    /// an earlier attempt may already have moved money. Parked for operator/provider reconciliation.
    ReconciliationRequired {
        adjustment_id: Uuid,
        attempt_id: Uuid,
        error_code: String,
        message: String,
    },
}

async fn stored_refund_response(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    attempt_id: Uuid,
    idempotency_key: Option<&str>,
) -> Result<Option<(u16, Value)>, ApiError> {
    let Some(key) = idempotency_key else {
        return Ok(None);
    };
    let scope_key = refund_scope_key(merchant_id, attempt_id);
    let row = sqlx::query(
        "SELECT response_status, response_body_json
           FROM idempotency_records
          WHERE scope_key = $1 AND idempotency_key = $2",
    )
    .bind(&scope_key)
    .bind(key)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let status: i32 = row.try_get("response_status").map_err(database)?;
    let mut body: Value = row.try_get("response_body_json").map_err(database)?;
    if let Some(object) = body.as_object_mut() {
        object.insert("idempotentReplay".to_owned(), Value::Bool(true));
    }
    Ok(Some((u16::try_from(status).unwrap_or(200), body)))
}

#[allow(clippy::too_many_arguments)]
async fn store_refund_idempotency_response(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    attempt_id: Uuid,
    idempotency_key: Option<&str>,
    request_hash: &str,
    response_status: u16,
    response_body: &Value,
    expires_at: DateTime<Utc>,
) -> Result<(), ApiError> {
    let Some(key) = idempotency_key else {
        return Ok(());
    };
    let scope_key = refund_scope_key(merchant_id, attempt_id);
    sqlx::query(
        "INSERT INTO idempotency_records
            (scope_key, idempotency_key, request_hash, response_status, response_body_json,
             expires_at)
         VALUES ($1, $2, $3, $4, $5::jsonb, $6)
         ON CONFLICT (scope_key, idempotency_key) DO UPDATE
            SET request_hash = EXCLUDED.request_hash,
                response_status = EXCLUDED.response_status,
                response_body_json = EXCLUDED.response_body_json,
                expires_at = EXCLUDED.expires_at",
    )
    .bind(&scope_key)
    .bind(key)
    .bind(request_hash)
    .bind(i32::from(response_status))
    .bind(response_body)
    .bind(expires_at)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    Ok(())
}

async fn synthesize_refund_response(
    connection: &mut PgConnection,
    operation: &RefundOperation,
) -> Result<(u16, Value), ApiError> {
    if operation.state == "EXECUTED" {
        let body = json!({
            "ok": true,
            "adjustmentId": operation.id,
            "state": "EXECUTED",
            "status": "EXECUTED",
            "journalEntryId": operation.journal_entry_id,
            "amount": money_text(operation.amount),
            "providerRefundRef": operation.provider_refund_ref,
            "idempotentReplay": true,
        });
        return Ok((201, body));
    }
    if operation.state == "REJECTED" {
        return Ok((
            409,
            json!({
                "ok": false,
                "code": "REFUND_REJECTED_BY_PROVIDER",
                "message": operation.provider_operation_state.as_deref().unwrap_or("Provider rejected the refund"),
                "adjustmentId": operation.id,
                "state": "REJECTED",
                "idempotentReplay": true,
            }),
        ));
    }
    let _ = connection;
    Ok((
        409,
        json!({
            "ok": false,
            "code": "REFUND_IN_PROGRESS",
            "message": "The refund operation is still pending",
            "adjustmentId": operation.id,
            "state": operation.state,
        }),
    ))
}

/// Phase 1 (short transaction): lock the payment attempt, validate the request and atomically
/// reserve refundable capacity by inserting an `EXECUTING`/`DISPATCHING` adjustment intent. The
/// provider call never runs inside this transaction.
#[allow(clippy::too_many_arguments)]
async fn reserve_sandbox_refund_in_conn(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    attempt_id: Uuid,
    amount_lyd: Option<Decimal>,
    reason: &str,
    idempotency_key: Option<&str>,
) -> Result<RefundDecision, ApiError> {
    let now = Utc::now();
    let request_hash = refund_request_hash(amount_lyd, reason);
    let attempt = sqlx::query(
        "SELECT pa.id, pa.status::text AS status, pa.substatus,
                pa.settled_amount, pa.total_charged_amount,
                pa.platform_commission_amount, pa.currency, pa.merchant_id, pa.route_id,
                pa.rail_id, pa.terminal_at, pa.settlement_target::text AS settlement_target,
                g.kind::text AS gateway_kind,
                COALESCE(pa.wallet_gl_account_id, w.gl_account_id) AS wallet_gl_account_id
           FROM payment_attempts pa
           JOIN rail_routes rr ON rr.id = pa.route_id
           JOIN gateways g ON g.id = rr.gateway_id
           JOIN payment_links l ON l.id = pa.link_id
           JOIN wallets w ON w.id = l.wallet_id
          WHERE pa.id = $1 AND pa.merchant_id = $2
          FOR UPDATE OF pa",
    )
    .bind(attempt_id)
    .bind(merchant_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "PAYMENT_ATTEMPT_NOT_FOUND",
            "The sandbox payment does not exist",
        )
    })?;

    // Idempotency is resolved under the attempt row lock: a concurrent retry waits for the first
    // reservation to commit and then observes the durable adjustment row.
    if let Some(key) = idempotency_key {
        if let Some(existing) =
            find_refund_operation_by_client_key(&mut *connection, attempt_id, key).await?
        {
            if existing.client_request_hash.as_deref() != Some(request_hash.as_str()) {
                return Err(ApiError::new(
                    409,
                    "IDEMPOTENCY_KEY_REUSED",
                    "The Idempotency-Key was already used with a different refund request",
                ));
            }
            let operation_state = existing
                .provider_operation_state
                .as_deref()
                .unwrap_or_default()
                .to_owned();
            let decision = match (existing.state.as_str(), operation_state.as_str()) {
                ("EXECUTED", _) | (_, "FINALIZED") => {
                    let response = match stored_refund_response(
                        &mut *connection,
                        merchant_id,
                        attempt_id,
                        Some(key),
                    )
                    .await?
                    {
                        Some(response) => response,
                        None => synthesize_refund_response(&mut *connection, &existing).await?,
                    };
                    RefundDecision::Replay {
                        status: response.0,
                        body: response.1,
                    }
                }
                ("REJECTED", _) | (_, "PROVIDER_REJECTED") => {
                    let response = match stored_refund_response(
                        &mut *connection,
                        merchant_id,
                        attempt_id,
                        Some(key),
                    )
                    .await?
                    {
                        Some(response) => response,
                        None => synthesize_refund_response(&mut *connection, &existing).await?,
                    };
                    RefundDecision::Replay {
                        status: response.0,
                        body: response.1,
                    }
                }
                (_, "PROVIDER_CONFIRMED") => RefundDecision::Finalize {
                    adjustment_id: existing.id,
                    client_idempotency_key: Some(key.to_owned()),
                    request_hash,
                },
                (_, "RECONCILIATION_REQUIRED") => RefundDecision::ReconciliationRequired {
                    adjustment_id: existing.id,
                    attempt_id,
                    error_code: "REFUND_RECONCILIATION_REQUIRED".to_owned(),
                    message: "The provider refund outcome requires operator reconciliation"
                        .to_owned(),
                },
                (_, "FAILED") => RefundDecision::InFlight {
                    adjustment_id: existing.id,
                    state: operation_state,
                },
                (_, "RESERVED" | "DISPATCHING" | "AMBIGUOUS") => {
                    let lease_active = existing
                        .next_reconcile_at
                        .is_some_and(|deadline| deadline > now);
                    if lease_active && operation_state == "DISPATCHING" {
                        RefundDecision::InFlight {
                            adjustment_id: existing.id,
                            state: operation_state,
                        }
                    } else {
                        RefundDecision::Resume {
                            adjustment_id: existing.id,
                            client_idempotency_key: Some(key.to_owned()),
                            request_hash,
                            previous_state: operation_state,
                        }
                    }
                }
                _ => RefundDecision::InFlight {
                    adjustment_id: existing.id,
                    state: existing.state.clone(),
                },
            };
            return Ok(decision);
        }
    }

    let attempt_status: String = attempt.try_get("status").map_err(database)?;
    if attempt_status != "SUCCEEDED" && attempt_status != "PARTIALLY_REFUNDED" {
        return Err(ApiError::new(
            409,
            "REFUND_NOT_ALLOWED",
            "Only a successful sandbox payment can be refunded",
        ));
    }
    let substatus: Option<String> = attempt.try_get("substatus").map_err(database)?;
    if substatus.as_deref() == Some("AML_HOLD") {
        return Err(ApiError::new(
            409,
            "REFUND_ATTEMPT_NOT_SETTLED",
            "A refund cannot book on an AML-held payment",
        )
        .with_details(json!({ "attemptId": attempt_id, "substatus": "AML_HOLD" })));
    }
    let rail_id: Uuid = attempt.try_get("rail_id").map_err(database)?;
    let route_id: Uuid = attempt.try_get("route_id").map_err(database)?;
    let terminal_at: Option<NaiveDateTime> = attempt.try_get("terminal_at").map_err(database)?;
    let currency: String = attempt.try_get("currency").map_err(database)?;
    let settled_amount: Option<Decimal> = attempt.try_get("settled_amount").map_err(database)?;
    let total_charged: Decimal = attempt.try_get("total_charged_amount").map_err(database)?;
    let wallet_gl_account_id: Uuid = attempt.try_get("wallet_gl_account_id").map_err(database)?;
    let refundable_base = settled_amount.unwrap_or(total_charged);

    // Reservations (`EXECUTING`) and committed adjustments count against the cap, so concurrent
    // requests serialize on the attempt lock and cannot over-reserve.
    let prior_rows: Vec<(Decimal, bool, String)> = sqlx::query_as(
        "SELECT a.amount, a.reverse_commission, a.state::text
           FROM adjustments a
           LEFT JOIN disputes d ON d.id = a.dispute_id
          WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1
            AND a.type IN ('REFUND'::\"AdjustmentType\", 'CHARGEBACK'::\"AdjustmentType\")
            AND a.state IN ('PENDING_REVIEW', 'APPROVED', 'EXECUTING', 'EXECUTED')
            AND (a.type = 'REFUND'::\"AdjustmentType\"
                 OR a.dispute_id IS NULL OR d.status IS NULL
                 OR d.status::text NOT IN ('WON', 'WITHDRAWN'))
          ORDER BY a.created_at ASC, a.id ASC",
    )
    .bind(attempt_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(database)?;
    let prior_refunds: Vec<Decimal> = prior_rows.iter().map(|(amount, _, _)| *amount).collect();
    let already_reserved: Decimal = prior_refunds.iter().copied().sum();
    let remaining = (refundable_base - already_reserved).max(Decimal::ZERO);
    if remaining <= Decimal::ZERO {
        return Err(ApiError::new(
            409,
            "REFUND_ALREADY_COMPLETED",
            "The sandbox payment is fully refunded",
        ));
    }
    let amount = amount_lyd.unwrap_or(remaining);
    if amount <= Decimal::ZERO || amount > remaining {
        return Err(ApiError::new(
            409,
            "REFUND_EXCEEDS_SETTLED_AMOUNT",
            format!(
                "The refund must be between 0.0001 and the remaining {} LYD",
                money_text(remaining)
            ),
        ));
    }
    // Preflight the merchant negative-balance ceiling *including* other reserved refund
    // operations, so the provider call is not made for a refund the local ledger cannot book.
    let platform_commission: Decimal = attempt
        .try_get("platform_commission_amount")
        .map_err(database)?;
    let settlement_target: String = attempt.try_get("settlement_target").map_err(database)?;
    let gateway_kind: String = attempt.try_get("gateway_kind").map_err(database)?;
    let target_type: Option<String> =
        sqlx::query_scalar("SELECT account_type::text FROM gl_accounts WHERE id = $1")
            .bind(wallet_gl_account_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(database)?;
    let merchant_direct =
        target_type.as_deref() != Some("SUSPENSE") && settlement_target == "MERCHANT_DIRECT";
    let commission = if merchant_direct || gateway_kind == "INTERNAL" {
        proportional_refund_commission(platform_commission, amount, refundable_base)
    } else {
        Decimal::ZERO
    };
    let merchant_amount = amount - commission;
    if target_type.as_deref() == Some("MERCHANT_WALLET") {
        let ceiling: Decimal =
            sqlx::query_scalar("SELECT negative_balance_ceiling FROM merchants WHERE id = $1")
                .bind(merchant_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(database)?
                .unwrap_or_default();
        let balance = merchant_wallet_balance(&mut *connection, merchant_id, &currency).await?;
        let mut pending_merchant = Decimal::ZERO;
        for (prior_amount, reverses, state) in &prior_rows {
            if state != "EXECUTED" && *reverses {
                let prior_commission = proportional_refund_commission(
                    platform_commission,
                    *prior_amount,
                    refundable_base,
                );
                pending_merchant += prior_amount - prior_commission;
            }
        }
        let projected = balance - pending_merchant - merchant_amount;
        if projected < -ceiling {
            return Err(ApiError::new(
                409,
                "REFUND_NEGATIVE_BALANCE_CEILING_EXCEEDED",
                "The refund would take the merchant wallet below its negative-balance ceiling",
            )
            .with_details(json!({
                "adjustmentId": Value::Null,
                "balance": money_text(balance),
                "ceiling": money_text(ceiling),
                "projected": money_text(projected),
            })));
        }
    }
    refund_rail_guard(
        &mut *connection,
        rail_id,
        route_id,
        amount,
        refundable_base,
        terminal_at,
        now,
    )
    .await?;

    let adjustment_id = refund_adjustment_id(merchant_id, attempt_id, idempotency_key);
    let idempotency_text = adjustment_id.to_string();
    let expires_at = now + Duration::hours(24);
    sqlx::query(
        "INSERT INTO adjustments
           (id, created_at, updated_at, type, target_gl_account_id, source_attempt_id, amount,
            reverse_commission, reason, state, provider_operation_state,
            provider_idempotency_key, client_idempotency_key, client_request_hash,
            provider_attempted_at, operation_attempts, next_reconcile_at, operation_source)
         VALUES ($1, now(), now(), 'REFUND'::\"AdjustmentType\", $2, $3, $4, true, $5,
                 'EXECUTING'::\"AdjustmentState\", 'DISPATCHING', $6, $7, $8, now(), 1, $9,
                 'SANDBOX')",
    )
    .bind(adjustment_id)
    .bind(wallet_gl_account_id)
    .bind(attempt_id)
    .bind(amount)
    .bind(reason)
    .bind(&idempotency_text)
    .bind(idempotency_key)
    .bind(&request_hash)
    .bind(now + Duration::seconds(60))
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    let _ = (currency, expires_at);
    Ok(RefundDecision::Dispatch {
        adjustment_id,
        client_idempotency_key: idempotency_key.map(str::to_owned),
        request_hash,
        amount,
    })
}

#[allow(clippy::too_many_arguments)]
async fn reserve_sandbox_refund(
    state: &AppState,
    merchant_id: Uuid,
    attempt_id: Uuid,
    amount_lyd: Option<Decimal>,
    reason: &str,
    idempotency_key: Option<&str>,
) -> Result<RefundDecision, ApiError> {
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    let decision = reserve_sandbox_refund_in_conn(
        &mut tx,
        merchant_id,
        attempt_id,
        amount_lyd,
        reason,
        idempotency_key,
    )
    .await?;
    tx.commit().await.map_err(database)?;
    Ok(decision)
}

/// Dispatches the pinned gateway version's REFUND/VOID flow through the shared egress adapter.
/// Runs outside every database transaction. Pre-dispatch failures return `Err`; once the executor
/// has been invoked every failure is classified as `Confirmed`, `Rejected` or `Ambiguous`.
async fn dispatch_provider_refund_flow(
    state: &AppState,
    attempt_id: Uuid,
    amount: Decimal,
    adjustment_id: Uuid,
) -> Result<ProviderRefundOutcome, ApiError> {
    let attempt_string = attempt_id.to_string();
    let flow_attempt = state
        .checkout
        .load_attempt(&attempt_string)
        .await?
        .ok_or_else(|| {
            ApiError::new(
                404,
                "PAYMENT_ATTEMPT_NOT_FOUND",
                "The sandbox payment does not exist",
            )
        })?;
    let phase = if flow_attempt.settled_amount.is_none() {
        FlowPhase::Void
    } else {
        FlowPhase::Refund
    };
    let steps = state
        .checkout
        .flow
        .load_steps(phase, &flow_attempt)
        .await
        .map_err(|error| {
            ApiError::new(
                502,
                "REFUND_PROVIDER_FAILED",
                format!(
                    "The provider refund flow could not be loaded: {}",
                    error.message
                ),
            )
        })?;
    if steps.is_empty() {
        return Err(ApiError::new(
            409,
            "REFUND_FLOW_MISSING",
            "The pinned gateway version has no REFUND/VOID flow; a provider refund cannot be executed",
        ));
    }
    let bound = state
        .checkout
        .egress
        .bind(&flow_attempt)
        .await
        .map_err(|error| {
            ApiError::new(
                502,
                "REFUND_PROVIDER_FAILED",
                format!(
                    "The provider refund configuration could not be bound: {}",
                    error.message
                ),
            )
        })?;
    let identity = crate::routes::checkout::service::attempt_provider_identity(
        &state.pools.main,
        &flow_attempt.id,
    )
    .await?;
    let outbound_policy = state.checkout.outbound_policy(&identity);
    let credentials = CredentialResolver::credentials(&bound, &flow_attempt);
    let amount_text = format!("{amount:.4}");
    let adjustment_text = adjustment_id.to_string();
    let mut state_map = attempt_flow_state(state, &flow_attempt)?;
    state_map.insert("amount".to_owned(), Value::String(amount_text.clone()));
    state_map.insert(
        "adjustmentId".to_owned(),
        Value::String(adjustment_text.clone()),
    );
    let mut customer_fields = pg_flow_engine::context_fields(&state_map);
    customer_fields.insert("amount".to_owned(), Value::String(amount_text));
    customer_fields.insert("adjustmentId".to_owned(), Value::String(adjustment_text));
    let urls = state_map
        .get("urls")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let executor = StepExecutor::new(
        Arc::new(bound),
        state.checkout.clock.clone(),
        state.checkout.rng.clone(),
    )
    .with_options(state.checkout.step_executor_options())
    .with_outbound_policy(outbound_policy);
    let mut attempt_map = flow_attempt.context_map();
    attempt_map.insert("context".to_owned(), Value::Object(state_map.clone()));
    let mut context = StepContext {
        phase: Some(phase),
        credentials,
        attempt: attempt_map,
        customer_fields: customer_fields.clone(),
        state: state_map,
        previous_response: None,
        urls,
        template_values: customer_fields,
        ..StepContext::default()
    };
    let mut provider_reference = None;
    let mut last_response = None;
    for step in &steps {
        let result = match executor.execute(step, &mut context).await {
            Ok(result) => result,
            Err(error) => {
                return Ok(ProviderRefundOutcome::Ambiguous {
                    error_code: "REFUND_PROVIDER_UNKNOWN".to_owned(),
                    message: format!(
                        "The provider refund step failed ambiguously: {}",
                        error.message
                    ),
                });
            }
        };
        for (key, value) in &result.output.state {
            context.state.insert(key.clone(), value.clone());
        }
        for (key, value) in &result.output.public {
            context.template_values.insert(key.clone(), value.clone());
        }
        if result.output.provider_reference.is_some() {
            provider_reference = result.output.provider_reference.clone();
        }
        if result.response.is_some() {
            last_response = result.response.clone();
        }
        if result.status == CanonicalStepStatus::Succeeded {
            context.previous_response = result.response;
            continue;
        }
        let message = result
            .canonical_error
            .clone()
            .unwrap_or_else(|| format!("The provider refund step '{}' did not succeed", step.id));
        let http_status = result.logs.iter().rev().find_map(|log| log.http_status);
        let definitive_client_rejection = http_status
            .is_some_and(|status| (400..500).contains(&status) && status != 408 && status != 429);
        if result.status == CanonicalStepStatus::Failed || definitive_client_rejection {
            return Ok(ProviderRefundOutcome::Rejected {
                error_code: "REFUND_PROVIDER_REJECTED".to_owned(),
                message,
            });
        }
        return Ok(ProviderRefundOutcome::Ambiguous {
            error_code: "REFUND_PROVIDER_UNKNOWN".to_owned(),
            message,
        });
    }
    Ok(ProviderRefundOutcome::Confirmed {
        provider_refund_ref: provider_reference,
        response_json: last_response,
    })
}

/// Resolves a fenced/duplicated dispatch outcome: returns the terminal stored outcome if another
/// attempt already won the claim, otherwise refuses the stale write.
async fn fenced_outcome_decision(
    connection: &mut PgConnection,
    adjustment_id: Uuid,
) -> Result<RefundDecision, ApiError> {
    let Some(current) = load_refund_operation(&mut *connection, adjustment_id, false).await? else {
        return Err(ApiError::new(
            404,
            "ADJUSTMENT_NOT_FOUND",
            "The sandbox refund operation does not exist",
        ));
    };
    let provider_state = current.provider_operation_state.clone().unwrap_or_default();
    match (current.state.as_str(), provider_state.as_str()) {
        ("EXECUTED", _) | (_, "FINALIZED") => {
            let response = synthesize_refund_response(&mut *connection, &current).await?;
            Ok(RefundDecision::Replay {
                status: response.0,
                body: response.1,
            })
        }
        ("REJECTED", _) | (_, "PROVIDER_REJECTED") => {
            let response = synthesize_refund_response(&mut *connection, &current).await?;
            Ok(RefundDecision::Replay {
                status: response.0,
                body: response.1,
            })
        }
        (_, "PROVIDER_CONFIRMED") => Ok(RefundDecision::Finalize {
            adjustment_id: current.id,
            client_idempotency_key: current.client_idempotency_key.clone(),
            request_hash: current.client_request_hash.clone().unwrap_or_default(),
        }),
        _ => Err(ApiError::new(
            409,
            "REFUND_DISPATCH_FENCED",
            "A newer dispatch attempt owns this refund operation",
        )
        .with_details(json!({
            "adjustmentId": current.id,
            "state": provider_state,
            "attempts": current.operation_attempts,
        }))),
    }
}

/// Phase 2b (short transaction): persist the provider evidence before any local accounting
/// finalization. A crash after the provider confirms leaves a durable `PROVIDER_CONFIRMED` row.
#[allow(clippy::too_many_arguments)]
async fn record_provider_refund_outcome_in_conn(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    attempt_id: Uuid,
    adjustment_id: Uuid,
    idempotency_key: Option<&str>,
    request_hash: &str,
    expected_attempt: i32,
    outcome: &ProviderRefundOutcome,
) -> Result<RefundDecision, ApiError> {
    let now = Utc::now();
    let Some(operation) = load_refund_operation(&mut *connection, adjustment_id, true).await?
    else {
        return Err(ApiError::new(
            404,
            "ADJUSTMENT_NOT_FOUND",
            "The sandbox refund operation does not exist",
        ));
    };
    if operation.source_attempt_id != Some(attempt_id) {
        return Err(ApiError::new(
            409,
            "ADJUSTMENT_ATTEMPT_MISMATCH",
            "The refund operation belongs to another payment attempt",
        ));
    }
    if operation.state == "EXECUTED"
        || operation.provider_operation_state.as_deref() == Some("FINALIZED")
    {
        let response = match stored_refund_response(
            &mut *connection,
            merchant_id,
            attempt_id,
            idempotency_key,
        )
        .await?
        {
            Some(response) => response,
            None => synthesize_refund_response(&mut *connection, &operation).await?,
        };
        return Ok(RefundDecision::Replay {
            status: response.0,
            body: response.1,
        });
    }
    if operation.state == "REJECTED" {
        let response = match stored_refund_response(
            &mut *connection,
            merchant_id,
            attempt_id,
            idempotency_key,
        )
        .await?
        {
            Some(response) => response,
            None => synthesize_refund_response(&mut *connection, &operation).await?,
        };
        return Ok(RefundDecision::Replay {
            status: response.0,
            body: response.1,
        });
    }
    let decision = match outcome {
        ProviderRefundOutcome::Confirmed {
            provider_refund_ref,
            response_json,
        } => {
            let updated = sqlx::query(
                "UPDATE adjustments
                    SET provider_operation_state = 'PROVIDER_CONFIRMED',
                        provider_confirmed_at = now(),
                        provider_refund_ref = COALESCE($2, provider_refund_ref),
                        provider_response_json = $3,
                        provider_error = NULL,
                        next_reconcile_at = NULL,
                        updated_at = now()
                  WHERE id = $1 AND state = 'EXECUTING'::\"AdjustmentState\"
                    AND provider_operation_state IN ('DISPATCHING', 'AMBIGUOUS', 'RECONCILIATION_REQUIRED')
                    AND operation_attempts >= $4",
            )
            .bind(adjustment_id)
            .bind(provider_refund_ref.as_deref())
            .bind(response_json)
            .bind(expected_attempt)
            .execute(&mut *connection)
            .await
            .map_err(database)?;
            if updated.rows_affected() != 1 {
                return fenced_outcome_decision(connection, adjustment_id).await;
            }
            RefundDecision::Finalize {
                adjustment_id,
                client_idempotency_key: idempotency_key.map(str::to_owned),
                request_hash: request_hash.to_owned(),
            }
        }
        ProviderRefundOutcome::Rejected {
            error_code,
            message,
        } => {
            // Only the initial attempt may conclusively reject and release capacity. A resumed
            // dispatch (attempt >= 2) may be racing a slower original provider call, so a 4xx on
            // the retry must never turn the operation REJECTED while money may already have moved.
            if expected_attempt > 1 {
                let parked = sqlx::query(
                    "UPDATE adjustments
                        SET provider_operation_state = 'RECONCILIATION_REQUIRED',
                            provider_error = $2,
                            next_reconcile_at = NULL,
                            updated_at = now()
                      WHERE id = $1 AND state = 'EXECUTING'::\"AdjustmentState\"
                        AND provider_operation_state = 'DISPATCHING'
                        AND operation_attempts = $3",
                )
                .bind(adjustment_id)
                .bind(format!("{}: {}", error_code, message))
                .bind(expected_attempt)
                .execute(&mut *connection)
                .await
                .map_err(database)?;
                if parked.rows_affected() != 1 {
                    return fenced_outcome_decision(connection, adjustment_id).await;
                }
                return Ok(RefundDecision::ReconciliationRequired {
                    adjustment_id,
                    attempt_id,
                    error_code: error_code.clone(),
                    message: message.clone(),
                });
            }
            let rejected = sqlx::query(
                "UPDATE adjustments
                    SET state = 'REJECTED'::\"AdjustmentState\",
                        provider_operation_state = 'PROVIDER_REJECTED',
                        provider_error = $2,
                        next_reconcile_at = NULL,
                        updated_at = now()
                  WHERE id = $1 AND state = 'EXECUTING'::\"AdjustmentState\"
                    AND provider_operation_state = 'DISPATCHING'
                    AND operation_attempts = $3",
            )
            .bind(adjustment_id)
            .bind(message)
            .bind(expected_attempt)
            .execute(&mut *connection)
            .await
            .map_err(database)?;
            if rejected.rows_affected() != 1 {
                return fenced_outcome_decision(connection, adjustment_id).await;
            }
            let body = json!({
                "ok": false,
                "code": error_code,
                "message": message,
                "adjustmentId": adjustment_id,
                "state": "REJECTED",
            });
            store_refund_idempotency_response(
                &mut *connection,
                merchant_id,
                attempt_id,
                idempotency_key,
                request_hash,
                409,
                &body,
                now + Duration::hours(24),
            )
            .await?;
            RefundDecision::Replay { status: 409, body }
        }
        ProviderRefundOutcome::Ambiguous {
            error_code,
            message,
        } => {
            let next_attempt = now + Duration::seconds(60);
            let ambiguous = sqlx::query(
                "UPDATE adjustments
                    SET provider_operation_state = 'AMBIGUOUS',
                        provider_error = $2,
                        next_reconcile_at = $3,
                        updated_at = now()
                  WHERE id = $1 AND state = 'EXECUTING'::\"AdjustmentState\"
                    AND provider_operation_state = 'DISPATCHING'
                    AND operation_attempts = $4",
            )
            .bind(adjustment_id)
            .bind(message)
            .bind(next_attempt)
            .bind(expected_attempt)
            .execute(&mut *connection)
            .await
            .map_err(database)?;
            if ambiguous.rows_affected() != 1 {
                return fenced_outcome_decision(connection, adjustment_id).await;
            }
            return Ok(RefundDecision::Ambiguous {
                adjustment_id,
                attempt_id,
                error_code: error_code.clone(),
                message: message.clone(),
            });
        }
    };
    Ok(decision)
}

#[allow(clippy::too_many_arguments)]
async fn record_provider_refund_outcome(
    state: &AppState,
    merchant_id: Uuid,
    attempt_id: Uuid,
    adjustment_id: Uuid,
    idempotency_key: Option<&str>,
    request_hash: &str,
    expected_attempt: i32,
    outcome: &ProviderRefundOutcome,
) -> Result<RefundDecision, ApiError> {
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    let decision = record_provider_refund_outcome_in_conn(
        &mut tx,
        merchant_id,
        attempt_id,
        adjustment_id,
        idempotency_key,
        request_hash,
        expected_attempt,
        outcome,
    )
    .await?;
    tx.commit().await.map_err(database)?;
    Ok(decision)
}

/// Phase 3 (short transaction): lock the attempt and adjustment, post the proportional-commission
/// ledger journal, mark the adjustment EXECUTED/FINALIZED, update the attempt status, emit the
/// outbox/audit rows and store the idempotent response in one atomic commit. No provider network
/// call happens here; a local failure leaves `PROVIDER_CONFIRMED` durable for the recovery worker.
#[allow(clippy::too_many_arguments)]
async fn finalize_sandbox_refund_in_conn(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    attempt_id: Uuid,
    adjustment_id: Uuid,
    idempotency_key: Option<&str>,
    request_hash: &str,
    actor: Option<&AuditActor>,
    audit_enabled: bool,
) -> Result<(u16, Value), ApiError> {
    let now = Utc::now();
    let attempt = sqlx::query(
        "SELECT pa.id, pa.status::text AS status, pa.substatus,
                pa.settled_amount, pa.total_charged_amount,
                pa.platform_commission_amount, pa.currency, pa.merchant_id, pa.route_id,
                pa.rail_id, pa.terminal_at, pa.settlement_target::text AS settlement_target,
                g.kind::text AS gateway_kind,
                COALESCE(pa.wallet_gl_account_id, w.gl_account_id) AS wallet_gl_account_id
           FROM payment_attempts pa
           JOIN rail_routes rr ON rr.id = pa.route_id
           JOIN gateways g ON g.id = rr.gateway_id
           JOIN payment_links l ON l.id = pa.link_id
           JOIN wallets w ON w.id = l.wallet_id
          WHERE pa.id = $1 AND pa.merchant_id = $2
          FOR UPDATE OF pa",
    )
    .bind(attempt_id)
    .bind(merchant_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "PAYMENT_ATTEMPT_NOT_FOUND",
            "The sandbox payment does not exist",
        )
    })?;
    let Some(operation) = load_refund_operation(&mut *connection, adjustment_id, true).await?
    else {
        return Err(ApiError::new(
            404,
            "ADJUSTMENT_NOT_FOUND",
            "The sandbox refund operation does not exist",
        ));
    };
    if operation.source_attempt_id != Some(attempt_id) {
        return Err(ApiError::new(
            409,
            "ADJUSTMENT_ATTEMPT_MISMATCH",
            "The refund operation belongs to another payment attempt",
        ));
    }
    if operation.state == "EXECUTED"
        || operation.provider_operation_state.as_deref() == Some("FINALIZED")
    {
        let response = match stored_refund_response(
            &mut *connection,
            merchant_id,
            attempt_id,
            idempotency_key,
        )
        .await?
        {
            Some(response) => response,
            None => synthesize_refund_response(&mut *connection, &operation).await?,
        };
        return Ok(response);
    }
    if operation.state == "REJECTED" {
        let response = match stored_refund_response(
            &mut *connection,
            merchant_id,
            attempt_id,
            idempotency_key,
        )
        .await?
        {
            Some(response) => response,
            None => synthesize_refund_response(&mut *connection, &operation).await?,
        };
        return Ok(response);
    }
    if operation.provider_operation_state.as_deref() != Some("PROVIDER_CONFIRMED") {
        let state_label = operation
            .provider_operation_state
            .clone()
            .unwrap_or_else(|| operation.state.clone());
        return Err(ApiError::new(
            409,
            "REFUND_NOT_CONFIRMED",
            "The refund provider outcome is not confirmed",
        )
        .with_details(json!({
            "adjustmentId": adjustment_id,
            "state": state_label,
        })));
    }
    let amount = operation.amount;
    let target_gl_account_id = operation.target_gl_account_id;
    let attempt_status: String = attempt.try_get("status").map_err(database)?;
    if attempt_status != "SUCCEEDED" && attempt_status != "PARTIALLY_REFUNDED" {
        return Err(ApiError::new(
            409,
            "REFUND_NOT_ALLOWED",
            "Only a successful sandbox payment can be refunded",
        ));
    }
    let substatus: Option<String> = attempt.try_get("substatus").map_err(database)?;
    if substatus.as_deref() == Some("AML_HOLD") {
        return Err(ApiError::new(
            409,
            "REFUND_ATTEMPT_NOT_SETTLED",
            "A refund cannot book on an AML-held payment",
        ));
    }
    let rail_id: Uuid = attempt.try_get("rail_id").map_err(database)?;
    let route_id: Uuid = attempt.try_get("route_id").map_err(database)?;
    let terminal_at: Option<NaiveDateTime> = attempt.try_get("terminal_at").map_err(database)?;
    let currency: String = attempt.try_get("currency").map_err(database)?;
    let settled_amount: Option<Decimal> = attempt.try_get("settled_amount").map_err(database)?;
    let total_charged: Decimal = attempt.try_get("total_charged_amount").map_err(database)?;
    let platform_commission: Decimal = attempt
        .try_get("platform_commission_amount")
        .map_err(database)?;
    let settlement_target: String = attempt.try_get("settlement_target").map_err(database)?;
    let gateway_kind: String = attempt.try_get("gateway_kind").map_err(database)?;
    let wallet_gl_account_id: Uuid = attempt.try_get("wallet_gl_account_id").map_err(database)?;
    let refundable_base = settled_amount.unwrap_or(total_charged);

    let prior_rows: Vec<(Decimal, bool)> = sqlx::query_as(
        "SELECT a.amount, a.reverse_commission
           FROM adjustments a
           LEFT JOIN disputes d ON d.id = a.dispute_id
          WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1 AND a.id <> $2
            AND a.type IN ('REFUND'::\"AdjustmentType\", 'CHARGEBACK'::\"AdjustmentType\")
            AND a.state IN ('PENDING_REVIEW', 'APPROVED', 'EXECUTING', 'EXECUTED')
            AND (a.type = 'REFUND'::\"AdjustmentType\"
                 OR a.dispute_id IS NULL OR d.status IS NULL
                 OR d.status::text NOT IN ('WON', 'WITHDRAWN'))
          ORDER BY a.created_at ASC, a.id ASC",
    )
    .bind(attempt_id)
    .bind(adjustment_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(database)?;
    let prior_refunds: Vec<Decimal> = prior_rows.iter().map(|(amount, _)| *amount).collect();
    let already_refunded: Decimal = prior_refunds.iter().copied().sum();
    if already_refunded + amount > refundable_base {
        return Err(ApiError::new(
            409,
            "REFUND_EXCEEDS_SETTLED_AMOUNT",
            format!(
                "The refund of {} exceeds the remaining settled amount of {}",
                money_text(amount),
                money_text((refundable_base - already_refunded).max(Decimal::ZERO))
            ),
        ));
    }
    let prior_commission: Decimal = prior_rows
        .iter()
        .filter(|(_, reverses)| *reverses)
        .map(|(prior, _)| {
            proportional_refund_commission(platform_commission, *prior, refundable_base)
        })
        .sum();
    let remaining_commission = (platform_commission - prior_commission).max(Decimal::ZERO);
    let commission = proportional_refund_commission(platform_commission, amount, refundable_base)
        .min(remaining_commission);
    let merchant_amount = amount - commission;
    if merchant_amount < Decimal::ZERO {
        return Err(ApiError::new(
            409,
            "ADJUSTMENT_AMOUNT_INCONSISTENT",
            "The platform commission exceeds the adjustment amount",
        ));
    }
    let target_type: Option<String> =
        sqlx::query_scalar("SELECT account_type::text FROM gl_accounts WHERE id = $1")
            .bind(target_gl_account_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(database)?;
    let from_suspense = target_type.as_deref() == Some("SUSPENSE");
    let merchant_direct = !from_suspense && settlement_target == "MERCHANT_DIRECT";
    if target_type.as_deref() == Some("MERCHANT_WALLET") {
        let ceiling: Decimal =
            sqlx::query_scalar("SELECT negative_balance_ceiling FROM merchants WHERE id = $1")
                .bind(merchant_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(database)?
                .unwrap_or_default();
        let balance = merchant_wallet_balance(&mut *connection, merchant_id, &currency).await?;
        let projected = balance - merchant_amount;
        if projected < -ceiling {
            return Err(ApiError::new(
                409,
                "REFUND_NEGATIVE_BALANCE_CEILING_EXCEEDED",
                "The refund would take the merchant wallet below its negative-balance ceiling",
            )
            .with_details(json!({
                "adjustmentId": adjustment_id,
                "balance": money_text(balance),
                "ceiling": money_text(ceiling),
                "projected": money_text(projected),
            })));
        }
    }
    refund_rail_guard(
        &mut *connection,
        rail_id,
        route_id,
        amount,
        refundable_base,
        terminal_at,
        now,
    )
    .await?;
    let ownership_mode = if merchant_direct {
        Some("MERCHANT_DIRECT")
    } else if gateway_kind == "INTERNAL" {
        Some("INTERNAL")
    } else {
        None
    };
    let (scenario, stage, base_name): (LedgerScenario, Option<LedgerScenarioStage>, &str) =
        if from_suspense {
            (LedgerScenario::SuspenseRefund, None, "SUSPENSE_REFUND")
        } else {
            refund_scenario_for(ownership_mode)
        };
    let is_partial = amount < refundable_base;
    let template_name = if is_partial && scenario == LedgerScenario::FullRefund {
        "PARTIAL_REFUND"
    } else {
        base_name
    };
    let template = match build_ledger_template(
        scenario,
        &TemplateInput {
            amount,
            commission_amount: Some(commission),
            merchant_amount: Some(merchant_amount),
            stage,
            ..TemplateInput::default()
        },
        &currency,
    ) {
        Ok(mut template) => {
            template.ref_id = adjustment_id.to_string();
            Some(template)
        }
        Err(error)
            if error.code == "INVALID_JOURNAL_TEMPLATE"
                && !from_suspense
                && merchant_direct
                && stage == Some(LedgerScenarioStage::Refund)
                && commission.is_zero() =>
        {
            None
        }
        Err(error) => return Err(gov_error(error)),
    };
    let context = if from_suspense {
        PostContext::new()
            .with_merchant(merchant_id.to_string())
            .with_env("SANDBOX")
            .with_currency(currency.clone())
            .with_account(AccountType::Suspense, target_gl_account_id)
    } else {
        wallet_context(merchant_id, wallet_gl_account_id, &currency)
    };
    let journal_entry_id = match template.as_ref() {
        Some(template) => post_journal(&mut *connection, template, context).await?,
        None => None,
    };
    let changed = sqlx::query(
        "UPDATE adjustments
            SET state = 'EXECUTED'::\"AdjustmentState\", journal_entry_id = $2,
                provider_operation_state = 'FINALIZED',
                provider_refund_ref = COALESCE(provider_refund_ref, $3),
                next_reconcile_at = NULL, provider_error = NULL, updated_at = now()
          WHERE id = $1 AND state = 'EXECUTING'::\"AdjustmentState\"",
    )
    .bind(adjustment_id)
    .bind(journal_entry_id)
    .bind(operation.provider_refund_ref.as_deref())
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    if changed.rows_affected() != 1 {
        return Err(ApiError::new(
            409,
            "ADJUSTMENT_FINALIZE_CONFLICT",
            "The refund operation was finalized concurrently",
        ));
    }
    let executed_refunds_text: String = sqlx::query_scalar(
        "SELECT COALESCE(SUM(a.amount), 0)::text
           FROM adjustments a
           LEFT JOIN disputes d ON d.id = a.dispute_id
          WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1
            AND a.type IN ('REFUND'::\"AdjustmentType\", 'CHARGEBACK'::\"AdjustmentType\")
            AND a.state = 'EXECUTED'::\"AdjustmentState\"
            AND (a.type = 'REFUND'::\"AdjustmentType\"
                 OR a.dispute_id IS NULL OR d.status IS NULL
                 OR d.status::text NOT IN ('WON', 'WITHDRAWN'))",
    )
    .bind(attempt_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(database)?;
    let executed_refunds = parse_decimal(&executed_refunds_text);
    let next_status = if executed_refunds >= refundable_base {
        "REFUNDED"
    } else {
        "PARTIALLY_REFUNDED"
    };
    if attempt_status == "SUCCEEDED" || attempt_status == "PARTIALLY_REFUNDED" {
        sqlx::query(
            "UPDATE payment_attempts
                SET status = $2::\"AttemptStatus\",
                    terminal_at = CASE WHEN $2 = 'REFUNDED' THEN now() ELSE terminal_at END,
                    next_check_at = CASE WHEN $2 = 'REFUNDED' THEN NULL ELSE next_check_at END,
                    updated_at = now()
              WHERE id = $1",
        )
        .bind(attempt_id)
        .bind(next_status)
        .execute(&mut *connection)
        .await
        .map_err(database)?;
        // Every executed refund emits the lifecycle event, including repeated partial refunds
        // where the attempt status is already PARTIALLY_REFUNDED; the dedupe key includes the
        // adjustment so distinct refunds stay distinct while retries collapse.
        write_support::enqueue_outbox_on(
            &mut *connection,
            "attempt.transitioned",
            "PAYMENT_ATTEMPT",
            &attempt_id.to_string(),
            Some(merchant_id),
            json!({
                "event": "terminal",
                "attemptId": attempt_id,
                "merchantId": merchant_id,
                "routeId": route_id,
                "currency": currency,
                "status": next_status,
                "refundAmount": money_text(amount),
                "adjustmentId": adjustment_id,
                "occurredAt": iso_now(),
                "dedupeKey": format!("attempt:{attempt_id}:refund:{adjustment_id}:{next_status}"),
            }),
        )
        .await?;
    }
    let system_actor = if actor.is_none() {
        Some(system_audit_actor(&mut *connection).await?)
    } else {
        None
    };
    if let Some(actor) = actor.or(system_actor.as_ref()) {
        write_support::write_audit_on(
            &mut *connection,
            actor,
            audit_enabled,
            "ADJUSTMENT_EXECUTED",
            "ADJUSTMENT",
            &adjustment_id.to_string(),
            json!({ "state": "EXECUTING", "type": "REFUND" }),
            json!({
                "state": "EXECUTED",
                "type": "REFUND",
                "template": template_name,
                "journalEntryId": journal_entry_id,
                "amount": money_text(amount),
                "outcome": Value::Null,
                "providerRefundRef": operation.provider_refund_ref,
            }),
        )
        .await?;
    }
    let response_body = json!({
        "ok": true,
        "adjustmentId": adjustment_id,
        "state": "EXECUTED",
        "status": "EXECUTED",
        "journalEntryId": journal_entry_id,
        "amount": money_text(amount),
        "providerRefundRef": operation.provider_refund_ref,
    });
    store_refund_idempotency_response(
        &mut *connection,
        merchant_id,
        attempt_id,
        idempotency_key,
        request_hash,
        201,
        &response_body,
        now + Duration::hours(24),
    )
    .await?;
    Ok((201, response_body))
}

#[allow(clippy::too_many_arguments)]
async fn finalize_sandbox_refund(
    state: &AppState,
    merchant_id: Uuid,
    attempt_id: Uuid,
    adjustment_id: Uuid,
    idempotency_key: Option<&str>,
    request_hash: &str,
    actor: Option<&AuditActor>,
) -> Result<(u16, Value), ApiError> {
    let audit_enabled = state.pools.audit.is_some();
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    let response = finalize_sandbox_refund_in_conn(
        &mut tx,
        merchant_id,
        attempt_id,
        adjustment_id,
        idempotency_key,
        request_hash,
        actor,
        audit_enabled,
    )
    .await?;
    tx.commit().await.map_err(database)?;
    Ok(response)
}

/// Whether every monetary step of the pinned provider REFUND/VOID flow declares a usable
/// idempotency recipe (header or body field with a non-empty key/source template). Only such
/// providers may be safely re-dispatched after an ambiguous outcome; a flow with any monetary
/// step lacking idempotency requires provider inquiry/operator reconciliation and is never
/// blindly retried. Non-monetary read-only steps do not require a key.
async fn flow_supports_refund_idempotency(state: &AppState, attempt_id: Uuid) -> bool {
    let attempt_string = attempt_id.to_string();
    let Ok(Some(attempt)) = state.checkout.load_attempt(&attempt_string).await else {
        return false;
    };
    let phase = if attempt.settled_amount.is_none() {
        FlowPhase::Void
    } else {
        FlowPhase::Refund
    };
    match state.checkout.flow.load_steps(phase, &attempt).await {
        Ok(steps) if steps.is_empty() => false,
        Ok(steps) => {
            let monetary: Vec<_> = steps
                .iter()
                .filter(|step| {
                    step.side_effect == SideEffect::MovesMoney || step.point_of_no_return
                })
                .collect();
            !monetary.is_empty()
                && monetary.iter().all(|step| {
                    step.idempotency_config.mode != pg_flow_engine::schema::IdempotencyMode::None
                        && step
                            .idempotency_config
                            .key_name
                            .as_deref()
                            .is_some_and(|key| !key.trim().is_empty())
                        && step
                            .idempotency_config
                            .source_template
                            .as_deref()
                            .is_some_and(|template| !template.trim().is_empty())
                })
        }
        Err(_) => false,
    }
}

/// Attempts to claim a stale/ambiguous operation for a safe idempotent re-dispatch.
async fn claim_ambiguous_refund(
    state: &AppState,
    adjustment_id: Uuid,
    expected_state: &str,
) -> Result<Option<(Uuid, Decimal, Option<String>, String, i32)>, ApiError> {
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    let row = sqlx::query(
        "UPDATE adjustments
            SET provider_operation_state = 'DISPATCHING',
                operation_attempts = operation_attempts + 1,
                provider_attempted_at = now(),
                next_reconcile_at = now() + interval '60 seconds',
                updated_at = now()
          WHERE id = $1 AND provider_operation_state = $2
            AND state = 'EXECUTING'::\"AdjustmentState\"
            AND (next_reconcile_at IS NULL OR next_reconcile_at <= now())
          RETURNING amount, source_attempt_id, client_idempotency_key, client_request_hash,
                      operation_attempts",
    )
    .bind(adjustment_id)
    .bind(expected_state)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?;
    tx.commit().await.map_err(database)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let amount: Decimal = row.try_get("amount").map_err(database)?;
    let source_attempt_id: Option<Uuid> = row.try_get("source_attempt_id").map_err(database)?;
    let client_idempotency_key: Option<String> =
        row.try_get("client_idempotency_key").map_err(database)?;
    let request_hash: Option<String> = row.try_get("client_request_hash").map_err(database)?;
    let attempts: i32 = row.try_get("operation_attempts").map_err(database)?;
    let Some(attempt_id) = source_attempt_id else {
        return Ok(None);
    };
    Ok(Some((
        attempt_id,
        amount,
        client_idempotency_key,
        request_hash.unwrap_or_default(),
        attempts,
    )))
}

/// Runs the full three-phase Sandbox refund with a dispatch callback (production uses
/// [`dispatch_provider_refund_flow`]; tests inject slow/failing providers to prove locks are not
/// held across network I/O).
#[allow(clippy::too_many_arguments)]
async fn process_sandbox_refund<F, Fut>(
    state: &AppState,
    actor: Option<&AuditActor>,
    merchant_id: Uuid,
    attempt_id: Uuid,
    amount_lyd: Option<Decimal>,
    reason: &str,
    idempotency_key: Option<&str>,
    dispatch: F,
) -> Result<HttpResponse, ApiError>
where
    F: FnOnce(Uuid, Decimal, Uuid) -> Fut,
    Fut: std::future::Future<Output = Result<ProviderRefundOutcome, ApiError>>,
{
    let decision = reserve_sandbox_refund(
        state,
        merchant_id,
        attempt_id,
        amount_lyd,
        reason,
        idempotency_key,
    )
    .await?;
    let (
        dispatch_attempt_id,
        adjustment_id,
        client_key,
        request_hash,
        amount,
        expected_attempt,
        was_resume,
        previous_provider_state,
    ) = match decision {
        RefundDecision::Replay { status, body } => {
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::CREATED);
            return Ok(json_response(code, &body));
        }
        RefundDecision::Finalize {
            adjustment_id,
            client_idempotency_key,
            request_hash,
        } => {
            let (status, body) = finalize_sandbox_refund(
                state,
                merchant_id,
                attempt_id,
                adjustment_id,
                client_idempotency_key.as_deref(),
                &request_hash,
                actor,
            )
            .await?;
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::CREATED);
            return Ok(json_response(code, &body));
        }
        RefundDecision::Ambiguous {
            adjustment_id,
            attempt_id,
            error_code,
            message,
        } => {
            return Err(ApiError::new(
                504,
                error_code,
                format!(
                    "The provider refund outcome is unknown; reconciliation is required: {message}"
                ),
            )
            .with_details(json!({
                "adjustmentId": adjustment_id,
                "attemptId": attempt_id,
                "state": "AMBIGUOUS",
                "reconciliationRequired": true,
                "retryable": true,
            })));
        }
        RefundDecision::ReconciliationRequired {
            adjustment_id,
            attempt_id,
            error_code,
            message,
        } => {
            let _ = attempt_id;
            return Err(ApiError::new(
                409,
                "REFUND_RECONCILIATION_REQUIRED",
                format!("The provider refund requires operator reconciliation: {message}"),
            )
            .with_details(json!({
                "adjustmentId": adjustment_id,
                "state": "RECONCILIATION_REQUIRED",
                "errorCode": error_code,
                "reconciliationRequired": true,
            })));
        }
        RefundDecision::InFlight {
            adjustment_id,
            state: op_state,
        } => {
            return Err(ApiError::new(
                409,
                "REFUND_IN_PROGRESS",
                "A refund operation for this request is already in progress",
            )
            .with_details(json!({
                "adjustmentId": adjustment_id,
                "state": op_state,
                "retryable": true,
            })));
        }
        RefundDecision::Dispatch {
            adjustment_id,
            client_idempotency_key,
            request_hash,
            amount,
        } => (
            attempt_id,
            adjustment_id,
            client_idempotency_key,
            request_hash,
            amount,
            1_i32,
            false,
            None,
        ),
        RefundDecision::Resume {
            adjustment_id,
            client_idempotency_key,
            request_hash,
            previous_state,
        } => {
            if previous_state == "RECONCILIATION_REQUIRED" || previous_state == "FAILED" {
                return Err(ApiError::new(
                    409,
                    "REFUND_RECONCILIATION_REQUIRED",
                    "The refund outcome requires operator or provider reconciliation",
                )
                .with_details(json!({
                    "adjustmentId": adjustment_id,
                    "state": previous_state,
                })));
            }
            if !flow_supports_refund_idempotency(state, attempt_id).await {
                return Err(ApiError::new(
                        409,
                        "REFUND_RECONCILIATION_REQUIRED",
                        "The provider contract has no refund idempotency support; the ambiguous refund cannot be retried automatically",
                    )
                    .with_details(json!({
                        "adjustmentId": adjustment_id,
                        "state": previous_state,
                    })));
            }
            let Some((claimed_attempt, claimed_amount, claimed_key, claimed_hash, attempts)) =
                claim_ambiguous_refund(state, adjustment_id, &previous_state).await?
            else {
                return Err(ApiError::new(
                    409,
                    "REFUND_IN_PROGRESS",
                    "A refund operation for this request is already claimed",
                )
                .with_details(json!({
                    "adjustmentId": adjustment_id,
                    "state": previous_state,
                    "retryable": true,
                })));
            };
            (
                claimed_attempt,
                adjustment_id,
                claimed_key.or(client_idempotency_key),
                if claimed_hash.is_empty() {
                    request_hash
                } else {
                    claimed_hash
                },
                claimed_amount,
                attempts,
                true,
                Some(previous_state),
            )
        }
    };
    let outcome = match dispatch(dispatch_attempt_id, amount, adjustment_id).await {
        Ok(outcome) => outcome,
        Err(error) => {
            // Pre-dispatch failure (configuration/attempt load): the provider was never called.
            // Only a brand-new intent may be rejected/released; a resumed attempt may still have
            // an earlier in-flight provider call, so restore its durable unknown state and retry
            // later rather than freeing the refundable capacity.
            if let Ok(mut tx) = state.pools.main.begin().await {
                let message = format!("{}: {}", error.code, error.message);
                if was_resume {
                    let restore_state = previous_provider_state
                        .as_deref()
                        .filter(|state| matches!(*state, "DISPATCHING" | "AMBIGUOUS" | "RESERVED"))
                        .unwrap_or("AMBIGUOUS");
                    let _ = sqlx::query(
                        "UPDATE adjustments
                            SET provider_operation_state = $2,
                                provider_error = $3,
                                next_reconcile_at = now() + interval '60 seconds',
                                updated_at = now()
                          WHERE id = $1 AND state = 'EXECUTING'::\"AdjustmentState\"
                            AND provider_operation_state = 'DISPATCHING'
                            AND operation_attempts = $4",
                    )
                    .bind(adjustment_id)
                    .bind(restore_state)
                    .bind(&message)
                    .bind(expected_attempt)
                    .execute(&mut *tx)
                    .await;
                } else {
                    let _ = sqlx::query(
                        "UPDATE adjustments
                            SET state = 'REJECTED'::\"AdjustmentState\",
                                provider_operation_state = 'PROVIDER_REJECTED',
                                provider_error = $2,
                                next_reconcile_at = NULL,
                                updated_at = now()
                          WHERE id = $1 AND state = 'EXECUTING'::\"AdjustmentState\"
                            AND provider_operation_state = 'DISPATCHING'
                            AND operation_attempts = $3",
                    )
                    .bind(adjustment_id)
                    .bind(&message)
                    .bind(expected_attempt)
                    .execute(&mut *tx)
                    .await;
                }
                let _ = tx.commit().await;
            }
            return Err(error);
        }
    };
    let decision = record_provider_refund_outcome(
        state,
        merchant_id,
        dispatch_attempt_id,
        adjustment_id,
        client_key.as_deref(),
        &request_hash,
        expected_attempt,
        &outcome,
    )
    .await?;
    match decision {
        RefundDecision::Replay { status, body } => {
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::CREATED);
            Ok(json_response(code, &body))
        }
        RefundDecision::Finalize {
            adjustment_id,
            client_idempotency_key,
            request_hash,
        } => {
            let (status, body) = finalize_sandbox_refund(
                state,
                merchant_id,
                dispatch_attempt_id,
                adjustment_id,
                client_idempotency_key.as_deref(),
                &request_hash,
                actor,
            )
            .await?;
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::CREATED);
            Ok(json_response(code, &body))
        }
        RefundDecision::Ambiguous {
            adjustment_id,
            attempt_id,
            error_code,
            message,
        } => Err(ApiError::new(
            504,
            error_code,
            format!(
                "The provider refund outcome is unknown; reconciliation is required: {message}"
            ),
        )
        .with_details(json!({
            "adjustmentId": adjustment_id,
            "attemptId": attempt_id,
            "state": "AMBIGUOUS",
            "reconciliationRequired": true,
            "retryable": true,
        }))),
        RefundDecision::ReconciliationRequired {
            adjustment_id,
            attempt_id,
            error_code,
            message,
        } => {
            let _ = attempt_id;
            Err(ApiError::new(
                409,
                "REFUND_RECONCILIATION_REQUIRED",
                format!("The provider refund requires operator reconciliation: {message}"),
            )
            .with_details(json!({
                "adjustmentId": adjustment_id,
                "state": "RECONCILIATION_REQUIRED",
                "errorCode": error_code,
                "reconciliationRequired": true,
            })))
        }
        RefundDecision::InFlight {
            adjustment_id,
            state,
        }
        | RefundDecision::Resume {
            adjustment_id,
            previous_state: state,
            ..
        } => Err(ApiError::new(
            409,
            "REFUND_IN_PROGRESS",
            "The refund operation is already in progress",
        )
        .with_details(json!({"adjustmentId": adjustment_id, "state": state}))),
        RefundDecision::Dispatch { .. } => Err(ApiError::new(
            409,
            "REFUND_IN_PROGRESS",
            "The refund operation could not be completed",
        )),
    }
}

/// Applies the bounded backoff and park policy when local finalization of a provider-confirmed
/// refund fails. The update is fenced on the loaded provider state and operation-attempt
/// generation so a concurrent successful finalization or newer claim is never clobbered.
async fn record_refund_finalize_failure(
    state: &AppState,
    adjustment_id: Uuid,
    expected_attempt: i32,
    error: &ApiError,
) -> Result<(), ApiError> {
    let attempts = expected_attempt.saturating_add(1);
    let backoff = i64::from(attempts.clamp(1, 15)) * 60;
    let next_state = if attempts >= 5 {
        "RECONCILIATION_REQUIRED"
    } else {
        "PROVIDER_CONFIRMED"
    };
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    sqlx::query(
        "UPDATE adjustments
            SET provider_operation_state = $2,
                provider_error = $3,
                operation_attempts = $4,
                next_reconcile_at = CASE
                    WHEN $2 = 'RECONCILIATION_REQUIRED' THEN NULL
                    ELSE now() + ($5::bigint * interval '1 second')
                END,
                updated_at = now()
          WHERE id = $1
            AND state = 'EXECUTING'::\"AdjustmentState\"
            AND provider_operation_state = 'PROVIDER_CONFIRMED'
            AND operation_attempts = $6",
    )
    .bind(adjustment_id)
    .bind(next_state)
    .bind(format!("{}: {}", error.code, error.message))
    .bind(attempts)
    .bind(backoff)
    .bind(expected_attempt)
    .execute(&mut *tx)
    .await
    .map_err(database)?;
    tx.commit().await.map_err(database)?;
    Ok(())
}

/// Background recovery sweep for durable Sandbox refund operations. It finalizes confirmed local
/// failures, safely replays stale/ambiguous operations only when every monetary provider step
/// declares idempotency, and parks non-idempotent/ambiguous outcomes for operator reconciliation.
pub async fn recover_sandbox_refunds(state: &AppState) -> Result<u64, ApiError> {
    let candidates: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM adjustments
          WHERE operation_source = 'SANDBOX'
            AND type = 'REFUND'::\"AdjustmentType\"
            AND provider_operation_state IN
                ('DISPATCHING', 'AMBIGUOUS', 'PROVIDER_CONFIRMED')
            AND (next_reconcile_at IS NULL OR next_reconcile_at <= now())
          ORDER BY updated_at ASC
          LIMIT 25",
    )
    .fetch_all(&state.pools.main)
    .await
    .map_err(database)?;
    let mut processed = 0_u64;
    for adjustment_id in candidates {
        let operation = {
            let mut tx = state.pools.main.begin().await.map_err(database)?;
            let operation = load_refund_operation(&mut tx, adjustment_id, false).await?;
            tx.commit().await.map_err(database)?;
            operation
        };
        let Some(operation) = operation else {
            continue;
        };
        let provider_state = operation
            .provider_operation_state
            .clone()
            .unwrap_or_default();
        // Parked operations require an operator/provider inquiry; never re-dispatch them.
        if provider_state == "RECONCILIATION_REQUIRED" {
            continue;
        }
        let Some(attempt_id) = operation.source_attempt_id else {
            continue;
        };
        let Some(merchant_id) =
            sqlx::query_scalar::<_, Uuid>("SELECT merchant_id FROM payment_attempts WHERE id = $1")
                .bind(attempt_id)
                .fetch_optional(&state.pools.main)
                .await
                .map_err(database)?
        else {
            continue;
        };
        if provider_state == "PROVIDER_CONFIRMED" {
            let request_hash = operation.client_request_hash.clone().unwrap_or_default();
            match finalize_sandbox_refund(
                state,
                merchant_id,
                attempt_id,
                adjustment_id,
                operation.client_idempotency_key.as_deref(),
                &request_hash,
                None,
            )
            .await
            {
                Ok(_) => processed += 1,
                Err(error) => {
                    record_refund_finalize_failure(
                        state,
                        adjustment_id,
                        operation.operation_attempts,
                        &error,
                    )
                    .await?;
                }
            }
            continue;
        }
        let idempotent = flow_supports_refund_idempotency(state, attempt_id).await;
        if !idempotent {
            let mut tx = state.pools.main.begin().await.map_err(database)?;
            sqlx::query(
                "UPDATE adjustments
                    SET provider_operation_state = 'RECONCILIATION_REQUIRED',
                        provider_error = COALESCE(provider_error, '') ||
                            ' | Provider lacks refund idempotency support; manual inquiry required',
                        next_reconcile_at = NULL,
                        updated_at = now()
                  WHERE id = $1 AND provider_operation_state = $2
                    AND operation_attempts = $3",
            )
            .bind(adjustment_id)
            .bind(&provider_state)
            .bind(operation.operation_attempts)
            .execute(&mut *tx)
            .await
            .map_err(database)?;
            tx.commit().await.map_err(database)?;
            continue;
        }
        let claimed = claim_ambiguous_refund(state, adjustment_id, &provider_state).await?;
        let Some((claimed_attempt_id, amount, client_key, request_hash, attempts)) = claimed else {
            continue;
        };
        match dispatch_provider_refund_flow(state, claimed_attempt_id, amount, adjustment_id).await
        {
            Ok(outcome) => {
                match record_provider_refund_outcome(
                    state,
                    merchant_id,
                    claimed_attempt_id,
                    adjustment_id,
                    client_key.as_deref(),
                    &request_hash,
                    attempts,
                    &outcome,
                )
                .await
                {
                    Ok(RefundDecision::Finalize {
                        adjustment_id,
                        client_idempotency_key,
                        request_hash,
                    }) => {
                        match finalize_sandbox_refund(
                            state,
                            merchant_id,
                            claimed_attempt_id,
                            adjustment_id,
                            client_idempotency_key.as_deref(),
                            &request_hash,
                            None,
                        )
                        .await
                        {
                            Ok(_) => processed += 1,
                            Err(error) => {
                                record_refund_finalize_failure(
                                    state,
                                    adjustment_id,
                                    attempts,
                                    &error,
                                )
                                .await?;
                            }
                        }
                    }
                    Ok(_) => processed += 1,
                    Err(_) => {
                        // A transient persistence failure leaves the claimed row with its
                        // lease; the next sweep retries after the lease expires.
                    }
                }
            }
            Err(error) => {
                let restore_state = match provider_state.as_str() {
                    "DISPATCHING" | "AMBIGUOUS" => provider_state.as_str(),
                    _ => "AMBIGUOUS",
                };
                let mut tx = state.pools.main.begin().await.map_err(database)?;
                sqlx::query(
                    "UPDATE adjustments
                        SET provider_operation_state = $2,
                            provider_error = $3,
                            next_reconcile_at = now() + interval '5 minutes',
                            updated_at = now()
                      WHERE id = $1 AND provider_operation_state = 'DISPATCHING'
                        AND operation_attempts = $4",
                )
                .bind(adjustment_id)
                .bind(restore_state)
                .bind(format!("{}: {}", error.code, error.message))
                .bind(attempts)
                .execute(&mut *tx)
                .await
                .map_err(database)?;
                tx.commit().await.map_err(database)?;
            }
        }
    }
    Ok(processed)
}

/// `POST /internal/sandbox/merchant/payments/:attemptId/refund`.
pub fn refund_payment<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match refund_payment_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn refund_payment_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["amountLyd", "reason", "idempotencyKey"], true)?;
    let amount_lyd = field_money(&map, "amountLyd", false, false)?;
    let reason = field_string(&map, "reason", false, 2, 1000)?;
    let body_key = field_string(&map, "idempotencyKey", false, 8, 128)?;
    let header_key = request
        .headers()
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if let Some(key) = header_key.as_deref() {
        if key.encode_utf16().count() < 8 || key.encode_utf16().count() > 128 {
            return Err(invalid_body(vec![issue(
                "Idempotency-Key",
                "invalid_string",
                "The Idempotency-Key must be 8-128 characters",
            )]));
        }
    }
    let idempotency_key = header_key.or(body_key);
    let attempt_id = path_segment(request, 5);
    let attempt_id = Uuid::parse_str(&attempt_id).map_err(|_| {
        ApiError::new(
            404,
            "PAYMENT_ATTEMPT_NOT_FOUND",
            "The sandbox payment does not exist",
        )
    })?;
    let reason = reason.unwrap_or_else(|| "Sandbox refund".to_owned());
    let actor = audit_actor(&principal, merchant_id, request);
    process_sandbox_refund(
        state,
        actor.as_ref(),
        merchant_id,
        attempt_id,
        amount_lyd,
        &reason,
        idempotency_key.as_deref(),
        |attempt_id, amount, adjustment_id| async move {
            dispatch_provider_refund_flow(state, attempt_id, amount, adjustment_id).await
        },
    )
    .await
}

// ---------------------------------------------------------------------------------------------
// Dispute simulation and resolution
// ---------------------------------------------------------------------------------------------

/// `POST /internal/sandbox/merchant/payments/:attemptId/simulate-dispute`.
pub fn simulate_dispute<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match simulate_dispute_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn simulate_dispute_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["reasonCode"], true)?;
    let reason_code = field_string(&map, "reasonCode", false, 0, 80)?;
    let attempt_id = Uuid::parse_str(&path_segment(request, 5)).map_err(|_| {
        ApiError::new(
            404,
            "PAYMENT_ATTEMPT_NOT_FOUND",
            "The sandbox payment does not exist",
        )
    })?;
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    // Lock the attempt row so two concurrent simulate-dispute requests (or a resolve/refund)
    // serialize and cannot both create an open dispute or race the refundable cap.
    let attempt = sqlx::query(
        "SELECT pa.id, pa.status::text AS status, pa.total_charged_amount, pa.currency,
                pa.rail_id, pa.merchant_id, pa.reference, rr.gateway_id
           FROM payment_attempts pa
           JOIN rail_routes rr ON rr.id = pa.route_id
          WHERE pa.id = $1 AND pa.merchant_id = $2
          FOR UPDATE OF pa",
    )
    .bind(attempt_id)
    .bind(merchant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "PAYMENT_ATTEMPT_NOT_FOUND",
            "The sandbox payment does not exist",
        )
    })?;
    let status: String = attempt.try_get("status").map_err(database)?;
    if !["SUCCEEDED", "PARTIALLY_REFUNDED", "DISPUTED"].contains(&status.as_str()) {
        return Err(ApiError::new(
            409,
            "DISPUTE_NOT_ALLOWED",
            "Only a successful sandbox payment can be disputed",
        ));
    }
    // A dispute cannot open while a refund is reserved or awaiting provider confirmation:
    // finalize only books against a refundable attempt, so declaring the attempt DISPUTED
    // here would strand a provider-confirmed refund with no ledger posting.
    let active_refund: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM adjustments
          WHERE source_attempt_id = $1 AND type = 'REFUND'::\"AdjustmentType\"
            AND state IN ('PENDING_REVIEW', 'APPROVED', 'EXECUTING')
          LIMIT 1",
    )
    .bind(attempt_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?;
    if let Some(adjustment_id) = active_refund {
        return Err(ApiError::new(
            409,
            "REFUND_IN_PROGRESS",
            "A refund is still in progress for this payment; resolve it before opening a dispute",
        )
        .with_details(json!({ "adjustmentId": adjustment_id })));
    }
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM disputes WHERE attempt_id = $1
          AND status IN ('OPENED','EVIDENCE_REQUESTED','EVIDENCE_SUBMITTED') LIMIT 1",
    )
    .bind(attempt_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?;
    if existing.is_some() {
        return Err(ApiError::new(
            409,
            "DISPUTE_ALREADY_OPEN",
            "An open dispute already exists for this payment",
        ));
    }
    let gateway_id: Uuid = attempt.try_get("gateway_id").map_err(database)?;
    let rail_id: Uuid = attempt.try_get("rail_id").map_err(database)?;
    let amount: Decimal = attempt.try_get("total_charged_amount").map_err(database)?;
    let currency: String = attempt.try_get("currency").map_err(database)?;
    let reference: String = attempt.try_get("reference").map_err(database)?;
    let now = now_naive();
    let dispute_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO disputes
           (id, created_at, updated_at, attempt_id, gateway_id, rail_id, external_dispute_ref,
            source, reason_code, amount, currency, status, opened_at, evidence_due_at,
            evidence_json)
         VALUES ($1, $2, $2, $3, $4, $5, $6, 'MANUAL'::\"DisputeSource\", $7, $8, $9,
                 'OPENED'::\"DisputeStatus\", $2, $10,
                 '{\"sandbox\":true,\"note\":\"Created from the Sandbox Studio dispute simulator\"}'::jsonb)",
    )
    .bind(dispute_id)
    .bind(now)
    .bind(attempt_id)
    .bind(gateway_id)
    .bind(rail_id)
    .bind(format!("SBX-DSP-{}", Uuid::new_v4()))
    .bind(
        reason_code
            .clone()
            .unwrap_or_else(|| "SANDBOX_SIMULATED".to_owned()),
    )
    .bind(amount)
    .bind(&currency)
    .bind(now + Duration::days(7))
    .execute(&mut *tx)
    .await
    .map_err(database)?;
    sqlx::query(
        "UPDATE payment_attempts SET status = 'DISPUTED'::\"AttemptStatus\", updated_at = now()
          WHERE id = $1",
    )
    .bind(attempt_id)
    .execute(&mut *tx)
    .await
    .map_err(database)?;
    write_support::enqueue_outbox_on(
        &mut tx,
        "dispute.opened",
        "DISPUTE",
        &dispute_id.to_string(),
        Some(merchant_id),
        json!({
            "disputeId": dispute_id,
            "attemptId": attempt_id,
            "reference": reference,
            "amount": money_text(amount),
            "currency": currency,
            "occurredAt": iso_now(),
        }),
    )
    .await?;
    tx.commit().await.map_err(database)?;
    Ok(json_response(
        StatusCode::CREATED,
        &json!({ "ok": true, "disputeId": dispute_id, "attemptId": attempt_id }),
    ))
}

#[derive(Debug, Clone)]
struct ChargebackExecution {
    status: &'static str,
    journal_entry_id: Option<Uuid>,
}

/// Execute a lost chargeback adjustment inside the caller's transaction.
///
/// The adjustment row was inserted by [`resolve_dispute_inner`] in the same transaction (state
/// `APPROVED`). The chargeback amount is capped by the caller against prior refunds/chargebacks,
/// and this function re-checks the cumulative cap and nets commission against every prior
/// commission reversal so a partially-refunded payment neither refunds twice nor reverses more
/// commission than was originally charged.
#[allow(clippy::too_many_arguments)]
async fn execute_chargeback_on(
    state: &AppState,
    request: &HttpRequest,
    connection: &mut PgConnection,
    adjustment_id: Uuid,
    checker_id: Uuid,
    merchant_id: Uuid,
) -> Result<ChargebackExecution, ApiError> {
    let adjustment = sqlx::query(
        "SELECT id, state::text AS state, amount, target_gl_account_id, source_attempt_id,
                dispute_id FROM adjustments WHERE id = $1 FOR UPDATE",
    )
    .bind(adjustment_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?
    .ok_or_else(|| ApiError::new(404, "ADJUSTMENT_NOT_FOUND", "The adjustment does not exist"))?;
    let state_text: String = adjustment.try_get("state").map_err(database)?;
    if state_text == "EXECUTED" || state_text == "REJECTED" {
        return Ok(ChargebackExecution {
            status: "SKIPPED",
            journal_entry_id: None,
        });
    }
    let amount: Decimal = adjustment.try_get("amount").map_err(database)?;
    if amount <= Decimal::ZERO {
        return Err(ApiError::new(
            400,
            "INVALID_LEDGER_AMOUNT",
            "The adjustment amount must be greater than zero",
        ));
    }
    let target_gl_account_id: Uuid = adjustment
        .try_get("target_gl_account_id")
        .map_err(database)?;
    let dispute_id: Option<Uuid> = adjustment.try_get("dispute_id").map_err(database)?;
    let source_attempt_id: Option<Uuid> =
        adjustment.try_get("source_attempt_id").map_err(database)?;
    let attempt = sqlx::query(
        "SELECT id, merchant_id, route_id, currency, platform_commission_amount,
                settled_amount, total_charged_amount,
                settlement_target::text AS settlement_target
           FROM payment_attempts WHERE id = $1 FOR UPDATE",
    )
    .bind(source_attempt_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "PAYMENT_ATTEMPT_NOT_FOUND",
            "The payment attempt does not exist",
        )
    })?;
    let attempt_id: Uuid = attempt.try_get("id").map_err(database)?;
    let currency: String = attempt.try_get("currency").map_err(database)?;
    let platform_commission: Decimal = attempt
        .try_get("platform_commission_amount")
        .map_err(database)?;
    let settled_amount: Option<Decimal> = attempt.try_get("settled_amount").map_err(database)?;
    let total_charged: Decimal = attempt.try_get("total_charged_amount").map_err(database)?;
    let settlement_target: String = attempt.try_get("settlement_target").map_err(database)?;
    let refundable_base = settled_amount.unwrap_or(total_charged).max(Decimal::ZERO);

    // Cumulative cap and commission netting share one definition with the refund state machine:
    // only non-rejected refunds/chargebacks consume the refundable base, and only rows marked
    // `reverse_commission` consume the remaining platform commission.
    let prior_rows: Vec<(Decimal, bool, String)> = sqlx::query_as(
        "SELECT a.amount, a.reverse_commission, a.type::text AS type
           FROM adjustments a
           LEFT JOIN disputes d ON d.id = a.dispute_id
          WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1 AND a.id <> $2
            AND a.type IN ('REFUND'::\"AdjustmentType\", 'CHARGEBACK'::\"AdjustmentType\")
            AND a.state IN ('PENDING_REVIEW', 'APPROVED', 'EXECUTING', 'EXECUTED')
            AND (a.type = 'REFUND'::\"AdjustmentType\"
                 OR a.dispute_id IS NULL OR d.status IS NULL
                 OR d.status::text NOT IN ('WON', 'WITHDRAWN'))
          ORDER BY a.created_at ASC, a.id ASC",
    )
    .bind(attempt_id)
    .bind(adjustment_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(database)?;
    let prior_recovered: Decimal = prior_rows.iter().map(|(prior, _, _)| *prior).sum();
    if refundable_base > Decimal::ZERO && prior_recovered + amount > refundable_base {
        return Err(ApiError::new(
            409,
            "ADJUSTMENT_EXCEEDS_REFUNDABLE_AMOUNT",
            format!(
                "The chargeback of {} exceeds the remaining unrefunded amount of {}",
                money_text(amount),
                money_text((refundable_base - prior_recovered).max(Decimal::ZERO))
            ),
        ));
    }
    let prior_commission: Decimal = prior_rows
        .iter()
        .filter(|(_, reverses, _)| *reverses)
        .map(|(prior, _, _)| {
            proportional_refund_commission(platform_commission, *prior, refundable_base)
        })
        .sum();
    let remaining_commission = (platform_commission - prior_commission).max(Decimal::ZERO);
    let commission = proportional_refund_commission(platform_commission, amount, refundable_base)
        .min(remaining_commission);
    let merchant_amount = amount - commission;
    if merchant_amount < Decimal::ZERO {
        return Err(ApiError::new(
            409,
            "ADJUSTMENT_AMOUNT_INCONSISTENT",
            "The platform commission exceeds the adjustment amount",
        ));
    }

    // `executeAdjustment`: the intake reserve of the dispute (a `DISPUTE_OUTCOME` entry keyed by
    // the dispute) already moved the merchant's share, so a lost chargeback with a reserve does not
    // reduce the wallet again and books against the reserve instead.
    let reserve_posted: Option<Uuid> = match dispute_id {
        Some(dispute_id) => sqlx::query_scalar(
            "SELECT id FROM journal_entries
              WHERE ref_type = 'DISPUTE_OUTCOME' AND ref_id = $1 LIMIT 1",
        )
        .bind(dispute_id.to_string())
        .fetch_optional(&mut *connection)
        .await
        .map_err(database)?,
        None => None,
    };

    let merchant_direct = settlement_target == "MERCHANT_DIRECT";
    if !merchant_direct {
        let ceiling: Decimal =
            sqlx::query_scalar("SELECT negative_balance_ceiling FROM merchants WHERE id = $1")
                .bind(merchant_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(database)?
                .unwrap_or_default();
        let balance = merchant_wallet_balance(&mut *connection, merchant_id, &currency).await?;
        let projected = if reserve_posted.is_some() {
            balance
        } else {
            balance - merchant_amount
        };
        if projected < -ceiling {
            // The TS opens a P1 `HELD` operator case (4 h SLA) and audits
            // `ADJUSTMENT_HELD_FOR_REVIEW`; the adjustment stays APPROVED and nothing is posted.
            // `openOperatorCase` de-duplicates on `(kind, attempt, open state)`, so a repeated
            // resolve of the same adjustment reuses the case instead of flooding the queue.
            let now = Utc::now();
            let notes = format!(
                "Chargeback adjustment {adjustment_id} would take the wallet of {merchant_id} to {}, \
                 below the ceiling of {}",
                money_text(projected),
                money_text(ceiling)
            );
            let operator_case_id = open_operator_case(
                connection,
                "HELD",
                "P1",
                Some(attempt_id),
                None,
                &notes,
                4,
                now,
            )
            .await
            .map_err(gov_error)?;
            if let Some(case_id) = operator_case_id {
                sqlx::query(
                    "UPDATE operator_cases
                        SET case_type = 'ATTEMPT_HELD', source = 'ENGINE', domain = 'COMPLIANCE',
                            confidentiality = 'AML', subject_type = 'PAYMENT_ATTEMPT',
                            subject_id = $2, title_key = 'operatorCase.type.ATTEMPT_HELD',
                            updated_at = $3
                      WHERE id = $1 AND case_type IS NULL",
                )
                .bind(case_id)
                .bind(attempt_id.to_string())
                .bind(now.naive_utc())
                .execute(&mut *connection)
                .await
                .map_err(database)?;
                sqlx::query(
                    "INSERT INTO operator_case_links (id, case_id, created_at, link_type, target_id)
                     VALUES ($1, $2, $3, 'ADJUSTMENT', $4)
                     ON CONFLICT (case_id, link_type, target_id) DO NOTHING",
                )
                .bind(pg_types::new_v7())
                .bind(case_id)
                .bind(now.naive_utc())
                .bind(adjustment_id.to_string())
                .execute(&mut *connection)
                .await
                .map_err(database)?;
            }
            let actor = audit_actor_id(checker_id, "FINANCE", merchant_id, request);
            write_support::write_audit_on(
                connection,
                &actor,
                state.pools.audit.is_some(),
                "ADJUSTMENT_HELD_FOR_REVIEW",
                "ADJUSTMENT",
                &adjustment_id.to_string(),
                Value::Null,
                json!({
                    "reason": "NEGATIVE_BALANCE_CEILING_EXCEEDED",
                    "balance": money_text(balance),
                    "ceiling": money_text(ceiling),
                    "projected": money_text(projected),
                    "operatorCaseId": operator_case_id,
                }),
            )
            .await?;
            return Ok(ChargebackExecution {
                status: "HELD",
                journal_entry_id: None,
            });
        }
    }

    // The ledger scenario is the shared `executeAdjustment` one: the merchant-direct commission
    // reversal, the reserve release of a lost chargeback, or the insufficient-wallet chargeback.
    let (scenario, stage, template_name): (LedgerScenario, Option<LedgerScenarioStage>, &str) =
        if merchant_direct {
            (
                LedgerScenario::MerchantDirectConfirmation,
                Some(LedgerScenarioStage::Refund),
                "MERCHANT_DIRECT_CHARGEBACK",
            )
        } else if reserve_posted.is_some() {
            (
                LedgerScenario::ChargebackReserveAndLost,
                Some(LedgerScenarioStage::Lost),
                "CHARGEBACK_RESERVE_AND_LOST",
            )
        } else {
            (
                LedgerScenario::ChargebackInsufficient,
                None,
                "CHARGEBACK_INSUFFICIENT",
            )
        };
    let mut template = build_ledger_template(
        scenario,
        &TemplateInput {
            amount,
            commission_amount: Some(commission),
            merchant_amount: Some(amount - commission),
            stage,
            ..TemplateInput::default()
        },
        &currency,
    )
    .map_err(gov_error)?;
    template.ref_id = adjustment_id.to_string();
    let context = if reserve_posted.is_some() && !merchant_direct {
        // The reserve release debits the chargeback reserve, not the merchant wallet.
        PostContext::new()
            .with_merchant(merchant_id.to_string())
            .with_env("SANDBOX")
            .with_currency(currency.clone())
    } else {
        wallet_context(merchant_id, target_gl_account_id, &currency)
    };
    let journal_entry_id = post_journal(&mut *connection, &template, context).await?;
    let changed = sqlx::query(
        "UPDATE adjustments
            SET state = 'EXECUTED'::\"AdjustmentState\", journal_entry_id = $2, updated_at = now()
          WHERE id = $1 AND state IN ('PENDING_REVIEW', 'APPROVED')",
    )
    .bind(adjustment_id)
    .bind(journal_entry_id)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    if changed.rows_affected() != 1 {
        return Err(ApiError::new(
            409,
            "ADJUSTMENT_EXECUTE_CONFLICT",
            "The adjustment was changed concurrently",
        ));
    }
    let actor = audit_actor_id(checker_id, "FINANCE", merchant_id, request);
    write_support::write_audit_on(
        connection,
        &actor,
        state.pools.audit.is_some(),
        "ADJUSTMENT_EXECUTED",
        "ADJUSTMENT",
        &adjustment_id.to_string(),
        json!({ "state": state_text, "type": "CHARGEBACK" }),
        json!({
            "state": "EXECUTED",
            "type": "CHARGEBACK",
            "template": template_name,
            "journalEntryId": journal_entry_id,
            "amount": money_text(amount),
            "commission": money_text(commission),
            "outcome": "LOST",
        }),
    )
    .await?;
    Ok(ChargebackExecution {
        status: "EXECUTED",
        journal_entry_id,
    })
}

/// `POST /internal/sandbox/merchant/disputes/:disputeId/resolve`.
pub fn resolve_dispute<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match resolve_dispute_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

/// Resolve one Sandbox dispute atomically.
///
/// Every side effect (dispute outcome, optional adjustment row, chargeback journal, attempt
/// status, outbox and audit) commits or rolls back together; a retry after any failure can
/// therefore never observe a LOST dispute with no ledger posting. A LOST chargeback is capped at
/// the remaining unrefunded principal and nets prior commission reversals.
async fn resolve_dispute_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["outcome", "notes"], true)?;
    let outcome =
        field_enum(&map, "outcome", true, &["WON", "LOST"])?.unwrap_or_else(|| "LOST".to_owned());
    let notes = field_string(&map, "notes", false, 0, 1000)?;
    let dispute_id = Uuid::parse_str(&path_segment(request, 5)).map_err(|_| {
        ApiError::new(
            404,
            "DISPUTE_NOT_FOUND",
            "The sandbox dispute does not exist",
        )
    })?;
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    // Lock the dispute and attempt rows up front so concurrent resolves, refunds and simulated
    // disputes serialize; the status/content checks below all run inside the same transaction.
    let dispute = sqlx::query(
        "SELECT d.id, d.status::text AS status, d.amount, d.currency, d.attempt_id,
                d.evidence_json, pa.merchant_id,
                COALESCE(pa.wallet_gl_account_id, w.gl_account_id) AS wallet_gl_account_id
           FROM disputes d
           JOIN payment_attempts pa ON pa.id = d.attempt_id
           JOIN payment_links l ON l.id = pa.link_id
           JOIN wallets w ON w.id = l.wallet_id
          WHERE d.id = $1 AND pa.merchant_id = $2
          FOR UPDATE OF d, pa",
    )
    .bind(dispute_id)
    .bind(merchant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "DISPUTE_NOT_FOUND",
            "The sandbox dispute does not exist",
        )
    })?;
    let status: String = dispute.try_get("status").map_err(database)?;
    if ["WON", "LOST", "WITHDRAWN"].contains(&status.as_str()) {
        return Err(ApiError::new(
            409,
            "DISPUTE_ALREADY_RESOLVED",
            "The sandbox dispute is already resolved",
        ));
    }
    let attempt_id: Uuid = dispute.try_get("attempt_id").map_err(database)?;
    let dispute_amount: Decimal = dispute.try_get("amount").map_err(database)?;
    let wallet_gl_account_id: Uuid = dispute.try_get("wallet_gl_account_id").map_err(database)?;
    let attempt = sqlx::query(
        "SELECT status::text AS status, settled_amount, total_charged_amount
           FROM payment_attempts WHERE id = $1",
    )
    .bind(attempt_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(database)?;
    let attempt_status: String = attempt.try_get("status").map_err(database)?;
    let settled_amount: Option<Decimal> = attempt.try_get("settled_amount").map_err(database)?;
    let total_charged: Decimal = attempt.try_get("total_charged_amount").map_err(database)?;
    let refundable_base = settled_amount.unwrap_or(total_charged).max(Decimal::ZERO);
    let mut evidence = dispute
        .try_get::<Option<Value>, _>("evidence_json")
        .map_err(database)?
        .unwrap_or_else(|| json!({}));
    if let Value::Object(map) = &mut evidence {
        map.insert("sandboxOutcome".to_owned(), Value::String(outcome.clone()));
        map.insert(
            "sandboxNotes".to_owned(),
            notes.clone().map(Value::String).unwrap_or(Value::Null),
        );
    }
    let updated = sqlx::query(
        "UPDATE disputes SET status = $2::\"DisputeStatus\", outcome_at = now(),
                evidence_json = $3::jsonb, updated_at = now()
          WHERE id = $1 AND status NOT IN ('WON','LOST','WITHDRAWN')",
    )
    .bind(dispute_id)
    .bind(&outcome)
    .bind(&evidence)
    .execute(&mut *tx)
    .await
    .map_err(database)?;
    if updated.rows_affected() != 1 {
        return Err(ApiError::new(
            409,
            "DISPUTE_ALREADY_RESOLVED",
            "The sandbox dispute is already resolved",
        ));
    }
    let actor_uuid = actor_uuid(&principal, merchant_id);
    if outcome == "WON" {
        let refunds_text: String = sqlx::query_scalar(
            "SELECT COALESCE(SUM(a.amount), 0)::text
               FROM adjustments a
               LEFT JOIN disputes d ON d.id = a.dispute_id
              WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1
                AND a.type IN ('REFUND'::\"AdjustmentType\", 'CHARGEBACK'::\"AdjustmentType\")
                AND a.state = 'EXECUTED'::\"AdjustmentState\"
                AND (a.type = 'REFUND'::\"AdjustmentType\"
                     OR a.dispute_id IS NULL OR d.status IS NULL
                     OR d.status::text NOT IN ('WON', 'WITHDRAWN'))",
        )
        .bind(attempt_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database)?;
        let refunded = parse_decimal(&refunds_text);
        let restored_status = if refunded >= refundable_base && refundable_base > Decimal::ZERO {
            "REFUNDED"
        } else if refunded > Decimal::ZERO {
            "PARTIALLY_REFUNDED"
        } else {
            "SUCCEEDED"
        };
        if attempt_status == "DISPUTED" {
            sqlx::query(
                "UPDATE payment_attempts SET status = $2::\"AttemptStatus\",
                        terminal_at = CASE WHEN $2 = 'REFUNDED' THEN COALESCE(terminal_at, now())
                                           ELSE terminal_at END,
                        updated_at = now()
                  WHERE id = $1",
            )
            .bind(attempt_id)
            .bind(restored_status)
            .execute(&mut *tx)
            .await
            .map_err(database)?;
        }
        write_support::enqueue_outbox_on(
            &mut tx,
            "dispute.closed",
            "DISPUTE",
            &dispute_id.to_string(),
            Some(merchant_id),
            json!({
                "disputeId": dispute_id,
                "outcome": "WON",
                "occurredAt": iso_now(),
            }),
        )
        .await?;
        write_support::write_audit_on(
            &mut tx,
            &audit_actor_id(
                actor_uuid,
                &principal.role.clone().unwrap_or_default(),
                merchant_id,
                request,
            ),
            state.pools.audit.is_some(),
            "DISPUTE_RESOLVED",
            "DISPUTE",
            &dispute_id.to_string(),
            json!({ "status": status }),
            json!({
                "outcome": "WON",
                "attemptStatus": restored_status,
                "notes": notes,
            }),
        )
        .await?;
        tx.commit().await.map_err(database)?;
        return Ok(json_ok(&json!({
            "ok": true,
            "disputeId": dispute_id,
            "outcome": "WON",
            "ledgerPosted": false,
            "requestedBy": actor_uuid,
        })));
    }

    // LOST: cap the chargeback at the unrefunded principal (prior refunds and chargebacks).
    let prior_rows: Vec<(Decimal, String)> = sqlx::query_as(
        "SELECT a.amount, a.type::text AS type
           FROM adjustments a
           LEFT JOIN disputes d ON d.id = a.dispute_id
          WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1
            AND a.type IN ('REFUND'::\"AdjustmentType\", 'CHARGEBACK'::\"AdjustmentType\")
            AND a.state IN ('PENDING_REVIEW', 'APPROVED', 'EXECUTING', 'EXECUTED')
            AND (a.type = 'REFUND'::\"AdjustmentType\"
                 OR a.dispute_id IS NULL OR d.status IS NULL
                 OR d.status::text NOT IN ('WON', 'WITHDRAWN'))",
    )
    .bind(attempt_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(database)?;
    let prior_recovered: Decimal = prior_rows.iter().map(|(amount, _)| *amount).sum();
    let remaining = (refundable_base - prior_recovered).max(Decimal::ZERO);
    let chargeback_amount = dispute_amount.min(remaining);
    if chargeback_amount <= Decimal::ZERO {
        return Err(ApiError::new(
            409,
            "DISPUTE_ALREADY_REFUNDED",
            "The payment has no remaining unrefunded amount to charge back",
        ));
    }
    let checker: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, role::text AS role FROM users
          WHERE role = 'FINANCE' AND status = 'ACTIVE' AND merchant_id IS NULL
          ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(database)?;
    let Some((checker_id, _checker_role)) = checker else {
        return Err(ApiError::new(
            503,
            "SANDBOX_FINANCE_CHECKER_MISSING",
            "The sandbox finance checker user is missing",
        ));
    };
    let adjustment_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO adjustments
           (id, created_at, updated_at, type, target_gl_account_id, source_attempt_id, dispute_id,
            amount, reverse_commission, reason, state)
         VALUES ($1, now(), now(), 'CHARGEBACK'::\"AdjustmentType\", $2, $3, $4, $5, TRUE, $6,
                 'APPROVED'::\"AdjustmentState\")",
    )
    .bind(adjustment_id)
    .bind(wallet_gl_account_id)
    .bind(attempt_id)
    .bind(dispute_id)
    .bind(chargeback_amount)
    .bind(
        notes
            .clone()
            .unwrap_or_else(|| "Sandbox chargeback (lost dispute)".to_owned()),
    )
    .execute(&mut *tx)
    .await
    .map_err(database)?;
    let execution = execute_chargeback_on(
        state,
        request,
        &mut tx,
        adjustment_id,
        checker_id,
        merchant_id,
    )
    .await?;
    let mut attempt_final = attempt_status.clone();
    if execution.status == "EXECUTED" {
        let recovered_text: String = sqlx::query_scalar(
            "SELECT COALESCE(SUM(a.amount), 0)::text
               FROM adjustments a
               LEFT JOIN disputes d ON d.id = a.dispute_id
              WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1
                AND a.type IN ('REFUND'::\"AdjustmentType\", 'CHARGEBACK'::\"AdjustmentType\")
                AND a.state = 'EXECUTED'::\"AdjustmentState\"
                AND (a.type = 'REFUND'::\"AdjustmentType\"
                     OR a.dispute_id IS NULL OR d.status IS NULL
                     OR d.status::text NOT IN ('WON', 'WITHDRAWN'))",
        )
        .bind(attempt_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database)?;
        let recovered = parse_decimal(&recovered_text);
        attempt_final = if refundable_base > Decimal::ZERO && recovered >= refundable_base {
            "REFUNDED".to_owned()
        } else {
            "PARTIALLY_REFUNDED".to_owned()
        };
        sqlx::query(
            "UPDATE payment_attempts
                SET status = $2::\"AttemptStatus\",
                    terminal_at = CASE WHEN $2 = 'REFUNDED' THEN COALESCE(terminal_at, now())
                                       ELSE terminal_at END,
                    next_check_at = CASE WHEN $2 = 'REFUNDED' THEN NULL ELSE next_check_at END,
                    updated_at = now()
              WHERE id = $1",
        )
        .bind(attempt_id)
        .bind(&attempt_final)
        .execute(&mut *tx)
        .await
        .map_err(database)?;
        write_support::enqueue_outbox_on(
            &mut tx,
            "attempt.transitioned",
            "PAYMENT_ATTEMPT",
            &attempt_id.to_string(),
            Some(merchant_id),
            json!({
                "event": "terminal",
                "attemptId": attempt_id,
                "merchantId": merchant_id,
                "currency": dispute.try_get::<String, _>("currency").unwrap_or_default(),
                "status": &attempt_final,
                "reason": "CHARGEBACK",
                "disputeId": dispute_id,
                "occurredAt": iso_now(),
                "dedupeKey": format!("attempt:{attempt_id}:chargeback:{dispute_id}:{attempt_final}"),
            }),
        )
        .await?;
        write_support::enqueue_outbox_on(
            &mut tx,
            "payment.reversed",
            "DISPUTE",
            &dispute_id.to_string(),
            Some(merchant_id),
            json!({
                "attemptId": attempt_id,
                "disputeId": dispute_id,
                "merchantId": merchant_id,
                "amount": money_text(chargeback_amount),
                "currency": dispute.try_get::<String, _>("currency").unwrap_or_default(),
                "occurredAt": iso_now(),
                "dedupeKey": format!("payment.reversed:{dispute_id}"),
            }),
        )
        .await?;
    }
    sqlx::query("UPDATE disputes SET adjustment_id = $2, updated_at = now() WHERE id = $1")
        .bind(dispute_id)
        .bind(adjustment_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(database)?;
    write_support::enqueue_outbox_on(
        &mut tx,
        "dispute.closed",
        "DISPUTE",
        &dispute_id.to_string(),
        Some(merchant_id),
        json!({
            "disputeId": dispute_id,
            "outcome": "LOST",
            "status": execution.status,
            "adjustmentId": adjustment_id,
            "amount": money_text(chargeback_amount),
            "occurredAt": iso_now(),
        }),
    )
    .await?;
    write_support::write_audit_on(
        &mut tx,
        &audit_actor_id(
            actor_uuid,
            &principal.role.clone().unwrap_or_default(),
            merchant_id,
            request,
        ),
        state.pools.audit.is_some(),
        "DISPUTE_RESOLVED",
        "DISPUTE",
        &dispute_id.to_string(),
        json!({ "status": status }),
        json!({
            "outcome": "LOST",
            "adjustmentId": adjustment_id,
            "chargebackAmount": money_text(chargeback_amount),
            "adjustmentStatus": execution.status,
            "journalEntryId": execution.journal_entry_id,
            "attemptStatus": &attempt_final,
            "notes": notes,
        }),
    )
    .await?;
    tx.commit().await.map_err(database)?;
    Ok(json_ok(&json!({
        "ok": true,
        "disputeId": dispute_id,
        "outcome": "LOST",
        "adjustmentId": adjustment_id,
        "journalEntryId": execution.journal_entry_id,
        "status": execution.status,
        "chargebackAmount": money_text(chargeback_amount),
        "requestedBy": actor_uuid,
    })))
}

// ---------------------------------------------------------------------------------------------
// Wallet status and webhook test ping
// ---------------------------------------------------------------------------------------------

/// `PATCH /internal/sandbox/merchant/wallets/:walletId/status`.
pub fn wallet_status<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match wallet_status_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

/// `body.status === "FROZEN" ? "WALLET_FROZEN" : "WALLET_ACTIVATED"`.
fn wallet_status_sync_type(status: &str) -> &'static str {
    if status == "FROZEN" {
        "WALLET_FROZEN"
    } else {
        "WALLET_ACTIVATED"
    }
}

async fn wallet_status_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["status", "reason"], true)?;
    let status = field_enum(&map, "status", true, &["ACTIVE", "FROZEN"])?
        .unwrap_or_else(|| "ACTIVE".to_owned());
    let reason = field_string(&map, "reason", true, 3, 255)?.unwrap_or_default();
    let wallet_id = Uuid::parse_str(&path_segment(request, 5)).map_err(|_| wallet_not_found())?;
    let wallet = load_wallet(&state.pools.main, wallet_id, merchant_id).await?;
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    sqlx::query(
        "UPDATE wallets SET status = $2::\"WalletStatus\", updated_at = now() WHERE id = $1",
    )
    .bind(wallet.id)
    .bind(&status)
    .execute(&mut *tx)
    .await
    .map_err(database)?;
    sync_audit(
        &mut tx,
        wallet_status_sync_type(&status),
        Some(merchant_id),
        Some(actor_uuid(&principal, merchant_id)),
        actor_role(&principal),
        json!({ "walletId": wallet.id, "reason": reason }),
    )
    .await?;
    tx.commit().await.map_err(database)?;
    Ok(json_ok(&json!({
        "wallet": { "id": wallet.id, "status": status },
    })))
}

/// `POST /internal/sandbox/merchant/webhooks/test-ping`.
pub fn webhook_test_ping<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match webhook_test_ping_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn webhook_test_ping_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["event"], true)?;
    let event = field_string(&map, "event", false, 0, 64)?
        .unwrap_or_else(|| "payment.succeeded".to_owned());
    let endpoints: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM merchant_webhook_endpoints
          WHERE merchant_id = $1 AND status = 'ACTIVE' ORDER BY created_at ASC, id ASC",
    )
    .bind(merchant_id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database)?;
    if endpoints.is_empty() {
        return Err(ApiError::new(
            409,
            "NO_WEBHOOK_ENDPOINT",
            "The merchant has no active webhook endpoint",
        ));
    }
    let now = Utc::now();
    let now_naive = now.naive_utc();
    let created = now.to_rfc3339_opts(SecondsFormat::Millis, true);
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    for endpoint_id in &endpoints {
        let event_id = format!("evt_test_{}", Uuid::new_v4());
        let body = json!({
            "id": event_id,
            "type": event,
            "created": created,
            "data": { "sandbox": true, "message": "Sandbox Studio test event" },
        });
        sqlx::query(
            "INSERT INTO merchant_webhook_deliveries
               (id, created_at, updated_at, endpoint_id, merchant_id, event_id, event_type, body,
                status, next_attempt_at)
             VALUES ($1, $2, $2, $3, $4, $5, $6, $7, 'PENDING', $2)",
        )
        .bind(pg_types::new_v7())
        .bind(now_naive)
        .bind(endpoint_id)
        .bind(merchant_id)
        .bind(&event_id)
        .bind(&event)
        .bind(body.to_string())
        .execute(&mut *tx)
        .await
        .map_err(database)?;
    }
    tx.commit().await.map_err(database)?;
    Ok(json_response(
        StatusCode::ACCEPTED,
        &json!({ "ok": true, "endpoints": endpoints.len(), "event": event }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Fake Rails write handlers
// ---------------------------------------------------------------------------------------------

fn fake_account_not_found() -> ApiError {
    ApiError::new(
        404,
        "FAKE_ACCOUNT_NOT_FOUND",
        "The test account does not exist",
    )
}

fn fake_account_forbidden(message: &str) -> ApiError {
    ApiError::new(403, "FAKE_ACCOUNT_FORBIDDEN", message)
}

fn fake_account_global_readonly() -> ApiError {
    ApiError::new(
        403,
        "FAKE_ACCOUNT_GLOBAL_READONLY",
        "The shared Fake Rails preset is read-only; duplicate it into the merchant sandbox before editing",
    )
}

/// `getAccount` + the handler's ownership rule (`null` merchant id is another merchant's account
/// for a merchant principal in the restore route).
async fn require_account(account_id: &str) -> Result<Value, ApiError> {
    let payload = ControlClient::from_env().account(account_id).await?;
    payload
        .get("account")
        .cloned()
        .filter(|value| value.is_object())
        .ok_or_else(fake_account_not_found)
}

/// `merchantScopeForAccounts`: the authenticated merchant, else the header/body/query candidate.
fn merchant_scope_for_accounts(
    principal: &Principal,
    request: &HttpRequest,
    body: Option<&Map<String, Value>>,
    required: bool,
) -> Result<Option<String>, ApiError> {
    if let Some(raw) = principal.merchant_id.as_deref() {
        return Ok(Some(raw.to_owned()));
    }
    let header = header_value(request, "x-sandbox-merchant-id");
    let from_body = body
        .and_then(|map| map.get("merchantId"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let candidate = header
        .or(from_body)
        .or_else(|| query_scalar(request, "merchantId"))
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    if candidate.is_some() {
        return Ok(candidate);
    }
    if required {
        return Err(ApiError::new(
            400,
            "SANDBOX_MERCHANT_REQUIRED",
            "A merchant id is required for this account operation",
        ));
    }
    if !principal.is_staff() {
        return Err(ApiError::new(
            403,
            "MERCHANT_CONTEXT_REQUIRED",
            "A merchant principal is required",
        ));
    }
    Ok(None)
}

/// `adjustAccount`'s ownership check: a scope must match the account's merchant; a global preset is
/// read-only for a merchant scope.
async fn assert_merchant_account(
    account_id: &str,
    merchant_id: Option<&str>,
) -> Result<Value, ApiError> {
    let account = require_account(account_id).await?;
    if let Some(merchant_id) = merchant_id {
        let owner = account.get("merchant_id").and_then(Value::as_str);
        match owner {
            None => return Err(fake_account_global_readonly()),
            Some(owner) if owner != merchant_id => {
                return Err(fake_account_forbidden(
                    "The test account belongs to another merchant",
                ));
            }
            Some(_) => {}
        }
    }
    Ok(account)
}

/// `POST /internal/sandbox/fake-rails/accounts/:accountId/restore`.
pub fn restore_fake_account<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match restore_fake_account_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn restore_fake_account_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let _ = json_body(payload, JSON_LIMIT).await?;
    let account_id = path_segment(request, 5);
    let account = require_account(&account_id).await?;
    if !principal.is_staff()
        && account.get("merchant_id").and_then(Value::as_str) != principal.merchant_id.as_deref()
    {
        return Err(fake_account_forbidden(
            "Only a merchant-owned test account can be restored",
        ));
    }
    let payload = FakeRailsWriteClient::from_env()
        .post(
            &format!("/accounts/{}/restore", encode_component(&account_id)),
            &json!({}),
        )
        .await?;
    Ok(json_ok(
        &json!({ "account": payload.get("account").cloned().unwrap_or(Value::Null) }),
    ))
}

/// `POST /internal/sandbox/fake-rails/accounts`.
pub fn create_fake_account<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match create_fake_account_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

/// The shared `adjustmentBody` of the Fake Rails account routes (`strict`).
const ACCOUNT_FIELDS: [&str; 19] = [
    "merchantId",
    "railCode",
    "gatewayCode",
    "instrumentType",
    "identifier",
    "holderName",
    "secretPin",
    "expiry",
    "availableBalanceLyd",
    "deltaLyd",
    "dailyLimitLyd",
    "dailySpentLyd",
    "status",
    "staticOtp",
    "presetFault",
    "quickPreset",
    "linkAmountLyd",
    "notes",
    "reason",
];

async fn create_fake_account_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &ACCOUNT_FIELDS, false)?;
    let _ = field_uuid(&map, "merchantId", false)?;
    let merchant_id = merchant_scope_for_accounts(&principal, request, Some(&map), false)?;
    validate_account_patch(&map)?;
    // The create route extends the shared body with four required fields.
    let _ = field_string(&map, "railCode", true, 1, 64)?;
    let _ = field_string(&map, "gatewayCode", true, 1, 64)?;
    let _ = field_string(&map, "identifier", true, 3, 64)?;
    let _ = field_string(&map, "holderName", true, 2, 120)?;
    let mut forward = match account_patch_body(&map) {
        Value::Object(forward) => forward,
        _ => Map::new(),
    };
    forward.insert(
        "merchantId".to_owned(),
        merchant_id.map(Value::String).unwrap_or(Value::Null),
    );
    let account = FakeRailsWriteClient::from_env()
        .post("/accounts", &Value::Object(forward))
        .await?;
    Ok(json_response(
        StatusCode::CREATED,
        &json!({ "account": account.get("account").cloned().unwrap_or(Value::Null) }),
    ))
}

/// `PATCH /internal/sandbox/fake-rails/accounts/:accountId`.
pub fn patch_fake_account<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match patch_fake_account_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn patch_fake_account_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &ACCOUNT_FIELDS, false)?;
    let _ = field_uuid(&map, "merchantId", false)?;
    let merchant_id = merchant_scope_for_accounts(&principal, request, Some(&map), false)?;
    let account_id = path_segment(request, 5);
    validate_account_patch(&map)?;
    assert_merchant_account(&account_id, merchant_id.as_deref()).await?;
    let forward = account_patch_body(&map);
    let payload = FakeRailsWriteClient::from_env()
        .patch(
            &format!("/accounts/{}", encode_component(&account_id)),
            &forward,
        )
        .await?;
    Ok(json_ok(
        &json!({ "account": payload.get("account").cloned().unwrap_or(Value::Null) }),
    ))
}

/// Validate the shared `adjustmentBody` (the create route requires four more fields).
fn validate_account_patch(map: &Map<String, Value>) -> Result<(), ApiError> {
    let _ = field_uuid(map, "merchantId", false)?;
    let _ = field_money(map, "availableBalanceLyd", false, false)?;
    let _ = field_money(map, "deltaLyd", false, true)?;
    let _ = field_money(map, "dailyLimitLyd", false, false)?;
    let _ = field_money(map, "dailySpentLyd", false, false)?;
    let _ = field_enum(
        map,
        "status",
        false,
        &["ACTIVE", "FROZEN", "EXPIRED", "BLOCKED"],
    )?;
    let _ = field_static_otp(map, "staticOtp")?;
    let _ = field_nullable_string(map, "presetFault", 64)?;
    let _ = field_enum(
        map,
        "quickPreset",
        false,
        &[
            "SET_ZERO",
            "SET_LINK_AMOUNT",
            "TOP_UP_5000",
            "RESET_DAILY_SPENT",
        ],
    )?;
    let _ = field_string(map, "linkAmountLyd", false, 0, 1024)?;
    let _ = field_nullable_string(map, "notes", 255)?;
    let _ = field_string(map, "reason", false, 0, 255)?;
    let _ = field_string(map, "railCode", false, 0, 1024)?;
    let _ = field_string(map, "gatewayCode", false, 0, 1024)?;
    let _ = field_string(map, "identifier", false, 0, 1024)?;
    let _ = field_string(map, "holderName", false, 0, 1024)?;
    let _ = field_string(map, "secretPin", false, 0, 1024)?;
    let _ = field_nullable_string(map, "expiry", 16)?;
    let _ = field_enum(
        map,
        "instrumentType",
        false,
        &["MOBILE_WALLET", "BANK_ACCOUNT", "CARD", "VOUCHER"],
    )?;
    Ok(())
}

/// The present keys of the parsed patch, in the TS spread order.
fn account_patch_body(map: &Map<String, Value>) -> Value {
    let mut forward = Map::new();
    for key in [
        "merchantId",
        "railCode",
        "gatewayCode",
        "instrumentType",
        "identifier",
        "holderName",
        "secretPin",
        "expiry",
        "availableBalanceLyd",
        "deltaLyd",
        "dailyLimitLyd",
        "dailySpentLyd",
        "status",
        "staticOtp",
        "presetFault",
        "quickPreset",
        "linkAmountLyd",
        "notes",
        "reason",
    ] {
        if let Some(value) = map.get(key) {
            forward.insert(key.to_owned(), value.clone());
        }
    }
    Value::Object(forward)
}

/// `PATCH /internal/sandbox/fake-rails/accounts/:accountId/balance`.
pub fn fake_account_balance<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match fake_account_balance_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

/// The TS balance-mode → patch mapping.
fn fake_account_balance_patch(
    mode: &str,
    amount: Option<Decimal>,
    reason: Option<String>,
) -> Map<String, Value> {
    let mut patch = Map::new();
    if let Some(amount) = amount {
        let text = money_text(amount);
        if mode == "SET_EXACT" {
            patch.insert("availableBalanceLyd".to_owned(), Value::String(text));
        } else {
            let delta = if mode == "DEBIT" {
                format!("-{text}")
            } else {
                text
            };
            patch.insert("deltaLyd".to_owned(), Value::String(delta));
        }
    }
    if let Some(reason) = reason {
        patch.insert("reason".to_owned(), Value::String(reason));
    }
    patch
}

async fn fake_account_balance_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(
        &body,
        &["mode", "amountLyd", "amount_minor", "reason"],
        false,
    )?;
    let merchant_id = merchant_scope_for_accounts(&principal, request, None, false)?;
    let mode = field_enum(&map, "mode", false, &["CREDIT", "DEBIT", "SET_EXACT"])?
        .unwrap_or_else(|| "SET_EXACT".to_owned());
    let amount_lyd = field_money(&map, "amountLyd", false, false)?;
    let amount_minor = field_int(&map, "amount_minor")?;
    let reason = field_string(&map, "reason", false, 0, 255)?;
    let amount = amount_lyd.or_else(|| {
        amount_minor.map(|minor| decimal_from_micros(i128::from(minor).saturating_mul(10)))
    });
    let account_id = path_segment(request, 5);
    assert_merchant_account(&account_id, merchant_id.as_deref()).await?;
    let patch = fake_account_balance_patch(&mode, amount, reason);
    let payload = FakeRailsWriteClient::from_env()
        .patch(
            &format!("/accounts/{}", encode_component(&account_id)),
            &Value::Object(patch),
        )
        .await?;
    Ok(json_ok(
        &json!({ "account": payload.get("account").cloned().unwrap_or(Value::Null) }),
    ))
}

/// `PATCH /internal/sandbox/fake-rails/accounts/:accountId/state`.
pub fn fake_account_state<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match fake_account_state_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn fake_account_state_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(
        &body,
        &[
            "status",
            "staticOtp",
            "static_otp",
            "dailyLimitLyd",
            "daily_limit_minor",
        ],
        false,
    )?;
    let merchant_id = merchant_scope_for_accounts(&principal, request, None, false)?;
    let status = field_enum(
        &map,
        "status",
        false,
        &["ACTIVE", "FROZEN", "EXPIRED", "BLOCKED"],
    )?;
    let static_otp = match field_static_otp(&map, "staticOtp")? {
        Some(Some(value)) => Some(Some(value)),
        _ => field_static_otp(&map, "static_otp")?,
    };
    let daily_limit_lyd = field_money(&map, "dailyLimitLyd", false, false)?;
    let daily_limit_minor = field_int(&map, "daily_limit_minor")?;
    let daily_limit = daily_limit_lyd.or_else(|| {
        daily_limit_minor.map(|minor| decimal_from_micros(i128::from(minor).saturating_mul(10)))
    });
    let mut patch = Map::new();
    if let Some(status) = status {
        patch.insert("status".to_owned(), Value::String(status));
    }
    if let Some(static_otp) = static_otp {
        patch.insert(
            "staticOtp".to_owned(),
            static_otp.map(Value::String).unwrap_or(Value::Null),
        );
    }
    if let Some(limit) = daily_limit {
        patch.insert("dailyLimitLyd".to_owned(), Value::String(money_text(limit)));
    }
    let account_id = path_segment(request, 5);
    assert_merchant_account(&account_id, merchant_id.as_deref()).await?;
    let payload = FakeRailsWriteClient::from_env()
        .patch(
            &format!("/accounts/{}", encode_component(&account_id)),
            &Value::Object(patch),
        )
        .await?;
    Ok(json_ok(
        &json!({ "account": payload.get("account").cloned().unwrap_or(Value::Null) }),
    ))
}

/// `POST /internal/sandbox/fake-rails/accounts/reset`.
pub fn reset_fake_accounts<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match reset_fake_accounts_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn reset_fake_accounts_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = merchant_scope_for_accounts(&principal, request, None, false)?;
    if merchant_id.is_none() {
        require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    }
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["checklist"], true)?;
    let checklist = filtered_checklist(&map, "checklist", &ACCOUNTS_RESET_CHECKLIST)?;
    let result = FakeRailsWriteClient::from_env()
        .post(
            "/accounts/reset",
            &json!({ "merchantId": merchant_id.clone() }),
        )
        .await?;
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    sync_audit(
        &mut tx,
        "FAKE_RAILS_ACCOUNTS_RESET",
        merchant_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
        principal
            .user_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
        actor_role(&principal),
        json!({ "checklist": checklist }),
    )
    .await?;
    tx.commit().await.map_err(database)?;
    Ok(json_ok(&result))
}

/// `POST /internal/sandbox/fake-rails/clearing/generate-statement`.
pub fn generate_clearing_statement<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match generate_clearing_statement_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn generate_clearing_statement_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(
        &body,
        &[
            "from",
            "to",
            "gatewayCode",
            "merchantId",
            "includeSettled",
            "includeIncluded",
        ],
        true,
    )?;
    let from = field_string(&map, "from", false, 0, 1024)?;
    let to = field_string(&map, "to", false, 0, 1024)?;
    let gateway_code = field_string(&map, "gatewayCode", false, 0, 1024)?;
    let body_merchant = field_uuid(&map, "merchantId", false)?.map(|value| value.to_string());
    let include_settled = field_bool(&map, "includeSettled", false)?;
    let include_included = field_bool(&map, "includeIncluded", false)?;
    let merchant_id = principal.merchant_id.clone().or(body_merchant);
    let mut forward = Map::new();
    if let Some(value) = from {
        forward.insert("from".to_owned(), Value::String(value));
    }
    if let Some(value) = to {
        forward.insert("to".to_owned(), Value::String(value));
    }
    if let Some(value) = gateway_code {
        forward.insert("gatewayCode".to_owned(), Value::String(value));
    }
    if let Some(value) = merchant_id {
        forward.insert("merchantId".to_owned(), Value::String(value));
    }
    if let Some(value) = include_settled {
        forward.insert("includeSettled".to_owned(), Value::Bool(value));
    }
    if let Some(value) = include_included {
        forward.insert("includeIncluded".to_owned(), Value::Bool(value));
    }
    let payload = FakeRailsWriteClient::from_env()
        .post("/clearing/generate-statement", &Value::Object(forward))
        .await?;
    Ok(json_ok(&payload))
}

/// `POST /internal/sandbox/fake-rails/clearing/settle`.
pub fn settle_clearing<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match settle_clearing_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn settle_clearing_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["gatewayCode"], true)?;
    let gateway_code = field_string(&map, "gatewayCode", false, 0, 64)?;
    let forward = gateway_code
        .map(|value| json!({ "gatewayCode": value }))
        .unwrap_or_else(|| json!({}));
    let payload = FakeRailsWriteClient::from_env()
        .post("/clearing/settle", &forward)
        .await?;
    Ok(json_ok(&payload))
}

// ---------------------------------------------------------------------------------------------
// Fake Rails staff control center
// ---------------------------------------------------------------------------------------------

/// `PUT /internal/sandbox/admin/fake-rails/scenarios/:railCode`.
pub fn update_scenario<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match update_scenario_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

/// Split a scenario body into the patch the emulator receives and the filtered checklist.
fn scenario_patch_parts(body: &Value) -> (Value, Vec<String>) {
    let map = body.as_object().cloned().unwrap_or_default();
    let checklist = map
        .get("checklist")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|entry| SCENARIO_CHECKLIST.contains(entry))
                .take(10)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut patch = map;
    patch.remove("checklist");
    (Value::Object(patch), checklist)
}

async fn update_scenario_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let (patch, checklist) = scenario_patch_parts(&body);
    let rail_code = path_segment(request, 6);
    let payload = FakeRailsWriteClient::from_env()
        .put(
            &format!("/scenarios/{}", encode_component(&rail_code)),
            &patch,
        )
        .await?;
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    sync_audit(
        &mut tx,
        "FAKE_RAILS_SCENARIO_UPDATED",
        None,
        principal
            .user_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
        "ADMIN",
        json!({ "railCode": rail_code, "checklist": checklist }),
    )
    .await?;
    tx.commit().await.map_err(database)?;
    Ok(json_ok(&json!({
        "scenario": payload.get("scenario").cloned().unwrap_or(Value::Null),
    })))
}

/// `applyScenarioPreset` path mapping: `/scenarios/preset/<rail>/<preset>`.
fn scenario_preset_path(rail_code: &str, preset: &str) -> String {
    format!(
        "/scenarios/preset/{}/{}",
        encode_component(rail_code),
        encode_component(preset)
    )
}

/// `applyGlobalScenarioPreset` path mapping: `/scenarios/global/<preset>`.
fn scenario_global_preset_path(preset: &str) -> String {
    format!("/scenarios/global/{}", encode_component(preset))
}

/// `POST /internal/sandbox/admin/fake-rails/scenarios/preset/:railCode/:preset`.
pub fn scenario_preset<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match scenario_preset_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn scenario_preset_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let _ = json_body(payload, JSON_LIMIT).await?;
    let rail_code = path_segment(request, 7);
    let preset = path_segment(request, 8);
    let payload = FakeRailsWriteClient::from_env()
        .post(&scenario_preset_path(&rail_code, &preset), &json!({}))
        .await?;
    Ok(json_ok(&json!({
        "scenario": payload.get("scenario").cloned().unwrap_or(Value::Null),
    })))
}

/// `POST /internal/sandbox/admin/fake-rails/scenarios/global/:preset`.
pub fn scenario_global_preset<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match scenario_global_preset_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn scenario_global_preset_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let _ = json_body(payload, JSON_LIMIT).await?;
    let preset = path_segment(request, 7);
    let payload = FakeRailsWriteClient::from_env()
        .post(&scenario_global_preset_path(&preset), &json!({}))
        .await?;
    Ok(json_ok(&json!({
        "scenarios": payload.get("scenarios").cloned().unwrap_or_else(|| json!([])),
    })))
}

/// `POST /internal/sandbox/admin/fake-rails/scenarios/reset`.
pub fn scenario_reset<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match scenario_reset_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn scenario_reset_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let _ = json_body(payload, JSON_LIMIT).await?;
    let payload = FakeRailsWriteClient::from_env()
        .post("/scenarios/reset", &json!({}))
        .await?;
    Ok(json_ok(&json!({
        "scenarios": payload.get("scenarios").cloned().unwrap_or_else(|| json!([])),
    })))
}

/// `POST /internal/sandbox/admin/fake-rails/transactions/:transactionId/action`.
pub fn transaction_action<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match transaction_action_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn transaction_action_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(
        &body,
        &["action", "phase", "failureMode", "checklist"],
        true,
    )?;
    let action = field_enum(
        &map,
        "action",
        true,
        &[
            "APPROVE",
            "REJECT",
            "APPROVE_MISMATCH",
            "APPROVE_LATE",
            "FORCE_OUTCOME",
            "CANCEL",
        ],
    )?
    .unwrap_or_else(|| "APPROVE".to_owned());
    let phase = field_string(&map, "phase", false, 0, 32)?.filter(|value| !value.is_empty());
    let failure_mode =
        field_string(&map, "failureMode", false, 0, 80)?.filter(|value| !value.is_empty());
    let checklist = filtered_checklist(&map, "checklist", &TRANSACTION_ACTION_CHECKLIST)?;
    let mut forward = Map::new();
    forward.insert("action".to_owned(), Value::String(action.clone()));
    if let Some(value) = phase {
        forward.insert("phase".to_owned(), Value::String(value));
    }
    if let Some(value) = failure_mode {
        forward.insert("failureMode".to_owned(), Value::String(value));
    }
    let transaction_id = path_segment(request, 6);
    let payload = FakeRailsWriteClient::from_env()
        .post(
            &format!("/transactions/{}/action", encode_component(&transaction_id)),
            &Value::Object(forward),
        )
        .await?;
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    sync_audit(
        &mut tx,
        "FAKE_RAILS_TRANSACTION_ACTION",
        None,
        principal
            .user_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
        "ADMIN",
        json!({
            "transactionId": transaction_id,
            "action": action,
            "checklist": checklist,
        }),
    )
    .await?;
    tx.commit().await.map_err(database)?;
    Ok(json_ok(&payload))
}

/// `POST /internal/sandbox/admin/fake-rails/webhooks/:transactionId/fire`.
pub fn webhook_fire<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match webhook_fire_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn webhook_fire_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let body = if body.is_null() { json!({}) } else { body };
    let transaction_id = path_segment(request, 6);
    let payload = FakeRailsWriteClient::from_env()
        .post(
            &format!("/webhooks/{}/fire", encode_component(&transaction_id)),
            &body,
        )
        .await?;
    Ok(json_ok(&payload))
}

/// `POST /internal/sandbox/admin/fake-rails/webhooks/deliveries/:deliveryId/replay`.
pub fn webhook_replay<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match webhook_replay_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn webhook_replay_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let _ = json_body(payload, JSON_LIMIT).await?;
    let delivery_id = path_segment(request, 7);
    let tamper = query_scalar(request, "tamper").as_deref() == Some("true");
    let payload = FakeRailsWriteClient::from_env()
        .post(
            &format!(
                "/webhooks/{}/replay?tamper={}",
                encode_component(&delivery_id),
                if tamper { "true" } else { "false" }
            ),
            &json!({}),
        )
        .await?;
    Ok(json_ok(&payload))
}

/// `POST /internal/sandbox/admin/fake-rails/webhooks/deliveries/:deliveryId/send-now`.
pub fn webhook_send_now<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match webhook_send_now_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn webhook_send_now_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let _ = json_body(payload, JSON_LIMIT).await?;
    let delivery_id = path_segment(request, 7);
    let payload = FakeRailsWriteClient::from_env()
        .post(
            &format!("/webhooks/{}/send-now", encode_component(&delivery_id)),
            &json!({}),
        )
        .await?;
    Ok(json_ok(&payload))
}

/// `POST /internal/sandbox/admin/fake-rails/webhooks/:transactionId/dispute`.
pub fn webhook_dispute<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match webhook_dispute_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn webhook_dispute_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let _ = json_body(payload, JSON_LIMIT).await?;
    let transaction_id = path_segment(request, 6);
    let payload = FakeRailsWriteClient::from_env()
        .post(
            &format!("/webhooks/{}/dispute", encode_component(&transaction_id)),
            &json!({}),
        )
        .await?;
    Ok(json_ok(&payload))
}

/// `POST /internal/sandbox/admin/fake-rails/statements/generate`.
pub fn generate_tester_statement<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match generate_tester_statement_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn generate_tester_statement_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["gatewayCode", "from", "to", "anomalies"], true)?;
    let gateway_code = field_string(&map, "gatewayCode", true, 1, 64)?.unwrap_or_default();
    let from = field_string(&map, "from", false, 0, 1024)?;
    let to = field_string(&map, "to", false, 0, 1024)?;
    let anomalies = field_record(&map, "anomalies")?;
    let mut forward = Map::new();
    forward.insert("gatewayCode".to_owned(), Value::String(gateway_code));
    if let Some(value) = from {
        forward.insert("from".to_owned(), Value::String(value));
    }
    if let Some(value) = to {
        forward.insert("to".to_owned(), Value::String(value));
    }
    forward.insert("anomalies".to_owned(), anomalies);
    forward.insert("format".to_owned(), Value::String("json".to_owned()));
    let payload = FakeRailsWriteClient::from_env()
        .post("/statements/generate", &Value::Object(forward))
        .await?;
    Ok(json_ok(&payload))
}

// ---------------------------------------------------------------------------------------------
// Admin reset
// ---------------------------------------------------------------------------------------------

/// `POST /internal/sandbox/admin/reset`.
pub fn admin_reset<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match admin_reset_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn admin_reset_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    require_staff_for(principal_ref, request.method().as_str(), request.path())?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(&body, &["confirm", "checklist"], true)?;
    let confirm = field_string(&map, "confirm", false, 0, 64)?;
    if confirm.as_deref() != Some("RESET SANDBOX") {
        return Err(invalid_body(vec![json!({
            "path": ["confirm"],
            "code": "invalid_value",
            "message": "Invalid input: expected \"RESET SANDBOX\"",
            "values": ["RESET SANDBOX"],
        })]));
    }
    let checklist = filtered_checklist(&map, "checklist", &GLOBAL_RESET_CHECKLIST)?;
    let merchants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM merchants ORDER BY id ASC")
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
    let mut summaries: Vec<Value> = Vec::with_capacity(merchants.len());
    for merchant_id in &merchants {
        let mut tx = state.pools.main.begin().await.map_err(database)?;
        let summary = reset_merchant_sandbox(&mut tx, *merchant_id).await?;
        let cleanup = cleanup_sandbox_storage(state, &mut tx, Some(*merchant_id)).await?;
        tx.commit().await.map_err(database)?;
        let storage = cleanup.finish().await;
        let removed = match FakeRailsWriteClient::from_env()
            .post("/accounts/reset", &json!({ "merchantId": merchant_id }))
            .await
        {
            Ok(value) => value.get("removed").and_then(Value::as_i64).unwrap_or(0),
            Err(_) => 0,
        };
        summaries.push(json!({
            "merchantId": merchant_id,
            "attempts": summary.attempts,
            "applications": summary.applications,
            "links": summary.links,
            "disputes": summary.disputes,
            "storageObjectsPurged": storage.objects_purged,
            "storageLocksReleased": storage.locks_released,
            "storageBlobsTrashed": storage.blobs_trashed,
            "storageCleanupSkipped": storage.skipped,
            "fakeCustomerAccountsRemoved": removed,
        }));
    }
    let global_storage = {
        let mut tx = state.pools.main.begin().await.map_err(database)?;
        let cleanup = cleanup_sandbox_storage(state, &mut tx, None).await?;
        tx.commit().await.map_err(database)?;
        cleanup.finish().await
    };
    let fake_reset = match FakeRailsWriteClient::from_env()
        .post("/accounts/reset", &json!({ "merchantId": Value::Null }))
        .await
    {
        Ok(value) => value,
        Err(error) => json!({ "error": error.message }),
    };
    sync_audit_pool(
        &state.pools.main,
        "GLOBAL_RESET",
        None,
        principal
            .user_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
        "ADMIN",
        json!({
            "merchants": summaries.len(),
            "checklist": checklist,
            "storageObjectsPurged": global_storage.objects_purged,
            "storageLocksReleased": global_storage.locks_released,
            "storageBlobsTrashed": global_storage.blobs_trashed,
            "storageCleanupSkipped": global_storage.skipped,
        }),
    )
    .await?;
    Ok(json_ok(&json!({
        "ok": true,
        "merchants": summaries,
        "storageObjectsPurged": global_storage.objects_purged,
        "storageLocksReleased": global_storage.locks_released,
        "storageBlobsTrashed": global_storage.blobs_trashed,
        "storageCleanupSkipped": global_storage.skipped,
        "fakeRails": fake_reset,
    })))
}

// ---------------------------------------------------------------------------------------------
// Reconciliation import (`StatementIngestor` subset)
// ---------------------------------------------------------------------------------------------

/// `z.string().uuid()`.
fn field_uuid(
    map: &Map<String, Value>,
    key: &str,
    required: bool,
) -> Result<Option<Uuid>, ApiError> {
    let Some(value) = field_value(map, key) else {
        if required {
            return Err(required_issue(key, "string"));
        }
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(invalid_body(vec![issue(
            key,
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                js_type(value)
            ),
        )]));
    };
    Uuid::parse_str(text)
        .map(Some)
        .map_err(|_| invalid_body(vec![issue(key, "invalid_format", "Invalid UUID")]))
}

/// Parse a timestamp on a Fake Rails statement row (`statementWindow`).
fn statement_datetime(raw: &str) -> Option<NaiveDateTime> {
    let trimmed = raw.trim();
    if let Ok(value) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(value.naive_utc());
    }
    for format in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d",
    ] {
        if let Ok(value) = NaiveDateTime::parse_from_str(trimmed, format) {
            return Some(value);
        }
        if let Ok(date) = chrono::NaiveDate::parse_from_str(trimmed, format) {
            return Some(date.and_time(chrono::NaiveTime::MIN));
        }
    }
    None
}

fn recon_object_keyring() -> Result<KekKeyring, ApiError> {
    let spec = std::env::var("OBJECT_STORAGE_KEK_KEYRING").unwrap_or_default();
    let active = std::env::var("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .ok()
        .and_then(|value| value.parse::<u32>().ok());
    KekKeyring::parse(&spec, active).map_err(|error| {
        tracing::error!(error = %error, "reconciliation object-storage keyring is invalid");
        ApiError::new(
            503,
            "STORAGE_OBJECT_UNAVAILABLE",
            "The storage vault is unavailable",
        )
    })
}

fn recon_storage_error(context: &str, error: impl std::fmt::Display) -> ApiError {
    tracing::error!(error = %error, "reconciliation statement storage failed: {context}");
    ApiError::new(
        503,
        "STORAGE_OBJECT_UNAVAILABLE",
        "The storage vault is unavailable",
    )
}

fn recon_object_store_plane(state: &AppState) -> pg_objstore::ExecutionPlane {
    match state.config.execution_plane {
        ExecutionPlane::Sandbox => pg_objstore::ExecutionPlane::Sandbox,
        ExecutionPlane::Live => pg_objstore::ExecutionPlane::Live,
    }
}

async fn open_recon_object_store(state: &AppState) -> Result<Arc<dyn BlobStore>, ApiError> {
    let settings = crate::routes::object_store::BlobStoreSettings::from_process_env();
    let store =
        crate::routes::object_store::open_with_plane(&settings, recon_object_store_plane(state))
            .await
            .map_err(|error| recon_storage_error("open", error))?;
    Ok(store.into_arc())
}

/// A staged encrypted statement file (`RECON_STATEMENTS` namespace) plus the vault/keyring used to
/// decrypt it for the shared reconciliation worker.
struct StagedReconStatement {
    object_id: Uuid,
    storage_key: String,
    bucket: BucketTier,
    store: Arc<dyn BlobStore>,
    keyring: Arc<KekKeyring>,
}

/// Seal and stage the generated clearing CSV in the shared object vault as the merchant actor.
/// The `storage_objects` row is created STAGING and only bound/promoted with the run in the same
/// transaction; on any failure the blob is moved to trash and never left ACTIVE without a run.
async fn stage_recon_statement(
    state: &AppState,
    merchant_id: Uuid,
    actor_id: &str,
    data: &[u8],
    file_name: &str,
) -> Result<StagedReconStatement, ApiError> {
    if data.is_empty() {
        return Err(ApiError::new(
            400,
            "STORAGE_EMPTY_PAYLOAD",
            "Cannot stage an empty 0-byte file",
        ));
    }
    let namespace = StorageNamespace::ReconStatements;
    let policy = namespace.policy();
    if u64::try_from(data.len()).unwrap_or(u64::MAX) > policy.max_byte_size {
        return Err(ApiError::new(
            413,
            "STORAGE_SIZE_EXCEEDED",
            format!(
                "Payload size {} exceeds max allowed {} for namespace {}",
                data.len(),
                policy.max_byte_size,
                namespace.as_str()
            ),
        ));
    }
    let keyring = Arc::new(recon_object_keyring()?);
    let object_id = pg_types::new_v7();
    let now = Utc::now();
    let storage_key = build_storage_key(namespace, Some(merchant_id), object_id, now);
    let (ciphertext, crypto) = seal_pgos1(object_id, data, &keyring, None)
        .map_err(|error| recon_storage_error("seal", error))?;
    let store = open_recon_object_store(state).await?;
    store
        .put(policy.default_bucket, &storage_key, &ciphertext)
        .await
        .map_err(|error| recon_storage_error("put", error))?;

    let original_filename: Option<String> = Some(file_name)
        .map(|name| name.chars().take(255).collect::<String>())
        .filter(|name| !name.is_empty());
    let staging_expires_at = now + Duration::minutes(60);
    let inserted = sqlx::query(
        "INSERT INTO storage_objects
            (id, bucket, namespace, storage_key, status, sha256_hex, byte_size, chunk_size_bytes,
             chunk_count, detected_mime_type, original_filename, kek_key_version, wrapped_dek,
             dek_nonce, stream_nonce_prefix, owner_merchant_id, uploaded_by_actor_type,
             uploaded_by_actor_id, required_authority, confidentiality_tier, av_scan_status,
             metadata, staging_expires_at, created_at, updated_at)
         VALUES ($1, $2::\"StorageBucketTier\", $3::\"StorageNamespace\", $4,
                 'STAGING'::\"StorageObjectStatus\", $5, $6, $7, $8, 'text/csv', $9, $10,
                 decode($11, 'base64'), decode($12, 'base64'), decode($13, 'base64'), $14::uuid,
                 'MERCHANT', $15, $16, 'CONFIDENTIAL', 'NOT_REQUIRED'::\"StorageAvScanStatus\",
                 $17::jsonb, $18, $18, $18)",
    )
    .bind(object_id)
    .bind(policy.default_bucket.as_str())
    .bind(namespace.as_str())
    .bind(storage_key.as_str())
    .bind(crypto.plaintext_sha256.as_str())
    .bind(i64::try_from(crypto.plaintext_size).unwrap_or(i64::MAX))
    .bind(i32::try_from(crypto.chunk_size).unwrap_or_default())
    .bind(i32::try_from(crypto.chunk_count).unwrap_or_default())
    .bind(original_filename.as_deref())
    .bind(i32::try_from(crypto.kek_version).unwrap_or(1))
    .bind(crypto.wrapped_dek.as_str())
    .bind(crypto.dek_nonce.as_str())
    .bind(crypto.stream_prefix.as_str())
    .bind(merchant_id)
    .bind(actor_id)
    .bind(policy.required_authority)
    .bind(json!({ "source": "FAKE_RAILS_CLEARING", "merchantId": merchant_id }))
    .bind(staging_expires_at)
    .execute(&state.pools.main)
    .await;
    if let Err(error) = inserted {
        let day = now.format("%Y-%m-%d").to_string();
        let _ = store
            .move_to_trash(policy.default_bucket, &storage_key, Some(&day))
            .await;
        return Err(database(error));
    }
    Ok(StagedReconStatement {
        object_id,
        storage_key,
        bucket: policy.default_bucket,
        store,
        keyring,
    })
}

/// Remove a staged statement that never became a run (idempotent duplicate or failed bind).
async fn discard_staged_recon_statement(state: &AppState, staged: &StagedReconStatement) {
    let day = Utc::now().format("%Y-%m-%d").to_string();
    let moved = staged
        .store
        .move_to_trash(staged.bucket, &staged.storage_key, Some(&day))
        .await
        .is_ok();
    let _ = sqlx::query(
        "UPDATE storage_objects
            SET status = CASE WHEN $2 THEN 'PURGED'::\"StorageObjectStatus\" ELSE status END,
                purged_at = CASE WHEN $2 THEN now() ELSE purged_at END,
                gc_claim_token = NULL, gc_claimed_at = NULL,
                gc_eligible_at = CASE WHEN $2 THEN gc_eligible_at ELSE now() END,
                updated_at = now()
          WHERE id = $1 AND status NOT IN ('ACTIVE'::\"StorageObjectStatus\", 'PURGED'::\"StorageObjectStatus\")",
    )
    .bind(staged.object_id)
    .bind(moved)
    .execute(&state.pools.main)
    .await;
}

/// Bind the `RECON_RUN` holder lock and promote the staged object ACTIVE inside the run
/// transaction.
async fn bind_recon_statement_object(
    connection: &mut PgConnection,
    object_id: Uuid,
    run_id: Uuid,
    actor_id: &str,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let row = sqlx::query(
        "SELECT status::text AS status, gc_claim_token
           FROM storage_objects WHERE id = $1 FOR UPDATE",
    )
    .bind(object_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?
    .ok_or_else(|| {
        ApiError::new(
            503,
            "STORAGE_OBJECT_UNAVAILABLE",
            "The staged reconciliation statement is missing",
        )
    })?;
    let status: String = row.try_get("status").map_err(database)?;
    let gc_claim: Option<Uuid> = row.try_get("gc_claim_token").map_err(database)?;
    if status == "PURGED" || status == "QUARANTINE_REJECTED" || gc_claim.is_some() {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_GC_IN_PROGRESS",
            "The staged reconciliation statement is no longer available",
        ));
    }
    let policy = StorageNamespace::ReconStatements.policy();
    let retain_until = now + Duration::days(policy.default_retention_days);
    sqlx::query(
        "INSERT INTO storage_object_locks
            (object_id, holder_type, holder_id, acquired_by_actor_id, acquired_reason)
         VALUES ($1::uuid, 'RECON_RUN', $2, $3, 'RECON_STATEMENT_INGEST')
         ON CONFLICT (object_id, holder_type, holder_id) DO UPDATE SET
            released_at = NULL, released_by_actor_id = NULL, release_reason = NULL,
            acquired_by_actor_id = EXCLUDED.acquired_by_actor_id,
            acquired_reason = EXCLUDED.acquired_reason, acquired_at = now()",
    )
    .bind(object_id)
    .bind(run_id.to_string())
    .bind(actor_id)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    let updated = sqlx::query(
        "UPDATE storage_objects
            SET status = 'ACTIVE'::\"StorageObjectStatus\",
                activated_at = COALESCE(activated_at, $2),
                retain_until = GREATEST(COALESCE(retain_until, $3), $3),
                gc_eligible_at = NULL, updated_at = now()
          WHERE id = $1 AND status IN ('STAGING'::\"StorageObjectStatus\", 'ACTIVE'::\"StorageObjectStatus\")
            AND gc_claim_token IS NULL
            AND EXISTS (SELECT 1 FROM storage_object_locks l
                         WHERE l.object_id = storage_objects.id AND l.released_at IS NULL)",
    )
    .bind(object_id)
    .bind(now)
    .bind(retain_until)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    if updated.rows_affected() != 1 {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_HOLDER_REQUIRED",
            "The staged reconciliation statement could not be activated",
        ));
    }
    Ok(())
}

async fn find_or_create_statement_source(
    connection: &mut PgConnection,
    gateway_id: Uuid,
    env: &str,
    currency: &str,
    parser_config: &Value,
) -> Result<Uuid, ApiError> {
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM statement_sources
          WHERE gateway_id = $1 AND type = 'UPLOAD'::\"StatementSourceType\"
            AND env = $2 AND trim(currency) = $3
          ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(gateway_id)
    .bind(env)
    .bind(currency)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO statement_sources
           (id, created_at, updated_at, gateway_id, type, parser_config, settlement_lag_days,
            currency, env)
         VALUES ($1, now(), now(), $2, 'UPLOAD'::\"StatementSourceType\", $3::jsonb, 0, $4, $5)",
    )
    .bind(id)
    .bind(gateway_id)
    .bind(parser_config)
    .bind(currency)
    .bind(env)
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    Ok(id)
}

/// The generated Fake Rails clearing statement must target exactly one gateway and one currency,
/// because the shared worker's match scope is the source's gateway/environment/currency.
fn statement_scope(
    requested_gateway: Option<&str>,
    rows: &[Value],
) -> Result<(Option<String>, String), ApiError> {
    let mut gateways: BTreeSet<String> = BTreeSet::new();
    let mut currencies: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        if let Some(code) = row
            .get("gatewayCode")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            gateways.insert(code.to_owned());
        }
        if let Some(currency) = row
            .get("currency")
            .and_then(Value::as_str)
            .map(|value| value.trim().to_ascii_uppercase())
            .filter(|value| !value.is_empty())
        {
            currencies.insert(currency);
        }
    }
    if currencies.len() > 1 {
        return Err(ApiError::new(
            409,
            "STATEMENT_CURRENCY_AMBIGUOUS",
            "The Fake Rails statement contains more than one currency",
        ));
    }
    if gateways.len() > 1 {
        return Err(ApiError::new(
            409,
            "STATEMENT_GATEWAY_AMBIGUOUS",
            "The Fake Rails statement contains more than one gateway",
        ));
    }
    if let (Some(requested), Some(row_gateway)) = (requested_gateway, gateways.first()) {
        if !requested.eq_ignore_ascii_case(row_gateway) {
            return Err(ApiError::new(
                409,
                "STATEMENT_GATEWAY_MISMATCH",
                "The Fake Rails statement belongs to a different gateway than requested",
            ));
        }
    }
    let gateway = requested_gateway
        .map(str::to_owned)
        .or_else(|| gateways.into_iter().next());
    let currency = currencies
        .into_iter()
        .next()
        .unwrap_or_else(|| "LYD".to_owned());
    Ok((gateway, currency))
}

fn worker_error_to_api(error: pg_workers::runtime::WorkerError) -> ApiError {
    let message = error.to_string();
    let code = if message.starts_with("STATEMENT_PARSE_FAILED") {
        (400, "STATEMENT_PARSE_FAILED")
    } else if message.starts_with("STATEMENT_SOURCE_NOT_FOUND") {
        (404, "STATEMENT_SOURCE_NOT_FOUND")
    } else if message.starts_with("RECONCILIATION_FILE_MISSING") {
        (409, "RECONCILIATION_FILE_MISSING")
    } else if message.starts_with("STORAGE_OBJECT")
        || message.starts_with("OBJECT_STORAGE_UNAVAILABLE")
    {
        (503, "STORAGE_OBJECT_UNAVAILABLE")
    } else {
        (500, "RECONCILIATION_IMPORT_FAILED")
    };
    tracing::warn!(error = %message, "sandbox clearing import worker failed");
    ApiError::new(code.0, code.1, message)
}

/// Run the shared `ReconciliationJobHandler` synchronously for a queued run. The handler owns
/// matching, ambiguity cases, settlement sweeps, fee-variance postings and follow-up cases; the
/// route only records the job outcome. A failure leaves the job QUEUED for the background worker
/// and returns the error without marking the Fake Rails statement included.
async fn run_reconciliation_job_now(
    state: &AppState,
    job: &BackgroundJobRow,
    store: Option<Arc<dyn BlobStore>>,
    keyring: Option<Arc<KekKeyring>>,
) -> Result<(), ApiError> {
    let pool = state.pools.main.clone();
    let mut config = ReconciliationHandlerConfig::new(pool.clone());
    config.follow_up = true;
    config.fee_variance_poster =
        Arc::new(crate::worker_ports::scenario_poster::LedgerScenarioPoster::new());
    if let (Some(store), Some(keyring)) = (store, keyring) {
        let content = Arc::new(
            crate::worker_ports::kyb::ObjectStorageKybContentSource::new(pool, store, keyring),
        );
        config.object_reader = Some(Arc::new(
            crate::worker_ports::production::VaultObjectReader::new(content),
        ));
    }
    let handler = ReconciliationJobHandler::new(config);
    match handler.handle(job).await {
        Ok(()) => {
            let _ = sqlx::query(
                "UPDATE background_jobs
                    SET state = 'SUCCEEDED', completed_at = now(), locked_at = NULL,
                        updated_at = now()
                  WHERE id = $1 AND state IN ('QUEUED', 'RUNNING')",
            )
            .bind(job.id)
            .execute(&state.pools.main)
            .await;
            Ok(())
        }
        Err(error) => {
            let message = error.to_string();
            let _ = sqlx::query(
                "UPDATE background_jobs
                    SET last_error = $2, updated_at = now()
                  WHERE id = $1 AND state = 'QUEUED'",
            )
            .bind(job.id)
            .bind(message.chars().take(2000).collect::<String>())
            .execute(&state.pools.main)
            .await;
            Err(worker_error_to_api(error))
        }
    }
}

/// The committed run result shaped like the TypeScript `IngestResult`, limited to references the
/// importing merchant may see. The worker's unmatched-local scan is gateway/environment/currency
/// scoped; `MISSING_LOCALLY` rows for other merchants of the same gateway are excluded here so a
/// Sandbox merchant response never leaks another merchant's attempt references.
async fn merchant_scoped_run_result(
    state: &AppState,
    run_id: Uuid,
    merchant_id: Uuid,
    file_hash: &str,
    idempotent: bool,
    fallback_total_rows: usize,
) -> Result<Value, ApiError> {
    let stats: Option<Value> =
        sqlx::query_scalar("SELECT stats_json FROM reconciliation_runs WHERE id = $1")
            .bind(run_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database)?;
    let stats = stats.unwrap_or_else(|| json!({}));
    let rows = sqlx::query(
        "SELECT ri.id, ri.result::text AS result, ri.our_reference, ri.provider_reference
           FROM reconciliation_items ri
          WHERE ri.run_id = $1
            AND (
                ri.result::text <> 'MISSING_LOCALLY'
                OR EXISTS (
                    SELECT 1 FROM payment_attempts pa
                     WHERE pa.id = ri.attempt_id AND pa.merchant_id = $2
                )
            )
          ORDER BY ri.created_at ASC, ri.id ASC",
    )
    .bind(run_id)
    .bind(merchant_id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database)?;
    let mut items = Vec::with_capacity(rows.len());
    let mut visible_missing_locally = 0_i64;
    for row in rows {
        let result: String = row.try_get("result").map_err(database)?;
        if result == "MISSING_LOCALLY" {
            visible_missing_locally += 1;
        }
        items.push(json!({
            "id": row.try_get::<Uuid, _>("id").map_err(database)?,
            "result": result,
            "ourReference": row.try_get::<String, _>("our_reference").map_err(database)?,
            "providerReference": row.try_get::<String, _>("provider_reference").map_err(database)?,
        }));
    }
    let number = |key: &str| stats.get(key).and_then(Value::as_i64).unwrap_or(0);
    let total_rows = stats
        .get("totalRows")
        .and_then(Value::as_i64)
        .map(usize::try_from)
        .transpose()
        .ok()
        .flatten()
        .unwrap_or(fallback_total_rows);
    Ok(json!({
        "runId": run_id,
        "fileHash": file_hash,
        "idempotent": idempotent,
        "totalRows": total_rows,
        "matched": number("matched"),
        "amountMismatch": number("amountMismatch"),
        "missingAtGateway": number("missingAtGateway"),
        "missingLocally": visible_missing_locally,
        "duplicates": number("duplicates"),
        "feeVariances": number("feeVariances"),
        "ambiguous": number("ambiguous"),
        "items": items,
    }))
}

/// The first and last `createdAt` of the emulator's statement rows (`windowStart`/`windowEnd`).
fn statement_window(rows: &[Value]) -> (Option<NaiveDateTime>, Option<NaiveDateTime>) {
    let first = rows
        .first()
        .and_then(|row| row.get("createdAt"))
        .and_then(Value::as_str)
        .and_then(statement_datetime);
    let last = rows
        .last()
        .and_then(|row| row.get("createdAt"))
        .and_then(Value::as_str)
        .and_then(statement_datetime);
    (first, last)
}

/// `POST /internal/sandbox/merchant/reconciliation/import-fake-rails`.
pub fn import_fake_rails<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal_ref: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match import_fake_rails_inner(state, request, principal_ref, payload).await {
            Ok(response) => response,
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

async fn import_fake_rails_inner(
    state: &AppState,
    request: &HttpRequest,
    principal_ref: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = context(state, request, principal_ref)?;
    let merchant_id = resolve_merchant_id(&principal, request)?;
    let body = json_body(payload, JSON_LIMIT).await?;
    let map = strict_object(
        &body,
        &["gatewayCode", "includeSettled", "includeIncluded"],
        true,
    )?;
    let gateway_code = match field_string(&map, "gatewayCode", false, 0, 2048)? {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(invalid_body(vec![issue(
                    "gatewayCode",
                    "too_small",
                    "Too small: expected string to have >=1 characters",
                )]));
            }
            if trimmed.encode_utf16().count() > 80 {
                return Err(invalid_body(vec![issue(
                    "gatewayCode",
                    "too_big",
                    "Too big: expected string to have <=80 characters",
                )]));
            }
            Some(trimmed.to_owned())
        }
    };
    let include_settled = field_bool(&map, "includeSettled", false)?.unwrap_or(true);
    let include_included = field_bool(&map, "includeIncluded", false)?.unwrap_or(false);
    let mut forward = Map::new();
    if let Some(value) = gateway_code.clone() {
        forward.insert("gatewayCode".to_owned(), Value::String(value));
    }
    forward.insert(
        "merchantId".to_owned(),
        Value::String(merchant_id.to_string()),
    );
    forward.insert("includeSettled".to_owned(), Value::Bool(include_settled));
    forward.insert("includeIncluded".to_owned(), Value::Bool(include_included));
    let statement = FakeRailsWriteClient::from_env()
        .post("/clearing/generate-statement", &Value::Object(forward))
        .await?;
    let rows = statement
        .get("rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let csv = statement
        .get("csv")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let Some(csv) = csv.filter(|_| !rows.is_empty()) else {
        return Err(ApiError::new(
            409,
            "FAKE_RAILS_STATEMENT_EMPTY",
            "Fake Rails has no clearing entries for this merchant yet",
        ));
    };
    let (scoped_gateway, currency) = statement_scope(gateway_code.as_deref(), &rows)?;
    let gateway: Option<(Uuid, String)> = match scoped_gateway {
        Some(code) => {
            sqlx::query_as("SELECT id, code FROM gateways WHERE code = $1 ORDER BY id ASC LIMIT 1")
                .bind(code)
                .fetch_optional(&state.pools.main)
                .await
                .map_err(database)?
        }
        None => sqlx::query_as(
            "SELECT id, code FROM gateways WHERE status = 'LIVE'
              ORDER BY code ASC, id ASC LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database)?,
    };
    let Some((gateway_id, gateway_code)) = gateway else {
        return Err(ApiError::new(
            404,
            "GATEWAY_NOT_FOUND",
            "No sandbox gateway is available for reconciliation",
        ));
    };
    // The imported environment is the core execution plane: Sandbox statements only match
    // SANDBOX-plane attempts (`env` is part of the worker's gateway/env/currency MatchScope).
    let env = match state.config.execution_plane {
        ExecutionPlane::Sandbox => "SANDBOX",
        ExecutionPlane::Live => "LIVE",
    };
    let parser_config = json!({
        "format": "CSV",
        "headerRow": true,
        "delimiter": ",",
        "columnsMap": {
            "ourReference": "our_reference",
            "providerReference": "provider_reference",
            "amount": "amount_lyd",
            "fee": "fee_lyd",
            "currency": "currency",
            "occurredAt": "occurred_at",
            "type": "entry_type",
        },
    });
    let mut source_tx = state.pools.main.begin().await.map_err(database)?;
    let source_id =
        find_or_create_statement_source(&mut source_tx, gateway_id, env, &currency, &parser_config)
            .await?;
    source_tx.commit().await.map_err(database)?;

    let file_name = format!(
        "fake-rails-clearing-{}-{}.csv",
        gateway_code.to_ascii_lowercase(),
        Utc::now().format("%Y%m%dT%H%M%SZ")
    );
    let file_hash = pg_crypto::sha256_hex(csv.as_bytes());
    let existing: Option<(Uuid, Option<NaiveDateTime>)> = sqlx::query_as(
        "SELECT id, ingested_at FROM reconciliation_runs
          WHERE statement_source_id = $1 AND file_hash = $2 LIMIT 1",
    )
    .bind(source_id)
    .bind(&file_hash)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?;
    let (window_start, window_end) = statement_window(&rows);
    let now = Utc::now();
    let window_start = window_start.unwrap_or_else(|| now.naive_utc() - Duration::days(31));
    let window_end = window_end.unwrap_or_else(|| now.naive_utc());

    let mut staged: Option<StagedReconStatement> = None;
    let mut existing_run_id: Option<Uuid> = None;
    let mut was_ingested = false;
    if let Some((run_id, ingested_at)) = existing {
        existing_run_id = Some(run_id);
        was_ingested = ingested_at.is_some();
    }

    let (run_id, job_id) = if let Some(run_id) = existing_run_id {
        let job = ensure_recon_job(state, run_id, source_id, &file_hash).await?;
        (run_id, job)
    } else {
        let actor_id = principal
            .user_id
            .clone()
            .unwrap_or_else(|| merchant_id.to_string());
        let staged_object =
            stage_recon_statement(state, merchant_id, &actor_id, csv.as_bytes(), &file_name)
                .await?;
        let mut tx = state.pools.main.begin().await.map_err(database)?;
        let raced: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM reconciliation_runs
              WHERE statement_source_id = $1 AND file_hash = $2 LIMIT 1",
        )
        .bind(source_id)
        .bind(&file_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database)?;
        if let Some(run_id) = raced {
            tx.rollback().await.ok();
            discard_staged_recon_statement(state, &staged_object).await;
            let job = ensure_recon_job(state, run_id, source_id, &file_hash).await?;
            was_ingested = sqlx::query_scalar::<_, Option<NaiveDateTime>>(
                "SELECT ingested_at FROM reconciliation_runs WHERE id = $1",
            )
            .bind(run_id)
            .fetch_optional(&state.pools.main)
            .await
            .ok()
            .flatten()
            .flatten()
            .is_some();
            (run_id, job)
        } else {
            let run_id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO reconciliation_runs
                   (id, created_at, updated_at, statement_source_id, window_start, window_end,
                    file_hash, stats_json, file_name, storage_object_id, currency)
                 VALUES ($1, now(), now(), $2, $3, $4, $5, '{}'::jsonb, $6, $7, $8)",
            )
            .bind(run_id)
            .bind(source_id)
            .bind(window_start)
            .bind(window_end)
            .bind(&file_hash)
            .bind(&file_name)
            .bind(staged_object.object_id)
            .bind(&currency)
            .execute(&mut *tx)
            .await
            .map_err(database)?;
            if let Err(error) = bind_recon_statement_object(
                &mut tx,
                staged_object.object_id,
                run_id,
                &actor_id,
                now,
            )
            .await
            {
                tx.rollback().await.ok();
                discard_staged_recon_statement(state, &staged_object).await;
                return Err(error);
            }
            let job_id = insert_recon_job(&mut tx, run_id, source_id, &file_hash).await?;
            if let Err(error) = tx.commit().await {
                discard_staged_recon_statement(state, &staged_object).await;
                return Err(database(error));
            }
            staged = Some(staged_object);
            (run_id, job_id)
        }
    };

    let job = BackgroundJobRow {
        id: job_id,
        job_type: "RECONCILIATION_RUN".to_owned(),
        reference_type: "RECONCILIATION_RUN".to_owned(),
        reference_id: run_id.to_string(),
        payload_json: json!({ "runId": run_id, "statementSourceId": source_id }),
        attempts: 0,
        max_attempts: 5,
    };
    let (store, keyring) = match staged.as_ref() {
        Some(staged) => (Some(staged.store.clone()), Some(staged.keyring.clone())),
        None => {
            let keyring = recon_object_keyring().ok().map(Arc::new);
            let store = if keyring.is_some() {
                open_recon_object_store(state).await.ok()
            } else {
                None
            };
            (store, keyring)
        }
    };
    run_reconciliation_job_now(state, &job, store, keyring).await?;

    let result = merchant_scoped_run_result(
        state,
        run_id,
        merchant_id,
        &file_hash,
        was_ingested,
        rows.len(),
    )
    .await?;
    let entry_ids: Vec<Value> = rows
        .iter()
        .filter_map(|row| row.get("id").and_then(Value::as_str))
        .map(|value| Value::String(value.to_owned()))
        .collect();
    let marked = FakeRailsWriteClient::from_env()
        .post(
            "/clearing/mark-included",
            &json!({ "entryIds": entry_ids, "runId": run_id }),
        )
        .await?;
    let mut response = json!({
        "ok": true,
        "gatewayCode": gateway_code,
        "statementSourceId": source_id,
        "marked": marked,
    });
    if let (Some(target), Some(source)) = (response.as_object_mut(), result.as_object()) {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    Ok(json_response(StatusCode::CREATED, &response))
}

async fn insert_recon_job(
    connection: &mut PgConnection,
    run_id: Uuid,
    source_id: Uuid,
    _file_hash: &str,
) -> Result<Uuid, ApiError> {
    let live: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM background_jobs
          WHERE job_type::text = 'RECONCILIATION_RUN'
            AND reference_type = 'RECONCILIATION_RUN'
            AND reference_id = $1
            AND state::text IN ('QUEUED', 'RUNNING')
          ORDER BY created_at DESC LIMIT 1",
    )
    .bind(run_id.to_string())
    .fetch_optional(&mut *connection)
    .await
    .map_err(database)?;
    if let Some(job_id) = live {
        return Ok(job_id);
    }
    let job_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO background_jobs
            (id, created_at, updated_at, job_type, reference_type, reference_id, payload_json,
             state, attempts, max_attempts, available_at)
         VALUES ($1, now(), now(), 'RECONCILIATION_RUN'::\"BackgroundJobType\",
                 'RECONCILIATION_RUN', $2, $3::jsonb, 'QUEUED'::\"BackgroundJobState\",
                 0, 5, now())",
    )
    .bind(job_id)
    .bind(run_id.to_string())
    .bind(json!({ "runId": run_id, "statementSourceId": source_id }))
    .execute(&mut *connection)
    .await
    .map_err(database)?;
    Ok(job_id)
}

async fn ensure_recon_job(
    state: &AppState,
    run_id: Uuid,
    source_id: Uuid,
    file_hash: &str,
) -> Result<Uuid, ApiError> {
    let mut tx = state.pools.main.begin().await.map_err(database)?;
    let job = insert_recon_job(&mut tx, run_id, source_id, file_hash).await?;
    tx.commit().await.map_err(database)?;
    Ok(job)
}

// ---------------------------------------------------------------------------------------------
// Pure-helper tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(raw: &str) -> Decimal {
        parse_decimal(raw)
    }

    #[test]
    fn wallet_delta_and_guard_match_the_route() {
        assert_eq!(
            wallet_delta_micros(WalletMode::Credit, 125_0000, 10_0000),
            125_0000
        );
        assert_eq!(
            wallet_delta_micros(WalletMode::Debit, 25_0000, 100_0000),
            -25_0000
        );
        assert_eq!(
            wallet_delta_micros(WalletMode::SetExact, 500_0000, 125_0000),
            375_0000
        );
        assert!(wallet_balance_allows(100, -100));
        assert!(!wallet_balance_allows(100, -101));
    }

    #[test]
    fn wallet_status_maps_to_the_sync_audit_type() {
        assert_eq!(wallet_status_sync_type("FROZEN"), "WALLET_FROZEN");
        assert_eq!(wallet_status_sync_type("ACTIVE"), "WALLET_ACTIVATED");
    }

    #[test]
    fn refund_adjustment_id_is_stable_per_client_key_and_unique_without_one() {
        let merchant = Uuid::new_v4();
        let attempt = Uuid::new_v4();
        let first = refund_adjustment_id(merchant, attempt, Some("refund-key-0001"));
        assert_eq!(
            first,
            refund_adjustment_id(merchant, attempt, Some("refund-key-0001")),
            "a retry of the same client idempotency key must address the same durable intent"
        );
        assert_ne!(
            first,
            refund_adjustment_id(merchant, attempt, Some("refund-key-0002")),
            "distinct logical refund keys must have distinct identities"
        );
        assert_ne!(
            first,
            refund_adjustment_id(merchant, Uuid::new_v4(), Some("refund-key-0001"))
        );
        let random_one = refund_adjustment_id(merchant, attempt, None);
        let random_two = refund_adjustment_id(merchant, attempt, None);
        assert_ne!(random_one, random_two);
        let id = first.to_string();
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'5');
        assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    }

    #[test]
    fn fake_account_balance_modes_map_to_the_emulator_patch() {
        let set = fake_account_balance_patch("SET_EXACT", Some(dec("12.3400")), None);
        assert_eq!(set.get("availableBalanceLyd"), Some(&json!("12.3400")));
        let credit = fake_account_balance_patch("CREDIT", Some(dec("5.0000")), None);
        assert_eq!(credit.get("deltaLyd"), Some(&json!("5.0000")));
        let debit = fake_account_balance_patch("DEBIT", Some(dec("5.0000")), None);
        assert_eq!(debit.get("deltaLyd"), Some(&json!("-5.0000")));
        let none = fake_account_balance_patch("CREDIT", None, Some("why".to_owned()));
        assert!(!none.contains_key("deltaLyd"));
        assert_eq!(none.get("reason"), Some(&json!("why")));
    }

    #[test]
    fn scenario_patch_strips_and_filters_the_checklist() {
        let body = json!({
            "overallFailureChancePercent": 30,
            "checklist": [
                "SCENARIO_SCOPE_VERIFIED",
                "NOT_ALLOWED",
                "SANDBOX_ONLY_CONFIRMED",
                7
            ]
        });
        let (patch, checklist) = scenario_patch_parts(&body);
        assert!(patch.get("checklist").is_none());
        assert_eq!(patch.get("overallFailureChancePercent"), Some(&json!(30)));
        assert_eq!(
            checklist,
            vec![
                "SCENARIO_SCOPE_VERIFIED".to_owned(),
                "SANDBOX_ONLY_CONFIRMED".to_owned()
            ]
        );
        let (patch, checklist) = scenario_patch_parts(&Value::Null);
        assert!(patch.as_object().is_some_and(Map::is_empty));
        assert!(checklist.is_empty());
    }

    #[test]
    fn amount_literals_follow_the_route_regex() {
        assert!(is_amount_literal("0", false));
        assert!(is_amount_literal("125.0000", false));
        assert!(is_amount_literal("99999999999999.9999", false));
        assert!(!is_amount_literal("-1", false));
        assert!(!is_amount_literal("1.00000", false));
        assert!(!is_amount_literal("1.", false));
        assert!(!is_amount_literal(".5", false));
        assert!(!is_amount_literal("abc", false));
        assert!(is_amount_literal("-2.5", true));
        assert!(!is_amount_literal("--2.5", true));
    }

    #[test]
    fn micros_round_trip_without_floats() {
        let value = dec("125.4321");
        assert_eq!(micros_from_decimal(value).expect("micros"), 1_254_321);
        assert_eq!(money_text(decimal_from_micros(1_254_321)), "125.4321");
        assert_eq!(js_decimal_text(dec("125.0000")), "125");
        assert_eq!(js_decimal_text(dec("0.0000")), "0");
    }

    #[test]
    fn sandbox_link_keys_and_references_have_the_ts_shape() {
        let key = random_base64url12();
        assert_eq!(key.len(), 16);
        assert!(key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'));
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(random_hex3().len(), 6);
        assert!(random_hex3().bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn scenario_preset_paths_match_the_emulator_routes() {
        assert_eq!(
            scenario_preset_path("edfali", "DECLINE_ALL"),
            "/scenarios/preset/edfali/DECLINE_ALL"
        );
        assert_eq!(
            scenario_preset_path("sadad", "a/b"),
            "/scenarios/preset/sadad/a%2Fb"
        );
        assert_eq!(
            scenario_global_preset_path("HEALTHY"),
            "/scenarios/global/HEALTHY"
        );
    }

    #[test]
    fn checklist_filtering_keeps_only_allowed_entries() {
        let body = json!({
            "checklist": [
                "MERCHANT_SCOPE_VERIFIED",
                "NOT_ALLOWED",
                "DEMO_DATA_UNDERSTOOD",
                "NO_LIVE_IMPACT_CONFIRMED"
            ]
        });
        let map = strict_object(&body, &["checklist"], true).expect("object");
        let checklist =
            filtered_checklist(&map, "checklist", &SEED_HISTORY_CHECKLIST).expect("checklist");
        assert_eq!(
            checklist,
            vec![
                "MERCHANT_SCOPE_VERIFIED".to_owned(),
                "DEMO_DATA_UNDERSTOOD".to_owned(),
                "NO_LIVE_IMPACT_CONFIRMED".to_owned()
            ]
        );
    }

    #[test]
    fn merchant_reset_keeps_the_guarded_operator_case_history() {
        assert!(
            !RESET_MERCHANT_STATEMENTS
                .iter()
                .any(|statement| statement.starts_with("DELETE FROM operator_cases")),
            "deleting an operator case cascades into the append-only operator_case_events table"
        );
        assert!(
            !RESET_MERCHANT_STATEMENTS
                .iter()
                .any(|statement| statement.contains("operator_case_events")),
            "the reset must never touch the append-only case events"
        );
        let attempts = RESET_MERCHANT_STATEMENTS
            .iter()
            .position(|statement| statement.starts_with("DELETE FROM payment_attempts"))
            .expect("attempts are reset");
        let wallets = RESET_MERCHANT_STATEMENTS
            .iter()
            .position(|statement| statement.starts_with("DELETE FROM wallets"))
            .expect("wallets are reset");
        assert!(attempts < wallets);
        assert!(RESET_MERCHANT_STATEMENTS.iter().any(|statement| {
            statement.contains("UPDATE gl_accounts SET credential_set_id = NULL")
        }));
    }

    #[test]
    fn statement_scope_requires_one_gateway_and_currency() {
        let rows = vec![
            json!({ "gatewayCode": "edfali", "currency": "lyd" }),
            json!({ "gatewayCode": "edfali", "currency": "LYD" }),
        ];
        let (gateway, currency) = statement_scope(None, &rows).expect("scope");
        assert_eq!(gateway.as_deref(), Some("edfali"));
        assert_eq!(currency, "LYD");
        let (gateway, currency) =
            statement_scope(Some("EDFALI"), &rows).expect("case-insensitive request");
        assert_eq!(gateway.as_deref(), Some("EDFALI"));
        assert_eq!(currency, "LYD");
        assert_eq!(
            statement_scope(Some("sadad"), &rows)
                .expect_err("mismatched gateway")
                .code,
            "STATEMENT_GATEWAY_MISMATCH"
        );
        let mixed_currency = vec![
            json!({ "gatewayCode": "edfali", "currency": "LYD" }),
            json!({ "gatewayCode": "edfali", "currency": "USD" }),
        ];
        assert_eq!(
            statement_scope(None, &mixed_currency)
                .expect_err("mixed currency")
                .code,
            "STATEMENT_CURRENCY_AMBIGUOUS"
        );
        let mixed_gateway = vec![
            json!({ "gatewayCode": "edfali", "currency": "LYD" }),
            json!({ "gatewayCode": "sadad", "currency": "LYD" }),
        ];
        assert_eq!(
            statement_scope(None, &mixed_gateway)
                .expect_err("mixed gateway")
                .code,
            "STATEMENT_GATEWAY_AMBIGUOUS"
        );
        let (gateway, currency) = statement_scope(None, &[json!({})]).expect("defaults");
        assert_eq!(gateway, None);
        assert_eq!(currency, "LYD");
    }

    #[test]
    fn refund_idempotency_key_and_request_hash_are_deterministic() {
        let merchant = Uuid::new_v4();
        let attempt = Uuid::new_v4();
        assert_eq!(
            refund_scope_key(merchant, attempt),
            format!("sandbox-refund:{merchant}:{attempt}")
        );
        let full = refund_request_hash(None, "Sandbox refund");
        assert_eq!(full, refund_request_hash(None, "Sandbox refund"));
        assert_ne!(
            full,
            refund_request_hash(Some(dec("10.0000")), "Sandbox refund")
        );
        assert_ne!(full, refund_request_hash(None, "different reason"));
        assert_ne!(
            refund_request_hash(Some(dec("10.0000")), "Sandbox refund"),
            refund_request_hash(Some(dec("10.0001")), "Sandbox refund")
        );
    }

    #[test]
    fn sandbox_refund_and_clearing_use_the_shared_engine_and_worker_paths() {
        let source = include_str!("writes.rs");
        assert!(source.contains(concat!("dispatch_provider_refund_", "flow(")));
        assert!(source.contains("bind(&flow_attempt)"));
        assert!(source.contains("load_steps(phase, &flow_attempt)"));
        assert!(source.contains(concat!("proportional_refund_", "commission(")));
        assert!(source.contains(concat!("RefundDecision", "::Replay")));
        assert!(source.contains(concat!(
            "provider_operation_state = 'PROVIDER_",
            "CONFIRMED'"
        )));
        assert!(source.contains("FOR UPDATE OF pa"));
        assert!(source.contains(concat!("ReconciliationJob", "Handler::new(config)")));
        assert!(source.contains(concat!("run_reconciliation_", "job_now(")));
        assert!(source.contains(concat!("BackgroundJob", "Handler")));
        assert!(!source.contains(concat!("async fn ingest_", "statement(")));
        assert!(!source.contains(concat!("DEV-SANDBOX-", "15:")));
        assert!(!source.contains(concat!("DEV-SANDBOX-", "19:")));
    }

    #[test]
    fn fake_rails_clearing_csv_is_parsed_by_the_shared_worker_config() {
        let parser_config = json!({
            "format": "CSV",
            "headerRow": true,
            "delimiter": ",",
            "columnsMap": {
                "ourReference": "our_reference",
                "providerReference": "provider_reference",
                "amount": "amount_lyd",
                "fee": "fee_lyd",
                "currency": "currency",
                "occurredAt": "occurred_at",
                "type": "entry_type",
            },
        });
        let config = pg_workers::lifecycle_workers::background_jobs::statement_parser_config(
            &parser_config,
            false,
        );
        let csv = "our_reference,provider_reference,gateway_code,rail_code,currency,status,entry_type,amount_lyd,fee_lyd,occurred_at\n\
                   PAY-1,PROV-1,edfali,edfali,LYD,SETTLED,SETTLEMENT,125.5000,1.2500,2026-11-01T10:20:30Z\n\
                   PAY-2,PROV-2,edfali,edfali,LYD,SETTLED,REVERSAL,5.0000,0.0000,2026-11-02T11:00:00Z\n";
        let records = pg_workers::lifecycle_workers::background_jobs::parse_statement_rows(
            &config,
            csv.as_bytes(),
        )
        .expect("worker parses generated CSV");
        assert_eq!(records.len(), 2);
        let first =
            pg_workers::lifecycle_workers::background_jobs::normalize_row(&records[0], &config)
                .expect("first row");
        assert_eq!(first.our_reference.as_deref(), Some("PAY-1"));
        assert_eq!(first.provider_reference.as_deref(), Some("PROV-1"));
        assert_eq!(first.amount, dec("125.5000"));
        assert_eq!(first.fee, dec("1.2500"));
        assert_eq!(first.currency.as_deref(), Some("LYD"));
        assert_eq!(first.row_type, "SETTLEMENT");
        let second =
            pg_workers::lifecycle_workers::background_jobs::normalize_row(&records[1], &config)
                .expect("second row");
        assert_eq!(second.row_type, "REVERSAL");
        assert_eq!(second.amount, dec("5.0000"));
    }

    #[test]
    fn worker_error_maps_to_api_codes() {
        let parse = worker_error_to_api(pg_workers::runtime::WorkerError::Failed(
            "STATEMENT_PARSE_FAILED: bad row".to_owned(),
        ));
        assert_eq!(parse.status, 400);
        assert_eq!(parse.code, "STATEMENT_PARSE_FAILED");
        let storage = worker_error_to_api(pg_workers::runtime::WorkerError::Failed(
            "STORAGE_OBJECT_UNAVAILABLE: down".to_owned(),
        ));
        assert_eq!(storage.status, 503);
        assert_eq!(storage.code, "STORAGE_OBJECT_UNAVAILABLE");
        let generic = worker_error_to_api(pg_workers::runtime::WorkerError::Failed(
            "something else".to_owned(),
        ));
        assert_eq!(generic.status, 500);
        assert_eq!(generic.code, "RECONCILIATION_IMPORT_FAILED");
    }

    #[test]
    fn sandbox_storage_cleanup_queries_never_touch_live_rows() {
        // SQL-level guarantee: every cleanup statement filters the SANDBOX plane explicitly.
        let source = include_str!("writes.rs");
        assert!(source.contains("WHERE execution_plane = 'SANDBOX'"));
        assert!(source.contains("AND execution_plane = 'SANDBOX'"));
        assert!(source.contains("owner_merchant_id = $1"));
    }

    async fn test_pool_required() -> Option<sqlx::PgPool> {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_default();
        if url.trim().is_empty() {
            if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                panic!(
                    "REQUIRE_DB_TESTS=1 but neither PG_TEST_DATABASE_URL nor DATABASE_URL is set"
                );
            }
            return None;
        }
        match sqlx::PgPool::connect(&url).await {
            Ok(pool) => Some(pool),
            Err(error) => {
                if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                    panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}: {error}");
                }
                None
            }
        }
    }

    async fn set_test_plane_sandbox(connection: &mut PgConnection) {
        let plane: Option<String> =
            sqlx::query_scalar("SELECT plane FROM system_execution_plane WHERE id = 1")
                .fetch_optional(&mut *connection)
                .await
                .expect("read execution plane");
        if plane.as_deref() != Some("SANDBOX") {
            sqlx::query("UPDATE system_execution_plane SET plane = 'SANDBOX' WHERE id = 1")
                .execute(&mut *connection)
                .await
                .expect("set SANDBOX plane inside the isolated test transaction");
        }
    }

    async fn insert_cleanup_object(
        connection: &mut PgConnection,
        object_id: Uuid,
        owner: Uuid,
        storage_key: &str,
        byte_size: i64,
    ) {
        sqlx::query(
            "INSERT INTO storage_objects
                (id, bucket, namespace, storage_key, status, sha256_hex, byte_size,
                 chunk_size_bytes, chunk_count, detected_mime_type, kek_key_version,
                 wrapped_dek, dek_nonce, stream_nonce_prefix, owner_merchant_id,
                 uploaded_by_actor_type, uploaded_by_actor_id, required_authority,
                 confidentiality_tier, retain_until, staging_expires_at, activated_at, created_at,
                 updated_at)
             VALUES ($1, 'HOT', 'DISPUTE_EVIDENCE', $2, 'ACTIVE', $3, $4, 65536, 1,
                     'application/octet-stream', 1, $5, $6, $7, $8,
                     'MERCHANT', 'sandbox-reset-test', 'disputes:read',
                     'CONFIDENTIAL', now() + interval '30 days', now(), now(), now(), now())",
        )
        .bind(object_id)
        .bind(storage_key)
        .bind("a".repeat(64))
        .bind(byte_size)
        .bind(vec![1_u8; 32])
        .bind(vec![2_u8; 12])
        .bind(vec![3_u8; 7])
        .bind(owner)
        .execute(&mut *connection)
        .await
        .expect("insert sandbox storage object");
    }

    async fn ensure_system_account(
        conn: &mut PgConnection,
        account_type: &str,
        currency: &str,
    ) -> Uuid {
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM gl_accounts
              WHERE account_type::text = $1 AND currency = $2 AND owner_id IS NULL
              ORDER BY created_at ASC LIMIT 1",
        )
        .bind(account_type)
        .bind(currency)
        .fetch_optional(&mut *conn)
        .await
        .expect("system account lookup");
        if let Some(id) = existing {
            return id;
        }
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO gl_accounts (id, updated_at, account_type, currency, shard_count)
             VALUES ($1, now(), $2::\"GlAccountType\", $3, 1)",
        )
        .bind(id)
        .bind(account_type)
        .bind(currency)
        .execute(&mut *conn)
        .await
        .expect("insert system account");
        id
    }

    struct RefundFixture {
        actor_id: Uuid,
        merchant_id: Uuid,
        wallet_id: Uuid,
        wallet_gl: Uuid,
        attempt_id: Uuid,
        rail_id: Uuid,
        route_id: Uuid,
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_refund_fixture(
        conn: &mut PgConnection,
        label: &str,
        currency: &str,
        amount: Decimal,
        commission: Decimal,
        create_system_accounts: bool,
    ) -> RefundFixture {
        let now = Utc::now().naive_utc();
        let merchant_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO merchants (id, updated_at, legal_name, trade_name, status, kyb_status,
                                    onboarding_channel, country, negative_balance_ceiling)
             VALUES ($1, now(), $2, $2, 'ACTIVE'::\"MerchantStatus\", 'VERIFIED'::\"KybStatus\",
                     'SANDBOX', 'LY', 100000)",
        )
        .bind(merchant_id)
        .bind(format!("Refund Test {label}"))
        .execute(&mut *conn)
        .await
        .expect("insert refund merchant");
        let wallet_gl = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO gl_accounts (id, updated_at, account_type, owner_id, currency, shard_count)
             VALUES ($1, now(), 'MERCHANT_WALLET'::\"GlAccountType\", $2, $3, 1)",
        )
        .bind(wallet_gl)
        .bind(merchant_id.to_string())
        .bind(currency)
        .execute(&mut *conn)
        .await
        .expect("insert wallet gl account");
        if create_system_accounts {
            ensure_system_account(conn, "TREASURY", currency).await;
            ensure_system_account(conn, "PLATFORM_INCOME", currency).await;
        }
        let wallet_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO wallets (id, updated_at, merchant_id, gl_account_id, currency, name, status)
             VALUES ($1, now(), $2, $3, $4, $5, 'ACTIVE'::\"WalletStatus\")",
        )
        .bind(wallet_id)
        .bind(merchant_id)
        .bind(wallet_gl)
        .bind(currency)
        .bind(format!("Refund wallet {label}"))
        .execute(&mut *conn)
        .await
        .expect("insert refund wallet");
        let application_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO applications (id, updated_at, merchant_id, name, assigned_wallet_id, status)
             VALUES ($1, now(), $2, 'Refund Test App', $3, 'ACTIVE'::\"ApplicationStatus\")",
        )
        .bind(application_id)
        .bind(merchant_id)
        .bind(wallet_id)
        .execute(&mut *conn)
        .await
        .expect("insert refund application");
        let link_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO payment_links (id, updated_at, key, application_id, wallet_id, amount,
                                        currency, fee_bearer, env, state)
             VALUES ($1, now(), $2, $3, $4, $5, $6, 'MERCHANT_ABSORBS'::\"FeeBearer\",
                     'SANDBOX'::\"GatewayEnvironmentType\", 'PENDING'::\"PaymentLinkState\")",
        )
        .bind(link_id)
        .bind(format!("refund-link-{label}-{link_id}"))
        .bind(application_id)
        .bind(wallet_id)
        .bind(amount)
        .bind(currency)
        .execute(&mut *conn)
        .await
        .expect("insert refund link");
        let actor = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, updated_at, email, role, authorities_map, is_maker, is_checker,
                                mfa_required, status)
             VALUES ($1, now(), $2, 'COMPLIANCE'::\"UserRole\", '[\"*\"]'::jsonb,
                     true, true, false, 'ACTIVE'::\"UserStatus\")",
        )
        .bind(actor)
        .bind(format!("refund-{label}-{actor}@refund.test"))
        .execute(&mut *conn)
        .await
        .expect("insert refund actor");
        let gateway_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO gateways (id, updated_at, code, name, operator, aliases, kind, status)
             VALUES ($1, now(), $2, 'Refund Test Gateway', 'Test', '[]'::jsonb,
                     'AGGREGATOR'::\"GatewayKind\", 'LIVE'::\"GatewayStatus\")",
        )
        .bind(gateway_id)
        .bind(format!("refund-gw-{label}-{gateway_id}"))
        .execute(&mut *conn)
        .await
        .expect("insert refund gateway");
        let version_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO gateway_versions (id, updated_at, gateway_id, version_number,
                                           snapshot_ciphertext, content_hash, created_by)
             VALUES ($1, now(), $2, 1, '', $3, $4)",
        )
        .bind(version_id)
        .bind(gateway_id)
        .bind(pg_crypto::sha256_hex(
            format!("refund-version-{label}-{version_id}").as_bytes(),
        ))
        .bind(actor)
        .execute(&mut *conn)
        .await
        .expect("insert refund gateway version");
        let credential_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO credential_sets (id, updated_at, gateway_id, env, owner_type,
                                          settlement_target, entries_ciphertext, status)
             VALUES ($1, now(), $2, 'SANDBOX'::\"GatewayEnvironmentType\",
                     'PLATFORM'::\"CredentialOwnerType\", 'PLATFORM_CLEARING'::\"SettlementTarget\",
                     '{}'::jsonb, 'VERIFIED'::\"CredentialStatus\")",
        )
        .bind(credential_id)
        .bind(gateway_id)
        .execute(&mut *conn)
        .await
        .expect("insert refund credential set");
        let rail_id = Uuid::new_v4();
        let rail_code = format!("refund_rail_{rail_id}");
        sqlx::query(
            "INSERT INTO rails (id, updated_at, code, name_ar, name_en, collection_mode,
                                currency, capabilities)
             VALUES ($1, now(), $2, 'اختبار', 'Refund Test Rail',
                     'OTP_PULL'::\"CollectionMode\", $3,
                     '{\"refund\": true, \"partial_refund\": true}'::jsonb)",
        )
        .bind(rail_id)
        .bind(&rail_code)
        .bind(currency)
        .execute(&mut *conn)
        .await
        .expect("insert refund rail");
        let route_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO rail_routes (id, updated_at, rail_id, gateway_id, credential_policy,
                                      cost_model, mismatch_policy, scope)
             VALUES ($1, now(), $2, $3, 'PLATFORM'::\"CredentialPolicy\", '{}'::jsonb,
                     '{}'::jsonb, '{}'::jsonb)",
        )
        .bind(route_id)
        .bind(rail_id)
        .bind(gateway_id)
        .execute(&mut *conn)
        .await
        .expect("insert refund route");
        let profile_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO commission_profiles (id, updated_at, rail_code, calc_type,
                                              fee_bearer_default, rounding_mode, effective_from)
             VALUES ($1, now(), $2, 'FLAT'::\"CommissionCalcType\",
                     'MERCHANT_ABSORBS'::\"FeeBearer\", 'HALF_UP', now())",
        )
        .bind(profile_id)
        .bind(&rail_code)
        .execute(&mut *conn)
        .await
        .expect("insert refund commission profile");
        let group_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO attempt_groups (id, updated_at, link_id, customer_fingerprint)
             VALUES ($1, now(), $2, $3)",
        )
        .bind(group_id)
        .bind(link_id)
        .bind("b".repeat(64))
        .execute(&mut *conn)
        .await
        .expect("insert refund attempt group");
        let attempt_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO payment_attempts
               (id, created_at, updated_at, reference, link_id, attempt_group_id, application_id,
                merchant_id, rail_id, route_id, credential_set_id, gateway_version_id,
                commission_profile_id, env, mode, status, requested_amount, total_charged_amount,
                settled_amount, platform_commission_amount, net_merchant_amount, fee_bearer,
                settlement_target, currency, customer_fields_masked, context_ciphertext,
                expires_at, grace_expires_at, terminal_at, wallet_id, wallet_gl_account_id)
             VALUES ($1, $2, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12,
                     'SANDBOX'::\"GatewayEnvironmentType\", 'DIRECT',
                     'SUCCEEDED'::\"AttemptStatus\", $13, $13, $13, $14, $15,
                     'MERCHANT_ABSORBS'::\"FeeBearer\", 'PLATFORM_CLEARING'::\"SettlementTarget\",
                     $16, '{}'::jsonb, '', $17, $18, $2, $19, $20)",
        )
        .bind(attempt_id)
        .bind(now)
        .bind(format!("REFUND-{label}-{attempt_id}"))
        .bind(link_id)
        .bind(group_id)
        .bind(application_id)
        .bind(merchant_id)
        .bind(rail_id)
        .bind(route_id)
        .bind(credential_id)
        .bind(version_id)
        .bind(profile_id)
        .bind(amount)
        .bind(commission)
        .bind(amount - commission)
        .bind(currency)
        .bind(now + Duration::minutes(30))
        .bind(now + Duration::hours(2))
        .bind(wallet_id)
        .bind(wallet_gl)
        .execute(&mut *conn)
        .await
        .expect("insert refund attempt");
        RefundFixture {
            actor_id: actor,
            merchant_id,
            wallet_id,
            wallet_gl,
            attempt_id,
            rail_id,
            route_id,
        }
    }

    #[tokio::test]
    async fn sandbox_refund_caps_partial_refunds_and_replays_idempotently() {
        let Some(pool) = test_pool_required().await else {
            return;
        };
        let mut tx = pool.begin().await.expect("tx");
        set_test_plane_sandbox(&mut tx).await;
        let fixture = insert_refund_fixture(
            &mut tx,
            "partial",
            "LYD",
            dec("100.0000"),
            dec("5.0000"),
            true,
        )
        .await;
        let request_hash = refund_request_hash(Some(dec("40.0000")), "Sandbox refund");

        // Phase 1: reserve the first partial refund (40 of 100) in the attempt-locked tx.
        let RefundDecision::Dispatch {
            adjustment_id: first_adjustment,
            ..
        } = reserve_sandbox_refund_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            Some(dec("40.0000")),
            "Sandbox refund",
            Some("refund-key-0001"),
        )
        .await
        .expect("first reservation")
        else {
            panic!("first reservation must create a dispatch intent");
        };
        let reserved: (String, Option<String>, i32) = sqlx::query_as(
            "SELECT state::text, provider_operation_state, operation_attempts
               FROM adjustments WHERE id = $1",
        )
        .bind(first_adjustment)
        .fetch_one(&mut *tx)
        .await
        .expect("reservation row");
        assert_eq!(reserved.0, "EXECUTING");
        assert_eq!(reserved.1.as_deref(), Some("DISPATCHING"));
        assert_eq!(reserved.2, 1);

        // Phase 2: record a confirmed provider outcome fenced to attempt 1.
        let confirmed = ProviderRefundOutcome::Confirmed {
            provider_refund_ref: Some("RF-PROV-1".to_owned()),
            response_json: Some(json!({"status": "REFUNDED"})),
        };
        let RefundDecision::Finalize { adjustment_id, .. } =
            record_provider_refund_outcome_in_conn(
                &mut tx,
                fixture.merchant_id,
                fixture.attempt_id,
                first_adjustment,
                Some("refund-key-0001"),
                &request_hash,
                1,
                &confirmed,
            )
            .await
            .expect("record provider outcome")
        else {
            panic!("confirmed outcome must require finalize");
        };
        assert_eq!(adjustment_id, first_adjustment);
        // A stale duplicate attempt cannot downgrade PROVIDER_CONFIRMED.
        let stale = ProviderRefundOutcome::Rejected {
            error_code: "REFUND_PROVIDER_REJECTED".to_owned(),
            message: "stale".to_owned(),
        };
        let fenced = record_provider_refund_outcome_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            first_adjustment,
            Some("refund-key-0001"),
            &request_hash,
            1,
            &stale,
        )
        .await
        .expect("fenced duplicate resolves stored confirmed state");
        assert!(matches!(fenced, RefundDecision::Finalize { .. }));
        let provider_state: String =
            sqlx::query_scalar("SELECT provider_operation_state FROM adjustments WHERE id = $1")
                .bind(first_adjustment)
                .fetch_one(&mut *tx)
                .await
                .expect("provider state");
        assert_eq!(provider_state, "PROVIDER_CONFIRMED");

        // Phase 3: finalize ledger/status/outbox/audit/idempotency atomically.
        let (status, first_body) = finalize_sandbox_refund_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            first_adjustment,
            Some("refund-key-0001"),
            &request_hash,
            None,
            false,
        )
        .await
        .expect("first finalize");
        assert_eq!(status, 201);
        assert_eq!(first_body["state"], "EXECUTED");
        assert_eq!(first_body["amount"], "40.0000");
        assert_eq!(first_body["providerRefundRef"], "RF-PROV-1");
        let attempt_status: String =
            sqlx::query_scalar("SELECT status::text FROM payment_attempts WHERE id = $1")
                .bind(fixture.attempt_id)
                .fetch_one(&mut *tx)
                .await
                .expect("attempt status");
        assert_eq!(attempt_status, "PARTIALLY_REFUNDED");
        let (adjustments, executed_amount): (i64, Decimal) = sqlx::query_as(
            "SELECT count(*), COALESCE(SUM(amount), 0) FROM adjustments
              WHERE source_attempt_id = $1 AND type = 'REFUND' AND state = 'EXECUTED'",
        )
        .bind(fixture.attempt_id)
        .fetch_one(&mut *tx)
        .await
        .expect("refund adjustments");
        assert_eq!(adjustments, 1);
        assert_eq!(executed_amount, dec("40.0000"));
        let (debits, credits): (Decimal, Decimal) = sqlx::query_as(
            "SELECT COALESCE(SUM(amount) FILTER (WHERE direction = 'DEBIT'), 0),
                    COALESCE(SUM(amount) FILTER (WHERE direction = 'CREDIT'), 0)
               FROM journal_lines WHERE entry_id = (SELECT journal_entry_id FROM adjustments
                                                      WHERE id = $1)",
        )
        .bind(first_adjustment)
        .fetch_one(&mut *tx)
        .await
        .expect("journal totals");
        assert_eq!(debits, dec("40.0000"));
        assert_eq!(credits, dec("40.0000"));
        // Same idempotency key + same request replays without a second posting.
        let replay = reserve_sandbox_refund_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            Some(dec("40.0000")),
            "Sandbox refund",
            Some("refund-key-0001"),
        )
        .await
        .expect("idempotent replay");
        let RefundDecision::Replay { status, body } = replay else {
            panic!("second call must replay");
        };
        assert_eq!(status, 201);
        assert_eq!(body["idempotentReplay"], true);
        assert_eq!(body["adjustmentId"], json!(first_adjustment));
        let entries: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT journal_entry_id) FROM adjustments WHERE source_attempt_id = $1",
        )
        .bind(fixture.attempt_id)
        .fetch_one(&mut *tx)
        .await
        .expect("journal entry count");
        assert_eq!(entries, 1);
        let error = reserve_sandbox_refund_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            Some(dec("30.0000")),
            "Sandbox refund",
            Some("refund-key-0001"),
        )
        .await
        .expect_err("same key with a different amount conflicts");
        assert_eq!(error.code, "IDEMPOTENCY_KEY_REUSED");

        // Second refund 60 completes the 100 cap; accumulated commission 2 + 3 = 5.
        let RefundDecision::Dispatch {
            adjustment_id: second_adjustment,
            ..
        } = reserve_sandbox_refund_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            Some(dec("60.0000")),
            "Second partial",
            Some("refund-key-0002"),
        )
        .await
        .expect("second reservation")
        else {
            panic!("second reservation must dispatch");
        };
        let second_hash = refund_request_hash(Some(dec("60.0000")), "Second partial");
        let confirmed_two = ProviderRefundOutcome::Confirmed {
            provider_refund_ref: Some("RF-PROV-2".to_owned()),
            response_json: None,
        };
        record_provider_refund_outcome_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            second_adjustment,
            Some("refund-key-0002"),
            &second_hash,
            1,
            &confirmed_two,
        )
        .await
        .expect("record second outcome");
        let (status, _) = finalize_sandbox_refund_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            second_adjustment,
            Some("refund-key-0002"),
            &second_hash,
            None,
            false,
        )
        .await
        .expect("second finalize");
        assert_eq!(status, 201);
        let attempt_status: String =
            sqlx::query_scalar("SELECT status::text FROM payment_attempts WHERE id = $1")
                .bind(fixture.attempt_id)
                .fetch_one(&mut *tx)
                .await
                .expect("final attempt status");
        assert_eq!(attempt_status, "REFUNDED");
        let (count, total): (i64, Decimal) = sqlx::query_as(
            "SELECT count(*), COALESCE(SUM(amount), 0) FROM adjustments
              WHERE source_attempt_id = $1 AND type = 'REFUND' AND state = 'EXECUTED'",
        )
        .bind(fixture.attempt_id)
        .fetch_one(&mut *tx)
        .await
        .expect("final refund total");
        assert_eq!(count, 2);
        assert_eq!(total, dec("100.0000"));
        // A retry of the full-refund request still replays even though the attempt is REFUNDED.
        let replay_full = reserve_sandbox_refund_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            Some(dec("60.0000")),
            "Second partial",
            Some("refund-key-0002"),
        )
        .await
        .expect("full refund replay");
        let RefundDecision::Replay { status, body } = replay_full else {
            panic!("full refund retry must replay");
        };
        assert_eq!(status, 201);
        assert_eq!(body["idempotentReplay"], true);
        assert_eq!(body["state"], "EXECUTED");
        let error = reserve_sandbox_refund_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            None,
            "Extra refund",
            Some("refund-key-0003"),
        )
        .await
        .expect_err("fully refunded attempt is no longer refundable");
        assert_eq!(error.code, "REFUND_NOT_ALLOWED");
        let _ = (
            fixture.wallet_id,
            fixture.wallet_gl,
            fixture.rail_id,
            fixture.route_id,
        );

        // A provider-confirmed refund whose local ledger finalize fails leaves the durable
        // PROVIDER_CONFIRMED operation (no partial accounting); a savepoint rollback clears the
        // local reservation when the caller retries. Use USD with no system accounts.
        let failing = insert_refund_fixture(
            &mut tx,
            "rollback",
            "USD",
            dec("100.0000"),
            dec("5.0000"),
            false,
        )
        .await;
        sqlx::query("SAVEPOINT refund_failure")
            .execute(&mut *tx)
            .await
            .expect("savepoint");
        let fail_hash = refund_request_hash(Some(dec("40.0000")), "Failing refund");
        let RefundDecision::Dispatch {
            adjustment_id: failing_adjustment,
            ..
        } = reserve_sandbox_refund_in_conn(
            &mut tx,
            failing.merchant_id,
            failing.attempt_id,
            Some(dec("40.0000")),
            "Failing refund",
            Some("refund-key-fail"),
        )
        .await
        .expect("failing reservation")
        else {
            panic!("failing reservation must dispatch");
        };
        let fail_outcome = ProviderRefundOutcome::Confirmed {
            provider_refund_ref: Some("RF-FAIL".to_owned()),
            response_json: None,
        };
        record_provider_refund_outcome_in_conn(
            &mut tx,
            failing.merchant_id,
            failing.attempt_id,
            failing_adjustment,
            Some("refund-key-fail"),
            &fail_hash,
            1,
            &fail_outcome,
        )
        .await
        .expect("record failing outcome");
        sqlx::query("SAVEPOINT refund_finalize")
            .execute(&mut *tx)
            .await
            .expect("finalize savepoint");
        let error = finalize_sandbox_refund_in_conn(
            &mut tx,
            failing.merchant_id,
            failing.attempt_id,
            failing_adjustment,
            Some("refund-key-fail"),
            &fail_hash,
            None,
            false,
        )
        .await
        .expect_err("missing ledger accounts must fail finalize");
        assert!(
            (400..600).contains(&error.status),
            "unexpected error: {}",
            error.code
        );
        sqlx::query("ROLLBACK TO SAVEPOINT refund_finalize")
            .execute(&mut *tx)
            .await
            .expect("rollback finalize");
        let (op_state, provider_state): (String, Option<String>) = sqlx::query_as(
            "SELECT state::text, provider_operation_state FROM adjustments WHERE id = $1",
        )
        .bind(failing_adjustment)
        .fetch_one(&mut *tx)
        .await
        .expect("durable provider-confirmed state");
        assert_eq!(op_state, "EXECUTING");
        assert_eq!(provider_state.as_deref(), Some("PROVIDER_CONFIRMED"));
        let (attempt_status, journal_exists): (String, bool) = sqlx::query_as(
            "SELECT pa.status::text, EXISTS (
                SELECT 1 FROM journal_entries je JOIN adjustments a ON a.journal_entry_id = je.id
                 WHERE a.id = $2)
             FROM payment_attempts pa WHERE pa.id = $1",
        )
        .bind(failing.attempt_id)
        .bind(failing_adjustment)
        .fetch_one(&mut *tx)
        .await
        .expect("attempt unchanged");
        assert_eq!(attempt_status, "SUCCEEDED");
        assert!(!journal_exists);
        sqlx::query("ROLLBACK TO SAVEPOINT refund_failure")
            .execute(&mut *tx)
            .await
            .expect("rollback failure");
        let orphan_adjustments: i64 =
            sqlx::query_scalar("SELECT count(*) FROM adjustments WHERE source_attempt_id = $1")
                .bind(failing.attempt_id)
                .fetch_one(&mut *tx)
                .await
                .expect("no orphan adjustments");
        assert_eq!(orphan_adjustments, 0);
        tx.rollback().await.expect("rollback fixture");
    }

    #[tokio::test]
    async fn sandbox_refund_records_ambiguous_outcome_without_finalizing_or_releasing_capacity() {
        let Some(pool) = test_pool_required().await else {
            return;
        };
        let mut tx = pool.begin().await.expect("tx");
        set_test_plane_sandbox(&mut tx).await;
        let fixture = insert_refund_fixture(
            &mut tx,
            "ambiguous",
            "LYD",
            dec("100.0000"),
            dec("5.0000"),
            true,
        )
        .await;
        let hash = refund_request_hash(Some(dec("40.0000")), "Ambiguous refund");
        let RefundDecision::Dispatch { adjustment_id, .. } = reserve_sandbox_refund_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            Some(dec("40.0000")),
            "Ambiguous refund",
            Some("refund-key-amb"),
        )
        .await
        .expect("reservation") else {
            panic!("reservation must dispatch");
        };
        let ambiguous = ProviderRefundOutcome::Ambiguous {
            error_code: "REFUND_PROVIDER_UNKNOWN".to_owned(),
            message: "provider timeout after request".to_owned(),
        };
        let decision = record_provider_refund_outcome_in_conn(
            &mut tx,
            fixture.merchant_id,
            fixture.attempt_id,
            adjustment_id,
            Some("refund-key-amb"),
            &hash,
            1,
            &ambiguous,
        )
        .await
        .expect("ambiguous recorded");
        assert!(matches!(decision, RefundDecision::Ambiguous { .. }));
        let (state, provider_state, next_reconcile): (
            String,
            Option<String>,
            Option<DateTime<Utc>>,
        ) = sqlx::query_as(
            "SELECT state::text, provider_operation_state, next_reconcile_at
                   FROM adjustments WHERE id = $1",
        )
        .bind(adjustment_id)
        .fetch_one(&mut *tx)
        .await
        .expect("ambiguous row");
        assert_eq!(
            state, "EXECUTING",
            "capacity remains reserved while ambiguous"
        );
        assert_eq!(provider_state.as_deref(), Some("AMBIGUOUS"));
        assert!(next_reconcile.is_some());
        let attempt_status: String =
            sqlx::query_scalar("SELECT status::text FROM payment_attempts WHERE id = $1")
                .bind(fixture.attempt_id)
                .fetch_one(&mut *tx)
                .await
                .expect("attempt status");
        assert_eq!(attempt_status, "SUCCEEDED");
        let refund_status: Option<String> =
            sqlx::query_scalar("SELECT provider_refund_ref FROM adjustments WHERE id = $1")
                .bind(adjustment_id)
                .fetch_one(&mut *tx)
                .await
                .expect("refund ref");
        assert!(refund_status.is_none());
        tx.rollback().await.expect("rollback");
    }

    /// Database-backed regression for the Sandbox reset storage cleanup. Uses an isolated
    /// transaction that also switches `system_execution_plane` to SANDBOX (rolled back at the end),
    /// so it runs against a LIVE-disposed test database when `REQUIRE_DB_TESTS=1`.
    #[tokio::test]
    async fn sandbox_cleanup_purges_only_its_own_plane_objects_and_dangling_locks() {
        let Some(pool) = test_pool_required().await else {
            return;
        };
        use pg_objstore::BlobStore as _;
        let temp = tempfile::tempdir().expect("tempdir");
        let store = pg_objstore::FsBlobStore::new_for_plane(
            temp.path(),
            pg_objstore::ExecutionPlane::Sandbox,
        )
        .await
        .expect("sandbox store");
        let object_id = Uuid::new_v4();
        let owner = Uuid::new_v4();
        let storage_key = format!("sandbox-reset-test/{}/{object_id}.v1.enc", owner);
        let ciphertext = b"encrypted sandbox bytes";
        store
            .put(pg_objstore::BucketTier::Hot, &storage_key, ciphertext)
            .await
            .expect("put sandbox blob");

        let mut tx = pool.begin().await.expect("tx");
        set_test_plane_sandbox(&mut tx).await;
        insert_cleanup_object(
            &mut tx,
            object_id,
            owner,
            &storage_key,
            ciphertext.len() as i64,
        )
        .await;
        let dangling_holder = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO storage_object_locks
                (object_id, holder_type, holder_id, acquired_by_actor_id, acquired_reason)
             VALUES ($1, 'DISPUTE_ATTACHMENT', $2, 'sandbox-reset-test', 'TEST')",
        )
        .bind(object_id)
        .bind(dangling_holder.to_string())
        .execute(&mut *tx)
        .await
        .expect("insert dangling lock");

        let candidates = sandbox_storage_candidates(&mut tx, Some(owner))
            .await
            .expect("candidates");
        assert_eq!(candidates.len(), 1);
        let (summary, moves) = mark_sandbox_storage_purged(&mut tx, &candidates, Utc::now())
            .await
            .expect("phase 1 cleanup");
        assert_eq!(summary.objects_purged, 1);
        assert_eq!(moves.len(), 1);
        assert_eq!(summary.locks_released, 1);
        let status: String =
            sqlx::query_scalar("SELECT status::text FROM storage_objects WHERE id = $1")
                .bind(object_id)
                .fetch_one(&mut *tx)
                .await
                .expect("status");
        assert_eq!(status, "PURGED");
        let active_locks: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM storage_object_locks
              WHERE object_id = $1 AND released_at IS NULL",
        )
        .bind(object_id)
        .fetch_one(&mut *tx)
        .await
        .expect("locks");
        assert_eq!(active_locks, 0);
        // Phase 1 (inside the DB transaction) must not move the blob yet: a rollback after this
        // point still leaves an ACTIVE row with a readable blob.
        assert!(
            store
                .stat(pg_objstore::BucketTier::Hot, &storage_key)
                .await
                .expect("stat")
                .0,
            "phase 1 leaves the blob in place until the transaction commits"
        );
        let cleanup = SandboxStorageCleanup {
            summary,
            store: Some(Arc::new(store.clone())),
            moves,
        };
        let finished = cleanup.finish().await;
        assert_eq!(finished.blobs_trashed, 1);
        assert!(
            !store
                .stat(pg_objstore::BucketTier::Hot, &storage_key)
                .await
                .expect("stat")
                .0,
            "post-commit finish moves the blob to the sandbox trash"
        );
        assert!(
            temp.path()
                .join("sandbox/.trash")
                .read_dir()
                .map(|mut entries| entries.next().is_some())
                .unwrap_or(false),
            "sandbox trash contains the moved blob"
        );
        tx.rollback().await.expect("rollback");
    }

    #[tokio::test]
    async fn sandbox_cleanup_rollback_leaves_the_active_object_and_blob_readable() {
        let Some(pool) = test_pool_required().await else {
            return;
        };
        use pg_objstore::BlobStore as _;
        let temp = tempfile::tempdir().expect("tempdir");
        let store = pg_objstore::FsBlobStore::new_for_plane(
            temp.path(),
            pg_objstore::ExecutionPlane::Sandbox,
        )
        .await
        .expect("sandbox store");
        let object_id = Uuid::new_v4();
        let owner = Uuid::new_v4();
        let storage_key = format!("sandbox-reset-rollback/{}/{object_id}.v1.enc", owner);
        let ciphertext = b"rollback-safe sandbox bytes";
        store
            .put(pg_objstore::BucketTier::Hot, &storage_key, ciphertext)
            .await
            .expect("put sandbox blob");

        let mut tx = pool.begin().await.expect("tx");
        set_test_plane_sandbox(&mut tx).await;
        insert_cleanup_object(
            &mut tx,
            object_id,
            owner,
            &storage_key,
            ciphertext.len() as i64,
        )
        .await;
        sqlx::query(
            "INSERT INTO storage_object_locks
                (object_id, holder_type, holder_id, acquired_by_actor_id, acquired_reason)
             VALUES ($1, 'DISPUTE_ATTACHMENT', $2, 'sandbox-reset-test', 'TEST')",
        )
        .bind(object_id)
        .bind(Uuid::new_v4().to_string())
        .execute(&mut *tx)
        .await
        .expect("insert dangling lock");
        let candidates = sandbox_storage_candidates(&mut tx, Some(owner))
            .await
            .expect("candidates");
        assert_eq!(candidates.len(), 1);
        sqlx::query("SAVEPOINT sandbox_cleanup_rollback")
            .execute(&mut *tx)
            .await
            .expect("savepoint");
        let (_, moves) = mark_sandbox_storage_purged(&mut tx, &candidates, Utc::now())
            .await
            .expect("phase 1");
        assert_eq!(moves.len(), 1);
        sqlx::query("ROLLBACK TO SAVEPOINT sandbox_cleanup_rollback")
            .execute(&mut *tx)
            .await
            .expect("rollback cleanup");
        let status: String =
            sqlx::query_scalar("SELECT status::text FROM storage_objects WHERE id = $1")
                .bind(object_id)
                .fetch_one(&mut *tx)
                .await
                .expect("status after rollback");
        assert_eq!(status, "ACTIVE");
        let active_locks: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM storage_object_locks
              WHERE object_id = $1 AND released_at IS NULL",
        )
        .bind(object_id)
        .fetch_one(&mut *tx)
        .await
        .expect("locks after rollback");
        assert_eq!(active_locks, 1);
        let bytes = store
            .read_bytes(pg_objstore::BucketTier::Hot, &storage_key)
            .await
            .expect("blob remains readable after rollback");
        assert_eq!(bytes, ciphertext);
        tx.rollback().await.expect("rollback");
    }

    #[tokio::test]
    async fn chargeback_caps_at_unrefunded_amount_and_nets_prior_commission() {
        let Some(pool) = test_pool_required().await else {
            return;
        };
        let mut tx = pool.begin().await.expect("tx");
        set_test_plane_sandbox(&mut tx).await;
        let fixture = insert_refund_fixture(
            &mut tx,
            "chargeback",
            "LYD",
            dec("100.0000"),
            dec("5.0000"),
            true,
        )
        .await;
        ensure_system_account(&mut tx, "CHARGEBACK_RESERVE", "LYD").await;
        // An earlier partial refund of 60 already reversed 3.00 of the 5.00 commission.
        let prior_refund = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO adjustments
               (id, created_at, updated_at, type, target_gl_account_id, source_attempt_id,
                amount, reverse_commission, reason, state)
             VALUES ($1, now(), now(), 'REFUND'::\"AdjustmentType\", $2, $3, $4, TRUE,
                     'Prior partial refund', 'EXECUTED'::\"AdjustmentState\")",
        )
        .bind(prior_refund)
        .bind(fixture.wallet_gl)
        .bind(fixture.attempt_id)
        .bind(dec("60.0000"))
        .execute(&mut *tx)
        .await
        .expect("prior refund adjustment");
        let chargeback = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO adjustments
               (id, created_at, updated_at, type, target_gl_account_id, source_attempt_id,
                amount, reverse_commission, reason, state)
             VALUES ($1, now(), now(), 'CHARGEBACK'::\"AdjustmentType\", $2, $3, $4, TRUE,
                     'Lost dispute', 'APPROVED'::\"AdjustmentState\")",
        )
        .bind(chargeback)
        .bind(fixture.wallet_gl)
        .bind(fixture.attempt_id)
        .bind(dec("40.0000"))
        .execute(&mut *tx)
        .await
        .expect("chargeback adjustment");
        let request = ntex::web::test::TestRequest::default().to_http_request();
        let Some(state) =
            crate::routes::sandbox::tests::state_or_skip(ExecutionPlane::Sandbox).await
        else {
            return;
        };
        let execution = execute_chargeback_on(
            &state,
            &request,
            &mut tx,
            chargeback,
            fixture.actor_id,
            fixture.merchant_id,
        )
        .await
        .expect("chargeback executes");
        assert_eq!(execution.status, "EXECUTED");
        let entry_id = execution.journal_entry_id.expect("journal entry");
        let (state_text, journal_entry): (String, Option<Uuid>) =
            sqlx::query_as("SELECT state::text, journal_entry_id FROM adjustments WHERE id = $1")
                .bind(chargeback)
                .fetch_one(&mut *tx)
                .await
                .expect("chargeback row");
        assert_eq!(state_text, "EXECUTED");
        assert_eq!(journal_entry, Some(entry_id));
        // Only the remaining 2.00 of commission is reversed on this 40.00 chargeback, not 5.00.
        let commission_reversed: Decimal = sqlx::query_scalar(
            "SELECT COALESCE(SUM(jl.amount), 0)
               FROM journal_lines jl
               JOIN gl_accounts ga ON ga.id = jl.gl_account_id
              WHERE jl.entry_id = $1 AND ga.account_type = 'PLATFORM_INCOME'::\"GlAccountType\"",
        )
        .bind(entry_id)
        .fetch_one(&mut *tx)
        .await
        .expect("commission line");
        assert_eq!(commission_reversed, dec("2.0000"));
        // A chargeback larger than the remaining 40.00 is refused before any posting.
        let over = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO adjustments
               (id, created_at, updated_at, type, target_gl_account_id, source_attempt_id,
                amount, reverse_commission, reason, state)
             VALUES ($1, now(), now(), 'CHARGEBACK'::\"AdjustmentType\", $2, $3, $4, TRUE,
                     'Over-cap chargeback', 'APPROVED'::\"AdjustmentState\")",
        )
        .bind(over)
        .bind(fixture.wallet_gl)
        .bind(fixture.attempt_id)
        .bind(dec("50.0000"))
        .execute(&mut *tx)
        .await
        .expect("over chargeback row");
        let error = execute_chargeback_on(
            &state,
            &request,
            &mut tx,
            over,
            fixture.actor_id,
            fixture.merchant_id,
        )
        .await
        .expect_err("over-cap chargeback must be refused");
        assert_eq!(error.code, "ADJUSTMENT_EXCEEDS_REFUNDABLE_AMOUNT");
    }
}
