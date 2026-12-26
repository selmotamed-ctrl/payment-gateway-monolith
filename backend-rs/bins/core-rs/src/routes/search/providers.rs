//! The global-search provider SQL.
//!
//! Port of the providers registered in `core-back/lib/globalSearch.ts` that this read slice
//! implements. Every query is parameterised; the term reaches PostgreSQL only as a bind value and
//! LIKE wildcards are composed in SQL (`'%' || $n || '%'`), never concatenated in Rust.
//!
//! Implemented providers: all 21 registered providers, in the TS order (`merchant` 10 through
//! `audit_log` 200). The audit provider reads the `audit_log` table through the main pool, exactly
//! like the TS provider when `auditStore` is absent; the dedicated audit-database port is not
//! wired here.
//!
//! The TS code has **no `application` provider** (`V1_SEARCH_TYPES` lists 21 types; the closest
//! commerce record is the merchant). This port does not invent one.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Utc};
use pg_search::{MatchSignals, MetaValue, SearchCandidate, SearchHit, SearchType};
use rust_decimal::RoundingStrategy;
use serde_json::Value;
use sqlx::postgres::{PgRow, Postgres};
use sqlx::{PgPool, QueryBuilder, Row};
use uuid::Uuid;

use super::Actor;

/// The providers this slice runs.
pub const IMPLEMENTED: &[SearchType] = &[
    SearchType::Merchant,
    SearchType::PaymentAttempt,
    SearchType::OperatorCase,
    SearchType::GatewayInquiry,
    SearchType::Approval,
    SearchType::JoinRequest,
    SearchType::KybDocument,
    SearchType::Dispute,
    SearchType::Adjustment,
    SearchType::Cashout,
    SearchType::ReconciliationRun,
    SearchType::AmlCase,
    SearchType::AmlScreening,
    SearchType::AmlRule,
    SearchType::AmlReport,
    SearchType::Gateway,
    SearchType::CredentialSet,
    SearchType::Rail,
    SearchType::Route,
    SearchType::User,
    SearchType::AuditLog,
];

/// True when [`run`] understands this provider.
#[must_use]
pub fn implemented(provider: SearchType) -> bool {
    IMPLEMENTED.contains(&provider)
}

/// `canAccess` of every registered provider.
#[must_use]
pub fn can_access(provider: SearchType, actor: Actor<'_>) -> bool {
    let confidential_aml = || {
        matches!(
            actor.role.to_ascii_uppercase().as_str(),
            "COMPLIANCE" | "MLRO"
        ) || actor.has_any(&["aml:read", "aml:write"])
    };
    match provider {
        SearchType::Merchant => actor.has("merchant:read"),
        SearchType::PaymentAttempt => actor.has("attempt:read") && actor.has("merchant:read"),
        SearchType::OperatorCase | SearchType::GatewayInquiry => {
            actor.has_any(&["case:read", "operator:read"])
        }
        SearchType::Approval => actor.has("approval:read"),
        SearchType::JoinRequest | SearchType::KybDocument => {
            actor.has_any(&["kyb:read", "compliance:read"])
        }
        SearchType::Dispute => actor.has("dispute:read"),
        SearchType::Adjustment => actor.has("finance:read"),
        SearchType::Cashout => actor.has("cashout:read"),
        SearchType::ReconciliationRun => actor.has("reconciliation:read"),
        SearchType::AmlCase
        | SearchType::AmlScreening
        | SearchType::AmlRule
        | SearchType::AmlReport => confidential_aml(),
        SearchType::Gateway => actor.has("gateway:read"),
        SearchType::CredentialSet => actor.has_any(&[
            "credential:read",
            "credential:write",
            "gateway:read",
            "gateway:write",
        ]),
        SearchType::Rail | SearchType::Route => actor.has("gateway:read"),
        SearchType::User => actor.has_any(&["user:read", "security:read"]),
        SearchType::AuditLog => actor.has("security:read"),
    }
}

/// The status values each provider accepts in `status:` (`scopedStatusIn`).
#[must_use]
pub fn scoped_status(provider: SearchType, status: Option<&str>) -> Option<String> {
    let value = status?;
    let allowed: &[&str] = match provider {
        SearchType::Merchant => &["PENDING", "ACTIVE", "SUSPENDED", "REJECTED", "CLOSED"],
        SearchType::PaymentAttempt => &[
            "CREATED",
            "INITIATING",
            "AWAITING_CUSTOMER",
            "AUTHORIZING",
            "VERIFYING",
            "UNKNOWN",
            "SUCCEEDED",
            "FAILED",
            "EXPIRED",
            "CANCELLED",
            "BLOCKED",
            "PARTIALLY_REFUNDED",
            "REFUNDED",
            "DISPUTED",
        ],
        SearchType::Cashout => &[
            "PENDING",
            "REJECTED",
            "PROCESSING",
            "COMPLETE",
            "SUBTRACTED",
        ],
        SearchType::Dispute => &[
            "OPENED",
            "EVIDENCE_REQUESTED",
            "EVIDENCE_SUBMITTED",
            "WON",
            "LOST",
            "EXPIRED",
            "WITHDRAWN",
        ],
        SearchType::Adjustment => &[
            "DRAFT",
            "PENDING_REVIEW",
            "APPROVED",
            "EXECUTING",
            "EXECUTED",
            "REJECTED",
        ],
        SearchType::Gateway => &[
            "DRAFT",
            "SANDBOX_VERIFIED",
            "PENDING_APPROVAL",
            "LIVE",
            "SUSPENDED",
            "RETIRED",
        ],
        SearchType::Route => &["ACTIVE", "PAUSED", "DRAINING"],
        SearchType::User => &["INVITED", "ACTIVE", "SUSPENDED", "DISABLED"],
        SearchType::OperatorCase => &["OPEN", "IN_PROGRESS", "PENDING_CHECKER", "RESOLVED"],
        SearchType::GatewayInquiry => &[
            "SCHEDULED",
            "RUNNING",
            "RETRYING",
            "COMPLETED",
            "FAILED",
            "CANCELLED",
            "EXPIRED",
        ],
        SearchType::Approval => &[
            "DRAFT",
            "PENDING_REVIEW",
            "APPROVED",
            "EXECUTED",
            "REJECTED",
            "EXPIRED",
        ],
        SearchType::JoinRequest => &[
            "DRAFT",
            "SUBMITTED",
            "IN_REVIEW",
            "INFO_REQUESTED",
            "PENDING_CHECKER",
            "APPROVED",
            "REJECTED",
            "WITHDRAWN",
            "EXPIRED",
        ],
        SearchType::KybDocument => &["UPLOADED", "ACCEPTED", "REJECTED", "EXPIRED"],
        SearchType::AmlCase => &[
            "OPEN",
            "IN_REVIEW",
            "PENDING_CHECKER",
            "RELEASED",
            "REJECTED_VOID",
            "FROZEN",
            "ESCALATED_STR",
        ],
        SearchType::AmlScreening => &["CLEAR", "POTENTIAL_MATCH", "CONFIRMED_MATCH", "ERROR"],
        SearchType::AmlRule => &["ACTIVE", "INACTIVE"],
        SearchType::AmlReport => &[
            "DRAFT",
            "PENDING_CHECKER",
            "APPROVED",
            "SUBMITTED",
            "ACKNOWLEDGED",
            "REJECTED_BY_AUTHORITY",
        ],
        SearchType::CredentialSet => &["UNTESTED", "VERIFIED", "FAILING", "REVOKED"],
        _ => &[],
    };
    allowed.contains(&value).then(|| value.to_owned())
}

static ARABIC_FTS_ENABLED: AtomicBool = AtomicBool::new(true);

/// Applies the `arabic_fts_search` flag once per search request (Campaign v2 R6): the previous
/// per-provider lookup issued up to 21 extra `feature_flags` queries per full search.
pub fn set_arabic_fts_enabled(enabled: bool) {
    ARABIC_FTS_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Escape `\`, `%`, and `_` in one pass for PostgreSQL `LIKE`/`ILIKE ... ESCAPE '\'`.
/// Returns [`std::borrow::Cow::Borrowed`] when the input contains no metacharacters.
fn escape_like(value: &str) -> std::borrow::Cow<'_, str> {
    if !value.bytes().any(|b| matches!(b, b'\\' | b'%' | b'_')) {
        return std::borrow::Cow::Borrowed(value);
    }
    let mut escaped = String::with_capacity(value.len() + 4);
    for ch in value.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    std::borrow::Cow::Owned(escaped)
}

fn or_like(builder: &mut QueryBuilder<Postgres>, first: &mut bool, column: &str, value: &str) {
    if *first {
        *first = false;
    } else {
        builder.push(" OR ");
    }
    let escaped_value = escape_like(value).into_owned();
    let arabic_normalized = pg_search::fts::normalize_arabic_fts(value);
    if ARABIC_FTS_ENABLED.load(Ordering::Relaxed)
        && value
            .chars()
            .any(|ch| ('\u{0600}'..='\u{06FF}').contains(&ch))
        && !arabic_normalized.is_empty()
    {
        let escaped_arabic = escape_like(&arabic_normalized).into_owned();
        builder
            .push("(")
            .push(column)
            .push(" ILIKE '%' || ")
            .push_bind(escaped_value)
            .push(" || '%' ESCAPE '\\' OR pgw_normalize_arabic(COALESCE(")
            .push(column)
            .push(", '')) LIKE '%' || ")
            .push_bind(escaped_arabic)
            .push(" || '%' ESCAPE '\\'")
            .push(")");
    } else {
        builder
            .push(column)
            .push(" ILIKE '%' || ")
            .push_bind(escaped_value)
            .push(" || '%' ESCAPE '\\'");
    }
}

fn or_like_phone(
    builder: &mut QueryBuilder<Postgres>,
    first: &mut bool,
    column: &str,
    variants: &[String],
) {
    for variant in variants {
        if *first {
            *first = false;
        } else {
            builder.push(" OR ");
        }
        builder
            .push(column)
            .push(" ILIKE '%' || ")
            .push_bind(escape_like(variant).into_owned())
            .push(" || '%' ESCAPE '\\'");
    }
}

fn or_id(
    builder: &mut QueryBuilder<Postgres>,
    first: &mut bool,
    column: &str,
    value: Option<Uuid>,
) {
    if let Some(id) = value {
        if *first {
            *first = false;
        } else {
            builder.push(" OR ");
        }
        builder.push(column).push(" = ").push_bind(id);
    }
}

fn parse_uuid(value: &str) -> Option<Uuid> {
    Uuid::parse_str(value.trim()).ok()
}

fn opt(row: &PgRow, column: &str) -> Result<Option<String>, sqlx::Error> {
    row.try_get(column)
}

fn millis(naive: chrono::NaiveDateTime) -> i64 {
    DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc).timestamp_millis()
}

fn compact(values: &[Option<&str>]) -> Option<String> {
    let parts: Vec<&str> = values
        .iter()
        .flatten()
        .copied()
        .filter(|value| !value.is_empty())
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    }
}

/// `amountText` without floats: two decimals, half away from zero.
fn amount_text(value: Option<rust_decimal::Decimal>) -> String {
    let mut amount = value
        .unwrap_or_default()
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    amount.rescale(2);
    amount.to_string()
}

/// Run one provider (`fetchCandidates` + `extractMatchSignals` + `toResultItem`).
pub async fn run(
    pool: &PgPool,
    provider: SearchType,
    parsed: &pg_search::ParsedSearchQuery,
    actor: Actor<'_>,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    match provider {
        SearchType::Merchant => merchants(pool, parsed, actor, take).await,
        SearchType::PaymentAttempt => payment_attempts(pool, parsed, take).await,
        SearchType::OperatorCase => operator_cases(pool, parsed, take).await,
        SearchType::GatewayInquiry => gateway_inquiries(pool, parsed, take).await,
        SearchType::Approval => approvals(pool, parsed, take).await,
        SearchType::JoinRequest => join_requests(pool, parsed, take).await,
        SearchType::KybDocument => kyb_documents(pool, parsed, take).await,
        SearchType::Dispute => disputes(pool, parsed, take).await,
        SearchType::Adjustment => adjustments(pool, parsed, take).await,
        SearchType::Cashout => cashouts(pool, parsed, take).await,
        SearchType::ReconciliationRun => reconciliation_runs(pool, parsed, take).await,
        SearchType::AmlCase => aml_cases(pool, parsed, take).await,
        SearchType::AmlScreening => aml_screenings(pool, parsed, take).await,
        SearchType::AmlRule => aml_rules(pool, parsed, take).await,
        SearchType::AmlReport => aml_reports(pool, parsed, take).await,
        SearchType::Gateway => gateways(pool, parsed, take).await,
        SearchType::CredentialSet => credential_sets(pool, parsed, take).await,
        SearchType::Rail => rails(pool, parsed, take).await,
        SearchType::Route => routes(pool, parsed, take).await,
        SearchType::User => users(pool, parsed, take).await,
        SearchType::AuditLog => audit_logs(pool, parsed, take).await,
    }
}

async fn merchants(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    actor: Actor<'_>,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    // `hasMerchantSensitiveAccess`: SUPPORT never sees tax id / registration number.
    let sensitive = actor.role != "SUPPORT"
        && actor.has_any(&["merchant:write", "compliance:read", "compliance:write"]);
    let mut builder = QueryBuilder::new(
        "SELECT m.id, m.legal_name, m.trade_name, m.display_name, m.contact_email, \
                m.contact_phone, m.status::text AS status, m.risk_tier::text AS risk_tier, \
                m.updated_at",
    );
    if sensitive {
        builder.push(", m.tax_id, m.registration_no");
    }
    builder.push(" FROM merchants m WHERE true");
    if let Some(status) = scoped_status(SearchType::Merchant, parsed.scoped_status.as_deref()) {
        builder.push(" AND m.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "m.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "m.legal_name", &parsed.term);
    or_like(&mut builder, &mut first, "m.trade_name", &parsed.term);
    or_like(&mut builder, &mut first, "m.display_name", &parsed.term);
    or_like(&mut builder, &mut first, "m.contact_email", &parsed.term);
    or_like(&mut builder, &mut first, "m.contact_phone", &parsed.term);
    or_like_phone(
        &mut builder,
        &mut first,
        "m.contact_phone",
        &parsed.phone_variants,
    );
    if sensitive {
        or_like(&mut builder, &mut first, "m.tax_id", &parsed.term);
        or_like(&mut builder, &mut first, "m.registration_no", &parsed.term);
    }
    builder
        .push(") ORDER BY m.updated_at DESC, m.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    decode_merchant_candidates(&rows, sensitive)
}

fn decode_merchant_candidates(
    rows: &[PgRow],
    sensitive: bool,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let legal: Option<String> = opt(row, "legal_name")?;
            let trade: Option<String> = opt(row, "trade_name")?;
            let display: Option<String> = opt(row, "display_name")?;
            let email: Option<String> = opt(row, "contact_email")?;
            let phone: Option<String> = opt(row, "contact_phone")?;
            let status: String = row.try_get("status")?;
            let risk: Option<String> = opt(row, "risk_tier")?;
            let tax: Option<String> = if sensitive { opt(row, "tax_id")? } else { None };
            let registration: Option<String> = if sensitive {
                opt(row, "registration_no")?
            } else {
                None
            };
            let updated = millis(row.try_get("updated_at")?);
            let title = display
                .clone()
                .or(trade.clone())
                .or(legal.clone())
                .unwrap_or_else(|| id.to_string());
            let subtitle = compact(&[legal.as_deref(), email.as_deref(), risk.as_deref()]);
            let mut signals = MatchSignals::new().exact(id.to_string()).at(updated);
            for value in [
                email.as_deref(),
                phone.as_deref(),
                tax.as_deref(),
                registration.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                signals = signals.exact(value);
            }
            for value in [display.as_deref(), trade.as_deref(), legal.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.primary(value);
            }
            for value in [risk.as_deref()].into_iter().flatten() {
                signals = signals.secondary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(id.to_string())
                .with_status(status)
                .with_merchant(id.to_string());
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::Merchant, hit, signals))
        })
        .collect()
}

/// Attempts scanned by the recency fast path. For a common term the trigram entries are
/// low-selectivity and the cross-table OR (attempt columns + merchant names) stops PostgreSQL
/// from choosing the GIN index, so the plain query is a 500k-row index/seq scan plus sort
/// (473-697 ms measured). The newest 20,000 attempts are read index-only through the covering
/// `(created_at DESC, id DESC)` index for every non-UUID term; when that window holds fewer than
/// `take` matches the caller falls back to the exact unbounded queries (GIN-driven for the
/// attempt branch), so the visible result is unchanged (the newest `take` matches are necessarily
/// inside a window that has `take`).
const RECENT_WINDOW_ATTEMPTS: i64 = 20_000;

/// The bounded recency window used for a 1-2 character term. The covering index is walked from
/// the newest row and stops at this many entries; a term whose matches are all older falls back
/// to the unbounded branch instead of walking the whole index (measured 442-479 ms at 520k
/// attempts before the bound).
const SHORT_TERM_WINDOW_ATTEMPTS: i64 = 2_000;

/// The shortest pattern the `pg_trgm` GIN index can serve. PostgreSQL falls back to a filtered
/// scan for shorter `LIKE '%…%'` patterns, so a 1-2 character term never benefits from the GIN.
const TRIGRAM_MIN_CHARS: usize = 3;

/// Whether a term is too short for the trigram index (counted in non-wildcard characters,
/// like PostgreSQL's `pg_trgm` pattern extraction, so Arabic terms are classified correctly and
/// wildcard-padded terms cannot bypass the bounded short-term window).
fn is_short_search_term(term: &str) -> bool {
    term.chars()
        .filter(|ch| !matches!(ch, '%' | '_' | '\\'))
        .count()
        < TRIGRAM_MIN_CHARS
}

async fn payment_attempts(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    // A full UUID is an exact primary-key probe; the window scan cannot help and the GIN path is
    // the right one. For every other term the window is tried first: it is the fast, early-stop
    // path for common prefixes and costs ~50 ms at 520k attempts when it finds nothing and the
    // fallback runs.
    if parse_uuid(&parsed.term).is_none() {
        if is_short_search_term(&parsed.term) {
            // The trigram index cannot serve a 1-2 character pattern, so the fallback below would
            // materialise every match (500k-row filtered scan, ~400 ms at 520k attempts) before
            // sorting. Walk a bounded newest window of the covering recency index and stop early
            // when it already has `take` matches. If the window is exhausted, fall through to the
            // unbounded branches (the exact newest-`take` answer) rather than scanning the whole
            // index for a term whose matches are old or absent.
            let rows = payment_attempts_short_term(pool, parsed, take).await?;
            if rows.len() as i64 >= take {
                return Ok(rows);
            }
        } else {
            let rows = payment_attempts_recent(pool, parsed, take, RECENT_WINDOW_ATTEMPTS).await?;
            if rows.len() as i64 >= take {
                return Ok(rows);
            }
        }
    }
    // Either a UUID term or a term whose window did not contain `take` matches; the unbounded
    // branches are then the exact answer (the attempt branch forces the trigram GIN for rare
    // terms, which the planner otherwise skips in favour of an ordered recency scan).
    let (attempts, merchants) = tokio::try_join!(
        payment_attempts_branch(pool, parsed, take, false),
        payment_attempts_branch(pool, parsed, take, true),
    )?;
    Ok(merge_attempt_candidates(attempts, merchants, take))
}

/// Newest `take` distinct candidates across the attempt-column and merchant-name branches.
/// SQL orders each branch by `created_at DESC, id DESC`; sorting the union the same way and
/// de-duplicating before truncation returns exactly the newest `take` matches of the OR.
fn merge_attempt_candidates(
    attempts: Vec<SearchCandidate>,
    merchants: Vec<SearchCandidate>,
    take: i64,
) -> Vec<SearchCandidate> {
    let mut merged = attempts;
    merged.extend(merchants);
    merged.sort_by(|left, right| {
        right
            .signals
            .timestamp_ms
            .unwrap_or(0)
            .cmp(&left.signals.timestamp_ms.unwrap_or(0))
            .then_with(|| right.hit.id.cmp(&left.hit.id))
    });
    // Sorting puts duplicate ids (same timestamp) next to each other.
    merged.dedup_by(|left, right| left.hit.id == right.hit.id);
    merged.truncate(usize::try_from(take).unwrap_or(usize::MAX));
    merged
}

/// Cheap exact-window query tried first for terms of three or more characters: the newest
/// `window` attempts are read through the covering `(created_at DESC, id DESC)` index
/// (index-only), filtered on the attempt columns plus a merchant-name subquery, and only the
/// matches are joined back to the heap for the full response projection. If this returns fewer
/// than `take` rows the caller re-runs the unbounded branches, so the visible result is the exact
/// newest-`take` set.
async fn payment_attempts_recent(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
    window: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    if window <= 0 {
        return Ok(Vec::new());
    }
    let mut builder = QueryBuilder::new(format!(
        "WITH recent AS MATERIALIZED ( \
             SELECT w.id, w.reference, w.provider_reference, w.network_reference, \
                    w.gateway_reference, w.idempotency_key, w.merchant_id, w.created_at, \
                    w.provider_source, w.provider_environment \
               FROM payment_attempts w \
              ORDER BY w.created_at DESC, w.id DESC \
              LIMIT {window}) \
         SELECT a.id, a.reference, a.provider_reference, a.network_reference, \
                a.gateway_reference, a.requested_amount, a.total_charged_amount, a.currency, \
                a.status::text AS status, a.merchant_id, a.created_at, \
                a.provider_source::text AS provider_source, a.provider_environment::text AS provider_environment, \
                m.trade_name AS merchant_trade, m.legal_name AS merchant_legal, \
                r.code AS rail_code \
           FROM recent rec \
           JOIN payment_attempts a ON a.id = rec.id \
           LEFT JOIN merchants m ON m.id = a.merchant_id \
           LEFT JOIN rails r ON r.id = a.rail_id \
          WHERE true"
    ));
    if let Some(merchant) = parsed.scoped_merchant_id.as_deref().and_then(parse_uuid) {
        builder.push(" AND rec.merchant_id = ").push_bind(merchant);
    }
    if let Some(status) = scoped_status(SearchType::PaymentAttempt, parsed.scoped_status.as_deref())
    {
        builder
            .push(" AND a.status = ")
            .push_bind(status)
            .push("::\"AttemptStatus\"");
    }
    push_attempt_match(&mut builder, parsed, "rec.", "rec.merchant_id");
    builder
        .push(" ORDER BY a.created_at DESC, a.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    decode_attempt_candidates(&rows)
}

/// Appends the shared attempt match predicate: four reference columns (substring `ILIKE`) plus an
/// exact, case-sensitive `idempotency_key` match on `attempt_prefix`.
///
/// The final `OR` arm matches the owning merchant's names; `merchant_column` must belong to the
/// same relation as `attempt_prefix` so the bounded window and the unbounded fallback agree
/// (RADV-01). At least one `or_like` always emits a predicate, so the following arms always need
/// the leading `OR`.
fn push_attempt_match(
    builder: &mut QueryBuilder<Postgres>,
    parsed: &pg_search::ParsedSearchQuery,
    attempt_prefix: &str,
    merchant_column: &str,
) {
    builder.push(" AND (");
    let mut first = true;
    for column in [
        "reference",
        "provider_reference",
        "network_reference",
        "gateway_reference",
    ] {
        or_like(
            builder,
            &mut first,
            &format!("{attempt_prefix}{column}"),
            &parsed.term,
        );
    }
    builder
        .push(format!(" OR {attempt_prefix}idempotency_key = "))
        .push_bind(&parsed.term);
    builder.push(" OR ");
    builder
        .push(merchant_column)
        .push(" IN (SELECT m2.id FROM merchants m2 WHERE (");
    let mut sub_first = true;
    or_like(builder, &mut sub_first, "m2.trade_name", &parsed.term);
    or_like(builder, &mut sub_first, "m2.legal_name", &parsed.term);
    builder.push("))");
    builder.push(")");
}

/// Exact newest-`take` matches for a 1-2 character term.
///
/// A pattern shorter than three characters cannot use the trigram GIN, so the generic branch
/// filters every attempt. The covering recency index is walked in `created_at DESC, id DESC`
/// order over the newest [`SHORT_TERM_WINDOW_ATTEMPTS`] entries and stops as soon as `take` rows
/// match; the bounded window is materialised so the limit is applied before the response joins.
/// If the window holds fewer than `take` matches the caller falls back to the unbounded branches.
async fn payment_attempts_short_term(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "WITH top AS MATERIALIZED ( \
             SELECT a.id, a.reference, a.provider_reference, a.network_reference, \
                    a.gateway_reference, a.requested_amount, a.total_charged_amount, \
                    a.currency, a.status, a.merchant_id, a.rail_id, a.created_at, \
                    a.provider_source, a.provider_environment \
               FROM payment_attempts a WHERE true",
    );
    builder.push(
        " AND a.created_at >= ( \
             SELECT min(created_at) FROM ( \
               SELECT created_at FROM payment_attempts \
                ORDER BY created_at DESC, id DESC LIMIT ",
    );
    builder.push_bind(SHORT_TERM_WINDOW_ATTEMPTS);
    builder.push(") recent)");

    if let Some(merchant) = parsed.scoped_merchant_id.as_deref().and_then(parse_uuid) {
        builder.push(" AND a.merchant_id = ").push_bind(merchant);
    }
    if let Some(status) = scoped_status(SearchType::PaymentAttempt, parsed.scoped_status.as_deref())
    {
        builder
            .push(" AND a.status = ")
            .push_bind(status)
            .push("::\"AttemptStatus\"");
    }
    push_attempt_match(&mut builder, parsed, "a.", "a.merchant_id");
    builder
        .push(" ORDER BY a.created_at DESC, a.id DESC LIMIT ")
        .push_bind(take);
    builder.push(
        ") \
         SELECT top.id, top.reference, top.provider_reference, top.network_reference, \
                top.gateway_reference, top.requested_amount, top.total_charged_amount, \
                top.currency, top.status::text AS status, top.merchant_id, top.created_at, \
                top.provider_source::text AS provider_source, top.provider_environment::text AS provider_environment, \
                m.trade_name AS merchant_trade, m.legal_name AS merchant_legal, \
                r.code AS rail_code \
           FROM top \
           LEFT JOIN merchants m ON m.id = top.merchant_id \
           LEFT JOIN rails r ON r.id = top.rail_id \
          ORDER BY top.created_at DESC, top.id DESC",
    );
    let rows = builder.build().fetch_all(pool).await?;
    decode_attempt_candidates(&rows)
}

async fn payment_attempts_branch(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
    merchant_names: bool,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    if merchant_names {
        return payment_attempts_merchant_branch(pool, parsed, take).await;
    }
    payment_attempts_gin_branch(pool, parsed, take).await
}

/// The merchant-name branch: pick the newest `take` attempts per matching merchant with a
/// covering-index LATERAL, then rank the union. A plain join flips to a full recency-index walk
/// under the generic plan PostgreSQL chooses after five executions (293 ms for a term matching
/// zero merchants); the per-merchant LIMIT makes the plan stable and bounded (0.3-0.5 ms measured
/// for both rare and matching terms after six executions).
async fn payment_attempts_merchant_branch(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "WITH mm AS MATERIALIZED ( \
             SELECT m.id FROM merchants m WHERE (",
    );
    let mut first = true;
    or_like(&mut builder, &mut first, "m.trade_name", &parsed.term);
    or_like(&mut builder, &mut first, "m.legal_name", &parsed.term);
    builder.push(
        ")) \
         SELECT a.id, a.reference, a.provider_reference, a.network_reference, \
                a.gateway_reference, a.requested_amount, a.total_charged_amount, a.currency, \
                a.status::text AS status, a.merchant_id, a.created_at, \
                a.provider_source::text AS provider_source, a.provider_environment::text AS provider_environment, \
                m.trade_name AS merchant_trade, m.legal_name AS merchant_legal, \
                r.code AS rail_code \
           FROM mm \
           JOIN LATERAL ( \
                 SELECT t.id FROM payment_attempts t WHERE t.merchant_id = mm.id",
    );
    if let Some(merchant) = parsed.scoped_merchant_id.as_deref().and_then(parse_uuid) {
        builder.push(" AND t.merchant_id = ").push_bind(merchant);
    }
    if let Some(status) = scoped_status(SearchType::PaymentAttempt, parsed.scoped_status.as_deref())
    {
        builder
            .push(" AND t.status = ")
            .push_bind(status)
            .push("::\"AttemptStatus\"");
    }
    builder.push(" ORDER BY t.created_at DESC, t.id DESC LIMIT ");
    builder.push_bind(take);
    builder.push(
        ") top ON true \
           JOIN payment_attempts a ON a.id = top.id \
           LEFT JOIN merchants m ON m.id = a.merchant_id \
           LEFT JOIN rails r ON r.id = a.rail_id \
          ORDER BY a.created_at DESC, a.id DESC LIMIT ",
    );
    builder.push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    decode_attempt_candidates(&rows)
}

/// The attempt-column search for a rare term: materialise the matching ids (no ORDER BY inside,
/// so the planner can use `payment_attempts_trgm_search_idx` instead of walking the recency
/// index and filtering 500k rows), then join for the response projection and order the (few)
/// rows. Measured 2.75 ms for a real reference vs ~697 ms through the ordered recency scan; the
/// common-term case never reaches here because the recency window already returned `take` rows.
async fn payment_attempts_gin_branch(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "WITH matched AS MATERIALIZED ( \
             SELECT a.id FROM payment_attempts a WHERE true",
    );
    if let Some(merchant) = parsed.scoped_merchant_id.as_deref().and_then(parse_uuid) {
        builder.push(" AND a.merchant_id = ").push_bind(merchant);
    }
    if let Some(status) = scoped_status(SearchType::PaymentAttempt, parsed.scoped_status.as_deref())
    {
        builder
            .push(" AND a.status = ")
            .push_bind(status)
            .push("::\"AttemptStatus\"");
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "a.id", parse_uuid(&parsed.term));
    for column in [
        "a.reference",
        "a.provider_reference",
        "a.network_reference",
        "a.gateway_reference",
    ] {
        or_like(&mut builder, &mut first, column, &parsed.term);
    }
    builder
        .push(" OR a.idempotency_key = ")
        .push_bind(&parsed.term);
    builder.push(
        ")) \
         SELECT a.id, a.reference, a.provider_reference, a.network_reference, \
                a.gateway_reference, a.requested_amount, a.total_charged_amount, a.currency, \
                a.status::text AS status, a.merchant_id, a.created_at, \
                a.provider_source::text AS provider_source, a.provider_environment::text AS provider_environment, \
                m.trade_name AS merchant_trade, m.legal_name AS merchant_legal, \
                r.code AS rail_code \
           FROM matched mt \
           JOIN payment_attempts a ON a.id = mt.id \
           LEFT JOIN merchants m ON m.id = a.merchant_id \
           LEFT JOIN rails r ON r.id = a.rail_id \
          ORDER BY a.created_at DESC, a.id DESC LIMIT ",
    );
    builder.push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    decode_attempt_candidates(&rows)
}

fn decode_attempt_candidates(rows: &[PgRow]) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let reference: String = row.try_get("reference")?;
            let merchant_id: Uuid = row.try_get("merchant_id")?;
            let total: Option<rust_decimal::Decimal> = row.try_get("total_charged_amount")?;
            let requested: Option<rust_decimal::Decimal> = row.try_get("requested_amount")?;
            let currency: String = row.try_get("currency")?;
            let status: String = row.try_get("status")?;
            let created = millis(row.try_get("created_at")?);
            let provider: Option<String> = opt(row, "provider_reference")?;
            let merchant_trade: Option<String> = opt(row, "merchant_trade")?;
            let merchant_legal: Option<String> = opt(row, "merchant_legal")?;
            let rail: Option<String> = opt(row, "rail_code")?;
            let title = format!(
                "{reference} · {} {currency}",
                amount_text(total.or(requested))
            );
            let merchant_label = merchant_trade
                .as_deref()
                .or(merchant_legal.as_deref())
                .map(str::to_owned)
                .unwrap_or_else(|| merchant_id.to_string());
            let rail_upper = rail.as_deref().map(str::to_uppercase);
            let provider_label = provider.as_deref().map(|value| format!("Prov: {value}"));
            let provider_source: Option<String> = opt(row, "provider_source")?;
            let provider_environment: Option<String> = opt(row, "provider_environment")?;
            let provider_badge =
                compact(&[provider_source.as_deref(), provider_environment.as_deref()]);
            let subtitle = compact(&[
                Some(merchant_label.as_str()),
                rail_upper.as_deref(),
                provider_label.as_deref(),
                provider_badge.as_deref(),
            ]);
            let mut signals = MatchSignals::new().exact(id.to_string()).at(created);
            for column in [
                "reference",
                "provider_reference",
                "network_reference",
                "gateway_reference",
            ] {
                for value in [opt(row, column)?].into_iter().flatten() {
                    signals = signals.exact(value);
                }
            }
            for value in [merchant_trade.as_deref(), merchant_legal.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.primary(value);
            }
            for value in [rail.as_deref()].into_iter().flatten() {
                signals = signals.secondary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(reference)
                .with_status(status)
                .with_merchant(merchant_id.to_string());
            if let Some(value) = provider_source {
                hit = hit.with_meta("providerSource", MetaValue::Text(value));
            }
            if let Some(value) = provider_environment {
                hit = hit.with_meta("providerEnvironment", MetaValue::Text(value));
            }
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(
                SearchType::PaymentAttempt,
                hit,
                signals,
            ))
        })
        .collect()
}

async fn cashouts(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT c.id, c.wallet_id, c.amount, c.state::text AS state, c.merchant_id, c.created_at, \
                w.currency AS wallet_currency, m.trade_name AS merchant_trade, \
                m.legal_name AS merchant_legal \
           FROM cashout_requests c \
           LEFT JOIN wallets w ON w.id = c.wallet_id \
           LEFT JOIN merchants m ON m.id = c.merchant_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::Cashout, parsed.scoped_status.as_deref()) {
        builder.push(" AND c.state::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "c.id", parse_uuid(&parsed.term));
    or_id(
        &mut builder,
        &mut first,
        "c.wallet_id",
        parse_uuid(&parsed.term),
    );
    or_like(&mut builder, &mut first, "m.trade_name", &parsed.term);
    or_like(&mut builder, &mut first, "m.legal_name", &parsed.term);
    builder
        .push(") ORDER BY c.created_at DESC, c.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let wallet_id: Uuid = row.try_get("wallet_id")?;
            let amount: Option<rust_decimal::Decimal> = row.try_get("amount")?;
            let state: String = row.try_get("state")?;
            let merchant_id: Uuid = row.try_get("merchant_id")?;
            let created = millis(row.try_get("created_at")?);
            let currency = opt(row, "wallet_currency")?.unwrap_or_else(|| "LYD".to_owned());
            let trade = opt(row, "merchant_trade")?;
            let legal = opt(row, "merchant_legal")?;
            let title = format!("Cash-out {} {currency}", amount_text(amount));
            let wallet_label = format!("Wallet: {wallet_id}");
            let subtitle = compact(&[
                trade.as_deref().or(legal.as_deref()),
                Some(wallet_label.as_str()),
            ]);
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(wallet_id.to_string())
                .secondary(state.clone())
                .at(created);
            for value in [trade.as_deref(), legal.as_deref()].into_iter().flatten() {
                signals = signals.primary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(id.to_string())
                .with_status(state)
                .with_merchant(merchant_id.to_string());
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::Cashout, hit, signals))
        })
        .collect()
}

async fn disputes(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT d.id, d.external_dispute_ref, d.reason_code, d.amount, d.currency, \
                d.status::text AS status, d.created_at, a.reference AS attempt_reference, \
                a.merchant_id, m.trade_name AS merchant_trade, m.legal_name AS merchant_legal \
           FROM disputes d \
           LEFT JOIN payment_attempts a ON a.id = d.attempt_id \
           LEFT JOIN merchants m ON m.id = a.merchant_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::Dispute, parsed.scoped_status.as_deref()) {
        builder.push(" AND d.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "d.id", parse_uuid(&parsed.term));
    or_like(
        &mut builder,
        &mut first,
        "d.external_dispute_ref",
        &parsed.term,
    );
    or_like(&mut builder, &mut first, "d.reason_code", &parsed.term);
    or_like(&mut builder, &mut first, "a.reference", &parsed.term);
    or_like(&mut builder, &mut first, "m.trade_name", &parsed.term);
    or_like(&mut builder, &mut first, "m.legal_name", &parsed.term);
    builder
        .push(") ORDER BY d.created_at DESC, d.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let external: Option<String> = opt(row, "external_dispute_ref")?;
            let reason: Option<String> = opt(row, "reason_code")?;
            let amount: Option<rust_decimal::Decimal> = row.try_get("amount")?;
            let currency: String = row.try_get("currency")?;
            let status: String = row.try_get("status")?;
            let created = millis(row.try_get("created_at")?);
            let attempt_reference: Option<String> = opt(row, "attempt_reference")?;
            let merchant_id: Option<Uuid> = row.try_get("merchant_id")?;
            let trade = opt(row, "merchant_trade")?;
            let legal = opt(row, "merchant_legal")?;
            let title = format!(
                "Dispute {}{}",
                external.clone().unwrap_or_else(|| id.to_string()),
                reason
                    .as_deref()
                    .map(|value| format!(" ({value})"))
                    .unwrap_or_default()
            );
            let amount_label = format!("{} {currency}", amount_text(amount));
            let attempt_label = attempt_reference
                .as_deref()
                .map(|value| format!("Attempt: {value}"));
            let subtitle = compact(&[
                trade.as_deref().or(legal.as_deref()),
                attempt_label.as_deref(),
                Some(amount_label.as_str()),
            ]);
            let mut signals = MatchSignals::new().exact(id.to_string()).at(created);
            for value in [
                external.as_deref(),
                reason.as_deref(),
                attempt_reference.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                signals = signals.exact(value);
            }
            for value in [trade.as_deref(), legal.as_deref()].into_iter().flatten() {
                signals = signals.primary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(
                    external
                        .clone()
                        .or(attempt_reference)
                        .unwrap_or_else(|| id.to_string()),
                )
                .with_status(status);
            if let Some(merchant_id) = merchant_id {
                hit = hit.with_merchant(merchant_id.to_string());
            }
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::Dispute, hit, signals))
        })
        .collect()
}

async fn adjustments(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT j.id, j.type::text AS type, j.amount, j.reason, j.external_dispute_ref, \
                j.provider_refund_ref, j.state::text AS state, j.created_at, \
                a.reference AS attempt_reference, a.merchant_id, \
                a.currency AS attempt_currency \
           FROM adjustments j \
           LEFT JOIN payment_attempts a ON a.id = j.source_attempt_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::Adjustment, parsed.scoped_status.as_deref()) {
        builder.push(" AND j.state::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "j.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "j.reason", &parsed.term);
    or_like(
        &mut builder,
        &mut first,
        "j.external_dispute_ref",
        &parsed.term,
    );
    or_like(
        &mut builder,
        &mut first,
        "j.provider_refund_ref",
        &parsed.term,
    );
    or_like(&mut builder, &mut first, "a.reference", &parsed.term);
    builder
        .push(") ORDER BY j.created_at DESC, j.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let kind: String = row.try_get("type")?;
            let amount: Option<rust_decimal::Decimal> = row.try_get("amount")?;
            let reason: Option<String> = opt(row, "reason")?;
            let external: Option<String> = opt(row, "external_dispute_ref")?;
            let provider_refund: Option<String> = opt(row, "provider_refund_ref")?;
            let state: String = row.try_get("state")?;
            let created = millis(row.try_get("created_at")?);
            let attempt_reference: Option<String> = opt(row, "attempt_reference")?;
            let merchant_id: Option<Uuid> = row.try_get("merchant_id")?;
            let currency = opt(row, "attempt_currency")?.unwrap_or_else(|| "LYD".to_owned());
            let title = format!("{kind} · {} {currency}", amount_text(amount));
            let attempt_label = attempt_reference
                .as_deref()
                .map(|value| format!("Attempt: {value}"));
            let subtitle = compact(&[reason.as_deref(), attempt_label.as_deref()]);
            let mut signals = MatchSignals::new().exact(id.to_string()).at(created);
            for value in [
                provider_refund.as_deref(),
                external.as_deref(),
                attempt_reference.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                signals = signals.exact(value);
            }
            for value in [Some(kind.as_str()), reason.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.primary(value);
            }
            signals = signals.secondary(state.clone());
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(
                    provider_refund
                        .clone()
                        .or(external)
                        .or(attempt_reference)
                        .unwrap_or_else(|| id.to_string()),
                )
                .with_status(state);
            if let Some(merchant_id) = merchant_id {
                hit = hit.with_merchant(merchant_id.to_string());
            }
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::Adjustment, hit, signals))
        })
        .collect()
}

async fn gateways(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT g.id, g.code, g.name, g.operator, g.status::text AS status, g.updated_at, \
                g.provider_family, g.provider_source::text AS provider_source, \
                g.provider_environment::text AS provider_environment, g.provenance \
           FROM gateways g WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::Gateway, parsed.scoped_status.as_deref()) {
        builder.push(" AND g.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "g.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "g.code", &parsed.term);
    or_like(&mut builder, &mut first, "g.name", &parsed.term);
    or_like(&mut builder, &mut first, "g.operator", &parsed.term);
    or_like(&mut builder, &mut first, "g.provider_family", &parsed.term);
    builder
        .push(") ORDER BY g.updated_at DESC, g.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let code: String = row.try_get("code")?;
            let name: String = row.try_get("name")?;
            let operator: Option<String> = opt(row, "operator")?;
            let status: String = row.try_get("status")?;
            let updated = millis(row.try_get("updated_at")?);
            let provider_family: Option<String> = opt(row, "provider_family")?;
            let provider_source: Option<String> = opt(row, "provider_source")?;
            let provider_environment: Option<String> = opt(row, "provider_environment")?;
            let provenance: Option<String> = opt(row, "provenance")?;
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(code.clone())
                .primary(name.clone())
                .at(updated);
            for value in [operator.as_deref(), provider_family.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.primary(value);
            }
            for value in [provider_source.as_deref(), provider_environment.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.secondary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), format!("{name} ({code})"))
                .with_reference(code)
                .with_status(status);
            let provider_badge =
                compact(&[provider_source.as_deref(), provider_environment.as_deref()]);
            let subtitle = compact(&[
                operator.as_deref(),
                provider_family.as_deref(),
                provider_badge.as_deref(),
            ]);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            if let Some(value) = provider_family {
                hit = hit.with_meta("providerFamily", MetaValue::Text(value));
            }
            if let Some(value) = provider_source {
                hit = hit.with_meta("providerSource", MetaValue::Text(value));
            }
            if let Some(value) = provider_environment {
                hit = hit.with_meta("providerEnvironment", MetaValue::Text(value));
            }
            if let Some(value) = provenance {
                hit = hit.with_meta("provenance", MetaValue::Text(value));
            }
            Ok(SearchCandidate::new(SearchType::Gateway, hit, signals))
        })
        .collect()
}

async fn rails(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let blocked = match parsed.scoped_status.as_deref() {
        Some("BLOCKED") => Some(true),
        Some("ACTIVE") => Some(false),
        _ => None,
    };
    let mut builder = QueryBuilder::new(
        "SELECT r.id, r.code, r.name_en, r.name_ar, r.collection_mode::text AS collection_mode, \
                r.currency, r.blocked, r.updated_at \
           FROM rails r WHERE true",
    );
    if let Some(blocked) = blocked {
        builder.push(" AND r.blocked = ").push_bind(blocked);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "r.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "r.code", &parsed.term);
    or_like(&mut builder, &mut first, "r.name_en", &parsed.term);
    or_like(&mut builder, &mut first, "r.name_ar", &parsed.term);
    builder
        .push(") ORDER BY r.updated_at DESC, r.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let code: String = row.try_get("code")?;
            let name_en: String = row.try_get("name_en")?;
            let name_ar: Option<String> = opt(row, "name_ar")?;
            let collection: Option<String> = opt(row, "collection_mode")?;
            let currency: Option<String> = opt(row, "currency")?;
            let blocked: bool = row.try_get("blocked")?;
            let updated = millis(row.try_get("updated_at")?);
            let title = match name_ar.as_deref() {
                Some(name_ar) if !name_ar.is_empty() => format!("{name_en} ({name_ar})"),
                _ => name_en.clone(),
            };
            let subtitle = compact(&[collection.as_deref(), currency.as_deref()]);
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(code.clone())
                .primary(name_en)
                .at(updated);
            for value in [name_ar.as_deref()].into_iter().flatten() {
                signals = signals.primary(value);
            }
            for value in [collection.as_deref(), currency.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.secondary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(code)
                .with_status(if blocked { "BLOCKED" } else { "ACTIVE" });
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::Rail, hit, signals))
        })
        .collect()
}

async fn routes(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT rt.id, rt.priority, rt.status::text AS status, rt.health_state::text AS health_state, \
                rt.updated_at, r.code AS rail_code, r.name_en AS rail_name_en, \
                r.name_ar AS rail_name_ar, g.code AS gateway_code, g.name AS gateway_name, \
                g.operator AS gateway_operator, g.provider_family AS provider_family, \
                g.provider_source::text AS provider_source, \
                g.provider_environment::text AS provider_environment \
           FROM rail_routes rt \
           LEFT JOIN rails r ON r.id = rt.rail_id \
           LEFT JOIN gateways g ON g.id = rt.gateway_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::Route, parsed.scoped_status.as_deref()) {
        builder.push(" AND rt.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "rt.id", parse_uuid(&parsed.term));
    for column in [
        "r.code",
        "r.name_en",
        "r.name_ar",
        "g.code",
        "g.name",
        "g.operator",
    ] {
        or_like(&mut builder, &mut first, column, &parsed.term);
    }
    builder
        .push(") ORDER BY rt.updated_at DESC, rt.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let priority: i32 = row.try_get("priority")?;
            let status: String = row.try_get("status")?;
            let health: String = row.try_get("health_state")?;
            let updated = millis(row.try_get("updated_at")?);
            let rail_code: Option<String> = opt(row, "rail_code")?;
            let rail_name_en: Option<String> = opt(row, "rail_name_en")?;
            let rail_name_ar: Option<String> = opt(row, "rail_name_ar")?;
            let gateway_code: Option<String> = opt(row, "gateway_code")?;
            let gateway_name: Option<String> = opt(row, "gateway_name")?;
            let gateway_operator: Option<String> = opt(row, "gateway_operator")?;
            let provider_family: Option<String> = opt(row, "provider_family")?;
            let provider_source: Option<String> = opt(row, "provider_source")?;
            let provider_environment: Option<String> = opt(row, "provider_environment")?;
            let title = format!(
                "{} → {}",
                rail_code.clone().unwrap_or_default(),
                gateway_code.clone().unwrap_or_default()
            );
            let provider_badge =
                compact(&[provider_source.as_deref(), provider_environment.as_deref()]);
            let subtitle = match provider_badge {
                Some(badge) => format!("Priority {priority} · Health: {health} · {badge}"),
                None => format!("Priority {priority} · Health: {health}"),
            };
            let mut signals = MatchSignals::new().exact(id.to_string()).at(updated);
            for value in [rail_code.as_deref(), gateway_code.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.exact(value);
            }
            for value in [
                rail_name_en.as_deref(),
                rail_name_ar.as_deref(),
                gateway_name.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                signals = signals.primary(value);
            }
            let priority_label = priority.to_string();
            for value in [
                gateway_operator.as_deref(),
                Some(priority_label.as_str()),
                Some(health.as_str()),
                Some(status.as_str()),
            ]
            .into_iter()
            .flatten()
            {
                signals = signals.secondary(value);
            }
            let mut route_hit = SearchHit::new(id.to_string(), title);
            if let Some(value) = provider_family {
                route_hit = route_hit.with_meta("providerFamily", MetaValue::Text(value));
            }
            if let Some(value) = provider_source {
                route_hit = route_hit.with_meta("providerSource", MetaValue::Text(value));
            }
            if let Some(value) = provider_environment {
                route_hit = route_hit.with_meta("providerEnvironment", MetaValue::Text(value));
            }
            Ok(SearchCandidate::new(
                SearchType::Route,
                route_hit
                    .with_subtitle(subtitle)
                    .with_reference(id.to_string())
                    .with_status(status),
                signals,
            ))
        })
        .collect()
}

async fn users(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT u.id, u.email, u.phone, u.role::text AS role, u.status::text AS status, \
                u.created_at \
           FROM users u WHERE true",
    );
    if let Some(merchant) = parsed.scoped_merchant_id.as_deref().and_then(parse_uuid) {
        builder.push(" AND u.merchant_id = ").push_bind(merchant);
    }
    if let Some(status) = scoped_status(SearchType::User, parsed.scoped_status.as_deref()) {
        builder.push(" AND u.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "u.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "u.email", &parsed.term);
    or_like(&mut builder, &mut first, "u.phone", &parsed.term);
    or_like_phone(&mut builder, &mut first, "u.phone", &parsed.phone_variants);
    builder
        .push(") ORDER BY u.created_at DESC, u.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let email: String = row.try_get("email")?;
            let phone: Option<String> = opt(row, "phone")?;
            let role: String = row.try_get("role")?;
            let status: String = row.try_get("status")?;
            let created = millis(row.try_get("created_at")?);
            let title = if !email.is_empty() {
                email.clone()
            } else {
                phone.clone().unwrap_or_else(|| id.to_string())
            };
            let subtitle = compact(&[
                Some(role.as_str()),
                if email.is_empty() {
                    None
                } else {
                    phone.as_deref()
                },
            ]);
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(email)
                .secondary(role)
                .at(created);
            for value in [phone.as_deref()].into_iter().flatten() {
                signals = signals.exact(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(id.to_string())
                .with_status(status);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::User, hit, signals))
        })
        .collect()
}

async fn operator_cases(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT oc.id, oc.kind::text AS kind, oc.priority::text AS priority, \
                oc.state::text AS state, oc.created_at, oc.reconciliation_item_id, \
                a.reference AS attempt_reference, a.merchant_id, \
                m.trade_name AS merchant_trade, m.legal_name AS merchant_legal, \
                ri.our_reference, ri.provider_reference, u.email AS assignee_email \
           FROM operator_cases oc \
           LEFT JOIN payment_attempts a ON a.id = oc.attempt_id \
           LEFT JOIN merchants m ON m.id = a.merchant_id \
           LEFT JOIN reconciliation_items ri ON ri.id = oc.reconciliation_item_id \
           LEFT JOIN users u ON u.id = oc.assignee_user_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::OperatorCase, parsed.scoped_status.as_deref()) {
        builder.push(" AND oc.state::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "oc.id", parse_uuid(&parsed.term));
    for column in [
        "a.reference",
        "a.provider_reference",
        "a.network_reference",
        "ri.our_reference",
        "ri.provider_reference",
        "u.email",
        "m.trade_name",
        "m.legal_name",
    ] {
        or_like(&mut builder, &mut first, column, &parsed.term);
    }
    builder
        .push(") ORDER BY oc.created_at DESC, oc.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let kind: String = row.try_get("kind")?;
            let priority: String = row.try_get("priority")?;
            let state: String = row.try_get("state")?;
            let created = millis(row.try_get("created_at")?);
            let attempt_reference: Option<String> = opt(row, "attempt_reference")?;
            let merchant_id: Option<Uuid> = row.try_get("merchant_id")?;
            let merchant_trade: Option<String> = opt(row, "merchant_trade")?;
            let merchant_legal: Option<String> = opt(row, "merchant_legal")?;
            let our_reference: Option<String> = opt(row, "our_reference")?;
            let provider_reference: Option<String> = opt(row, "provider_reference")?;
            let assignee_email: Option<String> = opt(row, "assignee_email")?;
            let title = format!("{kind} · {priority}");
            let attempt_label = attempt_reference
                .as_ref()
                .map(|value| format!("Ref: {value}"));
            let subtitle = compact(&[
                merchant_trade.as_deref().or(merchant_legal.as_deref()),
                attempt_label.as_deref(),
                assignee_email.as_deref(),
            ]);
            let reference = attempt_reference
                .clone()
                .or_else(|| our_reference.clone())
                .or_else(|| provider_reference.clone())
                .unwrap_or_else(|| id.to_string());
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .secondary(kind.clone())
                .secondary(priority.clone())
                .secondary(state.clone())
                .at(created);
            for value in [
                attempt_reference.as_deref(),
                our_reference.as_deref(),
                provider_reference.as_deref(),
                assignee_email.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                signals = signals.exact(value);
            }
            for value in [merchant_trade.as_deref(), merchant_legal.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.primary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(reference)
                .with_status(state);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            if let Some(merchant_id) = merchant_id {
                hit = hit.with_merchant(merchant_id.to_string());
            }
            hit.operator_case_id = Some(id.to_string());
            Ok(SearchCandidate::new(SearchType::OperatorCase, hit, signals))
        })
        .collect()
}

async fn gateway_inquiries(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT s.id, s.operator_case_id, s.source::text AS source, s.status::text AS status, \
                s.reason, s.created_at, a.reference AS attempt_reference, \
                a.provider_reference, a.gateway_reference, a.merchant_id, \
                m.trade_name AS merchant_trade, m.legal_name AS merchant_legal, \
                r.code AS rail_code \
           FROM gateway_inquiry_schedules s \
           JOIN payment_attempts a ON a.id = s.attempt_id \
           LEFT JOIN merchants m ON m.id = a.merchant_id \
           LEFT JOIN rails r ON r.id = a.rail_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::GatewayInquiry, parsed.scoped_status.as_deref())
    {
        builder.push(" AND s.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "s.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "s.reason", &parsed.term);
    or_id(
        &mut builder,
        &mut first,
        "s.operator_case_id",
        parse_uuid(&parsed.term),
    );
    for column in [
        "a.reference",
        "a.provider_reference",
        "a.gateway_reference",
        "a.network_reference",
        "m.trade_name",
        "m.legal_name",
    ] {
        or_like(&mut builder, &mut first, column, &parsed.term);
    }
    builder
        .push(") ORDER BY s.created_at DESC, s.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let operator_case_id: Option<Uuid> = row.try_get("operator_case_id")?;
            let source: String = row.try_get("source")?;
            let status: String = row.try_get("status")?;
            let reason: Option<String> = opt(row, "reason")?;
            let created = millis(row.try_get("created_at")?);
            let attempt_reference: Option<String> = opt(row, "attempt_reference")?;
            let provider_reference: Option<String> = opt(row, "provider_reference")?;
            let gateway_reference: Option<String> = opt(row, "gateway_reference")?;
            let merchant_id: Option<Uuid> = row.try_get("merchant_id")?;
            let merchant_trade: Option<String> = opt(row, "merchant_trade")?;
            let merchant_legal: Option<String> = opt(row, "merchant_legal")?;
            let rail_code: Option<String> = opt(row, "rail_code")?;
            let title = format!(
                "Inquiry {}",
                attempt_reference.clone().unwrap_or_else(|| id.to_string())
            );
            let rail_upper = rail_code.as_deref().map(str::to_uppercase);
            let subtitle = compact(&[
                rail_upper.as_deref(),
                merchant_trade.as_deref().or(merchant_legal.as_deref()),
                Some(source.as_str()),
            ]);
            let reference = attempt_reference
                .clone()
                .or_else(|| provider_reference.clone())
                .or_else(|| gateway_reference.clone())
                .unwrap_or_else(|| id.to_string());
            let operator_case_label = operator_case_id.map(|value| value.to_string());
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .secondary(source.clone())
                .secondary(status.clone())
                .at(created);
            for value in [
                attempt_reference.as_deref(),
                provider_reference.as_deref(),
                gateway_reference.as_deref(),
                operator_case_label.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                signals = signals.exact(value);
            }
            for value in [
                reason.as_deref(),
                merchant_trade.as_deref(),
                merchant_legal.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                signals = signals.primary(value);
            }
            if let Some(rail) = rail_code.as_deref() {
                signals = signals.secondary(rail);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(reference)
                .with_status(status);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            if let Some(merchant_id) = merchant_id {
                hit = hit.with_merchant(merchant_id.to_string());
            }
            if let Some(case_id) = operator_case_id {
                hit.operator_case_id = Some(case_id.to_string());
            }
            Ok(SearchCandidate::new(
                SearchType::GatewayInquiry,
                hit,
                signals,
            ))
        })
        .collect()
}

async fn approvals(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT ar.id, ar.subject_type, ar.subject_id, ar.mode::text AS mode, \
                ar.state::text AS state, ar.created_at, maker.email AS maker_email, \
                checker.email AS checker_email \
           FROM approval_requests ar \
           JOIN users maker ON maker.id = ar.maker_user_id \
           LEFT JOIN users checker ON checker.id = ar.checker_user_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::Approval, parsed.scoped_status.as_deref()) {
        builder.push(" AND ar.state::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "ar.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "ar.subject_id", &parsed.term);
    or_like(&mut builder, &mut first, "ar.subject_type", &parsed.term);
    or_like(&mut builder, &mut first, "maker.email", &parsed.term);
    or_like(&mut builder, &mut first, "checker.email", &parsed.term);
    builder
        .push(") ORDER BY ar.created_at DESC, ar.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let subject_type: String = row.try_get("subject_type")?;
            let subject_id: String = row.try_get("subject_id")?;
            let mode: String = row.try_get("mode")?;
            let state: String = row.try_get("state")?;
            let created = millis(row.try_get("created_at")?);
            let maker_email: String = row.try_get("maker_email")?;
            let checker_email: Option<String> = opt(row, "checker_email")?;
            let checker_label = checker_email
                .as_deref()
                .map(|value| format!("Checker: {value}"));
            let subject_label = format!("Subject: {subject_id}");
            let maker_label = format!("Maker: {maker_email}");
            let subtitle = compact(&[
                Some(subject_label.as_str()),
                Some(maker_label.as_str()),
                checker_label.as_deref(),
            ]);
            let reference = if subject_id.is_empty() {
                id.to_string()
            } else {
                subject_id.clone()
            };
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(subject_id.clone())
                .exact(maker_email.clone())
                .primary(subject_type.clone())
                .primary(mode.clone())
                .at(created);
            if let Some(checker) = checker_email.as_deref() {
                signals = signals.exact(checker);
            }
            let mut hit = SearchHit::new(id.to_string(), format!("Approval · {subject_type}"))
                .with_reference(reference)
                .with_status(state);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::Approval, hit, signals))
        })
        .collect()
}

async fn join_requests(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT j.id, j.status::text AS status, j.merchant_id, \
                j.proposed_risk_tier::text AS proposed_risk_tier, j.created_at, \
                m.legal_name AS merchant_legal, m.trade_name AS merchant_trade, \
                m.contact_email, m.contact_phone \
           FROM join_requests j \
           JOIN merchants m ON m.id = j.merchant_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::JoinRequest, parsed.scoped_status.as_deref()) {
        builder.push(" AND j.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "j.id", parse_uuid(&parsed.term));
    or_id(
        &mut builder,
        &mut first,
        "j.merchant_id",
        parse_uuid(&parsed.term),
    );
    or_like(&mut builder, &mut first, "m.legal_name", &parsed.term);
    or_like(&mut builder, &mut first, "m.trade_name", &parsed.term);
    or_like(&mut builder, &mut first, "m.contact_email", &parsed.term);
    or_like(&mut builder, &mut first, "m.contact_phone", &parsed.term);
    or_like_phone(
        &mut builder,
        &mut first,
        "m.contact_phone",
        &parsed.phone_variants,
    );
    builder
        .push(") ORDER BY j.created_at DESC, j.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let status: String = row.try_get("status")?;
            let merchant_id: Uuid = row.try_get("merchant_id")?;
            let proposed_risk_tier: String = row.try_get("proposed_risk_tier")?;
            let created = millis(row.try_get("created_at")?);
            let legal: Option<String> = opt(row, "merchant_legal")?;
            let trade: Option<String> = opt(row, "merchant_trade")?;
            let email: Option<String> = opt(row, "contact_email")?;
            let phone: Option<String> = opt(row, "contact_phone")?;
            let title = trade
                .clone()
                .or(legal.clone())
                .unwrap_or_else(|| id.to_string());
            let subtitle = compact(&[
                email.as_deref(),
                phone.as_deref(),
                Some(proposed_risk_tier.as_str()),
            ]);
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(merchant_id.to_string())
                .secondary(proposed_risk_tier.clone())
                .secondary(status.clone())
                .at(created);
            for value in [email.as_deref(), phone.as_deref()].into_iter().flatten() {
                signals = signals.exact(value);
            }
            for value in [trade.as_deref(), legal.as_deref()].into_iter().flatten() {
                signals = signals.primary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(id.to_string())
                .with_status(status)
                .with_merchant(merchant_id.to_string());
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::JoinRequest, hit, signals))
        })
        .collect()
}

async fn kyb_documents(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT d.id, d.doc_type::text AS doc_type, d.original_file_name, d.sha256, \
                d.status::text AS status, d.merchant_id, d.created_at, \
                m.trade_name AS merchant_trade, m.legal_name AS merchant_legal \
           FROM kyb_documents d \
           JOIN merchants m ON m.id = d.merchant_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::KybDocument, parsed.scoped_status.as_deref()) {
        builder.push(" AND d.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "d.id", parse_uuid(&parsed.term));
    or_like(
        &mut builder,
        &mut first,
        "d.original_file_name",
        &parsed.term,
    );
    or_like(&mut builder, &mut first, "d.sha256", &parsed.term);
    or_like(&mut builder, &mut first, "m.trade_name", &parsed.term);
    or_like(&mut builder, &mut first, "m.legal_name", &parsed.term);
    builder
        .push(") ORDER BY d.created_at DESC, d.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let doc_type: String = row.try_get("doc_type")?;
            let original_file_name: Option<String> = opt(row, "original_file_name")?;
            let sha256: String = row.try_get("sha256")?;
            let status: String = row.try_get("status")?;
            let merchant_id: Uuid = row.try_get("merchant_id")?;
            let created = millis(row.try_get("created_at")?);
            let trade: Option<String> = opt(row, "merchant_trade")?;
            let legal: Option<String> = opt(row, "merchant_legal")?;
            let file_name = original_file_name
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "Document".to_owned());
            let short_sha: String = sha256.chars().take(12).collect();
            let sha_label = (!sha256.is_empty()).then(|| format!("SHA256: {short_sha}…"));
            let merchant_label = merchant_id.to_string();
            let subtitle = compact(&[
                trade
                    .as_deref()
                    .or(legal.as_deref())
                    .or(Some(merchant_label.as_str())),
                sha_label.as_deref(),
            ]);
            let reference = if sha256.is_empty() {
                id.to_string()
            } else {
                short_sha.clone()
            };
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(sha256.clone())
                .secondary(doc_type.clone())
                .at(created);
            if let Some(name) = original_file_name.as_deref() {
                signals = signals.exact(name);
            }
            for value in [trade.as_deref(), legal.as_deref()].into_iter().flatten() {
                signals = signals.primary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), format!("{doc_type} · {file_name}"))
                .with_reference(reference)
                .with_status(status)
                .with_merchant(merchant_id.to_string());
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::KybDocument, hit, signals))
        })
        .collect()
}

fn json_number(value: &Value, key: &str) -> i64 {
    value
        .get(key)
        .and_then(|entry| {
            entry
                .as_f64()
                .or_else(|| entry.as_str().and_then(|text| text.parse::<f64>().ok()))
        })
        .filter(|number| number.is_finite())
        .map_or(0, |number| number as i64)
}

async fn reconciliation_runs(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT rr.id, rr.file_name, rr.file_hash, rr.stats_json, rr.created_at, \
                rr.ingested_at, g.code AS gateway_code, g.name AS gateway_name, \
                g.operator AS gateway_operator \
           FROM reconciliation_runs rr \
           JOIN statement_sources ss ON ss.id = rr.statement_source_id \
           JOIN gateways g ON g.id = ss.gateway_id \
          WHERE true",
    );
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "rr.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "rr.file_name", &parsed.term);
    or_like(&mut builder, &mut first, "rr.file_hash", &parsed.term);
    or_like(&mut builder, &mut first, "g.code", &parsed.term);
    or_like(&mut builder, &mut first, "g.name", &parsed.term);
    or_like(&mut builder, &mut first, "g.operator", &parsed.term);
    builder
        .push(") ORDER BY rr.created_at DESC, rr.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let file_name: Option<String> = opt(row, "file_name")?;
            let file_hash: String = row.try_get("file_hash")?;
            let stats: Value = row.try_get("stats_json")?;
            let created = millis(row.try_get("created_at")?);
            let ingested_at: Option<chrono::NaiveDateTime> = row.try_get("ingested_at")?;
            let gateway_code: String = row.try_get("gateway_code")?;
            let gateway_name: String = row.try_get("gateway_name")?;
            let gateway_operator: Option<String> = opt(row, "gateway_operator")?;
            let matched = json_number(&stats, "matched");
            let mismatched = if stats.get("mismatched").is_some() {
                json_number(&stats, "mismatched")
            } else {
                json_number(&stats, "amountMismatch")
                    + json_number(&stats, "missingAtGateway")
                    + json_number(&stats, "missingLocally")
                    + json_number(&stats, "duplicates")
            };
            let ingested_label = ingested_at
                .map(|value| format!("Ingested {}", value.format("%Y-%m-%d")))
                .unwrap_or_else(|| "Pending ingestion".to_owned());
            let file_label = file_name
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "Statement".to_owned());
            let title = format!("{} · {file_label}", gateway_code.to_uppercase());
            let matched_label = format!("Matched {matched}");
            let mismatched_label = format!("Mismatched {mismatched}");
            let subtitle = compact(&[
                Some(matched_label.as_str()),
                Some(mismatched_label.as_str()),
                Some(ingested_label.as_str()),
            ]);
            let status = if ingested_at.is_some() {
                "INGESTED"
            } else {
                "PENDING"
            };
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(file_hash.clone())
                .exact(gateway_code.clone())
                .at(created);
            if let Some(name) = file_name.as_deref() {
                signals = signals.exact(name);
            }
            for value in [Some(gateway_name.as_str()), gateway_operator.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.primary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(id.to_string())
                .with_status(status);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(
                SearchType::ReconciliationRun,
                hit,
                signals,
            ))
        })
        .collect()
}

async fn aml_cases(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT c.id, c.subject_type::text AS subject_type, c.subject_id, \
                c.trigger_reason, c.severity::text AS severity, c.status::text AS status, \
                c.created_at, r.code AS rule_code, r.name AS rule_name, \
                u.email AS reviewer_email \
           FROM aml_cases c \
           LEFT JOIN aml_rules r ON r.id = c.rule_id \
           LEFT JOIN users u ON u.id = c.assigned_reviewer_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::AmlCase, parsed.scoped_status.as_deref()) {
        builder.push(" AND c.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "c.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "c.subject_id", &parsed.term);
    or_like(&mut builder, &mut first, "c.trigger_reason", &parsed.term);
    or_like(&mut builder, &mut first, "r.code", &parsed.term);
    or_like(&mut builder, &mut first, "r.name", &parsed.term);
    or_like(&mut builder, &mut first, "u.email", &parsed.term);
    builder
        .push(") ORDER BY c.created_at DESC, c.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let subject_type: String = row.try_get("subject_type")?;
            let subject_id: String = row.try_get("subject_id")?;
            let trigger_reason: String = row.try_get("trigger_reason")?;
            let severity: String = row.try_get("severity")?;
            let status: String = row.try_get("status")?;
            let created = millis(row.try_get("created_at")?);
            let rule_code: Option<String> = opt(row, "rule_code")?;
            let rule_name: Option<String> = opt(row, "rule_name")?;
            let reviewer_email: Option<String> = opt(row, "reviewer_email")?;
            let title = format!(
                "AML Case · {}",
                rule_code.clone().unwrap_or_else(|| trigger_reason.clone())
            );
            let subject_label = format!("Subject: {subject_type} {subject_id}");
            let subtitle = compact(&[
                Some(subject_label.as_str()),
                rule_name.as_deref(),
                reviewer_email.as_deref(),
                Some(severity.as_str()),
            ]);
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(subject_id.clone())
                .secondary(subject_type.clone())
                .secondary(severity.clone())
                .at(created);
            for value in [rule_code.as_deref(), reviewer_email.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.exact(value);
            }
            for value in [Some(trigger_reason.as_str()), rule_name.as_deref()]
                .into_iter()
                .flatten()
            {
                signals = signals.primary(value);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(id.to_string())
                .with_status(status);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::AmlCase, hit, signals))
        })
        .collect()
}

async fn aml_screenings(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT s.id, s.subject_type::text AS subject_type, s.subject_id, s.provider_code, \
                s.provider_request_ref, s.result::text AS result, s.trigger::text AS trigger, \
                s.requested_at, s.created_at \
           FROM aml_screenings s WHERE true",
    );
    if let Some(result) = scoped_status(SearchType::AmlScreening, parsed.scoped_status.as_deref()) {
        builder.push(" AND s.result::text = ").push_bind(result);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "s.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "s.subject_id", &parsed.term);
    or_like(&mut builder, &mut first, "s.provider_code", &parsed.term);
    or_like(
        &mut builder,
        &mut first,
        "s.provider_request_ref",
        &parsed.term,
    );
    builder
        .push(") ORDER BY s.requested_at DESC, s.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let subject_type: String = row.try_get("subject_type")?;
            let subject_id: String = row.try_get("subject_id")?;
            let provider_code: String = row.try_get("provider_code")?;
            let provider_request_ref: Option<String> = opt(row, "provider_request_ref")?;
            let result: String = row.try_get("result")?;
            let trigger: String = row.try_get("trigger")?;
            let requested_at: chrono::NaiveDateTime = row.try_get("requested_at")?;
            let created = millis(row.try_get("created_at")?);
            let requested = millis(requested_at);
            let title = format!("Screening · {provider_code}");
            let subject_label = format!("{subject_type}: {subject_id}");
            let subtitle = compact(&[
                Some(subject_label.as_str()),
                Some(result.as_str()),
                Some(trigger.as_str()),
            ]);
            let reference = provider_request_ref
                .clone()
                .unwrap_or_else(|| id.to_string());
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(subject_id.clone())
                .exact(provider_code.clone())
                .secondary(subject_type.clone())
                .secondary(result.clone())
                .secondary(trigger.clone())
                .at(requested.max(created));
            if let Some(request) = provider_request_ref.as_deref() {
                signals = signals.exact(request);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(reference)
                .with_status(result);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::AmlScreening, hit, signals))
        })
        .collect()
}

async fn aml_rules(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT r.id, r.code, r.name, r.rule_type::text AS rule_type, \
                r.action::text AS action, r.base_severity::text AS base_severity, \
                r.active, r.version, r.updated_at \
           FROM aml_rules r WHERE true",
    );
    match parsed.scoped_status.as_deref() {
        Some("ACTIVE") => {
            builder.push(" AND r.active = true");
        }
        Some("INACTIVE") => {
            builder.push(" AND r.active = false");
        }
        _ => {}
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "r.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "r.code", &parsed.term);
    or_like(&mut builder, &mut first, "r.name", &parsed.term);
    builder
        .push(") ORDER BY r.updated_at DESC, r.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let code: String = row.try_get("code")?;
            let name: String = row.try_get("name")?;
            let rule_type: String = row.try_get("rule_type")?;
            let action: String = row.try_get("action")?;
            let base_severity: String = row.try_get("base_severity")?;
            let active: bool = row.try_get("active")?;
            let version: i32 = row.try_get("version")?;
            let updated = millis(row.try_get("updated_at")?);
            let status = if active { "ACTIVE" } else { "INACTIVE" };
            let title = format!("{code} · {name}");
            let version_label = format!("v{version}");
            let subtitle = compact(&[
                Some(rule_type.as_str()),
                Some(base_severity.as_str()),
                Some(version_label.as_str()),
            ]);
            let signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(code.clone())
                .primary(name)
                .secondary(rule_type)
                .secondary(action)
                .secondary(base_severity)
                .at(updated);
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(code)
                .with_status(status);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::AmlRule, hit, signals))
        })
        .collect()
}

async fn aml_reports(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT rr.id, rr.report_type::text AS report_type, rr.subject_type, rr.subject_id, \
                rr.status::text AS status, rr.submission_ref, rr.authority, rr.created_at \
           FROM regulatory_reports rr WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::AmlReport, parsed.scoped_status.as_deref()) {
        builder.push(" AND rr.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "rr.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "rr.subject_id", &parsed.term);
    or_like(&mut builder, &mut first, "rr.submission_ref", &parsed.term);
    or_like(&mut builder, &mut first, "rr.authority", &parsed.term);
    builder
        .push(") ORDER BY rr.created_at DESC, rr.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let report_type: String = row.try_get("report_type")?;
            let subject_type: String = row.try_get("subject_type")?;
            let subject_id: String = row.try_get("subject_id")?;
            let status: String = row.try_get("status")?;
            let submission_ref: Option<String> = opt(row, "submission_ref")?;
            let authority: String = row.try_get("authority")?;
            let created = millis(row.try_get("created_at")?);
            let title = format!("{report_type} · {subject_id}");
            let subject_label = format!("Subject: {subject_type}");
            let subtitle = compact(&[
                Some(subject_label.as_str()),
                submission_ref.as_deref(),
                Some(authority.as_str()),
            ]);
            let reference = submission_ref.clone().unwrap_or_else(|| id.to_string());
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(subject_id.clone())
                .primary(report_type.clone())
                .secondary(authority.clone())
                .secondary(subject_type.clone())
                .at(created);
            if let Some(reference) = submission_ref.as_deref() {
                signals = signals.exact(reference);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(reference)
                .with_status(status);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::AmlReport, hit, signals))
        })
        .collect()
}

async fn credential_sets(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT cs.id, cs.env::text AS env, cs.owner_type::text AS owner_type, \
                cs.external_merchant_id, cs.status::text AS status, cs.updated_at, \
                g.code AS gateway_code, g.name AS gateway_name, g.provider_family, \
                g.provider_source::text AS provider_source, \
                g.provider_environment::text AS provider_environment \
           FROM credential_sets cs \
           JOIN gateways g ON g.id = cs.gateway_id \
          WHERE true",
    );
    if let Some(status) = scoped_status(SearchType::CredentialSet, parsed.scoped_status.as_deref())
    {
        builder.push(" AND cs.status::text = ").push_bind(status);
    }
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "cs.id", parse_uuid(&parsed.term));
    or_like(
        &mut builder,
        &mut first,
        "cs.external_merchant_id",
        &parsed.term,
    );
    or_like(&mut builder, &mut first, "g.code", &parsed.term);
    or_like(&mut builder, &mut first, "g.name", &parsed.term);
    builder
        .push(") ORDER BY cs.updated_at DESC, cs.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let env: String = row.try_get("env")?;
            let owner_type: String = row.try_get("owner_type")?;
            let external_merchant_id: Option<String> = opt(row, "external_merchant_id")?;
            let status: String = row.try_get("status")?;
            let updated = millis(row.try_get("updated_at")?);
            let gateway_code: String = row.try_get("gateway_code")?;
            let gateway_name: String = row.try_get("gateway_name")?;
            let provider_family: Option<String> = opt(row, "provider_family")?;
            let provider_source: Option<String> = opt(row, "provider_source")?;
            let provider_environment: Option<String> = opt(row, "provider_environment")?;
            let title = format!("{gateway_name} ({gateway_code}) · {env}");
            let provider_badge =
                compact(&[provider_source.as_deref(), provider_environment.as_deref()]);
            let subtitle = compact(&[
                Some(owner_type.as_str()),
                external_merchant_id.as_deref(),
                provider_family.as_deref(),
                provider_badge.as_deref(),
            ]);
            let reference = external_merchant_id
                .clone()
                .unwrap_or_else(|| id.to_string());
            let mut signals = MatchSignals::new()
                .exact(id.to_string())
                .primary(gateway_code)
                .primary(gateway_name)
                .at(updated);
            if let Some(external) = external_merchant_id.as_deref() {
                signals = signals.exact(external);
            }
            let mut hit = SearchHit::new(id.to_string(), title)
                .with_reference(reference)
                .with_status(status);
            if let Some(value) = provider_family {
                hit = hit.with_meta("providerFamily", MetaValue::Text(value));
            }
            if let Some(value) = provider_source {
                hit = hit.with_meta("providerSource", MetaValue::Text(value));
            }
            if let Some(value) = provider_environment {
                hit = hit.with_meta("providerEnvironment", MetaValue::Text(value));
            }
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(
                SearchType::CredentialSet,
                hit,
                signals,
            ))
        })
        .collect()
}

async fn audit_logs(
    pool: &PgPool,
    parsed: &pg_search::ParsedSearchQuery,
    take: i64,
) -> Result<Vec<SearchCandidate>, sqlx::Error> {
    let mut builder = QueryBuilder::new(
        "SELECT al.id, al.action, al.entity_type, al.entity_id, al.created_at, \
                u.email AS actor_email, al.role \
           FROM audit_log al \
           JOIN users u ON u.id = al.actor_id \
          WHERE true",
    );
    builder.push(" AND (");
    let mut first = true;
    or_id(&mut builder, &mut first, "al.id", parse_uuid(&parsed.term));
    or_like(&mut builder, &mut first, "al.action", &parsed.term);
    or_like(&mut builder, &mut first, "al.entity_type", &parsed.term);
    or_like(&mut builder, &mut first, "al.entity_id", &parsed.term);
    or_like(&mut builder, &mut first, "u.email", &parsed.term);
    builder
        .push(") ORDER BY al.created_at DESC, al.id DESC LIMIT ")
        .push_bind(take);
    let rows = builder.build().fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let action: String = row.try_get("action")?;
            let entity_type: String = row.try_get("entity_type")?;
            let entity_id: String = row.try_get("entity_id")?;
            let created = millis(row.try_get("created_at")?);
            let actor_email: String = row.try_get("actor_email")?;
            let role: String = row.try_get("role")?;
            let title = format!("{action} ({entity_type})");
            let target_label = (!entity_id.is_empty()).then(|| format!("Target: {entity_id}"));
            let subtitle = compact(&[
                Some(actor_email.as_str()),
                target_label.as_deref(),
                Some(role.as_str()),
            ]);
            let reference = if entity_id.is_empty() {
                id.to_string()
            } else {
                entity_id.clone()
            };
            let signals = MatchSignals::new()
                .exact(id.to_string())
                .exact(entity_id.clone())
                .exact(actor_email)
                .exact(action.clone())
                .primary(entity_type)
                .secondary(role)
                .at(created);
            let mut hit = SearchHit::new(id.to_string(), title).with_reference(reference);
            if let Some(subtitle) = subtitle {
                hit = hit.with_subtitle(subtitle);
            }
            Ok(SearchCandidate::new(SearchType::AuditLog, hit, signals))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registered_provider_has_sql() {
        assert_eq!(IMPLEMENTED.len(), pg_search::all_ordered().len());
        for provider in pg_search::all_ordered() {
            assert!(implemented(*provider), "{provider} is not implemented");
        }
    }

    #[test]
    fn short_search_terms_are_the_ones_the_trigram_index_cannot_serve() {
        for term in [
            "a", "ab", "PL", "12", "لا", "٠١", "%%%", "a%%", "__a", r"\%%",
        ] {
            assert!(is_short_search_term(term), "{term} should be short");
        }
        for term in ["abc", "PAY-1", "لا م", "123"] {
            assert!(!is_short_search_term(term), "{term} should not be short");
        }
    }

    #[test]
    fn escape_like_escapes_metacharacters_and_borrows_clean_input() {
        assert!(matches!(
            escape_like("hello"),
            std::borrow::Cow::Borrowed("hello")
        ));
        assert_eq!(escape_like(r"a%b_c\d").as_ref(), r"a\%b\_c\\d");
        assert_eq!(escape_like("%%").as_ref(), r"\%\%");
        assert_eq!(escape_like("متجر_100%").as_ref(), r"متجر\_100\%");
    }

    #[test]
    fn status_filters_match_the_prisma_enums() {
        assert_eq!(
            scoped_status(SearchType::OperatorCase, Some("RESOLVED")).as_deref(),
            Some("RESOLVED")
        );
        assert!(scoped_status(SearchType::OperatorCase, Some("CLOSED")).is_none());
        assert_eq!(
            scoped_status(SearchType::AmlScreening, Some("CONFIRMED_MATCH")).as_deref(),
            Some("CONFIRMED_MATCH")
        );
        assert_eq!(
            scoped_status(SearchType::AmlRule, Some("INACTIVE")).as_deref(),
            Some("INACTIVE")
        );
        assert_eq!(
            scoped_status(SearchType::AmlReport, Some("SUBMITTED")).as_deref(),
            Some("SUBMITTED")
        );
    }
}
