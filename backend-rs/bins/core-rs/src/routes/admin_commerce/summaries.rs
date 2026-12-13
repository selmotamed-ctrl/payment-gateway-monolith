//! Admin-commerce summaries, the wallet statement and the wallet audit trail (P4 gate).
//!
//! Port of the remaining `GET` handlers of `core-back/api/internal/adminCommerce.ts`:
//!
//! | Method | Path | TS origin | Authority |
//! | :--- | :--- | :--- | :--- |
//! | GET | `/internal/admin/wallets/summary` | `adminCommerce.ts:321` | `merchant:read` |
//! | GET | `/internal/admin/wallets/:id/statement` | `adminCommerce.ts:455` | `merchant:read` |
//! | GET | `/internal/admin/wallets/:id/audit-events` | `adminCommerce.ts:481` | `merchant:read` |
//! | GET | `/internal/admin/applications/summary` | `adminCommerce.ts:777` | `merchant:read` |
//! | GET | `/internal/admin/access-tokens/summary` | `adminCommerce.ts:1183` | `merchant:read` |
//!
//! Deliberate lines kept from TS:
//!
//! - the wallet totals are the sum of the **natural** (credit-positive) live balances per currency,
//!   every currency that has a wallet is present (zero-filled) and the list is sorted by currency
//!   code; a caller without financial visibility gets `total: null` per currency instead;
//! - the statement is `listAccountLines` (`api/internal/ledgerLines.ts:46`) of the wallet's GL
//!   account, so `refType`/`direction`/`search`/date filters, the `totals` block and the keyset
//!   cursor behave exactly like `GET /internal/admin/finance/gl-accounts/:id/lines`; a caller
//!   without financial visibility gets the empty page flagged `redactedFields:["statementLines"]`;
//! - the audit trail reads `audit_log` rows of `entity_type = 'WALLET'`, newest first, pages of ten
//!   and redacts `before`/`after` for a caller without sensitive visibility.
//!
//! No new SQL shape is invented: the statement query is the same join, covering aggregation and
//! partition-friendly predicates as `routes/admin_ledger/journal.rs`.
//!
//! Replica routing: `applications/summary` and `access-tokens/summary` are row-count summaries and
//! read through `routes::common::read_pool` (2,000 ms lag budget or the caller's `x-pg-min-lsn`).
//! The wallet summaries, the wallet statement and the wallet audit trail expose money or audit
//! rows and stay on the primary.

#![forbid(unsafe_code)]

use chrono::NaiveDateTime;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_db::{
    build_list_query, count_unless_skipped, BuiltListQuery, ColumnKind, ColumnMap, DateFilter,
    ListSpec, SortDirection, SqlBind,
};
use pg_domain_auth::Principal;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use sqlx::Row;
use uuid::Uuid;

use super::common;
use crate::routes::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// `JournalRefType` (`core-back/prisma/schema.prisma:99`), the `refType` filter vocabulary.
const JOURNAL_REF_TYPES: [&str; 8] = [
    "PAYMENT_ATTEMPT",
    "ADJUSTMENT",
    "AML_RELEASE",
    "AML_VOID",
    "SETTLEMENT_SWEEP",
    "FEE_VARIANCE",
    "COMMISSION_NETTING",
    "DISPUTE_OUTCOME",
];

/// `DIRECTIONS` (`ledgerLines.ts:18`).
const DIRECTIONS: [&str; 2] = ["DEBIT", "CREDIT"];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        route(
            "/internal/admin/wallets/summary",
            "core-back/api/internal/adminCommerce.ts:321",
            handle_wallets_summary,
        ),
        route(
            "/internal/admin/wallets/:id/statement",
            "core-back/api/internal/adminCommerce.ts:455",
            handle_wallet_statement,
        ),
        route(
            "/internal/admin/wallets/:id/audit-events",
            "core-back/api/internal/adminCommerce.ts:481",
            handle_wallet_audit_events,
        ),
        route(
            "/internal/admin/applications/summary",
            "core-back/api/internal/adminCommerce.ts:777",
            handle_applications_summary,
        ),
        route(
            "/internal/admin/access-tokens/summary",
            "core-back/api/internal/adminCommerce.ts:1183",
            handle_access_tokens_summary,
        ),
    ]
}

fn route(path: &str, ts_origin: &str, handler: crate::routes::CustomHandler) -> MountedRoute {
    MountedRoute {
        policy: Policy::new("GET", path, Channel::Admin, Authn::Session, ts_origin)
            .authorities(&["merchant:read"])
            .body(BodyRule::None),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

macro_rules! read_handler {
    ($name:ident, $inner:path) => {
        fn $name<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            principal: Option<&'a Principal>,
            _payload: Payload,
        ) -> HandlerFuture<'a> {
            Box::pin(async move {
                match $inner(state, request, principal).await {
                    Ok(value) => crate::routes::common::json_ok(&value),
                    Err(error) => crate::http::error_response(request, error),
                }
            })
        }
    };
}

// ---------------------------------------------------------------- handlers

async fn wallets_summary(
    state: &AppState,
    _request: &HttpRequest,
    principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    let flags = common::flags(principal);
    wallets_summary_value(&state.pools.main, &flags).await
}

async fn wallet_statement(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    let flags = common::flags(principal);
    wallet_statement_value(
        &state.pools.main,
        &flags,
        path_id(request),
        request.query_string(),
    )
    .await
}

async fn wallet_audit_events(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    let flags = common::flags(principal);
    wallet_audit_events_value(
        &state.pools.main,
        &flags,
        path_id(request),
        request.query_string(),
    )
    .await
}

async fn applications_summary(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    // A row-count summary that tolerates the replica lag budget; the wallet summaries below show
    // money and stay on the primary.
    let read = crate::routes::common::read_pool(
        &state.pools.main,
        crate::routes::common::request_read_consistency(request),
    )
    .await;
    applications_summary_value(read).await
}

async fn access_tokens_summary(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    let read = crate::routes::common::read_pool(
        &state.pools.main,
        crate::routes::common::request_read_consistency(request),
    )
    .await;
    access_tokens_summary_value(read).await
}

read_handler!(handle_wallets_summary, wallets_summary);
read_handler!(handle_wallet_statement, wallet_statement);
read_handler!(handle_wallet_audit_events, wallet_audit_events);
read_handler!(handle_applications_summary, applications_summary);
read_handler!(handle_access_tokens_summary, access_tokens_summary);

/// The `:id` of `/internal/<channel>/<resource>/:id/<suffix>`.
fn path_id(request: &HttpRequest) -> &str {
    request.path().split('/').nth(4).unwrap_or_default()
}

/// The zod-shaped `400 INVALID_BODY` for a malformed `:id` (`idSchema` is `z.string().uuid()`).
fn uuid_param(raw: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw).map_err(|_| {
        ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(json!([{
            "path": ["id"],
            "code": "invalid_string",
            "message": "must be a UUID",
        }]))
    })
}

// ---------------------------------------------------------------- summaries

/// `GET /internal/admin/wallets/summary` (`adminCommerce.ts:321`).
pub async fn wallets_summary_value(
    pool: &PgPool,
    flags: &common::Flags,
) -> Result<Value, ApiError> {
    // One statement for the wallet counts and the pending-cash-out wallet count (two queries
    // before). `count(DISTINCT wallet_id)` counts a wallet with any pending cash-out once.
    let counts = sqlx::query(
        "SELECT count(*)::bigint AS total,
                count(*) FILTER (WHERE status = 'ACTIVE')::bigint AS active,
                count(*) FILTER (WHERE status = 'FROZEN')::bigint AS frozen,
                (SELECT count(DISTINCT wallet_id)::bigint FROM cashout_requests
                  WHERE state::text IN ('PENDING', 'PROCESSING')) AS pending_cashout_wallets,
                COALESCE((
                    SELECT jsonb_agg(currency ORDER BY currency)
                      FROM (SELECT DISTINCT currency::text AS currency FROM wallets) c
                ), '[]'::jsonb) AS currencies
         FROM wallets",
    )
    .fetch_one(pool)
    .await
    .map_err(common::database_error)?;
    let total_wallets = common::i64_of(&counts, "total")?;
    let active_wallets = common::i64_of(&counts, "active")?;
    let frozen_wallets = common::i64_of(&counts, "frozen")?;
    let pending_wallets = common::i64_of(&counts, "pending_cashout_wallets")?;

    let (totals, redacted) = if flags.can_financial {
        // Sum of the shard balances per currency. A wallet's GL account is `MERCHANT_WALLET`, which
        // is credit-natural, so the natural balance is the negated stored (debit-positive) sum.
        let rows = sqlx::query(
            "SELECT w.currency::text AS currency, COALESCE(s.total, 0) AS total \
             FROM wallets w LEFT JOIN ( \
                 SELECT gl_account_id, sum(current_balance) AS total \
                 FROM gl_account_shards GROUP BY gl_account_id \
             ) s ON s.gl_account_id = w.gl_account_id \
             ORDER BY w.currency ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(common::database_error)?;
        let mut stored = Vec::with_capacity(rows.len());
        for row in &rows {
            stored.push((
                common::text(row, "currency")?,
                common::decimal(row, "total")?,
            ));
        }
        (
            Value::Array(wallet_totals_by_currency(&stored)),
            Value::Array(Vec::new()),
        )
    } else {
        // The distinct currencies ride the counts statement for the redacted view.
        let currencies = counts
            .try_get::<Option<Value>, _>("currencies")
            .map_err(common::database_error)?
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .map(|currency| {
                json!({
                    "currency": currency,
                    "total": Value::Null,
                })
            })
            .collect::<Vec<_>>();
        (Value::Array(currencies), json!(["totalBalanceByCurrency"]))
    };

    Ok(json!({
        "totalWallets": total_wallets,
        "activeWallets": active_wallets,
        "frozenWallets": frozen_wallets,
        "pendingCashoutWallets": pending_wallets,
        "totalBalanceByCurrency": totals,
        "redactedFields": redacted,
    }))
}

/// `totalBalanceByCurrency`: natural (credit-positive) live balances summed per currency, sorted
/// by currency code, money formatted with `toFixed(4)`.
///
/// `rows` are `(currency, stored debit-positive total)` pairs, as `loadLiveAccountBalances` +
/// `naturalBalance("MERCHANT_WALLET", …)` produce them.
#[must_use]
pub fn wallet_totals_by_currency(rows: &[(String, Decimal)]) -> Vec<Value> {
    let mut totals: Vec<(String, Decimal)> = Vec::new();
    for (currency, stored) in rows {
        let natural = if stored.is_zero() {
            Decimal::ZERO
        } else {
            -*stored
        };
        match totals.iter_mut().find(|(code, _)| code == currency) {
            Some((_, sum)) => *sum += natural,
            None => totals.push((currency.clone(), natural)),
        }
    }
    totals.sort_by(|(left, _), (right, _)| left.cmp(right));
    totals
        .into_iter()
        .map(|(currency, total)| {
            json!({
                "currency": currency,
                "total": pg_types::Money4(total).to_string(),
            })
        })
        .collect()
}

/// `GET /internal/admin/applications/summary` (`adminCommerce.ts:777`).
pub async fn applications_summary_value(pool: &PgPool) -> Result<Value, ApiError> {
    // `withoutWhitelistWhere` ORs `Prisma.DbNull` with `Prisma.JsonNull`, i.e. SQL NULL with a
    // JSON `null` document.
    let row = sqlx::query(
        "SELECT count(*)::bigint AS total,
                count(*) FILTER (WHERE status = 'ACTIVE')::bigint AS active,
                count(*) FILTER (WHERE status = 'SUSPENDED')::bigint AS suspended,
                count(*) FILTER (WHERE status = 'PENDING')::bigint AS pending,
                count(*) FILTER (
                    WHERE rail_whitelist IS NULL OR rail_whitelist = 'null'::jsonb
                )::bigint AS without_whitelist
         FROM applications",
    )
    .fetch_one(pool)
    .await
    .map_err(common::database_error)?;
    Ok(json!({
        "total": common::i64_of(&row, "total")?,
        "active": common::i64_of(&row, "active")?,
        "suspended": common::i64_of(&row, "suspended")?,
        "pending": common::i64_of(&row, "pending")?,
        "withoutWhitelist": common::i64_of(&row, "without_whitelist")?,
    }))
}

/// `GET /internal/admin/access-tokens/summary` (`adminCommerce.ts:1183`).
pub async fn access_tokens_summary_value(pool: &PgPool) -> Result<Value, ApiError> {
    // The handler builds one `new Date()` and compares every status against it.
    let now = chrono::Utc::now().naive_utc();
    let row = sqlx::query(
        "SELECT count(*)::bigint AS total,
                count(*) FILTER (
                    WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > $1)
                )::bigint AS active,
                count(*) FILTER (WHERE revoked_at IS NOT NULL)::bigint AS revoked,
                count(*) FILTER (
                    WHERE revoked_at IS NULL AND expires_at <= $1
                )::bigint AS expired,
                count(*) FILTER (WHERE ip_whitelist_enabled)::bigint AS ip_restricted,
                (SELECT count(*)::bigint FROM access_token_ips) AS ip_cidrs
         FROM access_tokens",
    )
    .bind(now)
    .fetch_one(pool)
    .await
    .map_err(common::database_error)?;
    let ip_cidrs: i64 = common::i64_of(&row, "ip_cidrs")?;
    Ok(json!({
        "total": common::i64_of(&row, "total")?,
        "active": common::i64_of(&row, "active")?,
        "revoked": common::i64_of(&row, "revoked")?,
        "expired": common::i64_of(&row, "expired")?,
        "ipRestricted": common::i64_of(&row, "ip_restricted")?,
        "ipCidrs": ip_cidrs,
    }))
}

// ---------------------------------------------------------------- statement

/// The empty page a caller without financial visibility receives instead of the statement.
#[must_use]
pub fn redacted_statement_page(currency: &str) -> Value {
    json!({
        "lines": [],
        "total": 0,
        "page": 1,
        "pageSize": 25,
        "totals": {
            "lineCount": 0,
            "totalDebit": Value::Null,
            "totalCredit": Value::Null,
            "netDebit": Value::Null,
        },
        "currency": currency,
        "redactedFields": ["statementLines"],
    })
}

/// `GET /internal/admin/wallets/:id/statement` (`adminCommerce.ts:455`).
pub async fn wallet_statement_value(
    pool: &PgPool,
    flags: &common::Flags,
    id: &str,
    query_string: &str,
) -> Result<Value, ApiError> {
    let wallet_id = uuid_param(id)?;
    let row = sqlx::query(
        "SELECT id, gl_account_id, currency::text AS currency FROM wallets WHERE id = $1::uuid",
    )
    .bind(wallet_id)
    .fetch_optional(pool)
    .await
    .map_err(common::database_error)?
    .ok_or_else(|| ApiError::new(404, "WALLET_NOT_FOUND", "The wallet does not exist"))?;
    let currency = common::text(&row, "currency")?;
    let gl_account_id = common::uuid_text(&row, "gl_account_id")?;

    if !flags.can_financial {
        return Ok(redacted_statement_page(&currency));
    }

    let mut page = account_lines(pool, &gl_account_id, query_string).await?;
    if let Value::Object(map) = &mut page {
        map.insert("currency".to_owned(), Value::String(currency));
        map.insert("redactedFields".to_owned(), Value::Array(Vec::new()));
    }
    Ok(page)
}

/// `listAccountLines` (`ledgerLines.ts:46`) for one GL account.
async fn account_lines(
    pool: &PgPool,
    gl_account_id: &str,
    query_string: &str,
) -> Result<Value, ApiError> {
    let account_id = Uuid::parse_str(gl_account_id).map_err(|_| ApiError::server_error())?;
    let mut query = common::parse_query(query_string);
    let ref_types = enum_list_filter(&query, "refType", &JOURNAL_REF_TYPES)?;
    let direction = direction_filter(&query)?;
    let search = common::query_text(&query, "search");
    for key in ["search", "refType", "direction"] {
        query.remove(key);
    }

    let spec = ListSpec::default()
        .with_date(DateFilter::new("createdAt", "createdAt"))
        .with_sortable("createdAt", "createdAt")
        .with_sortable("amount", "amount")
        .with_default_sort("createdAt", SortDirection::Desc)
        .with_default_page_size(25.0);
    let columns = ColumnMap::new()
        .with("id", "jl.id", ColumnKind::Uuid)
        .with("createdAt", "jl.created_at", ColumnKind::Timestamp)
        .with("amount", "jl.amount", ColumnKind::Decimal);
    let mut built = build_list_query(&query, &spec, &columns).map_err(common::list_error)?;

    let account = bind_uuid(&mut built, account_id);
    push_condition(&mut built, format!("jl.gl_account_id = {account}"));
    if let Some(direction) = &direction {
        let placeholder = bind_text(&mut built, direction.clone());
        push_condition(&mut built, format!("jl.direction::text = {placeholder}"));
    }
    let mut entry_clauses = Vec::new();
    if let Some(ref_types) = &ref_types {
        let placeholders: Vec<String> = ref_types
            .iter()
            .map(|ref_type| bind_text(&mut built, ref_type.clone()))
            .collect();
        entry_clauses.push(format!(
            "je.ref_type::text IN ({})",
            placeholders.join(", ")
        ));
    }
    if let Some(search) = &search {
        let pattern = bind_text(&mut built, format!("%{search}%"));
        entry_clauses.push(format!(
            "(je.description ILIKE {pattern} OR je.ref_id ILIKE {pattern})"
        ));
    }
    if !entry_clauses.is_empty() {
        push_condition(&mut built, entry_clauses.join(" AND "));
    }

    const FROM: &str = "journal_lines jl INNER JOIN journal_entries je ON je.id = jl.entry_id";
    const COLUMNS: &[&str] = &[
        "jl.id AS id",
        "jl.entry_id AS entry_id",
        "jl.created_at AS created_at",
        "jl.direction::text AS direction",
        "jl.amount AS amount",
        "je.ref_type::text AS ref_type",
        "je.ref_id AS ref_id",
        "je.description AS description",
    ];

    let sql = built.select_sql(FROM, COLUMNS);
    let rows = built
        .bind_rows(&sql)
        .fetch_all(pool)
        .await
        .map_err(common::database_error)?;
    let mut lines = Vec::with_capacity(rows.len());
    let mut source_rows: Vec<Vec<pg_db::CursorValue>> = Vec::new();
    for row in &rows {
        let line_id = common::uuid_text(row, "id")?;
        let created_at: NaiveDateTime = common::naive(row, "created_at")?;
        lines.push(json!({
            "lineId": line_id,
            "entryId": common::uuid_text(row, "entry_id")?,
            "direction": common::text(row, "direction")?,
            "amount": common::money4_zero(Some(common::decimal(row, "amount")?)),
            "createdAt": common::iso_naive(created_at),
            "refType": common::text(row, "ref_type")?,
            "refId": common::text(row, "ref_id")?,
            "description": common::opt_text(row, "description")?,
        }));
        if let Some(plan) = &built.keyset {
            let values = common::cursor_values(plan, created_at, None, &line_id);
            if values.len() == plan.fields.len() {
                source_rows.push(values);
            }
        }
    }

    // One covering aggregation computes the filtered line count and both side sums.
    let totals_sql = format!(
        "SELECT jl.direction::text AS direction, count(*)::bigint AS line_count, \
                COALESCE(sum(jl.amount), 0) AS total \
         FROM {FROM} {} GROUP BY jl.direction",
        built.where_sql
    );
    let totals_rows = built
        .bind_count(&totals_sql)
        .fetch_all(pool)
        .await
        .map_err(common::database_error)?;
    let mut line_count: i64 = 0;
    let mut total_debit = Decimal::ZERO;
    let mut total_credit = Decimal::ZERO;
    for row in &totals_rows {
        let direction = common::text(row, "direction")?;
        line_count += common::i64_of(row, "line_count")?;
        let sum = common::decimal(row, "total")?;
        if direction == "DEBIT" {
            total_debit = sum;
        } else {
            total_credit = sum;
        }
    }
    let net = total_debit - total_credit;

    // `listAccountLines` always returns the filtered line count (the groupBy total), even when the
    // client sent `includeTotal=false`.
    let mut response = pg_db::list_response(
        "lines",
        Value::Array(lines),
        Some(line_count),
        &built,
        &source_rows,
    );
    if let Value::Object(map) = &mut response {
        map.insert(
            "totals".to_owned(),
            json!({
                "lineCount": line_count,
                "totalDebit": pg_types::Money4(total_debit).to_string(),
                "totalCredit": pg_types::Money4(total_credit).to_string(),
                "netDebit": pg_types::Money4(net).to_string(),
            }),
        );
    }
    Ok(response)
}

/// `enumListFilter`: a comma separated enum list; an unknown member is `400 INVALID_FILTER`.
fn enum_list_filter(
    query: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<Option<Vec<String>>, ApiError> {
    let Some(raw) = common::query_text(query, key) else {
        return Ok(None);
    };
    let values: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect();
    let unknown: Vec<&String> = values
        .iter()
        .filter(|entry| !allowed.contains(&entry.as_str()))
        .collect();
    if unknown.is_empty() && !values.is_empty() {
        return Ok(Some(values));
    }
    Err(ApiError::new(
        400,
        "INVALID_FILTER",
        format!("The '{key}' filter is invalid"),
    )
    .with_details(json!({ "allowed": allowed, "unknown": unknown })))
}

/// The single value of the `direction` filter (`DEBIT` or `CREDIT`).
fn direction_filter(query: &Map<String, Value>) -> Result<Option<String>, ApiError> {
    let Some(values) = enum_list_filter(query, "direction", &DIRECTIONS)? else {
        return Ok(None);
    };
    if values.len() != 1 {
        return Err(
            ApiError::new(400, "INVALID_FILTER", "The 'direction' filter is invalid")
                .with_details(json!({ "allowed": DIRECTIONS })),
        );
    }
    Ok(values.into_iter().next())
}

// ---------------------------------------------------------------- audit trail

const AUDIT_FROM: &str = "audit_log a LEFT JOIN users u ON u.id = a.actor_id";

const AUDIT_COLUMNS: &[&str] = &[
    "a.id AS id",
    "a.action AS action",
    "a.role AS role",
    "a.before_json AS before_json",
    "a.after_json AS after_json",
    "a.approval_request_id AS approval_request_id",
    "a.created_at AS created_at",
    "u.email AS actor_email",
];

fn audit_columns() -> ColumnMap {
    ColumnMap::new()
        .with("id", "a.id", ColumnKind::Uuid)
        .with("action", "a.action", ColumnKind::Text)
        .with("role", "a.role", ColumnKind::Text)
        .with("createdAt", "a.created_at", ColumnKind::Timestamp)
}

fn audit_spec() -> ListSpec {
    ListSpec::default()
        .with_in("action", "action")
        .with_in("role", "role")
        .with_date(DateFilter::new("createdAt", "createdAt"))
        .with_sortable("action", "action")
        .with_sortable("role", "role")
        .with_sortable("createdAt", "createdAt")
        .with_default_sort("createdAt", SortDirection::Desc)
        .with_default_page_size(10.0)
}

/// `GET /internal/admin/wallets/:id/audit-events` (`adminCommerce.ts:481`).
pub async fn wallet_audit_events_value(
    pool: &PgPool,
    flags: &common::Flags,
    id: &str,
    query_string: &str,
) -> Result<Value, ApiError> {
    let wallet_id = uuid_param(id)?;
    let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM wallets WHERE id = $1::uuid")
        .bind(wallet_id)
        .fetch_optional(pool)
        .await
        .map_err(common::database_error)?;
    if exists.is_none() {
        return Err(ApiError::new(
            404,
            "WALLET_NOT_FOUND",
            "The wallet does not exist",
        ));
    }

    let query = common::parse_query(query_string);
    let mut built =
        build_list_query(&query, &audit_spec(), &audit_columns()).map_err(common::list_error)?;
    let wallet = bind_text(&mut built, wallet_id.to_string());
    push_condition(
        &mut built,
        format!("a.entity_type = 'WALLET' AND a.entity_id = {wallet}"),
    );

    // The page carries its filtered total; the count statement is kept for an empty page.
    let mut columns: Vec<&str> = AUDIT_COLUMNS.to_vec();
    columns.push("count(*) OVER () AS page_total");
    let sql = built.select_sql(AUDIT_FROM, &columns);
    let rows = built
        .bind_rows(&sql)
        .fetch_all(pool)
        .await
        .map_err(common::database_error)?;
    let page_total: Option<i64> = rows
        .first()
        .map(|row| common::i64_of(row, "page_total"))
        .transpose()?;
    let total: Option<i64> = if !built.include_total {
        None
    } else if page_total.is_none() && built.skip != 0 {
        count_unless_skipped(&built, AUDIT_FROM, pool)
            .await
            .map_err(common::list_error)?
    } else {
        Some(page_total.unwrap_or(0))
    };

    let mut events = Vec::with_capacity(rows.len());
    let mut source_rows: Vec<Vec<pg_db::CursorValue>> = Vec::new();
    for row in &rows {
        let event_id = common::uuid_text(row, "id")?;
        let created_at: NaiveDateTime = common::naive(row, "created_at")?;
        events.push(json!({
            "id": event_id,
            "action": common::text(row, "action")?,
            "role": common::text(row, "role")?,
            "actorEmail": common::opt_text(row, "actor_email")?,
            "approvalRequestId": common::opt_uuid_text(row, "approval_request_id")?,
            "before": if flags.can_sensitive {
                common::json_value(row, "before_json")?
            } else {
                Value::Null
            },
            "after": if flags.can_sensitive {
                common::json_value(row, "after_json")?
            } else {
                Value::Null
            },
            "createdAt": common::iso_naive(created_at),
            "redacted": !flags.can_sensitive,
        }));
        if let Some(plan) = &built.keyset {
            let values = common::cursor_values(plan, created_at, None, &event_id);
            if values.len() == plan.fields.len() {
                source_rows.push(values);
            }
        }
    }

    Ok(pg_db::list_response(
        "auditEvents",
        Value::Array(events),
        total,
        &built,
        &source_rows,
    ))
}

// ---------------------------------------------------------------- SQL helpers

fn push_condition(built: &mut BuiltListQuery, clause: String) {
    if built.where_sql.is_empty() {
        built.where_sql = format!("WHERE {clause}");
    } else {
        built.where_sql.push_str(" AND ");
        built.where_sql.push_str(&clause);
    }
}

fn bind_text(built: &mut BuiltListQuery, value: String) -> String {
    built.binds.push(SqlBind::Text(value));
    format!("${}::text", built.binds.len())
}

fn bind_uuid(built: &mut BuiltListQuery, value: Uuid) -> String {
    built.binds.push(SqlBind::Text(value.to_string()));
    format!("${}::uuid", built.binds.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_route_is_an_admin_staff_session_with_no_body() {
        let routes = routes();
        assert_eq!(routes.len(), 5);
        let mut keys: Vec<String> = routes.iter().map(MountedRoute::key).collect();
        keys.sort();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count, "route keys must be unique");
        for route in &routes {
            assert_eq!(route.policy.method, "GET");
            assert_eq!(route.policy.channel, Channel::Admin);
            assert_eq!(route.policy.authn, Authn::Session);
            assert_eq!(route.policy.body, BodyRule::None);
            assert_eq!(route.guard, PrincipalGuard::Staff);
            assert_eq!(route.policy.authorities, vec!["merchant:read".to_owned()]);
            assert!(route
                .policy
                .ts_origin
                .starts_with("core-back/api/internal/"));
            assert!(!route.policy.ts_origin.trim().is_empty());
        }
    }

    #[test]
    fn statement_and_audit_routes_declare_the_id_placeholder() {
        let routes = routes();
        for path in [
            "/internal/admin/wallets/:id/statement",
            "/internal/admin/wallets/:id/audit-events",
        ] {
            assert!(
                routes.iter().any(|route| route.policy.path == path),
                "{path} is not mounted"
            );
        }
    }

    #[test]
    fn wallet_totals_are_natural_signed_sorted_and_zero_filled() {
        // A merchant owed 25.000 holds a stored (debit-positive) shard total of -25.0000.
        let rows = vec![
            ("USD".to_owned(), Decimal::new(-2_500_000, 4)),
            ("EUR".to_owned(), Decimal::new(1_000_000, 4)),
            ("LYD".to_owned(), Decimal::new(-15_000, 2)),
        ];
        let totals = wallet_totals_by_currency(&rows);
        assert_eq!(
            totals,
            vec![
                json!({ "currency": "EUR", "total": "-100.0000" }),
                json!({ "currency": "LYD", "total": "150.0000" }),
                json!({ "currency": "USD", "total": "250.0000" }),
            ]
        );
    }

    #[test]
    fn wallet_totals_never_render_negative_zero() {
        let totals = wallet_totals_by_currency(&[("LYD".to_owned(), Decimal::ZERO)]);
        assert_eq!(
            totals,
            vec![json!({ "currency": "LYD", "total": "0.0000" })]
        );
    }

    #[test]
    fn statement_redaction_page_matches_the_ts_literal() {
        let page = redacted_statement_page("LYD");
        assert_eq!(page["lines"], json!([]));
        assert_eq!(page["total"], json!(0));
        assert_eq!(page["page"], json!(1));
        assert_eq!(page["pageSize"], json!(25));
        assert_eq!(page["currency"], json!("LYD"));
        assert_eq!(page["redactedFields"], json!(["statementLines"]));
        assert_eq!(page["totals"]["lineCount"], json!(0));
        assert!(page["totals"]["totalDebit"].is_null());
        assert!(page["totals"]["netDebit"].is_null());
    }

    #[test]
    fn enum_filters_reject_unknown_members_and_keep_the_ts_detail_shape() {
        let query: Map<String, Value> = serde_json::from_value(json!({
            "refType": "PAYMENT_ATTEMPT,ADJUSTMENT",
            "direction": "DEBIT",
        }))
        .expect("map");
        let ref_types = enum_list_filter(&query, "refType", &JOURNAL_REF_TYPES)
            .expect("valid")
            .expect("present");
        assert_eq!(ref_types, vec!["PAYMENT_ATTEMPT", "ADJUSTMENT"]);
        assert_eq!(
            direction_filter(&query).expect("valid").as_deref(),
            Some("DEBIT")
        );

        let bogus: Map<String, Value> = serde_json::from_value(json!({
            "refType": "PAYMENT_ATTEMPT,NOPE",
        }))
        .expect("map");
        let error = enum_list_filter(&bogus, "refType", &JOURNAL_REF_TYPES).expect_err("invalid");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_FILTER");
        assert_eq!(
            error.details.expect("details")["unknown"],
            json!(["NOPE".to_owned()])
        );

        let both: Map<String, Value> = serde_json::from_value(json!({
            "direction": "DEBIT,CREDIT",
        }))
        .expect("map");
        assert!(direction_filter(&both).is_err());
        assert!(enum_list_filter(&Map::new(), "refType", &JOURNAL_REF_TYPES)
            .expect("absent")
            .is_none());
    }

    #[test]
    fn audit_list_defaults_are_ten_per_page_newest_first() {
        let spec = audit_spec();
        assert_eq!(spec.default_page_size, Some(10.0));
        assert_eq!(
            spec.default_sort,
            vec![("createdAt".to_owned(), SortDirection::Desc)]
        );
        assert_eq!(
            audit_columns()
                .get("action")
                .map(|column| column.sql.as_str()),
            Some("a.action")
        );
    }
}
