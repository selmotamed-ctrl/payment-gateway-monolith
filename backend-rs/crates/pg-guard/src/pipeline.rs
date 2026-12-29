//! The attempt-creation guard: one transaction, twenty-two stages.
//!
//! Port of `core-back/engine/guards/AttemptGuardPipeline.ts:351-1491`
//! (`AttemptGuardPipeline.guard` and its private stages), the guard transaction of
//! `core-back/api/internal/checkout.ts:1370-1435` and the repository SQL it calls
//! (`core-back/engine/db/repositories.ts` `payments`/`risk`/`governance`, `merchantOps`,
//! `GovernanceExecution.evaluateCommissionReceivableCeiling`).
//!
//! The stage order is the TS order (design chapter 2 §15):
//!
//! | # | Stage | TS |
//! | :--- | :--- | :--- |
//! | 1 | idempotent replay of `(link, idempotency key)` | `:359-391` |
//! | 2 | link row lock | `:393` |
//! | 3 | link state/expiry | `:397-402` |
//! | 4 | application/wallet commerce status | `:405-411` |
//! | 5 | merchant resolution | `:413-417` |
//! | 6 | pinned route | `:422`, `:884-953` |
//! | 7 | amounts | `:423`, `:1413-1431` |
//! | 8 | settlement target | `:425-430`, `repositories.ts:504-521` |
//! | 9 | merchant posture (status + receivable ceiling) | `:432-462`, `:974-1030` |
//! | 10 | link slot | `:464-490` |
//! | 11 | self-payment policy | `:495-524`, `:1117-1161` |
//! | 12 | watch-list publication | `:529`, `:1441-1453` |
//! | 13 | hot-path screening (fail closed) | `:531-571`, `:1044-1098` |
//! | 14 | confirmed sanctions match | `:572-602` |
//! | 15 | velocity rules | `:604-647`, `:1163-1338` |
//! | 16 | AML rules | `:649-708` |
//! | 17 | slot reserve | `:710` |
//! | 18 | attempt group | `:711`, `:955-972` |
//! | 19 | attempt create (+ `attempt.transitioned` outbox) | `:725-767` |
//! | 20 | AML case | `:769-791`, `:1455-1482` |
//! | 21 | hold substatus (`AML_HOLD`, no escrow before capture) | `:801-811` |
//! | 22 | guard audit | `:813-827` |
//!
//! Everything runs in **one** transaction, the caller's: [`run_guard`] takes the `&mut
//! PgConnection` the checkout initiate route already opened (the TS `guard(request, tx)`), so the
//! link lock, the slot reservation, the attempt, the AML case and the hold substatus commit or roll
//! back with the caller's work. A refusal still persists a terminal `BLOCKED` attempt so the refusal
//! is auditable. A held attempt gets `substatus = AML_HOLD` and keeps the slot reserved; nothing is
//! escrowed before the gateway capture (GAP-015) — the engine books the escrow once the capture is
//! verified.
//!
//! The decision is [`GuardDecision`]: the attempt id/reference, the [`GuardOutcome`] (whose
//! `Debug`/`Display` form is the TS wire name `ALLOW|FLAG|HOLD|CASE_ONLY|BLOCK`), the customer
//! message code and `slot_reserved` (the engine must not reserve the slot a second time).
//!
//! ## Deviations (historical compatibility notes)
//!
//! - The guard joins the caller's transaction, so it cannot retry the `(link, idempotency key)`
//!   unique violation itself; the replay is served by the caller (the checkout route re-reads the
//!   winner after a server-side error, exactly as TS re-runs the guard after `P2002`). The stage-1
//!   pre-check answers `500 IDEMPOTENT_REPLAY` for the same reason instead of the TS `ALLOW`
//!   decision that carries the existing attempt; the checkout route recognises that code and
//!   answers the `201` replay body of the winner (`initiate_writes::run_guard_with_replay`).
//! - When the caller pins no route, the guard resolves one from the rail code (TS `resolveRoute`);
//!   the fallback is also exposed as [`resolve_route_for_rail`].
//! - The programmable velocity store is a seam ([`VelocityCounter`]); without a store the guard runs
//!   the TS SQL fallback, which is the TS behaviour when `velocityStore` is absent.
//! - `expectedMonthlyVolume` is always `None`: the TS reads it from the merchant row, which has no
//!   such column (it lives on `applications`), so the escalation never fires in TS either.
//! - The guard audit stages only fire when `requested_by_user_id` is a UUID. The public checkout
//!   initiate route passes none (TS passes none either), so there is no row to write.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};
use std::task::{Poll, Waker};
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use serde_json::{Map, Value};
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use pg_domain_flow::guards::{
    aml_block_code, block_codes, customer_messages, screening_match_block_code,
    velocity_reject_code,
};

use crate::aml::{
    evaluate_aml_rules, sla_due_at, structuring_bands, AmlEvaluationContext, AmlRuleDefinition,
    AmlRuleType, AmlSubjectType, AmlWindowStats, RiskTier, SettlementTarget, Severity,
};
use crate::error::GuardError;
use crate::money::{money_from_string, money_text, round_money};
use crate::screening::{
    build_screening_subject, normalize_identifier, parse_published_watchlist, sha256_hex,
    CompiledWatchlist, ScreeningProbe, ScreeningResult, ScreeningResultCode, ScreeningSubjectInput,
    ScreeningSubjectType,
};
use crate::velocity::{
    counter_request, matches_scope, velocity_scope_key, window_exceeded, VelocityCounter,
    VelocityEvaluation, VelocityRule, VelocityScope, VelocityScopeType, ACTIVE_ATTEMPT_STATUSES,
};

/// The platform setting that publishes the internal watch list (`AttemptGuardPipeline.ts:160`).
pub const WATCHLIST_SETTING_KEY: &str = "screening.watchlist";
/// The fail-closed switch of the hot-path screening (`:170`).
pub const SCREENING_FAIL_CLOSED_SETTING_KEY: &str = "screening.fail_closed";
/// The default of [`SCREENING_FAIL_CLOSED_SETTING_KEY`] (`:171`).
pub const DEFAULT_SCREENING_FAIL_CLOSED: bool = true;
/// The anti-self-dealing policy setting (`:191`).
pub const SELF_PAYMENT_POLICY_SETTING_KEY: &str = "SELF_PAYMENT_POLICY";
/// The default of [`SELF_PAYMENT_POLICY_SETTING_KEY`] (`:192`).
pub const DEFAULT_SELF_PAYMENT_POLICY: &str = "BLOCK";
/// Upper bound on the individual amounts the AML window returns (`repositories.ts:25`).
pub const WINDOW_AMOUNTS_IN_BAND_CAP: i64 = 1_000;

/// The customer context of an attempt (`GuardCustomerContext`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuardCustomer {
    pub phone: Option<String>,
    pub ip: Option<String>,
    pub card_alias: Option<String>,
    /// The route's customer fingerprint (`fingerprint([clientIp, userAgent, link.id])`).
    pub device_fingerprint: Option<String>,
    pub wallet_id: Option<String>,
    pub name: Option<String>,
}

/// The configuration pinned on the attempt (`GuardPinnedRoute`, design §9.1 rule 1).
#[derive(Debug, Clone, PartialEq)]
pub struct PinnedRoute {
    pub rail_id: Uuid,
    pub route_id: Uuid,
    pub credential_set_id: Uuid,
    pub gateway_version_id: Uuid,
    pub commission_profile_id: Uuid,
    /// `MERCHANT_DIRECT` | `PROVIDER_HELD` | `PLATFORM_CLEARING`.
    pub settlement_target: String,
    pub gateway_id: Uuid,
    pub mode: Option<String>,
}

/// The monetary breakdown of the attempt (`GuardAttemptAmounts`), as the caller computed it.
///
/// Every amount is the exact string the route rounded once (`toFixed(4)`); a missing value falls
/// back inside [`ResolvedAmounts::resolve`] exactly like the TS `resolveAmounts`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuardAmounts {
    pub surcharge_amount: Option<String>,
    pub total_charged_amount: Option<String>,
    pub platform_commission_amount: Option<String>,
    pub net_merchant_amount: Option<String>,
    pub gateway_fee_amount: Option<String>,
}

/// The already-masked customer fields of the caller (`customerFields`).
#[derive(Debug, Clone, PartialEq)]
pub struct GuardCustomerFields {
    pub fingerprint: String,
    pub fields: Map<String, Value>,
}

/// The guard request (`AttemptGuardRequest`).
#[derive(Debug, Clone, PartialEq)]
pub struct GuardInput {
    pub link_key: String,
    pub rail_code: String,
    pub application_id: Uuid,
    pub merchant_id: Uuid,
    pub env: String,
    /// Declared by the TS request and unused by the guard body (kept for contract parity).
    pub channel: String,
    pub mode: Option<String>,
    pub sub_mode: Option<String>,
    pub customer: GuardCustomer,
    pub idempotency_key: Option<String>,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
    /// `requestedByUserId`: the actor of the guard audit stages. The public checkout route passes
    /// none; a value that is not a UUID cannot be an `audit_log.actor_id` and writes no audit row.
    pub requested_by_user_id: Option<String>,
    /// The route the payer was offered. `None` resolves one from the rail code (TS `resolveRoute`).
    pub pinned_route: Option<PinnedRoute>,
    pub amounts: Option<GuardAmounts>,
    pub customer_fields: Option<GuardCustomerFields>,
    pub expires_at: DateTime<Utc>,
    pub grace_expires_at: DateTime<Utc>,
    pub next_check_at: DateTime<Utc>,
    /// When true, the caller immediately invokes the flow engine after guard commit (slot already
    /// reserved in Stage 18), so Stage 19 creates the attempt directly in `INITIATING` instead of
    /// `CREATED`, avoiding an extra `CREATED -> INITIATING` update and commit.
    pub start_initiating: bool,
    /// When true, the caller already checked `(link_id, idempotency_key)` before opening the guard
    /// transaction and handles `23505` unique-violation replays on concurrent races, so Stage 1
    /// skips the redundant `JOIN payment_links` pre-check.
    pub skip_replay_precheck: bool,
}

/// The TS `GuardOutcome` union (`AttemptGuardPipeline.ts:34`).
///
/// The `Debug`/`Display` form is the wire name (`ALLOW|FLAG|HOLD|CASE_ONLY|BLOCK`), which is what
/// a caller logs and what the checkout route normalises before comparing `BLOCK`/`HOLD`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuardOutcome {
    Allow,
    Flag,
    Hold,
    CaseOnly,
    Block,
}

impl GuardOutcome {
    /// The TS union name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "ALLOW",
            Self::Flag => "FLAG",
            Self::Hold => "HOLD",
            Self::CaseOnly => "CASE_ONLY",
            Self::Block => "BLOCK",
        }
    }

    /// True for the terminal refusal.
    #[must_use]
    pub fn is_block(self) -> bool {
        self == Self::Block
    }

    /// True for the AML hold (the payment continues; the money is escrowed after capture).
    #[must_use]
    pub fn is_hold(self) -> bool {
        self == Self::Hold
    }
}

impl std::fmt::Debug for GuardOutcome {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::fmt::Display for GuardOutcome {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The guard decision (`GuardDecision`).
///
/// `attempt_id`/`reference` are `Some` for every decision this crate returns: a refusal is still a
/// persisted terminal attempt. `slot_reserved` tells the caller that the link slot is held by the
/// attempt, so the engine must not reserve a second one (`checkout.ts:1460-1490`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardDecision {
    pub attempt_id: Option<Uuid>,
    pub reference: Option<String>,
    pub outcome: GuardOutcome,
    pub customer_message_code: String,
    pub slot_reserved: bool,
}

impl GuardDecision {
    fn for_attempt(
        attempt: &CreatedAttempt,
        outcome: GuardOutcome,
        customer_message_code: &str,
        slot_reserved: bool,
    ) -> Self {
        Self {
            attempt_id: Some(attempt.id),
            reference: Some(attempt.reference.clone()),
            outcome,
            customer_message_code: customer_message_code.to_owned(),
            slot_reserved,
        }
    }
}

/// The injectable parts of the guard: the screening provider and an optional velocity store.
pub struct GuardContext<'a> {
    pub screening: &'a mut dyn ScreeningProbe,
    pub velocity: Option<&'a dyn VelocityCounter>,
}

impl<'a> GuardContext<'a> {
    /// A context with one screening provider and no velocity store.
    #[must_use]
    pub fn new(screening: &'a mut dyn ScreeningProbe) -> Self {
        Self {
            screening,
            velocity: None,
        }
    }

    /// Adds the programmable velocity store (TS `velocityStore`).
    #[must_use]
    pub fn with_velocity(mut self, velocity: &'a dyn VelocityCounter) -> Self {
        self.velocity = Some(velocity);
        self
    }
}

/// The anti-self-dealing policy (`SelfPaymentPolicy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfPaymentPolicy {
    Block,
    Allow,
}

/// `screeningFailClosedFromSetting`.
#[must_use]
pub fn screening_fail_closed_from_setting(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Object(map)) => map
            .get("failClosed")
            .or_else(|| map.get("fail_closed"))
            .and_then(Value::as_bool)
            .unwrap_or(DEFAULT_SCREENING_FAIL_CLOSED),
        _ => DEFAULT_SCREENING_FAIL_CLOSED,
    }
}

/// `selfPaymentPolicyFromSetting`.
#[must_use]
pub fn self_payment_policy_from_setting(value: Option<&Value>) -> SelfPaymentPolicy {
    let raw = match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Object(map)) => map.get("policy").and_then(Value::as_str).map(str::to_owned),
        _ => None,
    };
    match raw.map(|text| text.trim().to_ascii_uppercase()) {
        Some(policy) if policy == "ALLOW" || policy == "PERMIT" || policy == "OFF" => {
            SelfPaymentPolicy::Allow
        }
        _ => SelfPaymentPolicy::Block,
    }
}

/// The monetary breakdown of the attempt (`ResolvedAmounts`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedAmounts {
    requested: Decimal,
    surcharge: Decimal,
    total_charged: Decimal,
    commission: Decimal,
    net: Decimal,
    gateway_fee: Option<Decimal>,
}

/// `moneyFromDecimal` of one route amount: an unparseable value is the TS `400 INVALID_AMOUNT`
/// (`money.ts:13-14`), never a silent zero.
fn parse_amount(raw: &str) -> Result<Decimal, GuardError> {
    money_from_string(raw).ok_or_else(|| GuardError::invalid_amount(raw))
}

fn parse_optional_amount(raw: Option<&str>) -> Result<Option<Decimal>, GuardError> {
    match raw {
        Some(value) => parse_amount(value).map(Some),
        None => Ok(None),
    }
}

impl ResolvedAmounts {
    /// `resolveAmounts`: the caller's amounts win; a missing one falls back to the link amount,
    /// exactly like the TS helper (`AttemptGuardPipeline.ts:1413-1431`).
    fn resolve(requested: Decimal, amounts: Option<&GuardAmounts>) -> Result<Self, GuardError> {
        let requested = round_money(requested);
        let surcharge = match amounts.and_then(|value| value.surcharge_amount.as_deref()) {
            Some(raw) => parse_amount(raw)?,
            None => Decimal::ZERO,
        };
        let total_charged = match amounts.and_then(|value| value.total_charged_amount.as_deref()) {
            Some(raw) => parse_amount(raw)?,
            None => requested + surcharge,
        };
        let commission = match amounts.and_then(|value| value.platform_commission_amount.as_deref())
        {
            Some(raw) => parse_amount(raw)?,
            None => Decimal::ZERO,
        };
        let net = match amounts.and_then(|value| value.net_merchant_amount.as_deref()) {
            Some(raw) => parse_amount(raw)?,
            None => {
                if total_charged > commission {
                    total_charged - commission
                } else {
                    Decimal::ZERO
                }
            }
        };
        let gateway_fee =
            parse_optional_amount(amounts.and_then(|value| value.gateway_fee_amount.as_deref()))?;
        Ok(Self {
            requested,
            surcharge,
            total_charged,
            commission,
            net,
            gateway_fee,
        })
    }
}

/// The pinned route (`ResolvedRoute`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedRoute {
    rail_id: Uuid,
    route_id: Uuid,
    credential_set_id: Uuid,
    gateway_version_id: Uuid,
    commission_profile_id: Uuid,
    mode: String,
}

impl ResolvedRoute {
    /// `String(pinned.mode ?? request.mode ?? "OTP_PULL")`.
    fn from_pinned(pinned: &PinnedRoute, request_mode: Option<&str>) -> Self {
        let mode = pinned
            .mode
            .as_deref()
            .filter(|mode| !mode.is_empty())
            .or(request_mode.filter(|mode| !mode.is_empty()))
            .unwrap_or("OTP_PULL")
            .to_owned();
        Self {
            rail_id: pinned.rail_id,
            route_id: pinned.route_id,
            credential_set_id: pinned.credential_set_id,
            gateway_version_id: pinned.gateway_version_id,
            commission_profile_id: pinned.commission_profile_id,
            mode,
        }
    }
}

/// The attempt mode: `request.mode ?? route.mode`.
fn attempt_mode<'a>(input: &'a GuardInput, route: &'a ResolvedRoute) -> &'a str {
    input
        .mode
        .as_deref()
        .filter(|mode| !mode.is_empty())
        .unwrap_or(route.mode.as_str())
}

// ---------------------------------------------------------------------------------------------
// Row shapes. Every SELECT casts an enum column to text, so the mapping never depends on
// `sqlx::Type` names and an unexpected value is a typed refusal rather than a decode error.
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, sqlx::FromRow)]
struct LinkRow {
    id: Uuid,
    application_id: Uuid,
    application_status: Option<String>,
    application_merchant_id: Option<Uuid>,
    wallet_id: Uuid,
    wallet_status: Option<String>,
    wallet_merchant_id: Option<Uuid>,
    wallet_currency: Option<String>,
    wallet_gl_account_id: Option<Uuid>,
    amount: Decimal,
    currency: String,
    fee_bearer: String,
    infinite_use: bool,
    use_count: i32,
    confirmed_count: i32,
    active_locked_count: i32,
    state: String,
    expires_at: Option<NaiveDateTime>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MerchantRow {
    id: Uuid,
    legal_name: String,
    trade_name: Option<String>,
    tax_id: Option<String>,
    registration_no: Option<String>,
    status: String,
    risk_tier: String,
    country: Option<String>,
    commission_receivable_ceiling: Option<Decimal>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct CreatedAttempt {
    id: Uuid,
    created_at: NaiveDateTime,
    reference: String,
    status: String,
    currency: String,
    total_charged_amount: Decimal,
    net_merchant_amount: Decimal,
    route_id: Uuid,
    substatus: Option<String>,
}

const LINK_COLUMNS: &str = "pl.id, pl.application_id, a.status::text AS application_status, \
     a.merchant_id AS application_merchant_id, \
     pl.wallet_id, w.status::text AS wallet_status, w.merchant_id AS wallet_merchant_id, \
     w.currency::text AS wallet_currency, w.gl_account_id AS wallet_gl_account_id, \
     pl.amount, pl.currency::text AS currency, pl.fee_bearer::text AS fee_bearer, pl.infinite_use, \
     pl.use_count, pl.confirmed_count, pl.active_locked_count, pl.state::text AS state, pl.expires_at";

const MERCHANT_COLUMNS: &str = "m.id, m.legal_name, m.trade_name, m.tax_id, m.registration_no, \
     m.status::text AS status, m.risk_tier::text AS risk_tier, m.country::text AS country, \
     m.commission_receivable_ceiling";

const ATTEMPT_INSERT: &str = "INSERT INTO payment_attempts (\
       id, updated_at, reference, idempotency_key, link_id, attempt_group_id, application_id, \
       merchant_id, rail_id, route_id, credential_set_id, gateway_version_id, commission_profile_id, \
       env, mode, sub_mode, status, substatus, requested_amount, surcharge_amount, total_charged_amount, \
       gateway_fee_amount, platform_commission_amount, net_merchant_amount, fee_bearer, settlement_target, \
       wallet_id, wallet_gl_account_id, currency, customer_fields_masked, context_ciphertext, client_ip, \
       user_agent, expires_at, grace_expires_at, next_check_at, terminal_at\
     ) VALUES (\
       $1, now(), $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13::\"GatewayEnvironmentType\", \
       $14, $15, $16::\"AttemptStatus\", $17, $18, $19, $20, $21, $22, $23, $24::\"FeeBearer\", \
       $25::\"SettlementTarget\", $26, $27, $28, $29::jsonb, '', $30, $31, $32, $33, $34, $35\
     ) RETURNING id, created_at, reference, status::text AS status, currency::text AS currency, \
       total_charged_amount, net_merchant_amount, route_id, substatus";

/// The attempt to insert (`PaymentRepository.createAttempt` data).
struct NewAttempt<'a> {
    reference: &'a str,
    idempotency_key: Option<&'a str>,
    link_id: Uuid,
    attempt_group_id: Uuid,
    application_id: Uuid,
    merchant_id: Uuid,
    rail_id: Uuid,
    route_id: Uuid,
    credential_set_id: Uuid,
    gateway_version_id: Uuid,
    commission_profile_id: Uuid,
    env: &'a str,
    mode: &'a str,
    sub_mode: Option<&'a str>,
    status: &'a str,
    substatus: Option<&'a str>,
    requested_amount: Decimal,
    surcharge_amount: Decimal,
    total_charged_amount: Decimal,
    gateway_fee_amount: Option<Decimal>,
    platform_commission_amount: Decimal,
    net_merchant_amount: Decimal,
    fee_bearer: &'a str,
    settlement_target: &'a str,
    wallet_id: Option<Uuid>,
    wallet_gl_account_id: Option<Uuid>,
    currency: &'a str,
    customer_fields_masked: Value,
    client_ip: Option<&'a str>,
    user_agent: Option<&'a str>,
    expires_at: NaiveDateTime,
    grace_expires_at: NaiveDateTime,
    next_check_at: Option<NaiveDateTime>,
    terminal_at: Option<NaiveDateTime>,
}

/// The environment enum value, validated before it reaches the database.
fn environment_value(raw: &str) -> Result<&'static str, GuardError> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "LIVE" => Ok("LIVE"),
        "SANDBOX" => Ok("SANDBOX"),
        _ => Err(GuardError::new(
            500,
            "SERVER_ERROR",
            "Internal server error",
        )),
    }
}

/// `Date.now().toString(36).toUpperCase()`.
fn base36(mut value: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".to_owned();
    }
    let mut buffer = Vec::new();
    while value > 0 {
        let index = usize::try_from(value % 36).unwrap_or(0);
        buffer.push(DIGITS[index.min(DIGITS.len() - 1)] as char);
        value /= 36;
    }
    buffer.iter().rev().collect::<String>().to_uppercase()
}

/// `PA-<base36(now)>-<10 upper hex of a random UUID>` (`buildReference`).
///
/// TS uses `randomUUID()` (v4) for the suffix, so two references of the same millisecond still
/// differ; a v7 id would put the timestamp in the first ten hex characters and collide.
#[must_use]
fn build_reference(now_millis: u64) -> String {
    let suffix = Uuid::new_v4().simple().to_string().to_uppercase();
    let short: String = suffix.chars().take(10).collect();
    format!("PA-{}-{}", base36(now_millis), short)
}

/// `toISOString()` (`YYYY-MM-DDTHH:MM:SS.sssZ`).
#[must_use]
fn js_iso(value: NaiveDateTime) -> String {
    format!("{}Z", value.format("%Y-%m-%dT%H:%M:%S%.3f"))
}

fn naive_now() -> NaiveDateTime {
    let now = Utc::now().naive_utc();
    now.with_nanosecond_precision()
}

trait MillisecondPrecision {
    fn with_nanosecond_precision(self) -> Self;
}

impl MillisecondPrecision for NaiveDateTime {
    fn with_nanosecond_precision(self) -> Self {
        let nanos = self.and_utc().timestamp_subsec_nanos();
        self - Duration::nanoseconds(i64::from(nanos % 1_000_000))
    }
}

/// True when the deployment writes the audit outbox as well as the compatibility row
/// (`writeAudit.ts:58`: only with a dedicated audit database).
fn audit_outbox_enabled() -> bool {
    std::env::var_os("AUDIT_DATABASE_URL").is_some()
}

/// Runs the guard **inside the caller's transaction**.
///
/// The caller (the checkout initiate route) opens the transaction, sets the statement budget and
/// commits; this function never begins or commits one, so the slot reservation, the attempt, the
/// AML case and the hold substatus commit or roll back with the caller's work (design §9.1 rule 2).
///
/// It uses the default screening provider (the platform watch list read from Platform Settings) and
/// the SQL velocity window — the TS defaults when no velocity store is configured.
pub async fn run_guard(
    connection: &mut PgConnection,
    input: &GuardInput,
) -> Result<GuardDecision, GuardError> {
    let mut provider = crate::screening::InternalWatchlistProvider::default();
    let mut context = GuardContext::new(&mut provider);
    run_guard_with(connection, input, &mut context).await
}

/// Runs the guard on the caller's connection with injected providers.
///
/// A concurrent request with the same `(link, idempotency key)` cannot be retried here: the
/// caller's transaction is already aborted by the unique violation. The guard surfaces it as a
/// `500 SERVER_ERROR` (the TS `P2002` never escapes `AttemptGuardPipeline.guard` either — the caller
/// re-runs the guard, and the replay lookup then finds the winner, `checkout.ts:1421-1432`).
pub async fn run_guard_with(
    connection: &mut PgConnection,
    input: &GuardInput,
    context: &mut GuardContext<'_>,
) -> Result<GuardDecision, GuardError> {
    let now = naive_now();
    let decision = guard_in_tx(connection, input, context, now).await?;
    tracing::debug!(
        outcome = decision.outcome.as_str(),
        attempt_id = decision.attempt_id.map(|id| id.to_string()),
        slot_reserved = decision.slot_reserved,
        "attempt guard decision"
    );
    Ok(decision)
}

/// The guard transaction body. Every stage is the TS stage, in the TS order.
///
/// The caller owns the transaction; a refusal still writes its terminal `BLOCKED` attempt and then
/// returns the decision, so the caller commits the evidence with its own work.
async fn guard_in_tx(
    conn: &mut PgConnection,
    input: &GuardInput,
    context: &mut GuardContext<'_>,
    now: NaiveDateTime,
) -> Result<GuardDecision, GuardError> {
    let env = environment_value(&input.env)?;
    let idempotency_key = input
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned);
    let actor = input
        .requested_by_user_id
        .as_deref()
        .and_then(|raw| Uuid::parse_str(raw.trim()).ok());
    let client_ip = input
        .client_ip
        .clone()
        .or_else(|| input.customer.ip.clone())
        .filter(|value| !value.is_empty());
    let client_phone = input
        .customer
        .phone
        .as_deref()
        .map(normalize_identifier)
        .filter(|value| !value.is_empty());
    let card_alias = input
        .customer
        .card_alias
        .clone()
        .filter(|value| !value.is_empty());
    let device_fingerprint = input
        .customer
        .device_fingerprint
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    // Stage 1: an idempotent replay never creates a second attempt for the same key. The caller
    // serves the existing attempt (the checkout route re-reads `(link, idempotency key)` when the
    // guard answers with a server-side error), so this is a refusal, not a decision.
    if !input.skip_replay_precheck {
        if let Some(key) = idempotency_key.as_deref() {
            if idempotent_replay_exists(conn, &input.link_key, key).await? {
                tracing::debug!(stage = "IDEMPOTENT_REPLAY", "guard replay");
                return Err(GuardError::idempotent_replay());
            }
        }
    }

    // Stage 2: the link row lock serialises the slot decision across cluster nodes.
    let link = lock_link_by_key(conn, &input.link_key).await?;
    let Some(link) = link else {
        return Err(GuardError::payment_link_not_found());
    };
    // Stage 3: state and expiry.
    if link.state != "PENDING" {
        return Err(GuardError::payment_link_not_available());
    }
    if link.expires_at.is_some_and(|expires| expires <= now) {
        return Err(GuardError::payment_link_expired());
    }
    // Stage 4: a suspended application or a frozen wallet takes in no payment.
    assert_commerce_active(conn, input.application_id, &link).await?;
    // Stage 5: the merchant of the request/link.
    let merchant = resolve_merchant(conn, input.application_id, input.merchant_id).await?;
    let Some(merchant) = merchant else {
        return Err(GuardError::merchant_not_found());
    };
    let risk_tier = RiskTier::parse(&merchant.risk_tier).unwrap_or(RiskTier::Standard);
    // Stage 6: the pinned route (or the resolved one for a caller that has no route yet).
    let route = resolve_route(
        conn,
        input,
        merchant.id,
        link.amount,
        &merchant.risk_tier,
        &input.link_key,
        now,
    )
    .await?;
    // Stage 7: the amounts the caller resolved from the commission profile and the cost model.
    let amounts = ResolvedAmounts::resolve(link.amount, input.amounts.as_ref())?;
    let currency = link.currency.clone();
    // Stage 8: the settlement target.
    let settlement_target = resolve_settlement_target_for(conn, input).await?;

    // Stage 9: the merchant posture (status, then the receivable ceiling).
    let posture = merchant_posture(conn, &merchant, settlement_target, &currency).await?;
    if let Some(reason) = posture {
        return block(
            conn,
            actor,
            &BlockRequest {
                link: &link,
                merchant: &merchant,
                input,
                route: &route,
                amounts: &amounts,
                currency: &currency,
                env,
                reason,
                velocity_rule_ids: Vec::new(),
                client_ip: client_ip.as_deref(),
                client_phone: client_phone.as_deref(),
                device_fingerprint,
                now,
            },
        )
        .await;
    }

    // Stage 10: the link slot.
    if !link.infinite_use && link.confirmed_count + link.active_locked_count >= link.use_count {
        return block(
            conn,
            actor,
            &BlockRequest {
                link: &link,
                merchant: &merchant,
                input,
                route: &route,
                amounts: &amounts,
                currency: &currency,
                env,
                reason: block_codes::PAYMENT_LINK_SLOT_UNAVAILABLE.to_owned(),
                velocity_rule_ids: Vec::new(),
                client_ip: client_ip.as_deref(),
                client_phone: client_phone.as_deref(),
                device_fingerprint,
                now,
            },
        )
        .await;
    }

    // Stage 11: a merchant wallet paying its own link.
    let self_payment =
        is_self_payment(conn, &merchant, &link, input.customer.wallet_id.as_deref()).await?;
    let self_payment_blocked = if self_payment {
        self_payment_policy(conn).await? == SelfPaymentPolicy::Block
    } else {
        false
    };
    if self_payment_blocked {
        return block(
            conn,
            actor,
            &BlockRequest {
                link: &link,
                merchant: &merchant,
                input,
                route: &route,
                amounts: &amounts,
                currency: &currency,
                env,
                reason: block_codes::SELF_PAYMENT_NOT_ALLOWED.to_owned(),
                velocity_rule_ids: Vec::new(),
                client_ip: client_ip.as_deref(),
                client_phone: client_phone.as_deref(),
                device_fingerprint,
                now,
            },
        )
        .await;
    }

    // Stage 12: publish the platform watch list before the hot path screens against it.
    publish_platform_watchlist(conn, context.screening).await?;

    // Stage 13: the hot-path screen; an unavailable provider is never a clean result.
    let mut screening = Some(screen_hot_path(
        context.screening,
        &merchant,
        &input.customer,
        client_phone.as_deref(),
        card_alias.as_deref(),
    ));
    if screening
        .as_ref()
        .is_some_and(|result| result.result == ScreeningResultCode::Error)
    {
        if screening_fail_closed(conn).await? {
            return block(
                conn,
                actor,
                &BlockRequest {
                    link: &link,
                    merchant: &merchant,
                    input,
                    route: &route,
                    amounts: &amounts,
                    currency: &currency,
                    env,
                    reason: block_codes::SCREENING_UNAVAILABLE.to_owned(),
                    velocity_rule_ids: Vec::new(),
                    client_ip: client_ip.as_deref(),
                    client_phone: client_phone.as_deref(),
                    device_fingerprint,
                    now,
                },
            )
            .await;
        }
        // The deployment explicitly opted into the degraded mode: no screening result at all.
        screening = None;
    }

    // Stage 14: a confirmed sanctions match is a terminal block.
    if let Some(result) = screening.as_ref() {
        if result.result == ScreeningResultCode::ConfirmedMatch {
            if let Some(list_type) = result
                .matches
                .iter()
                .find(|hit| hit.list_type == crate::screening::ScreeningListType::Sanctions)
                .map(|hit| hit.list_type)
            {
                let reason = screening_match_block_code(list_type.as_str());
                return block(
                    conn,
                    actor,
                    &BlockRequest {
                        link: &link,
                        merchant: &merchant,
                        input,
                        route: &route,
                        amounts: &amounts,
                        currency: &currency,
                        env,
                        reason,
                        velocity_rule_ids: Vec::new(),
                        client_ip: client_ip.as_deref(),
                        client_phone: client_phone.as_deref(),
                        device_fingerprint,
                        now,
                    },
                )
                .await;
            }
        }
    }

    // Stage 15: velocity rules.
    let velocity_scope = VelocityScope {
        merchant_id: merchant.id,
        application_id: link.application_id,
        link_id: link.id,
        rail_code: input.rail_code.clone(),
        client_ip: client_ip.clone(),
        client_phone: client_phone.clone(),
        card_alias: card_alias.clone(),
        currency: currency.clone(),
    };
    let velocity_rules = load_velocity_rules(conn).await?;
    let velocity = evaluate_velocity(
        conn,
        context,
        &velocity_rules,
        &velocity_scope,
        route.rail_id,
        amounts.total_charged,
        now,
    )
    .await?;
    let rejected: Vec<&VelocityEvaluation> = velocity
        .iter()
        .filter(|evaluation| {
            evaluation.exceeded && evaluation.rule.action == crate::velocity::VelocityAction::Reject
        })
        .collect();
    let flagged: Vec<&VelocityEvaluation> = velocity
        .iter()
        .filter(|evaluation| {
            evaluation.exceeded && evaluation.rule.action == crate::velocity::VelocityAction::Flag
        })
        .collect();
    let flagged_rule_ids: Vec<String> = flagged
        .iter()
        .map(|evaluation| evaluation.rule.id.to_string())
        .collect();
    let rejected_rule_ids: Vec<String> = rejected
        .iter()
        .map(|evaluation| evaluation.rule.id.to_string())
        .collect();
    if let Some(first) = rejected.first() {
        let reason = velocity_reject_code(&first.rule.id.to_string());
        return block(
            conn,
            actor,
            &BlockRequest {
                link: &link,
                merchant: &merchant,
                input,
                route: &route,
                amounts: &amounts,
                currency: &currency,
                env,
                reason,
                velocity_rule_ids: rejected_rule_ids,
                client_ip: client_ip.as_deref(),
                client_phone: client_phone.as_deref(),
                device_fingerprint,
                now,
            },
        )
        .await;
    }

    // Stage 16: the AML rules over the merchant window.
    let aml_rules = load_aml_rules(conn).await?;
    let bands = structuring_bands(&aml_rules, now);
    let window = collect_aml_window_stats(
        conn,
        merchant.id,
        link.application_id,
        &currency,
        now - Duration::hours(24),
        &bands,
    )
    .await?;
    let open_cases = count_open_aml_cases(conn, merchant.id).await?;
    let aml_context = AmlEvaluationContext {
        subject_type: AmlSubjectType::PaymentAttempt,
        subject_id: link.id.to_string(),
        merchant_id: merchant.id,
        amount: amounts.total_charged,
        currency: currency.clone(),
        rail_code: Some(input.rail_code.clone()),
        risk_tier,
        settlement_target,
        counterparty_country: merchant.country.clone(),
        window_stats: std::sync::Arc::clone(&window),
        // The TS reads `merchant.expectedMonthlyVolume`, which is not a merchant column.
        expected_monthly_volume: None,
        open_case_count: open_cases,
        velocity_flagged: !flagged.is_empty(),
        screening_result: screening.as_ref().map(|result| result.result),
        screening_list_type: screening
            .as_ref()
            .and_then(|result| result.matches.first())
            .map(|hit| hit.list_type),
        now,
    };
    let aml = evaluate_aml_rules(&aml_rules, &aml_context);
    if aml.effective_action == Some(crate::aml::AmlAction::Block) {
        let code = aml
            .hits
            .first()
            .map_or_else(|| "UNKNOWN".to_owned(), |hit| hit.rule_code.clone());
        let reason = aml_block_code(&code);
        return block(
            conn,
            actor,
            &BlockRequest {
                link: &link,
                merchant: &merchant,
                input,
                route: &route,
                amounts: &amounts,
                currency: &currency,
                env,
                reason,
                velocity_rule_ids: flagged_rule_ids,
                client_ip: client_ip.as_deref(),
                client_phone: client_phone.as_deref(),
                device_fingerprint,
                now,
            },
        )
        .await;
    }

    // Stage 17: reserve the slot (only after every rule passed).
    sqlx::query(
        "UPDATE payment_links SET active_locked_count = GREATEST(0, active_locked_count + 1) \
         WHERE id = $1",
    )
    .bind(link.id)
    .execute(&mut *conn)
    .await
    .map_err(GuardError::from)?;

    // Stage 18: the attempt group of `(link, customer fingerprint)`.
    let attempt_group_id = resolve_attempt_group(
        conn,
        link.id,
        device_fingerprint,
        client_phone.as_deref(),
        client_ip.as_deref(),
    )
    .await?;

    // A held attempt waits for its case, so it outlives the payment session.
    let hold_severity = aml.severity.unwrap_or(Severity::Medium);
    let held = aml.effective_action == Some(crate::aml::AmlAction::Hold);
    let attempt_expires_at = if held {
        now + Duration::hours(crate::aml::sla_hours_for_severity(hold_severity))
    } else {
        input.expires_at.naive_utc()
    };
    let requested_grace = input.grace_expires_at.naive_utc();
    let attempt_grace_expires_at = if requested_grace > attempt_expires_at {
        requested_grace
    } else {
        attempt_expires_at + Duration::hours(24)
    };

    let mut customer_fields = Map::new();
    customer_fields.insert(
        "phone".to_owned(),
        client_phone.clone().map_or(Value::Null, Value::String),
    );
    customer_fields.insert(
        "ip".to_owned(),
        client_ip.clone().map_or(Value::Null, Value::String),
    );
    customer_fields.insert(
        "card_alias".to_owned(),
        card_alias.clone().map_or(Value::Null, Value::String),
    );
    customer_fields.insert(
        "device_fingerprint".to_owned(),
        device_fingerprint.map_or(Value::Null, |value| Value::String(value.to_owned())),
    );
    customer_fields.insert(
        "walletId".to_owned(),
        input
            .customer
            .wallet_id
            .clone()
            .map_or(Value::Null, Value::String),
    );
    if let Some(fields) = input.customer_fields.as_ref() {
        customer_fields.insert(
            "fingerprint".to_owned(),
            Value::String(fields.fingerprint.clone()),
        );
        customer_fields.insert("fields".to_owned(), Value::Object(fields.fields.clone()));
    }

    // Stage 19: create the attempt with the pinned configuration.
    let reference = build_reference(u64::try_from(now.and_utc().timestamp_millis()).unwrap_or(0));
    let attempt = insert_attempt(
        conn,
        &NewAttempt {
            reference: &reference,
            idempotency_key: idempotency_key.as_deref(),
            link_id: link.id,
            attempt_group_id,
            application_id: link.application_id,
            merchant_id: merchant.id,
            rail_id: route.rail_id,
            route_id: route.route_id,
            credential_set_id: route.credential_set_id,
            gateway_version_id: route.gateway_version_id,
            commission_profile_id: route.commission_profile_id,
            env,
            mode: attempt_mode(input, &route),
            sub_mode: input.sub_mode.as_deref(),
            status: if input.start_initiating {
                "INITIATING"
            } else {
                "CREATED"
            },
            substatus: if held { Some("AML_HOLD") } else { None },
            requested_amount: amounts.requested,
            surcharge_amount: amounts.surcharge,
            total_charged_amount: amounts.total_charged,
            gateway_fee_amount: amounts.gateway_fee,
            platform_commission_amount: amounts.commission,
            net_merchant_amount: amounts.net,
            fee_bearer: &link.fee_bearer,
            settlement_target: settlement_target.as_str(),
            wallet_id: Some(link.wallet_id),
            wallet_gl_account_id: link.wallet_gl_account_id,
            currency: &currency,
            customer_fields_masked: Value::Object(customer_fields),
            client_ip: client_ip.as_deref(),
            user_agent: input.user_agent.as_deref(),
            expires_at: attempt_expires_at,
            grace_expires_at: attempt_grace_expires_at,
            next_check_at: if held {
                None
            } else {
                Some(input.next_check_at.naive_utc())
            },
            terminal_at: None,
        },
    )
    .await?;

    // Stage 20: the AML case of a rule hit or a non-clear screening.
    let screening_match = screening.as_ref().filter(|result| {
        result.result != ScreeningResultCode::Clear && result.result != ScreeningResultCode::Error
    });
    let severity = aml.severity;
    if !aml.hits.is_empty() || screening_match.is_some() {
        let trigger_reason = if aml.hits.is_empty() {
            let list_type = screening_match
                .and_then(|result| result.matches.first())
                .map_or_else(
                    || "UNKNOWN".to_owned(),
                    |hit| hit.list_type.as_str().to_owned(),
                );
            let code = screening_match.map_or("ERROR", |result| result.result.as_str());
            format!("SCREENING_{code}:{list_type}")
        } else {
            format!(
                "AML_RULE:{}",
                aml.hits
                    .iter()
                    .map(|hit| hit.rule_code.clone())
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        let case_severity = severity.unwrap_or(Severity::Medium);
        let first_hit = aml.hits.first();
        insert_aml_case(
            conn,
            &AmlCaseInput {
                subject_type: AmlSubjectType::PaymentAttempt,
                subject_id: attempt.id.to_string(),
                trigger_reason,
                severity: case_severity,
                severity_inputs: aml.severity_inputs.as_slice(),
                rule_id: first_hit.map(|hit| hit.rule_id),
                rule_version: first_hit.map(|hit| hit.rule_version),
                now,
            },
        )
        .await?;
    }

    // Stage 21: `substatus = AML_HOLD` and `next_check_at = NULL` were written directly in Stage 19
    // `insert_attempt`; nothing is escrowed before capture.

    // Stage 22: the guard audit, when a caller supplied an actor.
    if let Some(actor) = actor {
        let mut after = Map::new();
        let audit_outcome = aml.effective_action.map_or_else(
            || {
                if flagged.is_empty() {
                    "ALLOW".to_owned()
                } else {
                    "FLAG".to_owned()
                }
            },
            |action| action.as_str().to_owned(),
        );
        after.insert("outcome".to_owned(), Value::String(audit_outcome));
        after.insert(
            "aml_hits".to_owned(),
            Value::Array(
                aml.hits
                    .iter()
                    .map(|hit| Value::String(hit.rule_code.clone()))
                    .collect(),
            ),
        );
        after.insert(
            "velocity_rules".to_owned(),
            Value::Array(
                flagged_rule_ids
                    .iter()
                    .map(|id| Value::String(id.clone()))
                    .collect(),
            ),
        );
        after.insert(
            "settlement_target".to_owned(),
            Value::String(settlement_target.as_str().to_owned()),
        );
        write_audit(
            conn,
            actor,
            "ATTEMPT_GUARD_EVALUATED",
            "PAYMENT_ATTEMPT",
            &attempt.id.to_string(),
            Value::Object(after),
        )
        .await?;
    }

    let (outcome, customer_message_code) = if held {
        (GuardOutcome::Hold, customer_messages::PAYMENT_UNDER_REVIEW)
    } else if aml.effective_action == Some(crate::aml::AmlAction::CaseOnly) {
        (
            GuardOutcome::CaseOnly,
            customer_messages::PAYMENT_UNDER_REVIEW,
        )
    } else if !flagged.is_empty() {
        (GuardOutcome::Flag, customer_messages::OK)
    } else {
        (GuardOutcome::Allow, customer_messages::OK)
    };
    Ok(GuardDecision::for_attempt(
        &attempt,
        outcome,
        customer_message_code,
        true,
    ))
}

/// The inputs of one blocked-attempt write (`createBlockedAttempt`).
struct BlockRequest<'a> {
    link: &'a LinkRow,
    merchant: &'a MerchantRow,
    input: &'a GuardInput,
    route: &'a ResolvedRoute,
    amounts: &'a ResolvedAmounts,
    currency: &'a str,
    env: &'a str,
    reason: String,
    velocity_rule_ids: Vec<String>,
    client_ip: Option<&'a str>,
    client_phone: Option<&'a str>,
    device_fingerprint: Option<&'a str>,
    now: NaiveDateTime,
}

/// Creates the terminal `BLOCKED` attempt of a refusal and answers the customer decision.
async fn block(
    conn: &mut PgConnection,
    actor: Option<Uuid>,
    request: &BlockRequest<'_>,
) -> Result<GuardDecision, GuardError> {
    let attempt_group_id = resolve_attempt_group(
        conn,
        request.link.id,
        request.device_fingerprint,
        request.client_phone,
        request.client_ip,
    )
    .await?;
    let reference =
        build_reference(u64::try_from(request.now.and_utc().timestamp_millis()).unwrap_or(0));
    // The blocked attempt carries the key too: a retry of the same request is a replay of the
    // refusal, not a second terminal attempt (`createBlockedAttempt` passes it).
    let blocked_key = request
        .input
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty());
    let attempt = insert_attempt(
        conn,
        &NewAttempt {
            reference: &reference,
            idempotency_key: blocked_key,
            link_id: request.link.id,
            attempt_group_id,
            application_id: request.link.application_id,
            merchant_id: request.merchant.id,
            rail_id: request.route.rail_id,
            route_id: request.route.route_id,
            credential_set_id: request.route.credential_set_id,
            gateway_version_id: request.route.gateway_version_id,
            commission_profile_id: request.route.commission_profile_id,
            env: request.env,
            mode: attempt_mode(request.input, request.route),
            sub_mode: request.input.sub_mode.as_deref(),
            status: "BLOCKED",
            substatus: Some(request.reason.as_str()),
            requested_amount: request.amounts.requested,
            surcharge_amount: request.amounts.surcharge,
            total_charged_amount: request.amounts.total_charged,
            gateway_fee_amount: None,
            platform_commission_amount: request.amounts.commission,
            net_merchant_amount: request.amounts.net,
            fee_bearer: "MERCHANT_ABSORBS",
            settlement_target: SettlementTarget::PlatformClearing.as_str(),
            wallet_id: Some(request.link.wallet_id),
            wallet_gl_account_id: request.link.wallet_gl_account_id,
            currency: request.currency,
            customer_fields_masked: Value::Object(Map::new()),
            client_ip: None,
            user_agent: None,
            expires_at: request.input.expires_at.naive_utc(),
            grace_expires_at: request.input.expires_at.naive_utc() + Duration::hours(24),
            next_check_at: None,
            terminal_at: Some(request.now),
        },
    )
    .await?;
    if let Some(actor) = actor {
        let mut after = Map::new();
        after.insert("reason".to_owned(), Value::String(request.reason.clone()));
        after.insert(
            "velocity_rules".to_owned(),
            Value::Array(
                request
                    .velocity_rule_ids
                    .iter()
                    .map(|id| Value::String(id.clone()))
                    .collect(),
            ),
        );
        write_audit(
            conn,
            actor,
            "ATTEMPT_BLOCKED",
            "PAYMENT_ATTEMPT",
            &attempt.id.to_string(),
            Value::Object(after),
        )
        .await?;
    }
    let code = if request.reason == block_codes::PAYMENT_LINK_SLOT_UNAVAILABLE {
        customer_messages::PAYMENT_IN_PROGRESS
    } else {
        customer_messages::PAYMENT_CANNOT_BE_PROCESSED
    };
    Ok(GuardDecision::for_attempt(
        &attempt,
        GuardOutcome::Block,
        code,
        false,
    ))
}

const PINNED_ROUTE_AVAILABILITY_SQL: &str = r#"
SELECT 1
  FROM rail_routes rr
  JOIN gateways g ON g.id = rr.gateway_id
 WHERE rr.id = $1::uuid
   AND rr.gateway_id = $2::uuid
   AND rr.status = 'ACTIVE'
   AND g.status = 'LIVE'
   AND (CASE WHEN g.health_override_state IS NOT NULL
              AND (g.health_override_expires_at IS NULL
                   OR g.health_override_expires_at > (now() AT TIME ZONE 'UTC'))
             THEN g.health_override_state
             ELSE COALESCE(g.health_computed_state, g.health_state) END) <> 'OPEN_BREAKER'
   AND (CASE WHEN rr.health_override_state IS NOT NULL
              AND (rr.health_override_expires_at IS NULL
                   OR rr.health_override_expires_at > (now() AT TIME ZONE 'UTC'))
             THEN rr.health_override_state
             ELSE COALESCE(rr.health_computed_state, rr.health_state) END) <> 'OPEN_BREAKER'
 LIMIT 1
"#;

/// The route of the request: the pinned one, or the first eligible one of the rail code.
///
/// The merchant is the one the guard resolved (the request's merchant, else the application's), not
/// the id the caller passed: when the requested merchant does not exist and the application belongs
/// to another one, the commission profile has to be looked up for the merchant that actually owns
/// the link (TS `resolveRoute(tx, request, merchant.id, applicationId)`).
async fn resolve_route(
    conn: &mut PgConnection,
    input: &GuardInput,
    merchant_id: Uuid,
    amount: Decimal,
    risk_tier: &str,
    canary_key: &str,
    now: NaiveDateTime,
) -> Result<ResolvedRoute, GuardError> {
    let request_mode = input.mode.as_deref();
    if let Some(pinned) = input.pinned_route.as_ref() {
        // Re-check live gateway/route availability under the guard transaction. The checkout
        // visible-rails metadata is cached for a couple of seconds; a suspension or an opened
        // gateway/route breaker must block a new attempt even inside that window.
        let available: Option<i32> = sqlx::query_scalar(PINNED_ROUTE_AVAILABILITY_SQL)
            .bind(pinned.route_id)
            .bind(pinned.gateway_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(GuardError::from)?;
        if available.is_none() {
            return Err(GuardError::no_eligible_route());
        }
        return Ok(ResolvedRoute::from_pinned(pinned, request_mode));
    }
    let requested = request_mode
        .filter(|mode| !mode.is_empty())
        .unwrap_or("OTP_PULL");
    let resolved = resolve_route_for_rail_with(
        conn,
        &RouteResolutionRequest {
            rail_code: &input.rail_code,
            env: &input.env,
            merchant_id,
            application_id: input.application_id,
            requested_mode: requested,
            amount: Some(amount),
            risk_tier: Some(risk_tier),
            canary_key,
            now: DateTime::<Utc>::from_naive_utc_and_offset(now, Utc),
        },
    )
    .await?;
    Ok(ResolvedRoute::from_pinned(&resolved, request_mode))
}

/// `idempotentReplayExists`: `(link_id, idempotency_key)` is unique, so an existing row is a
/// replay of the first request.
async fn idempotent_replay_exists(
    conn: &mut PgConnection,
    link_key: &str,
    idempotency_key: &str,
) -> Result<bool, GuardError> {
    let row = sqlx::query(
        "SELECT 1 AS present \
         FROM payment_attempts pa \
         JOIN payment_links pl ON pl.id = pa.link_id \
         WHERE pl.key = $1 AND pa.idempotency_key = $2 \
         LIMIT 1",
    )
    .bind(link_key)
    .bind(idempotency_key)
    .fetch_optional(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    Ok(row.is_some())
}

/// `lockLinkByKey`: load the link joined to its wallet and application, and take `FOR UPDATE` on
/// `payment_links` only when `!infinite_use` so finite-slot links serialize slot reservation
/// without serializing infinite-use links across all 18 guard stages.
async fn lock_link_by_key(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<LinkRow>, GuardError> {
    let sql = format!(
        "SELECT {LINK_COLUMNS} FROM payment_links pl \
         LEFT JOIN wallets w ON w.id = pl.wallet_id \
         LEFT JOIN applications a ON a.id = pl.application_id \
         WHERE pl.key = $1 LIMIT 1"
    );
    // audited: static fragments only (LINK_COLUMNS + the fixed join/where text).
    let mut link = sqlx::query_as::<_, LinkRow>(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(key)
        .fetch_optional(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    if let Some(ref row) = link {
        if !row.infinite_use {
            // Take the row lock and RE-READ under it. The first select is intentionally
            // lock-free (it decides whether this is a finite link); using its snapshot after
            // waiting for the lock let 64 concurrent requests all see `active_locked_count = 0`
            // and then exceed `use_count`, raising
            // `payment_links_slot_reservation_invariant` (23514) as a 500 (Campaign v2 R4).
            let locked_sql = format!("{sql} FOR UPDATE OF pl");
            link = sqlx::query_as::<_, LinkRow>(sqlx::AssertSqlSafe(locked_sql.as_str()))
                .bind(key)
                .fetch_optional(&mut *conn)
                .await
                .map_err(GuardError::from)?;
        }
    }
    Ok(link)
}

/// `assertCommerceActive` over the application and the settlement wallet
/// (`commerceStatus.ts:74-85`; the guard passes no merchant status).
async fn assert_commerce_active(
    conn: &mut PgConnection,
    application_id: Uuid,
    link: &LinkRow,
) -> Result<(), GuardError> {
    let application_status = if link.application_id == application_id {
        link.application_status.clone()
    } else {
        let application =
            sqlx::query("SELECT status::text AS status FROM applications WHERE id = $1")
                .bind(application_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(GuardError::from)?;
        application
            .as_ref()
            .map(|row| row.try_get::<String, _>("status"))
            .transpose()
            .map_err(GuardError::from)?
    };
    if application_status.as_deref() != Some("ACTIVE") {
        return Err(GuardError::application_not_active(
            application_status.as_deref(),
        ));
    }
    if link.wallet_status.as_deref() != Some("ACTIVE") {
        return Err(GuardError::wallet_not_active(link.wallet_status.as_deref()));
    }
    if link.wallet_gl_account_id.is_none() {
        return Err(GuardError::new(
            409,
            "WALLET_GL_MAPPING_MISSING",
            "The settlement wallet has no GL account binding",
        ));
    }
    if let (Some(app_merchant), Some(wallet_merchant)) =
        (link.application_merchant_id, link.wallet_merchant_id)
    {
        if app_merchant != wallet_merchant {
            return Err(GuardError::new(
                409,
                "WALLET_OWNER_MISMATCH",
                "The settlement wallet does not belong to the application's merchant",
            ));
        }
    }
    if let Some(wallet_currency) = link.wallet_currency.as_deref() {
        if !wallet_currency
            .trim()
            .eq_ignore_ascii_case(link.currency.trim())
        {
            return Err(GuardError::new(
                409,
                "WALLET_CURRENCY_MISMATCH",
                "The settlement wallet currency does not match the payment link currency",
            ));
        }
    }
    Ok(())
}

/// `resolveMerchant`: the requested merchant, else the merchant of the application.
async fn resolve_merchant(
    conn: &mut PgConnection,
    application_id: Uuid,
    requested_merchant_id: Uuid,
) -> Result<Option<MerchantRow>, GuardError> {
    let sql = format!("SELECT {MERCHANT_COLUMNS} FROM merchants m WHERE m.id = $1 LIMIT 1");
    // audited: static fragments only (MERCHANT_COLUMNS + the fixed where text).
    let direct = sqlx::query_as::<_, MerchantRow>(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(requested_merchant_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    if direct.is_some() {
        return Ok(direct);
    }
    let sql = format!(
        "SELECT {MERCHANT_COLUMNS} FROM applications a \
         INNER JOIN merchants m ON m.id = a.merchant_id WHERE a.id = $1 LIMIT 1"
    );
    // audited: static fragments only (MERCHANT_COLUMNS + the fixed join/where text).
    sqlx::query_as::<_, MerchantRow>(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(application_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(GuardError::from)
}

/// `resolveSettlementTarget` (`repositories.ts:504-521`): the settlement target of the first
/// verified credential set of the rail, `PLATFORM_CLEARING` when nothing matches.
async fn resolve_settlement_target(
    conn: &mut PgConnection,
    env: &str,
    rail_code: &str,
) -> Result<SettlementTarget, GuardError> {
    let row = sqlx::query(
        "SELECT cs.settlement_target::text AS settlement_target \
           FROM rail_routes r \
          INNER JOIN rails rl ON rl.id = r.rail_id \
          INNER JOIN credential_sets cs ON cs.gateway_id = r.gateway_id AND cs.env = $1::\"GatewayEnvironmentType\" \
          WHERE ($2::text IS NULL OR rl.code = $2::text) \
            AND cs.status = 'VERIFIED' \
          ORDER BY cs.owner_type ASC \
          LIMIT 1",
    )
    .bind(env)
    .bind(rail_code)
    .fetch_optional(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let raw = row
        .map(|row| row.try_get::<String, _>("settlement_target"))
        .transpose()
        .map_err(GuardError::from)?;
    Ok(raw
        .as_deref()
        .and_then(SettlementTarget::parse)
        .unwrap_or(SettlementTarget::PlatformClearing))
}

/// `request.pinnedRoute?.settlementTarget ?? await resolveSettlementTarget(...)`.
async fn resolve_settlement_target_for(
    conn: &mut PgConnection,
    input: &GuardInput,
) -> Result<SettlementTarget, GuardError> {
    if let Some(target) = input
        .pinned_route
        .as_ref()
        .and_then(|pinned| SettlementTarget::parse(&pinned.settlement_target))
    {
        return Ok(target);
    }
    resolve_settlement_target(conn, &input.env, &input.rail_code).await
}

/// `merchantStatusPosture` + `evaluateCommissionReceivableCeiling`. `Some(reason)` pauses the
/// merchant; `None` allows the attempt.
async fn merchant_posture(
    conn: &mut PgConnection,
    merchant: &MerchantRow,
    settlement_target: SettlementTarget,
    currency: &str,
) -> Result<Option<String>, GuardError> {
    let status_reason = match merchant.status.as_str() {
        "ACTIVE" => None,
        "PENDING" => Some("MERCHANT_NOT_ACTIVE"),
        "SUSPENDED" => Some("MERCHANT_SUSPENDED"),
        "REJECTED" => Some("MERCHANT_REJECTED"),
        "CLOSED" => Some("MERCHANT_CLOSED"),
        _ => Some("MERCHANT_STATUS_UNKNOWN"),
    };
    if let Some(reason) = status_reason {
        return Ok(Some(reason.to_owned()));
    }
    let Some(ceiling) = merchant.commission_receivable_ceiling.map(round_money) else {
        // No ceiling configured: the journal aggregation cannot change the decision.
        return Ok(None);
    };
    let receivable = commission_receivable_balance(conn, merchant.id, currency).await?;
    if receivable <= ceiling {
        return Ok(None);
    }
    let mut netting = settlement_target == SettlementTarget::MerchantDirect;
    if netting {
        let wallet = wallet_balance(conn, merchant.id, currency).await?;
        let open = open_cashout_total(conn, merchant.id, currency).await?;
        let nettable = (wallet - open).max(Decimal::ZERO);
        let collectable = receivable.min(nettable);
        netting = !(receivable - collectable > ceiling);
    }
    if netting {
        Ok(None)
    } else {
        Ok(Some("CEILING_EXCEEDED_PAUSE".to_owned()))
    }
}

/// `getCommissionReceivableBalance` (`repositories.ts:236-300`): the merchant share of the
/// `COMMISSION_RECEIVABLE` lines of its attempts, their adjustments and the merchant-level netting
/// entries, currency-scoped and partition-bounded by the entry.
async fn commission_receivable_balance(
    conn: &mut PgConnection,
    merchant_id: Uuid,
    currency: &str,
) -> Result<Decimal, GuardError> {
    let row = sqlx::query(
        "SELECT COALESCE(SUM(movement.delta), 0)::text AS receivable \
           FROM ( \
             SELECT CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END AS delta \
               FROM payment_attempts pa \
              INNER JOIN journal_entries je ON je.ref_id = pa.id::text \
                AND je.ref_type IN ('PAYMENT_ATTEMPT', 'COMMISSION_NETTING') \
              INNER JOIN journal_lines jl ON jl.entry_id = je.id \
                AND jl.created_at >= je.created_at - interval '5 minutes' \
                AND jl.created_at <= je.created_at + interval '5 minutes' \
              INNER JOIN gl_accounts a ON a.id = jl.gl_account_id AND a.account_type = 'COMMISSION_RECEIVABLE' \
              WHERE pa.merchant_id = $1::uuid AND a.currency = $2::text \
             UNION ALL \
             SELECT CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END AS delta \
               FROM payment_attempts pa \
              INNER JOIN adjustments adj ON pa.id = adj.source_attempt_id \
              INNER JOIN journal_entries je ON je.ref_id = adj.id::text AND je.ref_type = 'ADJUSTMENT' \
              INNER JOIN journal_lines jl ON jl.entry_id = je.id \
                AND jl.created_at >= je.created_at - interval '5 minutes' \
                AND jl.created_at <= je.created_at + interval '5 minutes' \
              INNER JOIN gl_accounts a ON a.id = jl.gl_account_id AND a.account_type = 'COMMISSION_RECEIVABLE' \
              WHERE pa.merchant_id = $1::uuid AND a.currency = $2::text \
             UNION ALL \
             SELECT CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END AS delta \
               FROM journal_entries je \
              INNER JOIN journal_lines jl ON jl.entry_id = je.id \
                AND jl.created_at >= je.created_at - interval '5 minutes' \
                AND jl.created_at <= je.created_at + interval '5 minutes' \
              INNER JOIN gl_accounts a ON a.id = jl.gl_account_id AND a.account_type = 'COMMISSION_RECEIVABLE' \
              WHERE je.ref_type = 'COMMISSION_NETTING' AND starts_with(je.ref_id, $3::text) \
                AND a.currency = $2::text \
           ) movement",
    )
    .bind(merchant_id)
    .bind(currency)
    .bind(format!("netting:{merchant_id}:"))
    .fetch_one(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    parse_money_column(&row, "receivable")
}

/// `getWalletBalance`: the merchant wallet shards, credit positive.
async fn wallet_balance(
    conn: &mut PgConnection,
    merchant_id: Uuid,
    currency: &str,
) -> Result<Decimal, GuardError> {
    let row = sqlx::query(
        "SELECT COALESCE(SUM(-s.current_balance), 0)::text AS balance \
           FROM gl_account_shards s \
          INNER JOIN gl_accounts a ON a.id = s.gl_account_id \
          WHERE a.account_type = 'MERCHANT_WALLET' AND a.owner_id = $1::text AND a.currency = $2::text",
    )
    .bind(merchant_id.to_string())
    .bind(currency)
    .fetch_one(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    parse_money_column(&row, "balance")
}

/// `merchantOpenCashoutTotal`: the merchant's `PENDING`/`PROCESSING` cash-outs in the currency.
async fn open_cashout_total(
    conn: &mut PgConnection,
    merchant_id: Uuid,
    currency: &str,
) -> Result<Decimal, GuardError> {
    let wallets =
        sqlx::query("SELECT id FROM wallets WHERE merchant_id = $1 AND currency::text = $2")
            .bind(merchant_id)
            .bind(currency)
            .fetch_all(&mut *conn)
            .await
            .map_err(GuardError::from)?;
    let wallet_ids = wallets
        .iter()
        .map(|wallet| wallet.try_get::<Uuid, _>("id"))
        .collect::<Result<Vec<Uuid>, sqlx::Error>>()
        .map_err(GuardError::from)?;
    if wallet_ids.is_empty() {
        return Ok(Decimal::ZERO);
    }
    let row = sqlx::query(
        "SELECT COALESCE(SUM(amount), 0)::text AS total FROM cashout_requests \
         WHERE merchant_id = $1 AND state::text IN ('PENDING', 'PROCESSING') \
           AND wallet_id = ANY($2::uuid[])",
    )
    .bind(merchant_id)
    .bind(wallet_ids.as_slice())
    .fetch_one(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    parse_money_column(&row, "total")
}

fn parse_money_column(row: &sqlx::postgres::PgRow, column: &str) -> Result<Decimal, GuardError> {
    let raw = row.try_get::<String, _>(column).map_err(GuardError::from)?;
    money_from_string(&raw)
        .ok_or_else(|| GuardError::new(500, "SERVER_ERROR", "Internal server error"))
}

/// `isSelfPayment`: the submitted payer wallet/account must not belong to the merchant.
async fn is_self_payment(
    conn: &mut PgConnection,
    merchant: &MerchantRow,
    link: &LinkRow,
    wallet_id: Option<&str>,
) -> Result<bool, GuardError> {
    let Some(wallet_id) = wallet_id.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(false);
    };
    let target = normalize_identifier(wallet_id);
    if target.is_empty() {
        return Ok(false);
    }
    let mut identifiers: BTreeSet<String> = BTreeSet::new();
    identifiers.insert(link.wallet_id.to_string());
    identifiers.insert(merchant.id.to_string());
    let wallets = sqlx::query("SELECT id, gl_account_id FROM wallets WHERE merchant_id = $1")
        .bind(merchant.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    for wallet in wallets {
        if let Ok(id) = wallet.try_get::<Uuid, _>("id") {
            identifiers.insert(id.to_string());
        }
        if let Ok(Some(gl)) = wallet.try_get::<Option<Uuid>, _>("gl_account_id") {
            identifiers.insert(gl.to_string());
        }
    }
    Ok(identifiers
        .iter()
        .any(|identifier| normalize_identifier(identifier) == target))
}

struct CachedSettingEntry {
    value: Option<Value>,
    fetched_at: Instant,
}

struct CachedWatchlistEntry {
    watchlist: Option<Arc<CompiledWatchlist>>,
    fetched_at: Instant,
}

struct CachedRulesEntry<T> {
    rules: Arc<Vec<T>>,
    fetched_at: Instant,
}

static SETTINGS_CACHE: OnceLock<RwLock<HashMap<String, CachedSettingEntry>>> = OnceLock::new();
static COMPILED_WATCHLIST_CACHE: OnceLock<RwLock<Option<CachedWatchlistEntry>>> = OnceLock::new();
static VELOCITY_RULES_CACHE: OnceLock<RwLock<Option<CachedRulesEntry<VelocityRule>>>> =
    OnceLock::new();
static AML_RULES_CACHE: OnceLock<RwLock<Option<CachedRulesEntry<AmlRuleDefinition>>>> =
    OnceLock::new();

fn settings_cache_ttl() -> StdDuration {
    static TTL_MS: OnceLock<u64> = OnceLock::new();
    let millis = *TTL_MS.get_or_init(|| {
        std::env::var("GUARD_SETTINGS_CACHE_MS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(5_000)
    });
    StdDuration::from_millis(millis)
}

fn rules_cache_ttl() -> StdDuration {
    static TTL_MS: OnceLock<u64> = OnceLock::new();
    let millis = *TTL_MS.get_or_init(|| {
        std::env::var("GUARD_RULES_CACHE_MS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(5_000)
    });
    StdDuration::from_millis(millis)
}

/// Clear all in-process guard configuration caches (settings, compiled watchlist, velocity rules,
/// and AML rules).
pub fn clear_config_caches() {
    if let Some(cache) = SETTINGS_CACHE.get() {
        cache
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
    if let Some(cache) = COMPILED_WATCHLIST_CACHE.get() {
        *cache.write().unwrap_or_else(PoisonError::into_inner) = None;
    }
    if let Some(cache) = VELOCITY_RULES_CACHE.get() {
        *cache.write().unwrap_or_else(PoisonError::into_inner) = None;
    }
    if let Some(cache) = AML_RULES_CACHE.get() {
        *cache.write().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// `getPlatformSetting`: the newest version of a setting (with TTL cache).
async fn read_platform_setting(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<Value>, GuardError> {
    let ttl = settings_cache_ttl();
    if !ttl.is_zero() {
        let cache = SETTINGS_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
        let guard = cache.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = guard.get(key) {
            if entry.fetched_at.elapsed() < ttl {
                return Ok(entry.value.clone());
            }
        }
    }
    let row = sqlx::query(
        "SELECT value_json FROM platform_settings WHERE key = $1 ORDER BY version DESC LIMIT 1",
    )
    .bind(key)
    .fetch_optional(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let value = match row {
        Some(row) => Some(
            row.try_get::<Value, _>("value_json")
                .map_err(GuardError::from)?,
        ),
        None => None,
    };
    if !ttl.is_zero() {
        let cache = SETTINGS_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
        let mut guard = cache.write().unwrap_or_else(PoisonError::into_inner);
        guard.insert(
            key.to_owned(),
            CachedSettingEntry {
                value: value.clone(),
                fetched_at: Instant::now(),
            },
        );
    }
    Ok(value)
}

/// `screeningFailClosed`.
async fn screening_fail_closed(conn: &mut PgConnection) -> Result<bool, GuardError> {
    let setting = read_platform_setting(conn, SCREENING_FAIL_CLOSED_SETTING_KEY).await?;
    Ok(screening_fail_closed_from_setting(setting.as_ref()))
}

/// `selfPaymentPolicy`.
async fn self_payment_policy(conn: &mut PgConnection) -> Result<SelfPaymentPolicy, GuardError> {
    let setting = read_platform_setting(conn, SELF_PAYMENT_POLICY_SETTING_KEY).await?;
    Ok(self_payment_policy_from_setting(setting.as_ref()))
}

/// `publishWatchlist`: render the platform list into the provider (using the compiled cache).
async fn publish_platform_watchlist(
    conn: &mut PgConnection,
    screening: &mut dyn ScreeningProbe,
) -> Result<(), GuardError> {
    let ttl = settings_cache_ttl();
    if !ttl.is_zero() {
        let cache = COMPILED_WATCHLIST_CACHE.get_or_init(|| RwLock::new(None));
        let guard = cache.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = guard.as_ref() {
            if entry.fetched_at.elapsed() < ttl {
                if let Some(watchlist) = &entry.watchlist {
                    screening.set_compiled_watchlist(Arc::clone(watchlist));
                }
                return Ok(());
            }
        }
    }
    let setting = read_platform_setting(conn, WATCHLIST_SETTING_KEY).await?;
    let compiled = setting
        .as_ref()
        .and_then(parse_published_watchlist)
        .map(|published| Arc::new(CompiledWatchlist::compile(published)));
    if !ttl.is_zero() {
        let cache = COMPILED_WATCHLIST_CACHE.get_or_init(|| RwLock::new(None));
        let mut guard = cache.write().unwrap_or_else(PoisonError::into_inner);
        *guard = Some(CachedWatchlistEntry {
            watchlist: compiled.clone(),
            fetched_at: Instant::now(),
        });
    }
    if let Some(watchlist) = compiled {
        screening.set_compiled_watchlist(watchlist);
    }
    Ok(())
}

/// `screenHotPath`: the merchant and the payer facts screened against the local list.
fn screen_hot_path(
    screening: &dyn ScreeningProbe,
    merchant: &MerchantRow,
    customer: &GuardCustomer,
    client_phone: Option<&str>,
    card_alias: Option<&str>,
) -> ScreeningResult {
    let mut identifiers: Vec<String> = Vec::new();
    for value in [
        merchant.registration_no.as_deref(),
        merchant.tax_id.as_deref(),
        client_phone,
        card_alias,
    ] {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            identifiers.push(value.to_owned());
        }
    }
    let subject = build_screening_subject(&ScreeningSubjectInput {
        subject_type: Some(ScreeningSubjectType::Merchant),
        subject_id: merchant.id.to_string(),
        names: vec![
            Some(merchant.legal_name.clone()),
            merchant.trade_name.clone(),
            customer.name.clone(),
        ],
        identifier: identifiers.first().cloned(),
        additional_identifiers: identifiers
            .iter()
            .skip(1)
            .map(|value| Some(value.clone()))
            .collect(),
        aliases: Vec::new(),
        ..ScreeningSubjectInput::default()
    });
    match screening.screen_local(&subject) {
        Ok(result) => result,
        Err(message) => ScreeningResult::error(&screening.code(), message),
    }
}

/// `loadRules` of the velocity repository (`where: { active: true }`, with TTL cache).
async fn load_velocity_rules(
    conn: &mut PgConnection,
) -> Result<Arc<Vec<VelocityRule>>, GuardError> {
    let ttl = rules_cache_ttl();
    if !ttl.is_zero() {
        let cache = VELOCITY_RULES_CACHE.get_or_init(|| RwLock::new(None));
        let guard = cache.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = guard.as_ref() {
            if entry.fetched_at.elapsed() < ttl {
                return Ok(Arc::clone(&entry.rules));
            }
        }
    }
    let rows = sqlx::query(
        "SELECT id, scope_type::text AS scope_type, scope_value, window_seconds, max_count, max_amount, \
                action::text AS action, active, version, effective_from, effective_to \
           FROM velocity_rules WHERE active = true",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let mut rules = Vec::with_capacity(rows.len());
    for row in rows {
        let scope_raw: String = row.try_get("scope_type").map_err(GuardError::from)?;
        let action_raw: String = row.try_get("action").map_err(GuardError::from)?;
        let (Some(scope_type), Some(action)) = (
            VelocityScopeType::parse(&scope_raw),
            crate::velocity::VelocityAction::parse(&action_raw),
        ) else {
            continue;
        };
        rules.push(VelocityRule {
            id: row.try_get("id").map_err(GuardError::from)?,
            scope_type,
            scope_value: row.try_get("scope_value").map_err(GuardError::from)?,
            window_seconds: row.try_get("window_seconds").map_err(GuardError::from)?,
            max_count: row.try_get("max_count").map_err(GuardError::from)?,
            max_amount: row.try_get("max_amount").map_err(GuardError::from)?,
            action,
            active: row.try_get("active").map_err(GuardError::from)?,
            version: row.try_get("version").map_err(GuardError::from)?,
            effective_from: row.try_get("effective_from").map_err(GuardError::from)?,
            effective_to: row.try_get("effective_to").map_err(GuardError::from)?,
        });
    }
    let rules = Arc::new(rules);
    if !ttl.is_zero() {
        let cache = VELOCITY_RULES_CACHE.get_or_init(|| RwLock::new(None));
        let mut guard = cache.write().unwrap_or_else(PoisonError::into_inner);
        *guard = Some(CachedRulesEntry {
            rules: Arc::clone(&rules),
            fetched_at: Instant::now(),
        });
    }
    Ok(rules)
}

/// The velocity loop (`:1178-1262`): the counter store when configured, else the scoped SQL window.
async fn evaluate_velocity(
    conn: &mut PgConnection,
    context: &GuardContext<'_>,
    rules: &[VelocityRule],
    scope: &VelocityScope,
    rail_id: Uuid,
    attempt_amount: Decimal,
    now: NaiveDateTime,
) -> Result<Vec<VelocityEvaluation>, GuardError> {
    let mut evaluations = Vec::new();
    // (rule index, scope type, window start) for every rule that needs the SQL window. One
    // UNION ALL round trip replaces the previous 4-7 per-rule aggregate scans (Campaign v2 R6).
    let mut pending: Vec<(usize, VelocityScopeType, NaiveDateTime)> = Vec::new();
    for (index, rule) in rules.iter().enumerate() {
        if !rule.is_effective(now) {
            continue;
        }
        if !matches_scope(rule, scope) {
            continue;
        }
        if let Some(counter) = context.velocity {
            if let Some(scope_key) = velocity_scope_key(rule.scope_type, scope) {
                let request = counter_request(rule, scope_key);
                match counter
                    .incr_window(&request, attempt_amount, now.and_utc().timestamp_millis())
                    .await
                {
                    Ok(result) => {
                        let stat = result.stat(&request.rule_id);
                        evaluations.push(VelocityEvaluation {
                            rule: rule.clone(),
                            count: stat.count,
                            total_amount: stat.amount,
                            exceeded: result.exceeded(&request.rule_id),
                        });
                        continue;
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = %error,
                            rule_id = %rule.id,
                            "velocity store unavailable; using the SQL window"
                        );
                    }
                }
            }
        }
        let since = now - Duration::seconds(i64::from(rule.window_seconds.max(1)));
        pending.push((index, rule.scope_type, since));
    }
    if pending.len() == 1 {
        let (index, scope_type, since) = pending[0];
        let (count, total_amount) = scoped_window(conn, scope_type, scope, rail_id, since).await?;
        let rule = &rules[index];
        evaluations.push(VelocityEvaluation {
            rule: rule.clone(),
            count,
            total_amount,
            exceeded: window_exceeded(rule, count, total_amount, attempt_amount),
        });
    } else if !pending.is_empty() {
        let windows = scoped_windows_batch(conn, &pending, scope, rail_id).await?;
        for ((index, _, _), (count, total_amount)) in pending.iter().zip(windows) {
            let rule = &rules[*index];
            evaluations.push(VelocityEvaluation {
                rule: rule.clone(),
                count,
                total_amount,
                exceeded: window_exceeded(rule, count, total_amount, attempt_amount),
            });
        }
    }
    Ok(evaluations)
}

/// `collectScopedWindowStats`: count and total of the active attempts in the rule's scope.
async fn scoped_window(
    conn: &mut PgConnection,
    scope_type: VelocityScopeType,
    scope: &VelocityScope,
    rail_id: Uuid,
    since: NaiveDateTime,
) -> Result<(i64, Decimal), GuardError> {
    let mut builder = QueryBuilder::<Postgres>::new(
        "SELECT count(*)::bigint AS count, \
                COALESCE(SUM(COALESCE(total_charged_amount, requested_amount, 0)), 0)::text AS total \
           FROM payment_attempts WHERE created_at >= ",
    );
    builder.push_bind(since);
    push_active_status_predicate(&mut builder);
    builder
        .push(" AND currency = ")
        .push_bind(scope.currency.as_str());
    push_scope_predicate(&mut builder, scope_type, scope, rail_id);
    let row = builder
        .build()
        .fetch_one(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    let count = row.try_get::<i64, _>("count").map_err(GuardError::from)?;
    let total = parse_money_column(&row, "total")?;
    Ok((count, total))
}

/// One UNION ALL aggregate over every rule that needs the SQL window. Each branch is byte-for-byte
/// the same predicate as [`scoped_window`], so counts/totals are unchanged; the round trips drop
/// from one per rule to one per initiate.
async fn scoped_windows_batch(
    conn: &mut PgConnection,
    windows: &[(usize, VelocityScopeType, NaiveDateTime)],
    scope: &VelocityScope,
    rail_id: Uuid,
) -> Result<Vec<(i64, Decimal)>, GuardError> {
    let mut builder = QueryBuilder::<Postgres>::new("");
    for (position, (_, scope_type, since)) in windows.iter().enumerate() {
        if position > 0 {
            builder.push(" UNION ALL ");
        }
        builder.push("SELECT ");
        builder.push(position.to_string());
        builder.push(
            "::bigint AS rule_index, count(*)::bigint AS count, \
             COALESCE(SUM(COALESCE(total_charged_amount, requested_amount, 0)), 0)::text AS total \
             FROM payment_attempts WHERE created_at >= ",
        );
        builder.push_bind(*since);
        push_active_status_predicate(&mut builder);
        builder
            .push(" AND currency = ")
            .push_bind(scope.currency.as_str());
        push_scope_predicate(&mut builder, *scope_type, scope, rail_id);
    }
    let rows = builder
        .build()
        .fetch_all(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    let mut totals = vec![(0i64, Decimal::ZERO); windows.len()];
    for row in &rows {
        let index: i64 = row.try_get("rule_index").map_err(GuardError::from)?;
        let count: i64 = row.try_get("count").map_err(GuardError::from)?;
        let total = parse_money_column(row, "total")?;
        if let Ok(index) = usize::try_from(index) {
            if let Some(slot) = totals.get_mut(index) {
                *slot = (count, total);
            }
        }
    }
    Ok(totals)
}

fn push_scope_predicate(
    builder: &mut QueryBuilder<Postgres>,
    scope_type: VelocityScopeType,
    scope: &VelocityScope,
    rail_id: Uuid,
) {
    match scope_type {
        VelocityScopeType::Merchant => {
            builder
                .push(" AND merchant_id = ")
                .push_bind(scope.merchant_id);
        }
        VelocityScopeType::Application => {
            builder
                .push(" AND application_id = ")
                .push_bind(scope.application_id);
        }
        VelocityScopeType::Link => {
            builder.push(" AND link_id = ").push_bind(scope.link_id);
        }
        VelocityScopeType::Rail => {
            builder.push(" AND rail_id = ").push_bind(rail_id);
        }
        VelocityScopeType::EndClientIp => {
            if let Some(ip) = scope.client_ip.as_deref() {
                builder.push(" AND client_ip = ").push_bind(ip);
            } else {
                // Fail closed so a missing client fact never drops the tenant/subject scope.
                builder.push(" AND FALSE");
            }
        }
        VelocityScopeType::EndClientPhone => {
            if let Some(phone) = scope.client_phone.as_deref() {
                builder
                    .push(" AND customer_fields_masked #>> '{phone}' = ")
                    .push_bind(phone);
            } else {
                // Fail closed so a missing client fact never drops the tenant/subject scope.
                builder.push(" AND FALSE");
            }
        }
        VelocityScopeType::EndClientCard => {
            if let Some(alias) = scope.card_alias.as_deref() {
                builder
                    .push(" AND customer_fields_masked #>> '{card_alias}' = ")
                    .push_bind(alias);
            } else {
                // Fail closed so a missing client fact never drops the tenant/subject scope.
                builder.push(" AND FALSE");
            }
        }
    }
}

/// `loadRules` of the AML repository (`where: { active: true }`, with TTL cache).
async fn load_aml_rules(
    conn: &mut PgConnection,
) -> Result<Arc<Vec<AmlRuleDefinition>>, GuardError> {
    let ttl = rules_cache_ttl();
    if !ttl.is_zero() {
        let cache = AML_RULES_CACHE.get_or_init(|| RwLock::new(None));
        let guard = cache.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = guard.as_ref() {
            if entry.fetched_at.elapsed() < ttl {
                return Ok(Arc::clone(&entry.rules));
            }
        }
    }
    let rows = sqlx::query(
        "SELECT id, code, name, rule_type::text AS rule_type, scope, params, action::text AS action, \
                base_severity::text AS base_severity, active, version, effective_from, effective_to \
           FROM aml_rules WHERE active = true",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let mut rules = Vec::with_capacity(rows.len());
    for row in rows {
        let rule_type_raw: String = row.try_get("rule_type").map_err(GuardError::from)?;
        let action_raw: String = row.try_get("action").map_err(GuardError::from)?;
        let severity_raw: String = row.try_get("base_severity").map_err(GuardError::from)?;
        let (Some(rule_type), Some(action), Some(base_severity)) = (
            AmlRuleType::parse(&rule_type_raw),
            crate::aml::AmlAction::parse(&action_raw),
            Severity::parse(&severity_raw),
        ) else {
            continue;
        };
        let scope = match row.try_get::<Value, _>("scope").map_err(GuardError::from)? {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        let params = match row
            .try_get::<Value, _>("params")
            .map_err(GuardError::from)?
        {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        rules.push(AmlRuleDefinition {
            id: row.try_get("id").map_err(GuardError::from)?,
            code: row.try_get("code").map_err(GuardError::from)?,
            name: row.try_get("name").map_err(GuardError::from)?,
            rule_type,
            scope,
            params,
            action,
            base_severity,
            active: row.try_get("active").map_err(GuardError::from)?,
            version: row.try_get("version").map_err(GuardError::from)?,
            effective_from: row.try_get("effective_from").map_err(GuardError::from)?,
            effective_to: row.try_get("effective_to").map_err(GuardError::from)?,
        });
    }
    let rules = Arc::new(rules);
    if !ttl.is_zero() {
        let cache = AML_RULES_CACHE.get_or_init(|| RwLock::new(None));
        let mut guard = cache.write().unwrap_or_else(PoisonError::into_inner);
        *guard = Some(CachedRulesEntry {
            rules: Arc::clone(&rules),
            fetched_at: Instant::now(),
        });
    }
    Ok(rules)
}

/// Bind the active-attempt status set as an enum array.
///
/// The original predicate used `status::text IN (...)`, which casts the column and prevents the
/// planner from using `payment_attempts (merchant_id, status, created_at)` or
/// `(application_id, created_at)` as a status index. `status = ANY($n::"AttemptStatus"[])` keeps
/// the predicate enum-typed while remaining fully parameterised.
fn push_active_status_predicate(builder: &mut QueryBuilder<Postgres>) {
    // The statuses are a fixed code constant, not user input. Inlining them lets PostgreSQL
    // estimate the selectivity and use `payment_attempts_aml_merchant_cov_idx`; a bound
    // `text[]` parameter made the planner fall back to a generic plan and scan the heap.
    builder.push(" AND status IN (");
    for (index, status) in ACTIVE_ATTEMPT_STATUSES.iter().enumerate() {
        if index > 0 {
            builder.push(", ");
        }
        builder.push("'").push(*status).push("'::\"AttemptStatus\"");
    }
    builder.push(")");
}

fn push_merchant_window_predicates(
    builder: &mut QueryBuilder<Postgres>,
    since: NaiveDateTime,
    merchant_id: Uuid,
    currency: &str,
) {
    builder.push("merchant_id = ");
    builder.push_bind(merchant_id);
    builder.push(" AND currency = ");
    builder.push_bind(currency);
    builder.push(" AND created_at >= ");
    builder.push_bind(since);
    push_active_status_predicate(builder);
}

fn push_application_window_predicates(
    builder: &mut QueryBuilder<Postgres>,
    since: NaiveDateTime,
    merchant_id: Uuid,
    application_id: Uuid,
    currency: &str,
) {
    builder.push("application_id = ");
    builder.push_bind(application_id);
    builder.push(" AND currency = ");
    builder.push_bind(currency);
    builder.push(" AND created_at >= ");
    builder.push_bind(since);
    push_active_status_predicate(builder);
    builder.push(" AND merchant_id IS DISTINCT FROM ");
    builder.push_bind(merchant_id);
}

/// Append the `STRUCTURING` amount-band predicate.
///
/// This must not use [`sqlx::QueryBuilder::separated`]: that builder inserts the separator before
/// every `push`/`push_bind` call, so a multi-part band predicate becomes
/// `... >= OR $n OR ... < OR $m OR ...`. The manual `OR` keeps every band as one parenthesized
/// predicate.
fn push_amount_band_predicates(
    builder: &mut QueryBuilder<Postgres>,
    bands: &[crate::aml::AmountBand],
) {
    if bands.is_empty() {
        return;
    }
    builder.push(" AND (");
    for (index, band) in bands.iter().enumerate() {
        if index > 0 {
            builder.push(" OR ");
        }
        builder
            .push("(COALESCE(total_charged_amount, requested_amount, 0) >= ")
            .push_bind(band.lower)
            .push(" AND COALESCE(total_charged_amount, requested_amount, 0) < ")
            .push_bind(band.upper)
            .push(")");
    }
    builder.push(")");
}

/// The AML window is a rolling 24-hour aggregate. Caching it for a short interval avoids rerunning
/// the same scan for every attempt in a burst; the next attempt sees the previous second's
/// additions. `AML_WINDOW_CACHE_MS=0` disables the cache. The window is not a money-authorization
/// balance, and the rule set is evaluated again on every attempt.
const AML_WINDOW_SHARDS: usize = 64;

struct AmlWindowCacheEntry {
    stats: Arc<AmlWindowStats>,
    fetched_at: Instant,
}

type AmlWindowCacheKey = (Uuid, Uuid, String);

struct SingleflightState {
    done: bool,
    waiters: Vec<Waker>,
}

struct SingleflightNotify {
    state: Mutex<SingleflightState>,
}

impl SingleflightNotify {
    fn new() -> Self {
        Self {
            state: Mutex::new(SingleflightState {
                done: false,
                waiters: Vec::new(),
            }),
        }
    }

    fn notify_all(&self) {
        let waiters = {
            let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            guard.done = true;
            std::mem::take(&mut guard.waiters)
        };
        for waker in waiters {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.done {
                Poll::Ready(())
            } else {
                let waker = cx.waker();
                if !guard
                    .waiters
                    .iter()
                    .any(|existing| existing.will_wake(waker))
                {
                    guard.waiters.push(waker.clone());
                }
                Poll::Pending
            }
        })
        .await;
    }
}

#[derive(Default)]
struct AmlWindowShard {
    entries: HashMap<AmlWindowCacheKey, AmlWindowCacheEntry>,
    inflight: HashMap<AmlWindowCacheKey, Arc<SingleflightNotify>>,
}

static AML_WINDOW_CACHE: OnceLock<[RwLock<AmlWindowShard>; AML_WINDOW_SHARDS]> = OnceLock::new();

fn aml_window_shard(key: &AmlWindowCacheKey) -> &'static RwLock<AmlWindowShard> {
    use std::hash::{Hash, Hasher};
    let shards = AML_WINDOW_CACHE
        .get_or_init(|| std::array::from_fn(|_| RwLock::new(AmlWindowShard::default())));
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    let idx = (hasher.finish() as usize) & (AML_WINDOW_SHARDS - 1);
    &shards[idx]
}

fn aml_window_cache_ttl() -> StdDuration {
    static TTL_MS: OnceLock<u64> = OnceLock::new();
    let millis = *TTL_MS.get_or_init(|| {
        std::env::var("AML_WINDOW_CACHE_MS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(5_000)
    });
    StdDuration::from_millis(millis)
}

fn aml_window_cache_key(
    merchant_id: Uuid,
    application_id: Uuid,
    currency: &str,
) -> AmlWindowCacheKey {
    (merchant_id, application_id, currency.to_owned())
}

struct InflightGuard<'a> {
    shard_lock: &'a RwLock<AmlWindowShard>,
    key: AmlWindowCacheKey,
    notify: Arc<SingleflightNotify>,
    armed: bool,
}

impl Drop for InflightGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let mut shard = self
                .shard_lock
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(current) = shard.inflight.get(&self.key) {
                if Arc::ptr_eq(current, &self.notify) {
                    shard.inflight.remove(&self.key);
                }
            }
            drop(shard);
            self.notify.notify_all();
        }
    }
}

const APPLICATION_MULTI_MERCHANT_TTL: StdDuration = StdDuration::from_secs(30);

/// Returns `true` when `application_id` has attempts belonging to more than one merchant so
/// `query_aml_window_stats` can skip the second `UNION ALL` branch for single-merchant apps.
async fn is_multi_merchant_application(
    conn: &mut PgConnection,
    application_id: Uuid,
    merchant_id: Uuid,
) -> Result<bool, GuardError> {
    type MultiMerchantAppMap = HashMap<(Uuid, Uuid), (bool, Instant)>;
    static CACHE: OnceLock<RwLock<MultiMerchantAppMap>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    let key = (application_id, merchant_id);
    {
        let guard = cache.read().unwrap_or_else(PoisonError::into_inner);
        if let Some((shared, fetched_at)) = guard.get(&key) {
            if fetched_at.elapsed() < APPLICATION_MULTI_MERCHANT_TTL {
                return Ok(*shared);
            }
        }
    }

    let shared = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM payment_attempts WHERE application_id = $1 AND merchant_id IS DISTINCT FROM $2 LIMIT 1)",
    )
    .bind(application_id)
    .bind(merchant_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(GuardError::from)?;

    let mut guard = cache.write().unwrap_or_else(PoisonError::into_inner);
    if guard.len() > 4096 {
        guard.retain(|_, (_, fetched_at)| fetched_at.elapsed() < APPLICATION_MULTI_MERCHANT_TTL);
    }
    guard.insert(key, (shared, Instant::now()));
    Ok(shared)
}

async fn query_aml_window_stats(
    conn: &mut PgConnection,
    merchant_id: Uuid,
    application_id: Uuid,
    currency: &str,
    since: NaiveDateTime,
    bands: &[crate::aml::AmountBand],
) -> Result<AmlWindowStats, GuardError> {
    let multi_merchant = is_multi_merchant_application(conn, application_id, merchant_id).await?;
    let mut builder = if multi_merchant {
        let mut builder = QueryBuilder::<Postgres>::new(
            "SELECT COALESCE(SUM(cnt), 0)::bigint AS count, \
                    COALESCE(SUM(tot), 0)::text AS total \
               FROM (SELECT count(*)::bigint AS cnt, \
                            COALESCE(SUM(COALESCE(total_charged_amount, requested_amount, 0)), 0) AS tot \
                       FROM payment_attempts WHERE ",
        );
        push_merchant_window_predicates(&mut builder, since, merchant_id, currency);
        builder.push(
            " UNION ALL \
             SELECT count(*)::bigint AS cnt, \
                    COALESCE(SUM(COALESCE(total_charged_amount, requested_amount, 0)), 0) AS tot \
               FROM payment_attempts WHERE ",
        );
        push_application_window_predicates(
            &mut builder,
            since,
            merchant_id,
            application_id,
            currency,
        );
        builder.push(") sub");
        builder
    } else {
        let mut builder = QueryBuilder::<Postgres>::new(
            "SELECT count(*)::bigint AS count, \
                    COALESCE(SUM(COALESCE(total_charged_amount, requested_amount, 0)), 0)::text AS total \
               FROM payment_attempts WHERE ",
        );
        push_merchant_window_predicates(&mut builder, since, merchant_id, currency);
        builder
    };
    let row = builder
        .build()
        .fetch_one(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    let count = row.try_get::<i64, _>("count").map_err(GuardError::from)?;
    let total_amount = parse_money_column(&row, "total")?;

    let mut amounts = Vec::new();
    if !bands.is_empty() {
        let mut builder = if multi_merchant {
            let mut builder = QueryBuilder::<Postgres>::new(
                "SELECT amount::text AS amount FROM (\
                 (SELECT COALESCE(total_charged_amount, requested_amount, 0) AS amount \
                    FROM payment_attempts WHERE ",
            );
            push_merchant_window_predicates(&mut builder, since, merchant_id, currency);
            push_amount_band_predicates(&mut builder, bands);
            builder
                .push(" LIMIT ")
                .push_bind(WINDOW_AMOUNTS_IN_BAND_CAP)
                .push(
                    ") UNION ALL \
                     (SELECT COALESCE(total_charged_amount, requested_amount, 0) AS amount \
                        FROM payment_attempts WHERE ",
                );
            push_application_window_predicates(
                &mut builder,
                since,
                merchant_id,
                application_id,
                currency,
            );
            push_amount_band_predicates(&mut builder, bands);
            builder
                .push(" LIMIT ")
                .push_bind(WINDOW_AMOUNTS_IN_BAND_CAP)
                .push(")) sub LIMIT ")
                .push_bind(WINDOW_AMOUNTS_IN_BAND_CAP);
            builder
        } else {
            let mut builder = QueryBuilder::<Postgres>::new(
                "SELECT COALESCE(total_charged_amount, requested_amount, 0)::text AS amount \
                   FROM payment_attempts WHERE ",
            );
            push_merchant_window_predicates(&mut builder, since, merchant_id, currency);
            push_amount_band_predicates(&mut builder, bands);
            builder
                .push(" LIMIT ")
                .push_bind(WINDOW_AMOUNTS_IN_BAND_CAP);
            builder
        };
        let rows = builder
            .build()
            .fetch_all(&mut *conn)
            .await
            .map_err(GuardError::from)?;
        for row in rows {
            amounts.push(parse_money_column(&row, "amount")?);
        }
    }
    Ok(AmlWindowStats {
        count,
        total_amount,
        amounts,
    })
}

/// `collectWindowStats` (`repositories.ts:617-668`): count and total are one aggregate, and the
/// individual amounts are loaded only inside the `STRUCTURING` bands, capped.
async fn collect_aml_window_stats(
    conn: &mut PgConnection,
    merchant_id: Uuid,
    application_id: Uuid,
    currency: &str,
    since: NaiveDateTime,
    bands: &[crate::aml::AmountBand],
) -> Result<Arc<AmlWindowStats>, GuardError> {
    let ttl = aml_window_cache_ttl();
    if ttl.is_zero() {
        let stats =
            query_aml_window_stats(conn, merchant_id, application_id, currency, since, bands)
                .await?;
        return Ok(Arc::new(stats));
    }

    let cache_key = aml_window_cache_key(merchant_id, application_id, currency);
    let shard_lock = aml_window_shard(&cache_key);

    enum SingleflightRole {
        Hit(Arc<AmlWindowStats>),
        Leader(Arc<SingleflightNotify>),
        Follower(Arc<SingleflightNotify>),
    }

    loop {
        {
            let shard = shard_lock.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(entry) = shard.entries.get(&cache_key) {
                if entry.fetched_at.elapsed() < ttl {
                    return Ok(Arc::clone(&entry.stats));
                }
            }
        }

        let role = {
            let mut shard = shard_lock.write().unwrap_or_else(PoisonError::into_inner);
            if let Some(entry) = shard.entries.get(&cache_key) {
                if entry.fetched_at.elapsed() < ttl {
                    SingleflightRole::Hit(Arc::clone(&entry.stats))
                } else if let Some(notify) = shard.inflight.get(&cache_key) {
                    SingleflightRole::Follower(Arc::clone(notify))
                } else {
                    let notify = Arc::new(SingleflightNotify::new());
                    shard
                        .inflight
                        .insert(cache_key.clone(), Arc::clone(&notify));
                    SingleflightRole::Leader(notify)
                }
            } else if let Some(notify) = shard.inflight.get(&cache_key) {
                SingleflightRole::Follower(Arc::clone(notify))
            } else {
                let notify = Arc::new(SingleflightNotify::new());
                shard
                    .inflight
                    .insert(cache_key.clone(), Arc::clone(&notify));
                SingleflightRole::Leader(notify)
            }
        };

        match role {
            SingleflightRole::Hit(stats) => return Ok(stats),
            SingleflightRole::Follower(notify) => {
                notify.wait().await;
            }
            SingleflightRole::Leader(notify) => {
                let mut guard = InflightGuard {
                    shard_lock,
                    key: cache_key.clone(),
                    notify: Arc::clone(&notify),
                    armed: true,
                };
                let stats = Arc::new(
                    query_aml_window_stats(
                        conn,
                        merchant_id,
                        application_id,
                        currency,
                        since,
                        bands,
                    )
                    .await?,
                );
                {
                    let mut shard = shard_lock.write().unwrap_or_else(PoisonError::into_inner);
                    shard.inflight.remove(&cache_key);
                    if shard.entries.len() > 256 {
                        shard.entries.retain(|_, entry| {
                            entry.fetched_at.elapsed() < StdDuration::from_secs(60)
                        });
                    }
                    shard.entries.insert(
                        cache_key,
                        AmlWindowCacheEntry {
                            stats: Arc::clone(&stats),
                            fetched_at: Instant::now(),
                        },
                    );
                }
                guard.armed = false;
                notify.notify_all();
                return Ok(stats);
            }
        }
    }
}

/// `countOpenAmlCases`.
async fn count_open_aml_cases(
    conn: &mut PgConnection,
    merchant_id: Uuid,
) -> Result<i64, GuardError> {
    let row = sqlx::query(
        "SELECT count(*)::bigint AS count FROM aml_cases \
         WHERE subject_type = 'MERCHANT'::\"AmlSubjectType\" AND subject_id = $1 \
           AND status::text IN ('OPEN', 'IN_REVIEW', 'PENDING_CHECKER', 'FROZEN', 'ESCALATED_STR')",
    )
    .bind(merchant_id.to_string())
    .fetch_one(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    row.try_get::<i64, _>("count").map_err(GuardError::from)
}

/// `resolveAttemptGroup`: fingerprint `sha256(deviceFingerprint:phone:ip)` with falsy parts dropped,
/// upserted on `(link_id, customer_fingerprint)`.
async fn resolve_attempt_group(
    conn: &mut PgConnection,
    link_id: Uuid,
    device_fingerprint: Option<&str>,
    client_phone: Option<&str>,
    client_ip: Option<&str>,
) -> Result<Uuid, GuardError> {
    let joined = [device_fingerprint, client_phone, client_ip]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(":");
    let fingerprint = sha256_hex(joined.as_bytes());
    let row = sqlx::query(
        "INSERT INTO attempt_groups (id, link_id, customer_fingerprint, updated_at) \
         VALUES ($1, $2, $3, now()) \
         ON CONFLICT (link_id, customer_fingerprint) DO UPDATE SET updated_at = now() \
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(link_id)
    .bind(fingerprint.as_str())
    .fetch_one(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    row.try_get::<Uuid, _>("id").map_err(GuardError::from)
}

/// `createAttempt` + the `attempt.transitioned` `created` outbox event (`repositories.ts:522-563`).
async fn insert_attempt(
    conn: &mut PgConnection,
    attempt: &NewAttempt<'_>,
) -> Result<CreatedAttempt, GuardError> {
    let id = Uuid::now_v7();
    let row = sqlx::query_as::<_, CreatedAttempt>(ATTEMPT_INSERT)
        .bind(id)
        .bind(attempt.reference)
        .bind(attempt.idempotency_key)
        .bind(attempt.link_id)
        .bind(attempt.attempt_group_id)
        .bind(attempt.application_id)
        .bind(attempt.merchant_id)
        .bind(attempt.rail_id)
        .bind(attempt.route_id)
        .bind(attempt.credential_set_id)
        .bind(attempt.gateway_version_id)
        .bind(attempt.commission_profile_id)
        .bind(attempt.env)
        .bind(attempt.mode)
        .bind(attempt.sub_mode)
        .bind(attempt.status)
        .bind(attempt.substatus)
        .bind(attempt.requested_amount)
        .bind(attempt.surcharge_amount)
        .bind(attempt.total_charged_amount)
        .bind(attempt.gateway_fee_amount)
        .bind(attempt.platform_commission_amount)
        .bind(attempt.net_merchant_amount)
        .bind(attempt.fee_bearer)
        .bind(attempt.settlement_target)
        .bind(attempt.wallet_id)
        .bind(attempt.wallet_gl_account_id)
        .bind(attempt.currency)
        .bind(attempt.customer_fields_masked.clone())
        .bind(attempt.client_ip)
        .bind(attempt.user_agent)
        .bind(attempt.expires_at)
        .bind(attempt.grace_expires_at)
        .bind(attempt.next_check_at)
        .bind(attempt.terminal_at)
        .fetch_one(&mut *conn)
        .await
        .map_err(GuardError::from)?;

    let mut payload = Map::new();
    payload.insert("event".to_owned(), Value::String("created".to_owned()));
    payload.insert("attemptId".to_owned(), Value::String(row.id.to_string()));
    payload.insert(
        "merchantId".to_owned(),
        Value::String(attempt.merchant_id.to_string()),
    );
    payload.insert(
        "routeId".to_owned(),
        Value::String(row.route_id.to_string()),
    );
    payload.insert("currency".to_owned(), Value::String(row.currency.clone()));
    payload.insert("status".to_owned(), Value::String(row.status.clone()));
    payload.insert(
        "substatus".to_owned(),
        row.substatus.clone().map_or(Value::Null, Value::String),
    );
    payload.insert(
        "totalChargedAmount".to_owned(),
        Value::String(money_text(&row.total_charged_amount)),
    );
    payload.insert(
        "netMerchantAmount".to_owned(),
        Value::String(money_text(&row.net_merchant_amount)),
    );
    payload.insert(
        "occurredAt".to_owned(),
        Value::String(js_iso(row.created_at)),
    );
    let created_at: DateTime<Utc> = DateTime::from_naive_utc_and_offset(row.created_at, Utc);
    sqlx::query(
        "INSERT INTO outbox_events (topic, aggregate_type, aggregate_id, merchant_id, payload_json, created_at) \
         VALUES ('attempt.transitioned', 'PAYMENT_ATTEMPT', $1, $2, $3::jsonb, $4)",
    )
    .bind(row.id.to_string())
    .bind(attempt.merchant_id)
    .bind(Value::Object(payload))
    .bind(created_at)
    .execute(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    Ok(row)
}

/// The inputs of one `aml_cases` insert (`createAmlCase`).
struct AmlCaseInput<'a> {
    subject_type: AmlSubjectType,
    subject_id: String,
    trigger_reason: String,
    severity: Severity,
    severity_inputs: &'a [crate::aml::SeverityInput],
    rule_id: Option<Uuid>,
    rule_version: Option<i32>,
    now: NaiveDateTime,
}

/// `createAmlCase`: an `OPEN`, confidential case with the SLA of its severity.
async fn insert_aml_case(
    conn: &mut PgConnection,
    case: &AmlCaseInput<'_>,
) -> Result<Uuid, GuardError> {
    let severity_inputs =
        serde_json::to_value(case.severity_inputs).unwrap_or_else(|_| Value::Array(Vec::new()));
    let row = sqlx::query(
        "INSERT INTO aml_cases (id, updated_at, subject_type, subject_id, trigger_reason, severity, \
                                severity_inputs_json, screening_id, rule_id, rule_version, status, sla_due_at, confidential) \
         VALUES ($1, now(), $2::\"AmlSubjectType\", $3, $4, $5::\"AmlSeverity\", $6::jsonb, NULL, $7, $8, \
                 'OPEN'::\"AmlCaseStatus\", $9, true) \
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(case.subject_type.as_str())
    .bind(case.subject_id.as_str())
    .bind(case.trigger_reason.as_str())
    .bind(case.severity.as_str())
    .bind(severity_inputs)
    .bind(case.rule_id)
    .bind(case.rule_version)
    .bind(sla_due_at(case.severity, case.now))
    .fetch_one(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    row.try_get::<Uuid, _>("id").map_err(GuardError::from)
}

/// `writeAuditLog` of the governance repository (`repositories.ts:830-847`, `writeAudit.ts`):
/// the compatibility `audit_log` row and, with a dedicated audit database, the outbox row that the
/// shipper copies.
pub(crate) async fn write_audit(
    conn: &mut PgConnection,
    actor_id: Uuid,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    after_json: Value,
) -> Result<(), GuardError> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO audit_log (id, updated_at, actor_id, role, action, entity_type, entity_id, \
                                before_json, after_json, approval_request_id) \
         VALUES ($1, now(), $2, 'SYSTEM', $3, $4, $5, '{}'::jsonb, $6::jsonb, NULL)",
    )
    .bind(id)
    .bind(actor_id)
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(after_json.clone())
    .execute(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    if audit_outbox_enabled() {
        sqlx::query(
            "INSERT INTO audit_outbox (id, actor_id, role, action, entity_type, entity_id, \
                                       before_json, after_json, created_at) \
             VALUES ($1, $2, 'SYSTEM', $3, $4, $5, '{}'::jsonb, $6::jsonb, now())",
        )
        .bind(id)
        .bind(actor_id)
        .bind(action)
        .bind(entity_type)
        .bind(entity_id)
        .bind(after_json)
        .execute(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    }
    Ok(())
}

/// `resolveRoute` without a pinned route (`:903-953`): the first active+healthy route of the rail
/// that has a verified credential set, a live gateway version and a commission profile.
///
/// The checkout initiate route resolves the visible rails first and passes a [`PinnedRoute`]; this
/// function exists for a caller that only has the rail code (POS intake, the sandbox console).
/// The inputs of the fallback route resolver (same filters as the visible-rails resolver).
pub struct RouteResolutionRequest<'a> {
    pub rail_code: &'a str,
    pub env: &'a str,
    pub merchant_id: Uuid,
    pub application_id: Uuid,
    pub requested_mode: &'a str,
    /// Requested amount; `None` skips amount limits/daily caps (legacy helper callers).
    pub amount: Option<Decimal>,
    /// Merchant risk tier; `None` loads it from the merchant row.
    pub risk_tier: Option<&'a str>,
    pub canary_key: &'a str,
    pub now: DateTime<Utc>,
}

/// The route of the request: the pinned one, or the first eligible one of the rail code.
///
/// Parity port of the checkout visible-rails resolver (`visible_rails.rs`): effective
/// gateway/route health (including canary routing), credential policy and verified credential
/// selection, commission profile hierarchy with effective windows, amount limits, daily caps,
/// maintenance windows, scope filters and effective-cost/priority/weight ranking.
///
/// The legacy helper without a requested amount/risk tier delegates here. Callers that have the
/// link amount should use [`resolve_route_for_rail_with`].
pub async fn resolve_route_for_rail(
    conn: &mut PgConnection,
    rail_code: &str,
    env: &str,
    merchant_id: Uuid,
    application_id: Uuid,
    requested_mode: &str,
) -> Result<PinnedRoute, GuardError> {
    resolve_route_for_rail_with(
        conn,
        &RouteResolutionRequest {
            rail_code,
            env,
            merchant_id,
            application_id,
            requested_mode,
            amount: None,
            risk_tier: None,
            canary_key: "",
            now: Utc::now(),
        },
    )
    .await
}

#[derive(Debug, Clone)]
struct RouteCandidateRow {
    route_id: Uuid,
    gateway_id: Uuid,
    active_version_id: Option<Uuid>,
    credential_policy: String,
    priority: i32,
    routing_strategy: String,
    weight: i32,
    cost_model: Value,
    min_amount: Decimal,
    max_amount: Option<Decimal>,
    daily_cap_amount: Option<Decimal>,
    status: String,
    route_health: String,
    route_gateway_health: String,
    maintenance_windows: Option<Value>,
    scope: Value,
}

#[derive(Debug, Clone)]
struct CredentialCandidate {
    id: Uuid,
    gateway_id: Uuid,
    owner_type: String,
    owner_merchant_id: Option<Uuid>,
    settlement_target: String,
}

#[derive(Debug, Clone)]
struct RankedCandidate {
    row: RouteCandidateRow,
    credential: CredentialCandidate,
    effective_cost: Decimal,
    degraded: bool,
}

#[derive(Debug, Clone, Copy)]
struct GuardRoutingPolicy {
    enabled: bool,
    canary_percent: Decimal,
    canary_max_amount: Option<Decimal>,
}

impl Default for GuardRoutingPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            canary_percent: Decimal::from(5),
            canary_max_amount: None,
        }
    }
}

/// Fallback route resolution with the full link/route context (parity with visible rails).
pub async fn resolve_route_for_rail_with(
    conn: &mut PgConnection,
    request: &RouteResolutionRequest<'_>,
) -> Result<PinnedRoute, GuardError> {
    let env_value = environment_value(request.env)?;
    let now_naive = request.now.naive_utc();

    let rail: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, collection_mode::text AS collection_mode FROM rails WHERE code = $1 LIMIT 1",
    )
    .bind(request.rail_code)
    .fetch_optional(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let Some((rail_id, collection_mode)) = rail else {
        return Err(GuardError::rail_not_found());
    };

    let risk_tier = match request.risk_tier {
        Some(value) => value.to_owned(),
        None => {
            let stored: Option<String> =
                sqlx::query_scalar("SELECT risk_tier::text FROM merchants WHERE id = $1")
                    .bind(request.merchant_id)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(GuardError::from)?;
            stored.unwrap_or_else(|| "STANDARD".to_owned())
        }
    };

    // Commission profile resolution: application+merchant, merchant, platform, default; each
    // newest effective_from, restricted to currently effective rows.
    let commission_profile_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT cp.id
           FROM commission_profiles cp
          WHERE cp.effective_from <= $4
            AND (cp.effective_to IS NULL OR cp.effective_to > $4)
            AND (
              (cp.rail_code = $1 AND cp.merchant_id = $2 AND cp.application_id = $3)
              OR (cp.rail_code = $1 AND cp.merchant_id = $2 AND cp.application_id IS NULL)
              OR (cp.rail_code = $1 AND cp.merchant_id IS NULL AND cp.application_id IS NULL)
              OR (cp.rail_code = 'default' AND cp.merchant_id IS NULL AND cp.application_id IS NULL)
            )
          ORDER BY CASE
                     WHEN cp.rail_code = $1 AND cp.merchant_id = $2 AND cp.application_id = $3 THEN 0
                     WHEN cp.rail_code = $1 AND cp.merchant_id = $2 AND cp.application_id IS NULL THEN 1
                     WHEN cp.rail_code = $1 AND cp.merchant_id IS NULL AND cp.application_id IS NULL THEN 2
                     ELSE 3
                   END ASC,
                   cp.effective_from DESC,
                   cp.created_at ASC,
                   cp.id ASC
          LIMIT 1",
    )
    .bind(request.rail_code)
    .bind(request.merchant_id)
    .bind(request.application_id)
    .bind(now_naive)
    .fetch_optional(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let Some(commission_profile_id) = commission_profile_id else {
        return Err(GuardError::no_eligible_route());
    };

    // Routing policy (canary subset).
    let policy_value: Option<Value> = sqlx::query_scalar(
        "SELECT value_json FROM platform_settings
          WHERE key = 'route_health.policy' AND scope = 'PLATFORM'
          ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let routing_policy = parse_guard_routing_policy(policy_value.as_ref());

    let route_rows = sqlx::query(
        "SELECT rr.id AS route_id,
                rr.gateway_id,
                g.active_version_id,
                rr.credential_policy::text AS credential_policy,
                rr.priority,
                rr.routing_strategy::text AS routing_strategy,
                rr.weight,
                rr.cost_model,
                rr.min_amount,
                rr.max_amount,
                rr.daily_cap_amount,
                rr.status::text AS status,
                rr.health_state::text AS route_health_state,
                rr.health_computed_state::text AS route_health_computed_state,
                rr.health_override_state::text AS route_health_override_state,
                rr.health_override_expires_at AS route_health_override_expires_at,
                rr.maintenance_windows,
                rr.scope,
                g.status::text AS gateway_status,
                g.health_state::text AS gateway_health_state,
                g.health_computed_state::text AS gateway_health_computed_state,
                g.health_override_state::text AS gateway_health_override_state,
                g.health_override_expires_at AS gateway_health_override_expires_at
           FROM rail_routes rr
           JOIN gateways g ON g.id = rr.gateway_id
          WHERE rr.rail_id = $1
          ORDER BY rr.id ASC",
    )
    .bind(rail_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(GuardError::from)?;

    let credential_rows = sqlx::query(
        "SELECT id, gateway_id, env::text AS env, owner_type::text AS owner_type,
                owner_merchant_id, settlement_target::text AS settlement_target
           FROM credential_sets
          WHERE status = 'VERIFIED' AND env = $1::\"GatewayEnvironmentType\"
          ORDER BY created_at ASC, id ASC",
    )
    .bind(env_value)
    .fetch_all(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let credentials: Vec<CredentialCandidate> = credential_rows
        .into_iter()
        .filter(|row| {
            row.try_get::<String, _>("env")
                .map(|env| env.eq_ignore_ascii_case(env_value))
                .unwrap_or(false)
        })
        .map(|row| {
            Ok(CredentialCandidate {
                id: row.try_get("id").map_err(GuardError::from)?,
                gateway_id: row.try_get("gateway_id").map_err(GuardError::from)?,
                owner_type: row.try_get("owner_type").map_err(GuardError::from)?,
                owner_merchant_id: row.try_get("owner_merchant_id").map_err(GuardError::from)?,
                settlement_target: row.try_get("settlement_target").map_err(GuardError::from)?,
            })
        })
        .collect::<Result<Vec<_>, GuardError>>()?;

    let mut candidates_rows: Vec<RouteCandidateRow> = Vec::new();
    for row in route_rows {
        let route_id: Uuid = row.try_get("route_id").map_err(GuardError::from)?;
        let gateway_id: Uuid = row.try_get("gateway_id").map_err(GuardError::from)?;
        let gateway_status: String = row.try_get("gateway_status").map_err(GuardError::from)?;
        if gateway_status != "LIVE" {
            continue;
        }
        let status: String = row.try_get("status").map_err(GuardError::from)?;
        if status != "ACTIVE" {
            continue;
        }
        let route_override_state: Option<String> = row
            .try_get("route_health_override_state")
            .map_err(GuardError::from)?;
        let route_override_expires: Option<NaiveDateTime> = row
            .try_get("route_health_override_expires_at")
            .map_err(GuardError::from)?;
        let route_health = effective_health_value(
            route_override_state,
            route_override_expires,
            row.try_get::<Option<String>, _>("route_health_computed_state")
                .map_err(GuardError::from)?,
            row.try_get::<String, _>("route_health_state")
                .map_err(GuardError::from)?,
            now_naive,
        );
        let gateway_health = effective_health_value(
            row.try_get::<Option<String>, _>("gateway_health_override_state")
                .map_err(GuardError::from)?,
            row.try_get::<Option<NaiveDateTime>, _>("gateway_health_override_expires_at")
                .map_err(GuardError::from)?,
            row.try_get::<Option<String>, _>("gateway_health_computed_state")
                .map_err(GuardError::from)?,
            row.try_get::<String, _>("gateway_health_state")
                .map_err(GuardError::from)?,
            now_naive,
        );
        candidates_rows.push(RouteCandidateRow {
            route_id,
            gateway_id,
            active_version_id: row.try_get("active_version_id").map_err(GuardError::from)?,
            credential_policy: row.try_get("credential_policy").map_err(GuardError::from)?,
            priority: row.try_get("priority").map_err(GuardError::from)?,
            routing_strategy: row.try_get("routing_strategy").map_err(GuardError::from)?,
            weight: row.try_get("weight").map_err(GuardError::from)?,
            cost_model: row.try_get("cost_model").map_err(GuardError::from)?,
            min_amount: row.try_get("min_amount").map_err(GuardError::from)?,
            max_amount: row.try_get("max_amount").map_err(GuardError::from)?,
            daily_cap_amount: row.try_get("daily_cap_amount").map_err(GuardError::from)?,
            status,
            route_health,
            route_gateway_health: gateway_health,
            maintenance_windows: row
                .try_get("maintenance_windows")
                .map_err(GuardError::from)?,
            scope: row.try_get("scope").map_err(GuardError::from)?,
        });
    }

    // Daily processed amounts only when an amount is provided and a candidate has a cap.
    let needs_daily = request.amount.is_some()
        && candidates_rows
            .iter()
            .any(|row| row.daily_cap_amount.is_some());
    let mut daily_processed = HashMap::new();
    if needs_daily {
        let timezone: String = sqlx::query_scalar(
            "SELECT COALESCE(NULLIF(trim(gateway_timezone), ''), 'Africa/Tripoli')
               FROM gateway_settings ORDER BY created_at ASC LIMIT 1",
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(GuardError::from)?
        .unwrap_or_else(|| "Africa/Tripoli".to_owned());
        let rows = sqlx::query(
            "SELECT route_id, SUM(total_charged_amount) AS processed_amount
               FROM payment_attempts
              WHERE status = 'SUCCEEDED'
                AND route_id IS NOT NULL
                AND COALESCE(terminal_at, created_at)
                    >= ((date_trunc('day', $1::timestamptz AT TIME ZONE $2) AT TIME ZONE $2)
                        AT TIME ZONE 'UTC')
                AND COALESCE(terminal_at, created_at)
                    < (((date_trunc('day', $1::timestamptz AT TIME ZONE $2) + interval '1 day')
                        AT TIME ZONE $2) AT TIME ZONE 'UTC')
              GROUP BY route_id",
        )
        .bind(request.now)
        .bind(&timezone)
        .fetch_all(&mut *conn)
        .await
        .map_err(GuardError::from)?;
        for row in rows {
            let route_id: Uuid = row.try_get("route_id").map_err(GuardError::from)?;
            let amount: Option<Decimal> =
                row.try_get("processed_amount").map_err(GuardError::from)?;
            daily_processed.insert(route_id, amount.unwrap_or_default());
        }
    }

    let routing_degraded_allowed = |route_id: Uuid, degraded: bool| -> bool {
        if !degraded {
            return true;
        }
        let percent = if routing_policy.enabled {
            routing_policy.canary_percent
        } else {
            Decimal::ZERO
        };
        if !canary_selected_guard(route_id, request.canary_key, percent) {
            return false;
        }
        if let (Some(max), Some(amount)) = (routing_policy.canary_max_amount, request.amount) {
            if amount > max {
                return false;
            }
        }
        true
    };

    let mut ranked: Vec<RankedCandidate> = Vec::new();
    for row in candidates_rows {
        if row.active_version_id.is_none() {
            continue;
        }
        if row.status != "ACTIVE" {
            continue;
        }
        if row.route_gateway_health == "OPEN_BREAKER" || row.route_health == "OPEN_BREAKER" {
            continue;
        }
        let degraded = row.route_gateway_health == "DEGRADED" || row.route_health == "DEGRADED";
        let health = if degraded {
            "DEGRADED"
        } else {
            row.route_health.as_str()
        };
        if health != "HEALTHY" && health != "DEGRADED" {
            continue;
        }
        if !routing_degraded_allowed(row.route_id, degraded) {
            continue;
        }
        if let Some(amount) = request.amount {
            if amount < row.min_amount {
                continue;
            }
            if row.max_amount.is_some_and(|max| amount > max) {
                continue;
            }
            if let Some(cap) = row.daily_cap_amount {
                let processed = daily_processed
                    .get(&row.route_id)
                    .copied()
                    .unwrap_or_default();
                if processed + amount > cap {
                    continue;
                }
            }
        }
        if maintenance_window_active_guard(row.maintenance_windows.as_ref(), request.now) {
            continue;
        }
        if !in_scope_guard(
            &row.scope,
            request.merchant_id,
            request.application_id,
            &risk_tier,
        ) {
            continue;
        }
        let Some(credential) =
            resolve_credential_candidate(&credentials, &row, request.merchant_id, env_value)
        else {
            continue;
        };
        let effective_cost =
            effective_route_cost(&row.cost_model, request.amount.unwrap_or_default());
        ranked.push(RankedCandidate {
            row,
            credential,
            effective_cost,
            degraded,
        });
    }

    if ranked.is_empty() {
        return Err(GuardError::no_eligible_route());
    }

    // Same comparator as the visible-rails resolver: the routing strategy of the LEFT route
    // decides the pair ordering.
    ranked.sort_by(|left, right| {
        let mut order = match left.row.routing_strategy.as_str() {
            "STRICT_PRIORITY" => right.row.priority.cmp(&left.row.priority),
            "WEIGHTED" => right.row.weight.cmp(&left.row.weight),
            _ => left
                .effective_cost
                .cmp(&right.effective_cost)
                .then_with(|| right.row.priority.cmp(&left.row.priority)),
        };
        if order.is_eq() {
            order = left.row.gateway_id.cmp(&right.row.gateway_id);
        }
        if order.is_eq() {
            order = left.credential.id.cmp(&right.credential.id);
        }
        if order.is_eq() {
            order = left.row.route_id.cmp(&right.row.route_id);
        }
        order
    });
    // Degraded canary candidates are placed at the front, mirroring the visible resolver.
    let (degraded, healthy): (Vec<_>, Vec<_>) =
        ranked.into_iter().partition(|entry| entry.degraded);
    let mut ordered = degraded;
    ordered.extend(healthy);
    let best = ordered
        .into_iter()
        .next()
        .ok_or_else(GuardError::no_eligible_route)?;

    Ok(PinnedRoute {
        rail_id,
        route_id: best.row.route_id,
        credential_set_id: best.credential.id,
        gateway_version_id: best
            .row
            .active_version_id
            .ok_or_else(GuardError::no_eligible_route)?,
        commission_profile_id,
        settlement_target: best.credential.settlement_target.clone(),
        gateway_id: best.row.gateway_id,
        mode: if collection_mode.is_empty() {
            Some(request.requested_mode.to_owned()).filter(|mode| !mode.is_empty())
        } else {
            Some(collection_mode)
        },
    })
}

fn effective_health_value(
    override_state: Option<String>,
    override_expires: Option<NaiveDateTime>,
    computed_state: Option<String>,
    base_state: String,
    now: NaiveDateTime,
) -> String {
    if let Some(override_state) = override_state {
        let active = override_expires.is_none_or(|expires| expires > now);
        if active {
            return override_state;
        }
    }
    computed_state.unwrap_or(base_state)
}

fn parse_guard_routing_policy(value: Option<&Value>) -> GuardRoutingPolicy {
    let defaults = GuardRoutingPolicy::default();
    let Some(Value::Object(map)) = value else {
        return defaults;
    };
    let enabled = map
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(defaults.enabled);
    let canary_percent = map
        .get("canaryPercent")
        .and_then(guard_json_decimal)
        .map(|percent| percent.clamp(Decimal::ZERO, Decimal::from(100)))
        .unwrap_or(defaults.canary_percent);
    let canary_max_amount = map
        .get("canaryMaxAmount")
        .and_then(guard_json_decimal)
        .filter(|amount| amount > &Decimal::ZERO);
    GuardRoutingPolicy {
        enabled,
        canary_percent,
        canary_max_amount,
    }
}

fn guard_json_decimal(value: &Value) -> Option<Decimal> {
    match value {
        Value::String(text) => Decimal::from_str_exact(text.trim()).ok(),
        Value::Number(number) => Decimal::from_str_exact(&number.to_string()).ok(),
        _ => None,
    }
}

fn canary_selected_guard(route_id: Uuid, canary_key: &str, percent: Decimal) -> bool {
    if canary_key.is_empty() || percent <= Decimal::ZERO {
        return false;
    }
    if percent >= Decimal::from(100) {
        return true;
    }
    let text = format!("{route_id}:{canary_key}");
    let mut hash: u32 = 2_166_136_261;
    for unit in text.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16_777_619);
    }
    Decimal::from(hash % 100) < percent
}

fn maintenance_window_active_guard(value: Option<&Value>, now: DateTime<Utc>) -> bool {
    let Some(Value::Array(windows)) = value else {
        return false;
    };
    let instant = now.timestamp_millis();
    windows.iter().any(|window| {
        let Some(object) = window.as_object() else {
            return false;
        };
        let start = object
            .get("start")
            .and_then(Value::as_str)
            .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
            .map(|instant| instant.timestamp_millis());
        let end = object
            .get("end")
            .and_then(Value::as_str)
            .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
            .map(|instant| instant.timestamp_millis());
        match (start, end) {
            (Some(start), Some(end)) => instant >= start && instant < end,
            _ => false,
        }
    })
}

fn in_scope_guard(scope: &Value, merchant_id: Uuid, application_id: Uuid, risk_tier: &str) -> bool {
    let Some(object) = scope.as_object() else {
        return true;
    };
    let list = |snake: &str, camel: &str| -> Option<Vec<String>> {
        object
            .get(snake)
            .or_else(|| object.get(camel))
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| match entry {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    })
                    .collect()
            })
    };
    if let Some(merchants) = list("merchant_ids", "merchantIds") {
        if !merchants.iter().any(|id| id == &merchant_id.to_string()) {
            return false;
        }
    }
    if let Some(applications) = list("application_ids", "applicationIds") {
        if !applications
            .iter()
            .any(|id| id == &application_id.to_string())
        {
            return false;
        }
    }
    if let Some(tiers) = list("risk_tiers", "riskTiers") {
        if !tiers.iter().any(|tier| tier == risk_tier) {
            return false;
        }
    }
    if let Some(channels) = list("channels", "channels") {
        if !channels.iter().any(|channel| channel == "WEB") {
            return false;
        }
    }
    true
}

fn resolve_credential_candidate(
    credentials: &[CredentialCandidate],
    route: &RouteCandidateRow,
    merchant_id: Uuid,
    env: &str,
) -> Option<CredentialCandidate> {
    let _ = env;
    let matching: Vec<&CredentialCandidate> = credentials
        .iter()
        .filter(|set| {
            if set.gateway_id != route.gateway_id {
                return false;
            }
            match route.credential_policy.as_str() {
                "PLATFORM" => set.owner_type == "PLATFORM",
                "MERCHANT_REQUIRED" => {
                    set.owner_type == "MERCHANT" && set.owner_merchant_id == Some(merchant_id)
                }
                _ => {
                    set.owner_type == "PLATFORM"
                        || (set.owner_type == "MERCHANT"
                            && set.owner_merchant_id == Some(merchant_id))
                }
            }
        })
        .collect();
    matching
        .iter()
        .find(|set| set.owner_type == "PLATFORM")
        .map(|set| (*set).clone())
        .or_else(|| matching.first().map(|set| (*set).clone()))
}

fn effective_route_cost(model: &Value, amount: Decimal) -> Decimal {
    let Some(model) = model.as_object() else {
        return Decimal::ZERO;
    };
    let hundred = Decimal::from(100);
    let mut cost = Decimal::ZERO;
    if let Some(flat) = model.get("flat").and_then(guard_json_decimal) {
        cost += flat;
    }
    if let Some(percent) = model.get("percent").and_then(guard_json_decimal) {
        cost += amount * percent / hundred;
    }
    if matches!(
        model.get("calc_type").and_then(Value::as_str),
        Some("TIERED" | "HYBRID")
    ) {
        if let Some(Value::Array(tiers)) = model.get("tiers") {
            for tier in tiers {
                let Some(tier) = tier.as_object() else {
                    continue;
                };
                let up_to = tier.get("up_to").and_then(guard_json_decimal);
                if up_to.is_none_or(|limit| amount <= limit) {
                    if let Some(flat) = tier.get("flat").and_then(guard_json_decimal) {
                        cost += flat;
                    }
                    if let Some(percent) = tier.get("percent").and_then(guard_json_decimal) {
                        cost += amount * percent / hundred;
                    }
                    break;
                }
            }
        }
    }
    if let Some(min) = model.get("min").and_then(guard_json_decimal) {
        cost = cost.max(min);
    }
    if let Some(max) = model.get("max").and_then(guard_json_decimal) {
        cost = cost.min(max);
    }
    cost
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screening::MockScreeningProvider;
    use sqlx::Execute;

    #[test]
    fn fail_closed_setting_parsing() {
        assert!(screening_fail_closed_from_setting(None));
        assert!(screening_fail_closed_from_setting(Some(&Value::Bool(true))));
        assert!(!screening_fail_closed_from_setting(Some(&Value::Bool(
            false
        ))));
        assert!(!screening_fail_closed_from_setting(Some(
            &serde_json::json!({"failClosed": false})
        )));
        assert!(!screening_fail_closed_from_setting(Some(
            &serde_json::json!({"fail_closed": false})
        )));
        assert!(screening_fail_closed_from_setting(Some(
            &serde_json::json!({"other": false})
        )));
        assert!(screening_fail_closed_from_setting(Some(
            &serde_json::json!("anything")
        )));
    }

    #[test]
    fn self_payment_policy_parsing() {
        assert_eq!(
            self_payment_policy_from_setting(None),
            SelfPaymentPolicy::Block
        );
        for allow in [
            serde_json::json!("ALLOW"),
            serde_json::json!(" allow "),
            serde_json::json!("PERMIT"),
            serde_json::json!("off"),
        ] {
            assert_eq!(
                self_payment_policy_from_setting(Some(&allow)),
                SelfPaymentPolicy::Allow,
                "{allow}"
            );
        }
        for block in [
            serde_json::json!("BLOCK"),
            serde_json::json!(""),
            serde_json::json!({"policy": "never"}),
            serde_json::json!(true),
        ] {
            assert_eq!(
                self_payment_policy_from_setting(Some(&block)),
                SelfPaymentPolicy::Block,
                "{block}"
            );
        }
        assert_eq!(
            self_payment_policy_from_setting(Some(&serde_json::json!({"policy": "ALLOW"}))),
            SelfPaymentPolicy::Allow
        );
    }

    #[test]
    fn references_look_like_the_ts_reference() {
        let reference = build_reference(1_700_000_000_000);
        assert!(reference.starts_with("PA-"), "{reference}");
        let parts: Vec<&str> = reference.split('-').collect();
        assert_eq!(parts.len(), 3, "{reference}");
        assert_eq!(parts[0], "PA");
        assert_eq!(parts[1], base36(1_700_000_000_000));
        assert_eq!(parts[2].len(), 10);
        assert!(parts[2]
            .chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_lowercase()));
        // Two references never collide (the suffix is UUID v7 based).
        assert_ne!(build_reference(1), build_reference(1));
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "Z");
        assert_eq!(base36(36), "10");
    }

    #[test]
    fn amounts_come_from_the_route_strings() {
        let amounts = GuardAmounts {
            surcharge_amount: Some("0.123456".to_owned()),
            total_charged_amount: Some("110.00005".to_owned()),
            platform_commission_amount: Some("5.5".to_owned()),
            net_merchant_amount: Some("104.5".to_owned()),
            gateway_fee_amount: Some("1".to_owned()),
        };
        let resolved = ResolvedAmounts::resolve("100".parse().expect("money"), Some(&amounts))
            .expect("amounts");
        assert_eq!(money_text(&resolved.requested), "100.0000");
        assert_eq!(money_text(&resolved.surcharge), "0.1235");
        assert_eq!(money_text(&resolved.total_charged), "110.0001");
        assert_eq!(money_text(&resolved.commission), "5.5000");
        assert_eq!(money_text(&resolved.net), "104.5000");
        assert_eq!(
            resolved.gateway_fee.map(|fee| money_text(&fee)),
            Some("1.0000".to_owned())
        );
    }

    #[test]
    fn missing_amounts_fall_back_like_the_ts_helper() {
        // No amounts at all: requested + 0 surcharge, total − 0 commission, no gateway fee.
        let resolved =
            ResolvedAmounts::resolve("100".parse().expect("money"), None).expect("amounts");
        assert_eq!(money_text(&resolved.total_charged), "100.0000");
        assert_eq!(money_text(&resolved.net), "100.0000");
        assert_eq!(resolved.gateway_fee, None);

        // A surcharge with no total: the total is requested + surcharge.
        let amounts = GuardAmounts {
            surcharge_amount: Some("2.5".to_owned()),
            ..GuardAmounts::default()
        };
        let resolved = ResolvedAmounts::resolve("100".parse().expect("money"), Some(&amounts))
            .expect("amounts");
        assert_eq!(money_text(&resolved.total_charged), "102.5000");

        // An unparseable amount is the TS 400 INVALID_AMOUNT.
        let broken = GuardAmounts {
            total_charged_amount: Some("1e5".to_owned()),
            ..GuardAmounts::default()
        };
        let error = ResolvedAmounts::resolve("100".parse().expect("money"), Some(&broken))
            .expect_err("invalid amount");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_AMOUNT");
    }

    #[test]
    fn outcome_names_are_the_ts_wire_names() {
        // The checkout route normalises `Debug` with `to_ascii_uppercase`; BLOCK and HOLD must be
        // exact, and the other outcomes keep the TS union spelling.
        assert_eq!(format!("{:?}", GuardOutcome::Block), "BLOCK");
        assert_eq!(format!("{:?}", GuardOutcome::Hold), "HOLD");
        assert_eq!(format!("{:?}", GuardOutcome::CaseOnly), "CASE_ONLY");
        assert_eq!(format!("{:?}", GuardOutcome::Allow), "ALLOW");
        assert_eq!(format!("{:?}", GuardOutcome::Flag), "FLAG");
        assert!(GuardOutcome::Block.is_block());
        assert!(GuardOutcome::Hold.is_hold());
        assert!(!GuardOutcome::Allow.is_block());
    }

    #[test]
    fn iso_timestamps_have_three_fraction_digits() {
        let value = NaiveDateTime::parse_from_str("2026-11-28 12:00:00.5", "%Y-%m-%d %H:%M:%S%.f")
            .expect("date");
        assert_eq!(js_iso(value), "2026-11-28T12:00:00.500Z");
        let value = NaiveDateTime::parse_from_str("2026-11-28 12:00:00", "%Y-%m-%d %H:%M:%S")
            .expect("date");
        assert_eq!(js_iso(value), "2026-11-28T12:00:00.000Z");
    }

    #[test]
    fn environment_values_are_validated() {
        assert_eq!(environment_value("live").expect("env"), "LIVE");
        assert_eq!(environment_value(" SANDBOX ").expect("env"), "SANDBOX");
        let error = environment_value("TEST").expect_err("refused");
        assert_eq!(error.status, 500);
    }

    #[test]
    fn hot_path_subject_uses_the_merchant_and_payer_identifiers() {
        let provider =
            MockScreeningProvider::new(None, ScreeningResultCode::Clear, Vec::new(), None);
        let merchant = MerchantRow {
            id: Uuid::from_u128(1),
            legal_name: "Al Noor".to_owned(),
            trade_name: Some("Noor Pay".to_owned()),
            tax_id: Some("TAX-1".to_owned()),
            registration_no: Some("REG-1".to_owned()),
            status: "ACTIVE".to_owned(),
            risk_tier: "STANDARD".to_owned(),
            country: Some("LY".to_owned()),
            commission_receivable_ceiling: None,
        };
        let customer = GuardCustomer {
            phone: Some("0912345678".to_owned()),
            ip: Some("1.2.3.4".to_owned()),
            card_alias: Some("411111".to_owned()),
            device_fingerprint: Some("fp".to_owned()),
            wallet_id: None,
            name: Some("Ahmed".to_owned()),
        };
        let result = screen_hot_path(
            &provider,
            &merchant,
            &customer,
            Some("0912345678"),
            Some("411111"),
        );
        assert_eq!(result.result, ScreeningResultCode::Clear);
        assert_eq!(result.input_hash.len(), 64);
    }

    #[test]
    fn hot_path_screening_fails_closed_without_a_local_list() {
        let provider = MockScreeningProvider::without_local_list("EXTERNAL");
        let merchant = MerchantRow {
            id: Uuid::from_u128(1),
            legal_name: "Al Noor".to_owned(),
            trade_name: None,
            tax_id: None,
            registration_no: None,
            status: "ACTIVE".to_owned(),
            risk_tier: "STANDARD".to_owned(),
            country: None,
            commission_receivable_ceiling: None,
        };
        let customer = GuardCustomer::default();
        let result = screen_hot_path(&provider, &merchant, &customer, None, None);
        assert_eq!(result.result, ScreeningResultCode::Error);
        assert_eq!(
            result.error.as_deref(),
            Some("SCREENING_PROVIDER_LOCAL_UNAVAILABLE")
        );
    }

    #[test]
    fn route_and_mode_resolution() {
        let mut input = sample_input();
        input.mode = Some("OTP_PULL".to_owned());
        let pinned = PinnedRoute {
            mode: Some("REDIRECT".to_owned()),
            ..sample_pinned_route()
        };
        let route = ResolvedRoute::from_pinned(&pinned, input.mode.as_deref());
        assert_eq!(route.mode, "REDIRECT");
        assert_eq!(attempt_mode(&input, &route), "OTP_PULL");

        input.mode = None;
        let route = ResolvedRoute::from_pinned(&pinned, input.mode.as_deref());
        assert_eq!(attempt_mode(&input, &route), "REDIRECT");

        let unpinned_mode = PinnedRoute {
            mode: None,
            ..sample_pinned_route()
        };
        let route = ResolvedRoute::from_pinned(&unpinned_mode, None);
        assert_eq!(route.mode, "OTP_PULL");
    }

    #[test]
    fn amount_band_predicates_keep_each_band_as_one_or_operand() {
        let mut builder =
            QueryBuilder::<Postgres>::new("SELECT 1 FROM payment_attempts WHERE created_at >= ");
        builder.push_bind(
            NaiveDateTime::parse_from_str("2026-11-28 12:00:00", "%Y-%m-%d %H:%M:%S")
                .expect("date"),
        );
        push_amount_band_predicates(
            &mut builder,
            &[
                crate::aml::AmountBand {
                    lower: Decimal::new(100, 0),
                    upper: Decimal::new(200, 0),
                },
                crate::aml::AmountBand {
                    lower: Decimal::new(300, 0),
                    upper: Decimal::new(400, 0),
                },
            ],
        );
        let query = builder.build();
        let sql = query.sql();
        let sql = sql.as_str();
        assert!(!sql.contains(">=  OR"), "{sql}");
        assert_eq!(sql.matches(" OR ").count(), 1, "{sql}");
        assert!(sql.contains(">= $2"), "{sql}");
        assert!(sql.contains("< $3"), "{sql}");
        assert!(sql.contains(">= $4"), "{sql}");
        assert!(sql.contains("< $5"), "{sql}");
    }

    #[test]
    fn pinned_route_availability_requires_a_live_gateway_and_closed_breakers() {
        assert!(PINNED_ROUTE_AVAILABILITY_SQL.contains("g.status = 'LIVE'"));
        assert!(PINNED_ROUTE_AVAILABILITY_SQL.contains("rr.status = 'ACTIVE'"));
        assert_eq!(
            PINNED_ROUTE_AVAILABILITY_SQL
                .matches("<> 'OPEN_BREAKER'")
                .count(),
            2
        );
        assert!(PINNED_ROUTE_AVAILABILITY_SQL.contains("JOIN gateways g"));
    }

    #[test]
    fn aml_window_cache_key_uses_the_scope() {
        let merchant = Uuid::from_u128(1);
        let application = Uuid::from_u128(2);
        let other_application = Uuid::from_u128(3);
        assert_eq!(
            aml_window_cache_key(merchant, application, "LYD"),
            aml_window_cache_key(merchant, application, "LYD")
        );
        assert_ne!(
            aml_window_cache_key(merchant, application, "LYD"),
            aml_window_cache_key(merchant, application, "USD")
        );
        assert_ne!(
            aml_window_cache_key(merchant, application, "LYD"),
            aml_window_cache_key(merchant, other_application, "LYD")
        );
    }

    #[test]
    fn active_status_predicate_stays_enum_typed() {
        let mut builder =
            QueryBuilder::<Postgres>::new("SELECT 1 FROM payment_attempts WHERE 1 = 1");
        push_active_status_predicate(&mut builder);
        let query = builder.build();
        let sql = query.sql();
        let sql = sql.as_str();
        assert!(sql.contains("status IN ("), "{sql}");
        assert!(sql.contains("'SUCCEEDED'::\"AttemptStatus\""), "{sql}");
        assert!(!sql.contains("status::text"), "{sql}");
    }

    #[test]
    fn scope_predicate_fails_closed_when_end_client_fact_is_missing() {
        let scope = VelocityScope {
            merchant_id: Uuid::from_u128(1),
            application_id: Uuid::from_u128(2),
            link_id: Uuid::from_u128(3),
            rail_code: "edfali".to_owned(),
            client_ip: None,
            client_phone: None,
            card_alias: None,
            currency: "LYD".to_owned(),
        };
        let rail_id = Uuid::from_u128(4);
        for scope_type in [
            VelocityScopeType::EndClientIp,
            VelocityScopeType::EndClientPhone,
            VelocityScopeType::EndClientCard,
        ] {
            let mut builder =
                QueryBuilder::<Postgres>::new("SELECT 1 FROM payment_attempts WHERE 1 = 1");
            push_scope_predicate(&mut builder, scope_type, &scope, rail_id);
            let query = builder.build();
            let sql = query.sql();
            let sql_str = sql.as_ref();
            assert!(
                sql_str.contains(" AND FALSE"),
                "expected AND FALSE for {scope_type:?}, got: {sql_str}"
            );
        }
    }

    fn sample_pinned_route() -> PinnedRoute {
        PinnedRoute {
            rail_id: Uuid::from_u128(3),
            route_id: Uuid::from_u128(4),
            credential_set_id: Uuid::from_u128(5),
            gateway_version_id: Uuid::from_u128(6),
            commission_profile_id: Uuid::from_u128(7),
            settlement_target: "PLATFORM_CLEARING".to_owned(),
            gateway_id: Uuid::from_u128(8),
            mode: None,
        }
    }

    fn sample_input() -> GuardInput {
        let now = chrono::DateTime::from_naive_utc_and_offset(
            NaiveDateTime::parse_from_str("2026-11-28 12:00:00", "%Y-%m-%d %H:%M:%S")
                .expect("date"),
            Utc,
        );
        GuardInput {
            link_key: "pl_key".to_owned(),
            rail_code: "edfali".to_owned(),
            application_id: Uuid::from_u128(1),
            merchant_id: Uuid::from_u128(2),
            env: "LIVE".to_owned(),
            channel: "WEB".to_owned(),
            mode: Some("OTP_PULL".to_owned()),
            sub_mode: None,
            customer: GuardCustomer::default(),
            idempotency_key: None,
            client_ip: None,
            user_agent: None,
            requested_by_user_id: None,
            pinned_route: Some(sample_pinned_route()),
            amounts: Some(GuardAmounts {
                surcharge_amount: None,
                total_charged_amount: Some("100.0000".to_owned()),
                platform_commission_amount: Some("5.0000".to_owned()),
                net_merchant_amount: Some("95.0000".to_owned()),
                gateway_fee_amount: Some("0.0000".to_owned()),
            }),
            customer_fields: None,
            expires_at: now,
            grace_expires_at: now,
            next_check_at: now,
            start_initiating: false,
            skip_replay_precheck: false,
        }
    }
}
