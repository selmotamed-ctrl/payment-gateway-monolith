//! Stateful Fake Rails v2 account ledger: test customers, holds, capture/release/refund and the
//! merchant clearing pools. Ported from `engine/accounts/AccountLedgerService.ts`.
//!
//! Balances are 4-decimal LYD strings; every calculation runs on integer micros.

#![forbid(unsafe_code)]

use crate::params;
use crate::sql_compat::types::Value as SqlValue;
use crate::sql_compat::{params_from_iter, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::chaos::{resolve_rail, RailDescriptor, RAIL_DESCRIPTORS};
use crate::clock::BusinessZone;
use crate::db::{int, now_iso, text, uuid_v7, Db};
use crate::error::{ApiError, ApiResult};
use crate::money::{lyd, micros};

pub const INSTRUMENT_TYPES: [&str; 4] = ["MOBILE_WALLET", "BANK_ACCOUNT", "CARD", "VOUCHER"];
pub const ACCOUNT_STATUSES: [&str; 4] = ["ACTIVE", "FROZEN", "EXPIRED", "BLOCKED"];
pub const QUICK_PRESETS: [&str; 4] = [
    "SET_ZERO",
    "SET_LINK_AMOUNT",
    "TOP_UP_5000",
    "RESET_DAILY_SPENT",
];

/// The default `Africa/Tripoli` business date (`YYYY-MM-DD`), retained for callers without a
/// store handle. The store-backed paths use [`Db::business_date`], which follows the configured
/// `FAKE_RAILS_TIMEZONE` (any IANA zone).
#[must_use]
pub fn business_date() -> String {
    BusinessZone::TRIPOLI.today()
}

#[derive(Debug, Clone)]
pub struct Account {
    pub id: String,
    pub rail_code: String,
    pub gateway_code: String,
    pub execution_plane: String,
    pub merchant_id: Option<String>,
    pub instrument_type: String,
    pub identifier: String,
    pub holder_name: String,
    pub secret_pin: String,
    pub expiry: Option<String>,
    pub currency: String,
    pub available_balance_lyd: String,
    pub reserved_balance_lyd: String,
    pub daily_limit_lyd: String,
    pub daily_spent_lyd: String,
    pub daily_spent_date: Option<String>,
    pub status: String,
    pub static_otp: Option<String>,
    pub preset_fault: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl Account {
    fn from_row(row: &crate::sql_compat::Row<'_>) -> crate::sql_compat::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            rail_code: row.get("rail_code")?,
            gateway_code: row.get("gateway_code")?,
            execution_plane: row.get("execution_plane")?,
            merchant_id: row.get("merchant_id")?,
            instrument_type: row.get("instrument_type")?,
            identifier: row.get("identifier")?,
            holder_name: row.get("holder_name")?,
            secret_pin: row.get("secret_pin")?,
            expiry: row.get("expiry")?,
            currency: row.get("currency")?,
            available_balance_lyd: row.get("available_balance_lyd")?,
            reserved_balance_lyd: row.get("reserved_balance_lyd")?,
            daily_limit_lyd: row.get("daily_limit_lyd")?,
            daily_spent_lyd: row.get("daily_spent_lyd")?,
            daily_spent_date: row.get("daily_spent_date")?,
            status: row.get("status")?,
            static_otp: row.get("static_otp")?,
            preset_fault: row.get("preset_fault")?,
            notes: row.get("notes")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }
}

struct InstrumentSpec {
    instrument_type: &'static str,
    identifiers: [String; 5],
    pin: &'static str,
}

fn instrument_for_rail(
    rail: &RailDescriptor,
    rail_index: usize,
    gateway_code: &str,
) -> InstrumentSpec {
    const CARD_GATEWAYS: [&str; 8] = [
        "moamalat", "mpgs", "numo_pay", "tadawul", "tlync", "mypay", "dpay", "plutu",
    ];
    if CARD_GATEWAYS.contains(&gateway_code) {
        let prefix = if gateway_code == "mpgs" {
            "512345"
        } else {
            "628000"
        }
        .to_owned();
        let mid = format!("{:02}", rail_index + 1);
        return InstrumentSpec {
            instrument_type: "CARD",
            identifiers: [
                format!("{prefix}{mid}0000001"),
                format!("{prefix}{mid}0000002"),
                format!("{prefix}{mid}0000005"),
                format!("{prefix}{mid}0000061"),
                format!("{prefix}{mid}0000999"),
            ],
            pin: "123",
        };
    }
    if gateway_code == "neompay" {
        return InstrumentSpec {
            instrument_type: "MOBILE_WALLET",
            identifiers: [
                format!("NEOM-WALLET-{rail_index}-RICH"),
                format!("NEOM-WALLET-{rail_index}-STD"),
                format!("NEOM-WALLET-{rail_index}-LOW"),
                format!("NEOM-WALLET-{rail_index}-LIM"),
                format!("NEOM-WALLET-{rail_index}-FRZ"),
            ],
            pin: "1234",
        };
    }
    let suffix = rail_index % 10;
    let _ = rail;
    InstrumentSpec {
        instrument_type: "MOBILE_WALLET",
        identifiers: [
            format!("091{suffix}000001"),
            format!("091{suffix}000002"),
            format!("091{suffix}000005"),
            format!("091{suffix}000061"),
            format!("091{suffix}000999"),
        ],
        pin: "1234",
    }
}

struct Persona {
    holder: String,
    available: &'static str,
    limit: &'static str,
    spent: &'static str,
    status: &'static str,
    fault: Option<&'static str>,
    notes: &'static str,
}

fn persona(rail: &RailDescriptor, index: usize) -> Persona {
    let name = rail.name;
    match index {
        0 => Persona {
            holder: format!("{name} — High-Balance Test Account"),
            available: "50000.0000",
            limit: "25000.0000",
            spent: "0.0000",
            status: "ACTIVE",
            fault: None,
            notes: "Default rich test account; succeeds for normal amounts",
        },
        1 => Persona {
            holder: format!("{name} — Standard Test Account"),
            available: "1500.0000",
            limit: "2000.0000",
            spent: "0.0000",
            status: "ACTIVE",
            fault: None,
            notes: "Standard retail balance (1,500 LYD)",
        },
        2 => Persona {
            holder: format!("{name} — Low Balance Account"),
            available: "5.0000",
            limit: "2000.0000",
            spent: "0.0000",
            status: "ACTIVE",
            fault: None,
            notes: "Fails with INSUFFICIENT_FUNDS above 5 LYD",
        },
        3 => Persona {
            holder: format!("{name} — Near Daily Limit"),
            available: "5000.0000",
            limit: "50.0000",
            spent: "45.0000",
            status: "ACTIVE",
            fault: None,
            notes: "Only 5 LYD left on the daily limit -> LIMIT_EXCEEDED",
        },
        _ => Persona {
            holder: format!("{name} — Frozen Test Account"),
            available: "10000.0000",
            limit: "5000.0000",
            spent: "0.0000",
            status: "FROZEN",
            fault: Some("TERMINAL_DECLINE_INSUFFICIENT_FUNDS"),
            notes: "FROZEN status declines immediately at INITIATE",
        },
    }
}

/// Seeds the five test personas of every rail and its clearing pool for one execution plane.
pub fn ensure_default_accounts_in_plane(db: &Db, plane: &str) -> ApiResult<()> {
    if db.default_accounts_seeded(plane) {
        return Ok(());
    }
    let now = now_iso();
    let today = db.business_date();
    db.transaction(|connection| {
        for (rail_index, rail) in RAIL_DESCRIPTORS.iter().enumerate() {
            connection.execute(
                "INSERT OR IGNORE INTO fake_merchant_clearing_pools (
                    id, gateway_code, rail_code, execution_plane, currency,
                    pending_settlement_lyd, settled_lyd, accumulated_gateway_fee_lyd,
                    tx_count, updated_at
                 ) VALUES (?, ?, ?, ?, 'LYD', '0.0000', '0.0000', '0.0000', 0, ?)",
                params![uuid_v7(), rail.gateway_code, rail.rail_code, plane, now],
            )?;
            let spec = instrument_for_rail(rail, rail_index, rail.gateway_code);
            for (persona_index, identifier) in spec.identifiers.iter().enumerate() {
                let p = persona(rail, persona_index);
                connection.execute(
                    "INSERT OR IGNORE INTO fake_accounts (
                        id, rail_code, gateway_code, execution_plane, merchant_id, instrument_type, identifier,
                        holder_name, secret_pin, expiry, currency, available_balance_lyd,
                        reserved_balance_lyd, daily_limit_lyd, daily_spent_lyd, daily_spent_date, status,
                        static_otp, preset_fault, notes, created_at, updated_at
                     ) VALUES (?, ?, ?, ?, NULL, ?, ?, ?, ?, '12/28', 'LYD', ?, '0.0000', ?, ?, ?, ?, NULL, ?, ?, ?, ?)",
                    params![
                        uuid_v7(),
                        rail.rail_code,
                        rail.gateway_code,
                        plane,
                        spec.instrument_type,
                        identifier,
                        p.holder,
                        spec.pin,
                        p.available,
                        p.limit,
                        p.spent,
                        today,
                        p.status,
                        p.fault,
                        p.notes,
                        now,
                        now
                    ],
                )?;
            }
        }
        Ok(())
    })?;
    db.mark_default_accounts_seeded(plane);
    Ok(())
}

pub fn ensure_default_accounts(db: &Db) -> ApiResult<()> {
    let plane = db.plane().to_owned();
    ensure_default_accounts_in_plane(db, &plane)
}

#[derive(Debug, Default, Clone)]
pub struct AccountFilters {
    pub rail_code: Option<String>,
    pub gateway_code: Option<String>,
    pub merchant_id: Option<String>,
    pub status: Option<String>,
    pub instrument_type: Option<String>,
    pub scope: Option<String>,
    pub created_from: Option<String>,
    pub created_to: Option<String>,
    pub search: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub include_global: bool,
}

fn account_where(filters: &AccountFilters, execution_plane: &str) -> (String, Vec<SqlValue>) {
    let mut clauses: Vec<&str> = Vec::new();
    let mut params: Vec<SqlValue> = vec![text(execution_plane)];
    clauses.push("execution_plane = ?");
    if let Some(value) = &filters.rail_code {
        clauses.push("rail_code = ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.gateway_code {
        clauses.push("gateway_code = ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.merchant_id {
        clauses.push(if filters.include_global {
            "(merchant_id = ? OR merchant_id IS NULL)"
        } else {
            "merchant_id = ?"
        });
        params.push(text(value));
    }
    if let Some(value) = &filters.status {
        clauses.push("status = ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.instrument_type {
        clauses.push("instrument_type = ?");
        params.push(text(value));
    }
    if filters.scope.as_deref() == Some("GLOBAL") {
        clauses.push("merchant_id IS NULL");
    } else if filters.scope.as_deref() == Some("MERCHANT") {
        clauses.push("merchant_id IS NOT NULL");
    }
    if let Some(value) = &filters.created_from {
        clauses.push("created_at >= ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.created_to {
        clauses.push("created_at <= ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.search {
        clauses.push("(LOWER(identifier) LIKE LOWER(?) OR LOWER(holder_name) LIKE LOWER(?) OR LOWER(notes) LIKE LOWER(?))");
        let term = format!("%{value}%");
        params.push(text(term.clone()));
        params.push(text(term.clone()));
        params.push(text(term));
    }
    (
        if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        },
        params,
    )
}

pub fn list_accounts_in_plane(
    db: &Db,
    filters: &AccountFilters,
    plane: &str,
) -> ApiResult<Vec<Value>> {
    ensure_default_accounts_in_plane(db, plane)?;
    if let Some(merchant_id) = &filters.merchant_id {
        ensure_merchant_presets_in_plane(db, merchant_id, plane)?;
    }
    let (where_clause, params) = account_where(filters, plane);
    db.query_json(
        &format!(
            "SELECT * FROM fake_accounts {where_clause} ORDER BY created_at ASC, identifier ASC"
        ),
        params,
    )
}

pub fn list_accounts(db: &Db, filters: &AccountFilters) -> ApiResult<Vec<Value>> {
    let plane = db.plane().to_owned();
    list_accounts_in_plane(db, filters, &plane)
}

pub struct AccountPage {
    pub accounts: Vec<Value>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

pub fn list_accounts_page_in_plane(
    db: &Db,
    filters: &AccountFilters,
    plane: &str,
) -> ApiResult<AccountPage> {
    ensure_default_accounts_in_plane(db, plane)?;
    if let Some(merchant_id) = &filters.merchant_id {
        ensure_merchant_presets_in_plane(db, merchant_id, plane)?;
    }
    let (where_clause, params) = account_where(filters, plane);
    let page = filters.page.unwrap_or(1).max(1);
    let page_size = filters.page_size.unwrap_or(50).clamp(1, 200);
    let total = db.count(
        &format!("SELECT COUNT(*) FROM fake_accounts {where_clause}"),
        params.clone(),
    )?;
    let mut page_params = params;
    page_params.push(int(page_size));
    page_params.push(int((page - 1) * page_size));
    let accounts = db.query_json(
        &format!(
            "SELECT * FROM fake_accounts {where_clause} ORDER BY created_at ASC, identifier ASC LIMIT ? OFFSET ?"
        ),
        page_params,
    )?;
    Ok(AccountPage {
        accounts,
        total,
        page,
        page_size,
    })
}

pub fn list_accounts_page(db: &Db, filters: &AccountFilters) -> ApiResult<AccountPage> {
    let plane = db.plane().to_owned();
    list_accounts_page_in_plane(db, filters, &plane)
}

pub fn get_account_in_plane(db: &Db, account_id: &str, plane: &str) -> ApiResult<Option<Account>> {
    db.with(|connection| {
        let account = connection
            .query_row(
                "SELECT * FROM fake_accounts WHERE id = ? AND execution_plane = ?",
                params![account_id, plane],
                Account::from_row,
            )
            .optional()?;
        Ok(account)
    })
}

pub fn get_account(db: &Db, account_id: &str) -> ApiResult<Option<Account>> {
    let plane = db.plane().to_owned();
    get_account_in_plane(db, account_id, &plane)
}

pub(crate) fn normalized_currency(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| entry.to_ascii_uppercase())
}

fn by_rail_identifier(
    connection: &Connection,
    rail_code: &str,
    identifier: &str,
    merchant_id: Option<&str>,
    currency: Option<&str>,
    execution_plane: &str,
) -> ApiResult<Option<Account>> {
    let currency = normalized_currency(currency);
    let query = |scope_merchant: Option<&str>, shared_only: bool| -> ApiResult<Option<Account>> {
        let mut clauses = vec!["execution_plane = ?", "rail_code = ?", "identifier = ?"];
        let mut values: Vec<SqlValue> =
            vec![text(execution_plane), text(rail_code), text(identifier)];
        if shared_only || scope_merchant.is_none() {
            clauses.push("merchant_id IS NULL");
        } else if let Some(merchant_id) = scope_merchant {
            clauses.push("merchant_id = ?");
            values.push(text(merchant_id));
        }
        if let Some(currency) = &currency {
            clauses.push("UPPER(COALESCE(currency, 'LYD')) = ?");
            values.push(text(currency.clone()));
        }
        let sql = format!(
            "SELECT * FROM fake_accounts WHERE {} LIMIT 1",
            clauses.join(" AND ")
        );
        Ok(connection
            .prepare_cached(&sql)?
            .query_row(
                crate::sql_compat::params_from_iter(values),
                Account::from_row,
            )
            .optional()?)
    };
    if let Some(merchant_id) = merchant_id {
        if let Some(account) = query(Some(merchant_id), false)? {
            return Ok(Some(account));
        }
        return query(None, true);
    }
    query(None, false)
}

/// Creates the merchant-owned copies of the shared presets for one plane (idempotent).
pub fn ensure_merchant_presets_in_plane(db: &Db, merchant_id: &str, plane: &str) -> ApiResult<()> {
    if merchant_id.is_empty() || db.is_merchant_seeded(plane, merchant_id) {
        return Ok(());
    }
    ensure_default_accounts_in_plane(db, plane)?;
    let now = now_iso();
    let today = db.business_date();
    db.transaction(|connection| {
        let mut statement = connection.prepare_cached(
            "SELECT * FROM fake_accounts WHERE execution_plane = ? AND merchant_id IS NULL ORDER BY created_at ASC, identifier ASC",
        )?;
        let globals: Vec<Account> = statement
            .query_map(params![plane], Account::from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);
        for account in globals {
            connection.execute(
                "INSERT OR IGNORE INTO fake_accounts (
                    id, rail_code, gateway_code, execution_plane, merchant_id, instrument_type, identifier,
                    holder_name, secret_pin, expiry, currency, available_balance_lyd,
                    reserved_balance_lyd, daily_limit_lyd, daily_spent_lyd, daily_spent_date,
                    status, static_otp, preset_fault, notes, created_at, updated_at
                 ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?, '0.0000', ?, '0.0000', ?, ?, ?, ?, ?, ?, ?)",
                params![
                    uuid_v7(),
                    account.rail_code,
                    account.gateway_code,
                    plane,
                    merchant_id,
                    account.instrument_type,
                    account.identifier,
                    account.holder_name,
                    account.secret_pin,
                    account.expiry.unwrap_or_else(|| "12/28".to_owned()),
                    account.currency,
                    account.available_balance_lyd,
                    account.daily_limit_lyd,
                    today,
                    account.status,
                    account.static_otp,
                    account.preset_fault,
                    account.notes,
                    now,
                    now
                ],
            )?;
        }
        Ok(())
    })?;
    db.mark_merchant_seeded(plane, merchant_id.to_owned());
    Ok(())
}

pub fn ensure_merchant_presets(db: &Db, merchant_id: &str) -> ApiResult<()> {
    let plane = db.plane().to_owned();
    ensure_merchant_presets_in_plane(db, merchant_id, &plane)
}

fn materialize_global_for_merchant(
    connection: &Connection,
    global: &Account,
    merchant_id: &str,
    today: &str,
) -> ApiResult<Account> {
    // The global preset is being materialized for this merchant. If the merchant already owns
    // the same rail+identifier in a different currency, fail closed instead of returning or
    // debiting the wrong-currency copy.
    if let Some(existing) = connection
        .prepare_cached(
            "SELECT * FROM fake_accounts
              WHERE execution_plane = ? AND rail_code = ? AND identifier = ? AND merchant_id = ?",
        )?
        .query_row(
            params![
                global.execution_plane,
                global.rail_code,
                global.identifier,
                merchant_id
            ],
            Account::from_row,
        )
        .optional()?
    {
        if !existing
            .currency
            .trim()
            .eq_ignore_ascii_case(global.currency.trim())
        {
            return Err(ApiError::new(
                409,
                "CURRENCY_MISMATCH",
                format!(
                    "The merchant account identifier '{}' is already {} but the shared preset is {}",
                    global.identifier, existing.currency, global.currency
                ),
            )
            .with_details(json!({
                "identifier": global.identifier,
                "accountCurrency": existing.currency,
                "requestedCurrency": global.currency,
            })));
        }
        return Ok(existing);
    }
    let now = now_iso();
    connection
        .prepare_cached(
            "INSERT OR IGNORE INTO fake_accounts (
                id, rail_code, gateway_code, execution_plane, merchant_id, instrument_type, identifier,
                holder_name, secret_pin, expiry, currency, available_balance_lyd,
                reserved_balance_lyd, daily_limit_lyd, daily_spent_lyd, daily_spent_date,
                status, static_otp, preset_fault, notes, created_at, updated_at
             ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?, '0.0000', ?, '0.0000', ?, ?, ?, ?, ?, ?, ?)",
        )?
        .execute(params![
            uuid_v7(),
            global.rail_code,
            global.gateway_code,
            global.execution_plane,
            merchant_id,
            global.instrument_type,
            global.identifier,
            global.holder_name,
            global.secret_pin,
            global.expiry.clone().unwrap_or_else(|| "12/28".to_owned()),
            global.currency,
            global.available_balance_lyd,
            global.daily_limit_lyd,
            today,
            global.status,
            global.static_otp,
            global.preset_fault,
            global.notes,
            now,
            now
        ])?;
    Ok(connection
        .prepare_cached(
            "SELECT * FROM fake_accounts WHERE execution_plane = ? AND rail_code = ? AND identifier = ? AND merchant_id = ?",
        )?
        .query_row(
            params![global.execution_plane, global.rail_code, global.identifier, merchant_id],
            Account::from_row,
        )
        .optional()?
        .unwrap_or_else(|| global.clone()))
}

fn fast_accounts_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("FAKE_RAILS_FAST_ACCOUNTS")
            .ok()
            .is_some_and(|value| {
                let trimmed = value.trim();
                trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
            })
    })
}

pub struct AutoCreate<'a> {
    pub rail_code: &'a str,
    pub gateway_code: &'a str,
    pub identifier: Option<&'a str>,
    pub merchant_id: Option<&'a str>,
    /// Account currency requested by the transaction. Selection and auto-creation are
    /// currency-isolated; `None` defaults to `LYD` for legacy callers.
    pub currency: Option<&'a str>,
}

pub fn find_or_auto_create_account_conn_in_plane(
    connection: &Connection,
    today: &str,
    execution_plane: &str,
    input: &AutoCreate<'_>,
) -> ApiResult<Account> {
    let merchant_id = input
        .merchant_id
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let currency = normalized_currency(input.currency).unwrap_or_else(|| "LYD".to_owned());
    let clean: String = input
        .identifier
        .unwrap_or_default()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    if !clean.is_empty() {
        if let Some(exact) = by_rail_identifier(
            connection,
            input.rail_code,
            &clean,
            merchant_id,
            Some(&currency),
            execution_plane,
        )? {
            if let Some(merchant_id) = merchant_id {
                if exact.merchant_id.is_none() {
                    return materialize_global_for_merchant(connection, &exact, merchant_id, today);
                }
            }
            return Ok(exact);
        }
        // The schema keeps one account row per rail/identifier/owner. If that identifier exists
        // under a different currency, fail closed instead of debiting the wrong currency or
        // silently reusing an unrelated account of the requested currency.
        let existing_currency = if let Some(merchant_id) = merchant_id {
            connection
                .prepare_cached(
                    "SELECT currency FROM fake_accounts
                      WHERE execution_plane = ? AND rail_code = ? AND identifier = ?
                        AND merchant_id = ? LIMIT 1",
                )?
                .query_row(
                    params![execution_plane, input.rail_code, clean, merchant_id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()?
                .or_else(|| {
                    connection
                        .prepare_cached(
                            "SELECT currency FROM fake_accounts
                              WHERE execution_plane = ? AND rail_code = ? AND identifier = ?
                                AND merchant_id IS NULL LIMIT 1",
                        )
                        .ok()
                        .and_then(|mut stmt| {
                            stmt.query_row(
                                params![execution_plane, input.rail_code, clean],
                                |row| row.get::<_, Option<String>>(0),
                            )
                            .optional()
                            .ok()
                            .flatten()
                        })
                })
        } else {
            connection
                .prepare_cached(
                    "SELECT currency FROM fake_accounts
                      WHERE execution_plane = ? AND rail_code = ? AND identifier = ?
                        AND merchant_id IS NULL LIMIT 1",
                )?
                .query_row(params![execution_plane, input.rail_code, clean], |row| {
                    row.get::<_, Option<String>>(0)
                })
                .optional()?
        };
        if let Some(existing_currency) = existing_currency {
            let existing_currency = normalized_currency(existing_currency.as_deref())
                .unwrap_or_else(|| "LYD".to_owned());
            return Err(ApiError::new(
                409,
                "CURRENCY_MISMATCH",
                format!(
                    "The account identifier '{clean}' belongs to a {existing_currency} account; refusing to use it for a {currency} transaction"
                ),
            )
            .with_details(json!({
                "identifier": clean,
                "accountCurrency": existing_currency,
                "requestedCurrency": currency,
            })));
        }
        let by_gateway = if let Some(merchant_id) = merchant_id {
            connection
                .prepare_cached(
                    "SELECT * FROM fake_accounts
                      WHERE execution_plane = ? AND gateway_code = ? AND identifier = ?
                        AND merchant_id = ? AND UPPER(COALESCE(currency, 'LYD')) = ? LIMIT 1",
                )?
                .query_row(
                    params![
                        execution_plane,
                        input.gateway_code,
                        clean,
                        merchant_id,
                        currency
                    ],
                    Account::from_row,
                )
                .optional()?
        } else {
            connection
                .prepare_cached(
                    "SELECT * FROM fake_accounts
                      WHERE execution_plane = ? AND gateway_code = ? AND identifier = ?
                        AND merchant_id IS NULL AND UPPER(COALESCE(currency, 'LYD')) = ? LIMIT 1",
                )?
                .query_row(
                    params![execution_plane, input.gateway_code, clean, currency],
                    Account::from_row,
                )
                .optional()?
        };
        if let Some(account) = by_gateway {
            return Ok(account);
        }
        if let Some(merchant_id) = merchant_id {
            let shared = connection
                .prepare_cached(
                    "SELECT * FROM fake_accounts
                      WHERE execution_plane = ? AND gateway_code = ? AND identifier = ?
                        AND merchant_id IS NULL AND UPPER(COALESCE(currency, 'LYD')) = ? LIMIT 1",
                )?
                .query_row(
                    params![execution_plane, input.gateway_code, clean, currency],
                    Account::from_row,
                )
                .optional()?;
            if let Some(shared) = shared {
                return materialize_global_for_merchant(connection, &shared, merchant_id, today);
            }
        }

        if fast_accounts_enabled() {
            let reused = if let Some(merchant_id) = merchant_id {
                connection
                    .prepare_cached(
                        "SELECT * FROM fake_accounts
                         WHERE execution_plane = ? AND rail_code = ? AND status = 'ACTIVE' AND merchant_id = ?
                           AND UPPER(COALESCE(currency, 'LYD')) = ?
                         ORDER BY created_at ASC, identifier ASC LIMIT 1",
                    )?
                    .query_row(
                        params![execution_plane, input.rail_code, merchant_id, currency],
                        Account::from_row,
                    )
                    .optional()?
            } else {
                connection
                    .prepare_cached(
                        "SELECT * FROM fake_accounts
                         WHERE execution_plane = ? AND rail_code = ? AND status = 'ACTIVE'
                           AND merchant_id IS NULL AND UPPER(COALESCE(currency, 'LYD')) = ?
                         ORDER BY created_at ASC, identifier ASC LIMIT 1",
                    )?
                    .query_row(
                        params![execution_plane, input.rail_code, currency],
                        Account::from_row,
                    )
                    .optional()?
            };
            if let Some(account) = reused {
                return Ok(account);
            }
        }

        let now = now_iso();
        let id = uuid_v7();
        let rail = resolve_rail(input.rail_code);
        let spec = rail.map(|rail| instrument_for_rail(rail, rail_index(rail), rail.gateway_code));
        connection
            .prepare_cached(
                "INSERT OR IGNORE INTO fake_accounts (
                    id, rail_code, gateway_code, execution_plane, merchant_id, instrument_type, identifier,
                    holder_name, secret_pin, expiry, currency, available_balance_lyd,
                    reserved_balance_lyd, daily_limit_lyd, daily_spent_lyd, daily_spent_date,
                    status, static_otp, preset_fault, notes, created_at, updated_at
                 ) VALUES (?,?,?,?,?,?,?,?,?, '12/28', ?, '2500.0000', '0.0000', '5000.0000', '0.0000', ?, 'ACTIVE', NULL, NULL, 'Auto-created on checkout', ?, ?)",
            )?
            .execute(params![
                id,
                input.rail_code,
                input.gateway_code,
                execution_plane,
                merchant_id,
                spec.as_ref().map_or("MOBILE_WALLET", |s| s.instrument_type),
                clean,
                format!("Ad-hoc Test Account ({clean})"),
                spec.as_ref().map_or("1234", |s| s.pin),
                currency,
                today,
                now,
                now
            ])?;
        if let Some(created) = get_account_in(connection, &id)? {
            return Ok(created);
        }
        return by_rail_identifier(
            connection,
            input.rail_code,
            &clean,
            merchant_id,
            Some(&currency),
            execution_plane,
        )?
        .ok_or_else(|| ApiError::new(500, "FAKE_ACCOUNT_CREATE_FAILED", "account not created"));
    }

    let fallback = if let Some(merchant_id) = merchant_id {
        connection
            .prepare_cached(
                "SELECT * FROM fake_accounts
                 WHERE execution_plane = ? AND (rail_code = ? OR gateway_code = ?) AND status = 'ACTIVE'
                   AND merchant_id = ? AND UPPER(COALESCE(currency, 'LYD')) = ?
                 ORDER BY created_at ASC, identifier ASC LIMIT 1",
            )?
            .query_row(
                params![
                    execution_plane,
                    input.rail_code,
                    input.gateway_code,
                    merchant_id,
                    currency
                ],
                Account::from_row,
            )
            .optional()?
    } else {
        connection
            .prepare_cached(
                "SELECT * FROM fake_accounts
                 WHERE execution_plane = ? AND (rail_code = ? OR gateway_code = ?) AND status = 'ACTIVE'
                   AND merchant_id IS NULL AND UPPER(COALESCE(currency, 'LYD')) = ?
                 ORDER BY created_at ASC, identifier ASC LIMIT 1",
            )?
            .query_row(
                params![
                    execution_plane,
                    input.rail_code,
                    input.gateway_code,
                    currency
                ],
                Account::from_row,
            )
            .optional()?
    };
    fallback.ok_or_else(|| {
        ApiError::new(
            409,
            "FAKE_ACCOUNT_NOT_FOUND",
            format!("No fake account available for rail={}", input.rail_code),
        )
    })
}

pub fn find_or_auto_create_account_conn(
    connection: &Connection,
    today: &str,
    input: &AutoCreate<'_>,
) -> ApiResult<Account> {
    find_or_auto_create_account_conn_in_plane(connection, today, "SANDBOX", input)
}

pub fn find_or_auto_create_account(db: &Db, input: &AutoCreate<'_>) -> ApiResult<Account> {
    let plane = db.plane().to_owned();
    let merchant_id = input
        .merchant_id
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(merchant_id) = merchant_id {
        ensure_merchant_presets_in_plane(db, merchant_id, &plane)?;
    }
    let today = db.business_date();
    db.transaction(|connection| {
        find_or_auto_create_account_conn_in_plane(connection, &today, &plane, input)
    })
}

fn rail_index(rail: &RailDescriptor) -> usize {
    RAIL_DESCRIPTORS
        .iter()
        .position(|candidate| candidate.rail_code == rail.rail_code)
        .unwrap_or(0)
}

pub(crate) fn adhoc_instrument_spec(rail_code: &str) -> (&'static str, &'static str) {
    let Some(rail) = resolve_rail(rail_code) else {
        return ("MOBILE_WALLET", "1234");
    };
    let spec = instrument_for_rail(rail, rail_index(rail), rail.gateway_code);
    (spec.instrument_type, spec.pin)
}

pub fn list_all_accounts(db: &Db) -> ApiResult<Vec<Account>> {
    db.with(|connection| {
        let mut statement = connection.prepare_cached(
            "SELECT * FROM fake_accounts ORDER BY created_at ASC, identifier ASC",
        )?;
        let rows = statement.query_map([], Account::from_row)?;
        let mut accounts = Vec::new();
        for row in rows {
            accounts.push(row?);
        }
        Ok(accounts)
    })
}

fn get_account_in_plane_conn(
    connection: &Connection,
    id: &str,
    plane: &str,
) -> ApiResult<Option<Account>> {
    Ok(connection
        .query_row(
            "SELECT * FROM fake_accounts WHERE id = ? AND execution_plane = ?",
            params![id, plane],
            Account::from_row,
        )
        .optional()?)
}

fn get_account_in(connection: &Connection, id: &str) -> ApiResult<Option<Account>> {
    Ok(connection
        .prepare_cached("SELECT * FROM fake_accounts WHERE id = ?")?
        .query_row(params![id], Account::from_row)
        .optional()?)
}

fn get_account_in_locked(connection: &Connection, id: &str) -> ApiResult<Option<Account>> {
    let sql = if connection.is_postgres() {
        "SELECT * FROM fake_accounts WHERE id = ? FOR UPDATE"
    } else {
        "SELECT * FROM fake_accounts WHERE id = ?"
    };
    Ok(connection
        .prepare_cached(sql)?
        .query_row(params![id], Account::from_row)
        .optional()?)
}

fn roll_daily_spent(connection: &Connection, account: &Account, today: &str) -> ApiResult<Account> {
    if account.daily_spent_date.as_deref() == Some(today) {
        return Ok(account.clone());
    }
    let now = now_iso();
    connection
        .prepare_cached(
            "UPDATE fake_accounts SET daily_spent_lyd = '0.0000', daily_spent_date = ?, updated_at = ? WHERE id = ?",
        )?
        .execute(params![today, now, account.id])?;
    let mut rolled = account.clone();
    rolled.daily_spent_lyd = "0.0000".to_owned();
    rolled.daily_spent_date = Some(today.to_owned());
    rolled.updated_at = now;
    Ok(rolled)
}

#[derive(Debug, Clone)]
pub struct HoldResult {
    pub allowed: bool,
    pub decline_code: Option<&'static str>,
    pub decline_message: Option<String>,
    pub account: Account,
}

pub(crate) fn decline_for_status(account: &Account) -> Option<HoldResult> {
    if account.status == "ACTIVE" {
        return None;
    }
    let code = match account.status.as_str() {
        "FROZEN" => "ACCOUNT_FROZEN",
        "EXPIRED" => "ACCOUNT_EXPIRED",
        _ => "ACCOUNT_BLOCKED",
    };
    Some(HoldResult {
        allowed: false,
        decline_code: Some(code),
        decline_message: Some(format!(
            "Account {} is {}",
            account.identifier, account.status
        )),
        account: account.clone(),
    })
}

#[allow(clippy::too_many_arguments)]
fn insert_movement(
    connection: &Connection,
    account_id: &str,
    execution_plane: &str,
    currency: &str,
    transaction_id: Option<&str>,
    direction: &str,
    amount_lyd: &str,
    before: &str,
    after: &str,
    reason: &str,
    actor: &str,
) -> ApiResult<()> {
    connection
        .prepare_cached(
            "INSERT INTO fake_account_movements (
                id, account_id, transaction_id, execution_plane, direction, amount_lyd, currency,
                available_before_lyd, available_after_lyd, reason, actor, created_at
             ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
        )?
        .execute(params![
            uuid_v7(),
            account_id,
            transaction_id,
            execution_plane,
            direction,
            amount_lyd,
            currency,
            before,
            after,
            reason,
            actor,
            now_iso()
        ])?;
    Ok(())
}

pub struct Reserve<'a> {
    pub rail_code: &'a str,
    pub gateway_code: &'a str,
    pub identifier: Option<&'a str>,
    pub transaction_id: &'a str,
    pub amount_lyd: &'a str,
    pub merchant_id: Option<&'a str>,
    /// Currency requested by the transaction; selection and auto-creation stay currency-isolated.
    pub currency: Option<&'a str>,
    /// Execution plane requested by the transaction; in-memory selection stays plane-isolated.
    pub execution_plane: Option<&'a str>,
}

/// INITIATE: validates status/balance/daily limit and atomically moves the amount from available
/// to reserved on an explicit connection (used inside a caller-owned transaction).
pub fn reserve_account_funds_conn(
    connection: &Connection,
    today: &str,
    input: &Reserve<'_>,
) -> ApiResult<HoldResult> {
    let transaction_scope: Option<(String, Option<String>)> = connection
        .query_row(
            "SELECT execution_plane, currency FROM fake_transactions WHERE id = ?",
            params![input.transaction_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (execution_plane, tx_currency) = transaction_scope.unwrap_or_else(|| {
        (
            input
                .execution_plane
                .map(str::to_owned)
                .unwrap_or_else(|| "SANDBOX".to_owned()),
            None,
        )
    });
    let currency = tx_currency.or_else(|| input.currency.map(str::to_owned));
    let account = find_or_auto_create_account_conn_in_plane(
        connection,
        today,
        &execution_plane,
        &AutoCreate {
            rail_code: input.rail_code,
            gateway_code: input.gateway_code,
            identifier: input.identifier,
            merchant_id: input.merchant_id,
            currency: currency.as_deref(),
        },
    )?;
    let account = if connection.is_postgres() {
        get_account_in_locked(connection, &account.id)?.unwrap_or(account)
    } else {
        account
    };
    let account = roll_daily_spent(connection, &account, today)?;
    let mut refreshed = account.clone();
    if let Some(decline) = decline_for_status(&account) {
        return Ok(decline);
    }
    let requested = micros(input.amount_lyd);
    if requested <= 0 {
        return Err(ApiError::new(
            400,
            "AMOUNT_INVALID",
            "Reserve amount must be greater than zero",
        ));
    }
    let available = micros(&account.available_balance_lyd);
    let reserved = micros(&account.reserved_balance_lyd);
    let remaining_daily = micros(&account.daily_limit_lyd) - micros(&account.daily_spent_lyd);
    let existing: Option<(String, String, String)> = connection
        .prepare_cached(
            "SELECT id, state, amount_lyd FROM fake_account_holds WHERE transaction_id = ?",
        )?
        .query_row(params![input.transaction_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?;
    if existing.is_none() {
        if available < requested {
            return Ok(HoldResult {
                allowed: false,
                decline_code: Some("INSUFFICIENT_FUNDS"),
                decline_message: Some(format!(
                    "Account {} available balance ({} LYD) is less than requested ({} LYD)",
                    account.identifier, account.available_balance_lyd, input.amount_lyd
                )),
                account: account.clone(),
            });
        }
        if requested > remaining_daily {
            return Ok(HoldResult {
                allowed: false,
                decline_code: Some("LIMIT_EXCEEDED"),
                decline_message: Some(format!(
                    "Account {} daily limit exceeded (limit {} LYD, spent {} LYD)",
                    account.identifier, account.daily_limit_lyd, account.daily_spent_lyd
                )),
                account: account.clone(),
            });
        }
        let now = now_iso();
        let next_available = lyd(available - requested);
        let next_reserved = lyd(reserved + requested);
        connection
            .prepare_cached(
                "UPDATE fake_accounts SET available_balance_lyd = ?, reserved_balance_lyd = ?, updated_at = ? WHERE id = ?",
            )?
            .execute(params![next_available, next_reserved, now, account.id])?;
        let expires_at = (chrono::Utc::now() + chrono::Duration::minutes(15))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        connection
            .prepare_cached(
                "INSERT INTO fake_account_holds (id, account_id, transaction_id, execution_plane, amount_lyd, currency, state, expires_at, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, 'HELD', ?, ?, ?)",
            )?
            .execute(params![
                uuid_v7(),
                account.id,
                input.transaction_id,
                execution_plane,
                lyd(requested),
                account.currency,
                expires_at,
                now,
                now
            ])?;
        insert_movement(
            connection,
            &account.id,
            &execution_plane,
            &account.currency,
            Some(input.transaction_id),
            "HOLD",
            &lyd(requested),
            &account.available_balance_lyd,
            &next_available,
            "Payment initiated hold",
            "switch",
        )?;
        refreshed.available_balance_lyd = next_available;
        refreshed.reserved_balance_lyd = next_reserved;
        refreshed.updated_at = now;
    }
    connection
        .prepare_cached(
            "UPDATE fake_transactions SET account_id = ?, held_amount_lyd = ?, updated_at = ? WHERE id = ? AND execution_plane = ?",
        )?
        .execute(params![account.id, lyd(requested), now_iso(), input.transaction_id, execution_plane])?;
    Ok(HoldResult {
        allowed: true,
        decline_code: None,
        decline_message: None,
        account: refreshed,
    })
}

/// INITIATE: validates status/balance/daily limit and atomically moves the amount from available
/// to reserved. Repeating the call for the same transaction is idempotent.
pub fn reserve_account_funds(db: &Db, input: &Reserve<'_>) -> ApiResult<HoldResult> {
    if let Some(merchant_id) = input
        .merchant_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        ensure_merchant_presets(db, merchant_id)?;
    }
    let today = db.business_date();
    db.transaction(|connection| reserve_account_funds_conn(connection, &today, input))
}

#[allow(clippy::too_many_arguments)]
fn add_clearing_entry(
    connection: &Connection,
    transaction_id: &str,
    execution_plane: &str,
    gateway_code: &str,
    rail_code: &str,
    account_id: Option<&str>,
    our_reference: Option<&str>,
    provider_reference: Option<&str>,
    currency: &str,
    status: &str,
    entry_type: &str,
    amount_lyd: &str,
    gateway_fee_lyd: &str,
) -> ApiResult<()> {
    connection
        .prepare_cached(
            "INSERT INTO fake_clearing_entries (
                id, transaction_id, gateway_code, rail_code, execution_plane, account_id,
                our_reference, provider_reference, currency, status, entry_type,
                amount_lyd, gateway_fee_lyd, settled_at, created_at
             ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,NULL,?)",
        )?
        .execute(params![
            uuid_v7(),
            transaction_id,
            gateway_code,
            rail_code,
            execution_plane,
            account_id,
            our_reference,
            provider_reference,
            currency,
            status,
            entry_type,
            amount_lyd,
            gateway_fee_lyd,
            now_iso()
        ])?;
    let delta = if entry_type == "REFUND" {
        -micros(amount_lyd)
    } else {
        micros(amount_lyd)
    };
    let fee = if entry_type == "CAPTURE" {
        micros(gateway_fee_lyd)
    } else {
        0
    };
    if connection.is_postgres() {
        // PostgreSQL NUMERIC columns support atomic arithmetic, so concurrent writer
        // connections can update the clearing pool without a read-modify-write race. The
        // upsert is a derived aggregate update; queue it for the end of the transaction
        // (immediately before COMMIT) so the single pool row is not locked while the rest of
        // the transaction (webhooks, step events) finishes, while still committing atomically
        // in the same WAL flush and rolling back with the transaction.
        connection.defer_until_commit_ordered(
            "INSERT INTO fake_merchant_clearing_pools (
                id, gateway_code, rail_code, execution_plane, currency, pending_settlement_lyd,
                settled_lyd, accumulated_gateway_fee_lyd, tx_count, updated_at
             ) VALUES (?,?,?,?,?, ?, '0.0000', ?, ?, ?)
             ON CONFLICT (gateway_code, rail_code, execution_plane, currency)
             DO UPDATE SET
                pending_settlement_lyd = fake_merchant_clearing_pools.pending_settlement_lyd + excluded.pending_settlement_lyd,
                accumulated_gateway_fee_lyd = fake_merchant_clearing_pools.accumulated_gateway_fee_lyd + excluded.accumulated_gateway_fee_lyd,
                tx_count = fake_merchant_clearing_pools.tx_count + excluded.tx_count,
                updated_at = excluded.updated_at",
            params![
                uuid_v7(),
                gateway_code,
                rail_code,
                execution_plane,
                currency,
                lyd(delta),
                lyd(fee),
                i64::from(entry_type == "CAPTURE"),
                now_iso()
            ],
            format!(
                "fake_merchant_clearing_pools\0{gateway_code}\0{rail_code}\0{execution_plane}\0{currency}"
            ),
        )?;
        return Ok(());
    }
    connection
        .prepare_cached(
            "INSERT OR IGNORE INTO fake_merchant_clearing_pools (
                id, gateway_code, rail_code, execution_plane, currency, pending_settlement_lyd,
                settled_lyd, accumulated_gateway_fee_lyd, tx_count, updated_at
             ) VALUES (?,?,?,?,?,'0.0000','0.0000','0.0000',0,?)",
        )?
        .execute(params![
            uuid_v7(),
            gateway_code,
            rail_code,
            execution_plane,
            currency,
            now_iso()
        ])?;
    let (pending, accumulated): (String, String) = connection
        .prepare_cached(
            "SELECT pending_settlement_lyd, accumulated_gateway_fee_lyd
             FROM fake_merchant_clearing_pools
             WHERE gateway_code = ? AND rail_code = ? AND execution_plane = ? AND currency = ?",
        )?
        .query_row(
            params![gateway_code, rail_code, execution_plane, currency],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
    connection
        .prepare_cached(
            "UPDATE fake_merchant_clearing_pools
                SET pending_settlement_lyd = ?, accumulated_gateway_fee_lyd = ?,
                    tx_count = tx_count + ?, updated_at = ?
              WHERE gateway_code = ? AND rail_code = ? AND execution_plane = ? AND currency = ?",
        )?
        .execute(params![
            lyd(micros(&pending) + delta),
            lyd(micros(&accumulated) + fee),
            i64::from(entry_type == "CAPTURE"),
            now_iso(),
            gateway_code,
            rail_code,
            execution_plane,
            currency
        ])?;
    Ok(())
}

/// SUBMIT / hosted APPROVE on an explicit connection (used inside a caller-owned transaction).
pub fn capture_hold_conn(
    connection: &Connection,
    today: &str,
    transaction_id: &str,
    settled_override: Option<&str>,
) -> ApiResult<Option<Account>> {
    // One joined read loads the hold, account and transaction fields (3 statements -> 1).
    // PostgreSQL locks the hold and account rows; SQLite is serialized by its single writer.
    let hold_sql = if connection.is_postgres() {
        "SELECT a.*,
                h.id AS hold_id, h.state AS hold_state, h.amount_lyd AS hold_amount_lyd,
                h.expires_at AS hold_expires_at,
                t.gateway_code AS tx_gateway_code, t.rail_code AS tx_rail_code,
                t.our_reference AS tx_our_reference,
                t.provider_reference AS tx_provider_reference,
                t.currency AS tx_currency, t.gateway_fee_lyd AS tx_gateway_fee_lyd
         FROM fake_account_holds h
         JOIN fake_accounts a ON a.id = h.account_id
         LEFT JOIN fake_transactions t ON t.id = h.transaction_id
         WHERE h.transaction_id = ?
           AND h.execution_plane = a.execution_plane
           AND (t.id IS NULL OR t.execution_plane = h.execution_plane)
         FOR UPDATE OF h, a"
    } else {
        "SELECT a.*,
                h.id AS hold_id, h.state AS hold_state, h.amount_lyd AS hold_amount_lyd,
                h.expires_at AS hold_expires_at,
                t.gateway_code AS tx_gateway_code, t.rail_code AS tx_rail_code,
                t.our_reference AS tx_our_reference,
                t.provider_reference AS tx_provider_reference,
                t.currency AS tx_currency, t.gateway_fee_lyd AS tx_gateway_fee_lyd
         FROM fake_account_holds h
         JOIN fake_accounts a ON a.id = h.account_id
         LEFT JOIN fake_transactions t ON t.id = h.transaction_id
         WHERE h.transaction_id = ?
           AND h.execution_plane = a.execution_plane
           AND (t.id IS NULL OR t.execution_plane = h.execution_plane)"
    };
    let hold_row = connection
        .prepare_cached(hold_sql)?
        .query_row(params![transaction_id], |row| {
            Ok((
                Account::from_row(row)?,
                row.get::<_, String>("hold_id")?,
                row.get::<_, String>("hold_state")?,
                row.get::<_, String>("hold_amount_lyd")?,
                row.get::<_, Option<String>>("hold_expires_at")?,
                row.get::<_, Option<String>>("tx_gateway_code")?,
                row.get::<_, Option<String>>("tx_rail_code")?,
                row.get::<_, Option<String>>("tx_our_reference")?,
                row.get::<_, Option<String>>("tx_provider_reference")?,
                row.get::<_, Option<String>>("tx_currency")?,
                row.get::<_, Option<String>>("tx_gateway_fee_lyd")?,
            ))
        })
        .optional()?;
    let Some((
        found,
        hold_id,
        hold_state,
        hold_amount,
        hold_expires_at,
        tx_gateway_code,
        tx_rail_code,
        tx_our_reference,
        tx_provider_reference,
        tx_currency,
        tx_gateway_fee_lyd,
    )) = hold_row
    else {
        return Err(ApiError::new(
            409,
            "CAPTURE_HOLD_NOT_ACTIVE",
            "Capture requires an active held test-customer account hold",
        ));
    };
    let account_id = found.id.clone();
    if hold_state == "CAPTURED" {
        return get_account_in(connection, &account_id);
    }
    if hold_state == "HELD"
        && hold_expires_at
            .as_deref()
            .is_some_and(|expires| expires <= now_iso().as_str())
    {
        return Err(ApiError::new(
            409,
            "CAPTURE_HOLD_NOT_ACTIVE",
            "The account hold has expired and cannot be captured",
        ));
    }
    if hold_state != "HELD" {
        return Err(ApiError::new(
            409,
            "CAPTURE_HOLD_NOT_ACTIVE",
            format!("Only HELD holds can be captured (hold is {hold_state})"),
        ));
    }
    let account = roll_daily_spent(connection, &found, today)?;
    let transaction = match (
        tx_gateway_code,
        tx_rail_code,
        tx_our_reference,
        tx_provider_reference,
        tx_currency,
        tx_gateway_fee_lyd,
    ) {
        (
            Some(gateway_code),
            Some(rail_code),
            Some(our_reference),
            Some(provider_reference),
            Some(currency),
            Some(fee),
        ) => Some((
            gateway_code,
            rail_code,
            our_reference,
            provider_reference,
            currency,
            fee,
        )),
        _ => None,
    };
    let held_micros = micros(&hold_amount);
    let captured = settled_override.map_or(held_micros, micros);
    let reserved = micros(&account.reserved_balance_lyd);
    let available = micros(&account.available_balance_lyd);
    let extra = captured - held_micros;
    if extra > available {
        return Err(ApiError::new(
            409,
            "CAPTURE_EXCEEDS_AVAILABLE",
            "The captured amount exceeds the available test balance",
        ));
    }
    let next_available = if extra >= 0 {
        available - extra
    } else {
        available + (-extra)
    };
    let next_reserved = if reserved >= held_micros {
        reserved - held_micros
    } else {
        0
    };
    let next_spent = micros(&account.daily_spent_lyd) + captured;
    let now = now_iso();
    let mut refreshed = account.clone();
    refreshed.available_balance_lyd = lyd(next_available);
    refreshed.reserved_balance_lyd = lyd(next_reserved);
    refreshed.daily_spent_lyd = lyd(next_spent);
    refreshed.daily_spent_date = Some(today.to_owned());
    refreshed.updated_at = now.clone();
    connection
        .prepare_cached(
            "UPDATE fake_accounts
                SET available_balance_lyd = ?, reserved_balance_lyd = ?, daily_spent_lyd = ?, daily_spent_date = ?, updated_at = ?
              WHERE id = ?",
        )?
        .execute(params![
            lyd(next_available),
            lyd(next_reserved),
            lyd(next_spent),
            today,
            now,
            account.id
        ])?;
    connection
        .prepare_cached(
            "UPDATE fake_account_holds SET state = 'CAPTURED', updated_at = ? WHERE id = ?",
        )?
        .execute(params![now, hold_id])?;
    insert_movement(
        connection,
        &account.id,
        &account.execution_plane,
        &account.currency,
        Some(transaction_id),
        "CAPTURE",
        &lyd(captured),
        &account.available_balance_lyd,
        &lyd(next_available),
        "Payment confirmed & settled",
        "switch",
    )?;
    if let Some((gateway_code, rail_code, our_reference, provider_reference, currency, fee)) =
        transaction
    {
        add_clearing_entry(
            connection,
            transaction_id,
            &account.execution_plane,
            &gateway_code,
            &rail_code,
            Some(&account.id),
            Some(&our_reference),
            Some(&provider_reference),
            &currency,
            "PAID",
            "CAPTURE",
            &lyd(captured),
            &fee,
        )?;
    }
    Ok(Some(refreshed))
}

/// SUBMIT / hosted APPROVE: captures the held amount and credits the clearing pool.
pub fn capture_hold(
    db: &Db,
    transaction_id: &str,
    settled_override: Option<&str>,
) -> ApiResult<Option<Account>> {
    let today = db.business_date();
    db.transaction(|connection| {
        capture_hold_conn(connection, &today, transaction_id, settled_override)
    })
}

/// CANCEL / DECLINE / expiry on an explicit connection (used inside a caller-owned transaction).
pub fn release_hold_conn(
    connection: &Connection,
    transaction_id: &str,
    reason: &str,
) -> ApiResult<Option<Account>> {
    let hold_sql = if connection.is_postgres() {
        "SELECT id, account_id, state, amount_lyd, execution_plane FROM fake_account_holds WHERE transaction_id = ? FOR UPDATE"
    } else {
        "SELECT id, account_id, state, amount_lyd, execution_plane FROM fake_account_holds WHERE transaction_id = ?"
    };
    let hold: Option<(String, String, String, String, String)> = connection
        .prepare_cached(hold_sql)?
        .query_row(params![transaction_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .optional()?;
    let Some((hold_id, account_id, hold_state, amount, hold_plane)) = hold else {
        return Ok(None);
    };
    let Some(account) = get_account_in_locked(connection, &account_id)? else {
        return Ok(None);
    };
    if account.execution_plane != hold_plane {
        return Err(ApiError::new(
            409,
            "PLANE_FENCE_VIOLATION",
            "The account hold and account belong to different execution planes",
        ));
    }
    if hold_state != "HELD" {
        if hold_state == "CAPTURED" {
            return Err(ApiError::new(
                409,
                "HOLD_ALREADY_CAPTURED",
                "The account hold was already captured and cannot be released",
            ));
        }
        if hold_state == "RELEASED" || hold_state == "EXPIRED" {
            return Ok(Some(account));
        }
        return Err(ApiError::new(
            409,
            "HOLD_STATE_INVALID",
            format!("The account hold is in state {hold_state} and cannot be released"),
        ));
    }
    let held = micros(&amount);
    let available = micros(&account.available_balance_lyd);
    let reserved = micros(&account.reserved_balance_lyd);
    let next_available = available + held;
    let next_reserved = if reserved >= held { reserved - held } else { 0 };
    let now = now_iso();
    let mut refreshed = account.clone();
    refreshed.available_balance_lyd = lyd(next_available);
    refreshed.reserved_balance_lyd = lyd(next_reserved);
    refreshed.updated_at = now.clone();
    connection
        .prepare_cached(
            "UPDATE fake_accounts SET available_balance_lyd = ?, reserved_balance_lyd = ?, updated_at = ? WHERE id = ?",
        )?
        .execute(params![lyd(next_available), lyd(next_reserved), now, account.id])?;
    connection
        .prepare_cached(
            "UPDATE fake_account_holds SET state = 'RELEASED', updated_at = ? WHERE id = ? AND state = 'HELD'",
        )?
        .execute(params![now, hold_id])?;
    insert_movement(
        connection,
        &account.id,
        &account.execution_plane,
        &account.currency,
        Some(transaction_id),
        "RELEASE",
        &amount,
        &account.available_balance_lyd,
        &lyd(next_available),
        reason,
        "switch",
    )?;
    Ok(Some(refreshed))
}

/// CANCEL / DECLINE / expiry: returns the held amount to the available balance.
pub fn release_hold(db: &Db, transaction_id: &str, reason: &str) -> ApiResult<Option<Account>> {
    db.transaction(|connection| release_hold_conn(connection, transaction_id, reason))
}

/// REFUND on an explicit connection (used inside a caller-owned transaction).
pub fn refund_transaction_conn(
    connection: &Connection,
    transaction_id: &str,
    amount_lyd: Option<&str>,
    reason: &str,
) -> ApiResult<Option<Account>> {
    let transaction_sql = if connection.is_postgres() {
        "SELECT account_id, gateway_code, rail_code, our_reference, provider_reference, currency,
                execution_plane
         FROM fake_transactions WHERE id = ? FOR UPDATE"
    } else {
        "SELECT account_id, gateway_code, rail_code, our_reference, provider_reference, currency,
                execution_plane
         FROM fake_transactions WHERE id = ?"
    };
    let transaction = connection
        .query_row(transaction_sql, params![transaction_id], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })
        .optional()?;
    let Some((
        account_id,
        gateway_code,
        rail_code,
        our_reference,
        provider_reference,
        currency,
        transaction_plane,
    )) = transaction
    else {
        return Ok(None);
    };
    let Some(account_id) = account_id else {
        return Err(ApiError::new(
            409,
            "REFUND_ACCOUNT_REQUIRED",
            "A refundable transaction must be bound to a test-customer account",
        ));
    };
    let Some(account) = get_account_in_locked(connection, &account_id)? else {
        return Err(ApiError::new(
            409,
            "REFUND_ACCOUNT_REQUIRED",
            "The test-customer account for this transaction no longer exists",
        ));
    };
    if account.execution_plane != transaction_plane {
        return Err(ApiError::new(
            409,
            "PLANE_FENCE_VIOLATION",
            "The refund transaction and account belong to different execution planes",
        ));
    }
    if !account
        .currency
        .trim()
        .eq_ignore_ascii_case(currency.trim())
    {
        return Err(ApiError::new(
            409,
            "CURRENCY_MISMATCH",
            format!(
                "The refund account currency {} does not match the transaction currency {}",
                account.currency, currency
            ),
        ));
    }
    let mut captured = 0i64;
    let mut refunded = 0i64;
    {
        let mut statement = connection.prepare_cached(
            "SELECT entry_type, amount_lyd FROM fake_clearing_entries WHERE transaction_id = ?",
        )?;
        let rows = statement.query_map(params![transaction_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (entry_type, amount) = row?;
            match entry_type.as_str() {
                "CAPTURE" => captured += micros(&amount),
                "REFUND" => refunded += micros(&amount),
                _ => {}
            }
        }
    }
    let requested = amount_lyd.map_or(captured - refunded, micros);
    if requested <= 0 {
        return Err(ApiError::new(
            409,
            "REFUND_EXCEEDS_CAPTURED_AMOUNT",
            "The transaction has nothing left to refund",
        ));
    }
    if refunded + requested > captured {
        return Err(ApiError::new(
            409,
            "REFUND_EXCEEDS_CAPTURED_AMOUNT",
            format!(
                "Refund {} LYD would exceed the captured amount {} LYD",
                lyd(requested),
                lyd(captured)
            ),
        ));
    }
    let next_available = micros(&account.available_balance_lyd) + requested;
    let now = now_iso();
    let mut refreshed = account.clone();
    refreshed.available_balance_lyd = lyd(next_available);
    refreshed.updated_at = now.clone();
    connection.execute(
        "UPDATE fake_accounts SET available_balance_lyd = ?, updated_at = ? WHERE id = ?",
        params![lyd(next_available), now, account.id],
    )?;
    insert_movement(
        connection,
        &account.id,
        &account.execution_plane,
        &account.currency,
        Some(transaction_id),
        "REFUND_CREDIT",
        &lyd(requested),
        &account.available_balance_lyd,
        &lyd(next_available),
        reason,
        "switch",
    )?;
    add_clearing_entry(
        connection,
        transaction_id,
        &account.execution_plane,
        &gateway_code,
        &rail_code,
        Some(&account.id),
        Some(&our_reference),
        Some(&provider_reference),
        &currency,
        "REFUNDED",
        "REFUND",
        &lyd(requested),
        "0.0000",
    )?;
    Ok(Some(refreshed))
}

/// REFUND: credits the customer back; can never exceed the captured amount.
pub fn refund_transaction(
    db: &Db,
    transaction_id: &str,
    amount_lyd: Option<&str>,
    reason: &str,
) -> ApiResult<Option<Account>> {
    db.transaction(|connection| {
        refund_transaction_conn(connection, transaction_id, amount_lyd, reason)
    })
}

pub struct AdjustAccount<'a> {
    pub account_id: &'a str,
    pub available_balance_lyd: Option<&'a str>,
    pub delta_lyd: Option<&'a str>,
    pub daily_limit_lyd: Option<&'a str>,
    pub daily_spent_lyd: Option<&'a str>,
    pub status: Option<&'a str>,
    pub static_otp: Option<Option<&'a str>>,
    pub preset_fault: Option<Option<&'a str>>,
    pub actor: Option<&'a str>,
    pub reason: Option<&'a str>,
}

pub fn adjust_account_in_plane(
    db: &Db,
    input: &AdjustAccount<'_>,
    plane: &str,
) -> ApiResult<Account> {
    let today = db.business_date();
    db.transaction(|connection| {
        let found = (if connection.is_postgres() {
            connection
                .prepare_cached(
                    "SELECT * FROM fake_accounts WHERE id = ? AND execution_plane = ? FOR UPDATE",
                )?
                .query_row(params![input.account_id, plane], Account::from_row)
                .optional()?
        } else {
            get_account_in_plane_conn(connection, input.account_id, plane)?
        })
        .ok_or_else(|| {
            ApiError::new(
                404,
                "FAKE_ACCOUNT_NOT_FOUND",
                format!("Fake account {} not found", input.account_id),
            )
        })?;
        let account = roll_daily_spent(connection, &found, &today)?;
        let next_available = if let Some(value) = input.available_balance_lyd {
            micros(value)
        } else if let Some(delta) = input.delta_lyd {
            micros(&account.available_balance_lyd) + micros(delta)
        } else {
            micros(&account.available_balance_lyd)
        };
        let next_limit = input
            .daily_limit_lyd
            .map_or_else(|| micros(&account.daily_limit_lyd), micros);
        let next_spent = input
            .daily_spent_lyd
            .map_or_else(|| micros(&account.daily_spent_lyd), micros);
        if next_available < 0 {
            return Err(ApiError::new(
                409,
                "NEGATIVE_ACCOUNT_BALANCE",
                "The test account balance cannot be negative",
            ));
        }
        if next_limit < 0 || next_spent < 0 {
            return Err(ApiError::new(
                409,
                "NEGATIVE_DAILY_LIMIT",
                "The daily limit and spent amount cannot be negative",
            ));
        }
        let next_status = input.status.unwrap_or(&account.status);
        let next_otp = match input.static_otp {
            Some(value) => value.map(str::to_owned),
            None => account.static_otp.clone(),
        };
        let next_fault = match input.preset_fault {
            Some(value) => value.map(str::to_owned),
            None => account.preset_fault.clone(),
        };
        let now = now_iso();
        connection.execute(
            "UPDATE fake_accounts
                SET available_balance_lyd = ?, daily_limit_lyd = ?, daily_spent_lyd = ?, daily_spent_date = ?,
                    status = ?, static_otp = ?, preset_fault = ?, updated_at = ?
              WHERE id = ? AND execution_plane = ?",
            params![
                lyd(next_available),
                lyd(next_limit),
                lyd(next_spent),
                today,
                next_status,
                next_otp,
                next_fault,
                now,
                account.id,
                plane
            ],
        )?;
        if next_available != micros(&account.available_balance_lyd) {
            let difference = next_available - micros(&account.available_balance_lyd);
            insert_movement(
                connection,
                &account.id,
                &account.execution_plane,
                &account.currency,
                None,
                "BALANCE_ADJUSTMENT",
                &lyd(difference.abs()),
                &account.available_balance_lyd,
                &lyd(next_available),
                input.reason.unwrap_or("Manual sandbox balance adjustment"),
                input.actor.unwrap_or("sandbox-user"),
            )?;
        }
        get_account_in(connection, &account.id)?
            .ok_or_else(|| ApiError::new(500, "FAKE_ACCOUNT_NOT_FOUND", "account vanished"))
    })
}

pub fn adjust_account(db: &Db, input: &AdjustAccount<'_>) -> ApiResult<Account> {
    let plane = db.plane().to_owned();
    adjust_account_in_plane(db, input, &plane)
}

pub fn list_account_movements(db: &Db, account_id: &str, limit: i64) -> ApiResult<Vec<Value>> {
    db.query_json(
        "SELECT * FROM fake_account_movements WHERE account_id = ? ORDER BY created_at DESC LIMIT ?",
        vec![text(account_id), int(limit.clamp(1, 500))],
    )
}

pub fn list_account_holds(db: &Db, account_id: &str, limit: i64) -> ApiResult<Vec<Value>> {
    db.query_json(
        "SELECT * FROM fake_account_holds WHERE account_id = ? ORDER BY created_at DESC LIMIT ?",
        vec![text(account_id), int(limit.clamp(1, 500))],
    )
}

/// Restores a merchant-owned copy from its shared preset.
pub fn restore_preset_account_in_plane(
    db: &Db,
    account_id: &str,
    plane: &str,
) -> ApiResult<Account> {
    let account = get_account_in_plane(db, account_id, plane)?.ok_or_else(|| {
        ApiError::new(
            404,
            "FAKE_ACCOUNT_NOT_FOUND",
            format!("Fake account {account_id} not found"),
        )
    })?;
    if account.merchant_id.is_none() {
        return Err(ApiError::new(
            409,
            "GLOBAL_ACCOUNT_READONLY",
            "Shared preset accounts are restored by editing the preset itself",
        ));
    }
    let preset = db
        .with(|connection| {
            Ok(connection
                .query_row(
                    "SELECT * FROM fake_accounts WHERE execution_plane = ? AND rail_code = ? AND identifier = ? AND merchant_id IS NULL LIMIT 1",
                    params![plane, account.rail_code, account.identifier],
                    Account::from_row,
                )
                .optional()?)
        })?
        .ok_or_else(|| {
            ApiError::new(
                409,
                "FAKE_ACCOUNT_PRESET_NOT_FOUND",
                "This account has no shared preset to restore",
            )
        })?;
    adjust_account_in_plane(
        db,
        &AdjustAccount {
            account_id,
            available_balance_lyd: Some(&preset.available_balance_lyd),
            delta_lyd: None,
            daily_limit_lyd: Some(&preset.daily_limit_lyd),
            daily_spent_lyd: Some("0.0000"),
            status: Some(&preset.status),
            static_otp: Some(preset.static_otp.as_deref()),
            preset_fault: Some(preset.preset_fault.as_deref()),
            actor: Some("sandbox-user"),
            reason: Some("Restored from the shared Fake Rails preset"),
        },
        plane,
    )
}

pub fn restore_preset_account(db: &Db, account_id: &str) -> ApiResult<Account> {
    let plane = db.plane().to_owned();
    restore_preset_account_in_plane(db, account_id, &plane)
}

pub fn reset_accounts_in_plane(db: &Db, merchant_id: Option<&str>, plane: &str) -> ApiResult<i64> {
    ensure_default_accounts_in_plane(db, plane)?;
    let removed = db.transaction(|connection| {
        let rows: Vec<String> = {
            let mut statement = if merchant_id.is_some() {
                connection.prepare_cached(
                    "SELECT id FROM fake_accounts WHERE execution_plane = ? AND merchant_id = ?",
                )?
            } else {
                connection.prepare_cached(
                    "SELECT id FROM fake_accounts WHERE execution_plane = ? AND merchant_id IS NOT NULL",
                )?
            };
            if let Some(merchant_id) = merchant_id {
                statement
                    .query_map(params![plane, merchant_id], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                statement
                    .query_map(params![plane], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?
            }
        };
        for id in &rows {
            connection.execute(
                "DELETE FROM fake_accounts WHERE id = ? AND execution_plane = ?",
                params![id, plane],
            )?;
        }
        if merchant_id.is_none() {
            connection.execute(
                "DELETE FROM fake_accounts WHERE execution_plane = ? AND merchant_id IS NULL",
                params![plane],
            )?;
        }
        connection.execute(
            "INSERT INTO fake_account_resets (id, execution_plane, merchant_id, actor, summary_json, created_at) VALUES (?,?,?,?,?,?)",
            params![
                uuid_v7(),
                plane,
                merchant_id,
                "sandbox-control",
                json!({ "removed": rows.len(), "plane": plane }).to_string(),
                now_iso()
            ],
        )?;
        Ok(rows.len() as i64)
    })?;
    if let Some(merchant_id) = merchant_id {
        db.clear_merchant_seeded(plane, merchant_id);
    } else {
        db.clear_default_accounts_seeded(plane);
        ensure_default_accounts_in_plane(db, plane)?;
    }
    Ok(removed)
}

pub fn reset_accounts(db: &Db, merchant_id: Option<&str>) -> ApiResult<i64> {
    let plane = db.plane().to_owned();
    reset_accounts_in_plane(db, merchant_id, &plane)
}

pub fn list_clearing_pools_in_plane(db: &Db, plane: &str) -> ApiResult<Vec<Value>> {
    db.query_json(
        "SELECT * FROM fake_merchant_clearing_pools WHERE execution_plane = ? ORDER BY gateway_code ASC, currency ASC",
        vec![text(plane)],
    )
}

pub fn list_clearing_pools(db: &Db) -> ApiResult<Vec<Value>> {
    let plane = db.plane().to_owned();
    list_clearing_pools_in_plane(db, &plane)
}

#[derive(Debug, Clone)]
pub struct ClearingStatement {
    pub rows: Vec<Value>,
    pub gross_lyd: String,
    pub refunds_lyd: String,
    pub net_lyd: String,
    pub fees_lyd: String,
    pub csv: String,
}

pub struct ClearingFilters<'a> {
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub gateway_code: Option<&'a str>,
    pub merchant_id: Option<&'a str>,
    pub include_settled: bool,
    pub include_included: bool,
    /// Currency filter; clearing rows/totals never aggregate across currencies.
    pub currency: Option<&'a str>,
}

pub fn list_clearing_rows_in_plane(
    db: &Db,
    input: &ClearingFilters<'_>,
    plane: &str,
) -> ApiResult<Vec<Value>> {
    let mut clauses: Vec<&str> = vec!["execution_plane = ?"];
    let mut params: Vec<SqlValue> = vec![text(plane)];
    if !input.include_settled {
        clauses.push("settled_at IS NULL");
    }
    if !input.include_included {
        clauses.push("statement_included_at IS NULL");
    }
    if let Some(merchant_id) = input.merchant_id {
        clauses.push(
            "(SELECT ftt.merchant_id FROM fake_transactions ftt WHERE ftt.id = fake_clearing_entries.transaction_id) = ?",
        );
        params.push(text(merchant_id));
    }
    if let Some(from) = input.from {
        clauses.push("created_at >= ?");
        params.push(text(from));
    }
    if let Some(to) = input.to {
        clauses.push("created_at <= ?");
        params.push(text(to));
    }
    if let Some(gateway_code) = input.gateway_code {
        clauses.push("gateway_code = ?");
        params.push(text(gateway_code));
    }
    if let Some(currency) = normalized_currency(input.currency) {
        clauses.push("UPPER(COALESCE(currency, 'LYD')) = ?");
        params.push(text(currency));
    }
    let where_clause = clauses.join(" AND ");
    db.query_json(
        &format!(
            "SELECT * FROM fake_clearing_entries WHERE {where_clause} ORDER BY created_at ASC"
        ),
        params,
    )
}

pub fn generate_clearing_statement_in_plane(
    db: &Db,
    input: &ClearingFilters<'_>,
    plane: &str,
) -> ApiResult<ClearingStatement> {
    let rows = list_clearing_rows_in_plane(db, input, plane)?;
    let mut currencies: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for row in &rows {
        currencies.insert(
            row.get("currency")
                .and_then(Value::as_str)
                .unwrap_or("LYD")
                .trim()
                .to_ascii_uppercase(),
        );
    }
    if currencies.len() > 1 {
        return Err(ApiError::new(
            400,
            "CURRENCY_FILTER_REQUIRED",
            "Clearing totals cannot aggregate across currencies; supply a currency filter",
        )
        .with_details(json!({
            "currencies": currencies.into_iter().collect::<Vec<_>>(),
        })));
    }
    let mut gross = 0i64;
    let mut refunds = 0i64;
    let mut fees = 0i64;
    let mut lines = Vec::new();
    let mut csv_lines = Vec::new();
    for row in &rows {
        let entry_type = row.get("entry_type").and_then(Value::as_str).unwrap_or("");
        let amount = row
            .get("amount_lyd")
            .and_then(Value::as_str)
            .unwrap_or("0.0000");
        let fee = row
            .get("gateway_fee_lyd")
            .and_then(Value::as_str)
            .unwrap_or("0.0000");
        match entry_type {
            "CAPTURE" => {
                gross += micros(amount);
                fees += micros(fee);
            }
            "REFUND" => refunds += micros(amount),
            _ => {}
        }
        let line = json!({
            "id": row.get("id").cloned().unwrap_or(Value::Null),
            "transactionId": row.get("transaction_id").cloned().unwrap_or(Value::Null),
            "gatewayCode": row.get("gateway_code").cloned().unwrap_or(Value::Null),
            "railCode": row.get("rail_code").cloned().unwrap_or(Value::Null),
            "accountId": row.get("account_id").cloned().unwrap_or(Value::Null),
            "ourReference": row.get("our_reference").cloned().unwrap_or(Value::Null),
            "providerReference": row.get("provider_reference").cloned().unwrap_or(Value::Null),
            "currency": row.get("currency").cloned().unwrap_or(Value::Null),
            "status": row.get("status").cloned().unwrap_or(Value::Null),
            "entryType": entry_type,
            "amountLyd": amount,
            "gatewayFeeLyd": fee,
            "createdAt": row.get("created_at").cloned().unwrap_or(Value::Null),
        });
        let entry_label = match entry_type {
            "CAPTURE" => "SETTLEMENT",
            "REFUND" => "REVERSAL",
            other => other,
        };
        csv_lines.push(crate::statements::csv_row(&[
            row.get("our_reference")
                .and_then(Value::as_str)
                .unwrap_or(""),
            row.get("provider_reference")
                .and_then(Value::as_str)
                .unwrap_or(""),
            row.get("gateway_code")
                .and_then(Value::as_str)
                .unwrap_or(""),
            row.get("rail_code").and_then(Value::as_str).unwrap_or(""),
            row.get("currency").and_then(Value::as_str).unwrap_or(""),
            row.get("status").and_then(Value::as_str).unwrap_or(""),
            entry_label,
            amount,
            fee,
            row.get("created_at").and_then(Value::as_str).unwrap_or(""),
        ]));
        lines.push(line);
    }
    let csv = format!(
        "our_reference,provider_reference,gateway_code,rail_code,currency,status,entry_type,amount_lyd,fee_lyd,occurred_at\n{}",
        csv_lines.join("\n")
    );
    Ok(ClearingStatement {
        rows: lines,
        gross_lyd: lyd(gross),
        refunds_lyd: lyd(refunds),
        net_lyd: lyd(gross - refunds),
        fees_lyd: lyd(fees),
        csv,
    })
}

pub fn generate_clearing_statement(
    db: &Db,
    input: &ClearingFilters<'_>,
) -> ApiResult<ClearingStatement> {
    let plane = db.plane().to_owned();
    generate_clearing_statement_in_plane(db, input, &plane)
}

pub fn mark_statement_included_in_plane(
    db: &Db,
    entry_ids: &[String],
    run_id: &str,
    plane: &str,
) -> ApiResult<i64> {
    if entry_ids.is_empty() {
        return Ok(0);
    }
    db.transaction(|connection| {
        let now = now_iso();
        let mut changed = 0i64;
        for id in entry_ids {
            changed += connection.execute(
                "UPDATE fake_clearing_entries SET statement_included_at = ?, statement_run_id = ?
                 WHERE id = ? AND execution_plane = ? AND statement_included_at IS NULL",
                params![now, run_id, id, plane],
            )? as i64;
        }
        Ok(changed)
    })
}

pub fn mark_statement_included(db: &Db, entry_ids: &[String], run_id: &str) -> ApiResult<i64> {
    let plane = db.plane().to_owned();
    mark_statement_included_in_plane(db, entry_ids, run_id, &plane)
}

pub fn release_expired_holds(db: &Db, now: &str) -> ApiResult<i64> {
    let rows = db.query_json(
        "SELECT transaction_id, execution_plane FROM fake_account_holds
         WHERE state = 'HELD' AND expires_at IS NOT NULL AND expires_at <= ?",
        vec![text(now)],
    )?;
    let mut released = 0i64;
    for row in rows {
        let Some(transaction_id) = row
            .get("transaction_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            continue;
        };
        let Some(plane) = row
            .get("execution_plane")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            continue;
        };
        let changed = db.transaction(|connection| {
            let account =
                release_hold_conn(connection, &transaction_id, "Sandbox hold expired")?;
            if account.is_none() {
                return Ok(false);
            }
            connection.execute(
                "UPDATE fake_account_holds SET state = 'EXPIRED', updated_at = ?
                 WHERE transaction_id = ? AND execution_plane = ? AND state = 'RELEASED'",
                params![now_iso(), transaction_id, plane],
            )?;
            // Update only the transaction in the hold's own execution plane; a cross-plane
            // expired hold can never mutate the other plane's transaction state.
            let changed = connection.execute(
                "UPDATE fake_transactions
                    SET status = 'EXPIRED', settled_amount_lyd = NULL, updated_at = ?
                  WHERE id = ? AND execution_plane = ? AND status IN ('INITIATED','AUTHORIZED','AWAITING_ACTION')",
                params![now_iso(), transaction_id, plane],
            )?;
            Ok(changed > 0)
        })?;
        if changed {
            released += 1;
        }
    }
    Ok(released)
}

pub fn mark_clearing_settled_in_plane(
    db: &Db,
    gateway_code: Option<&str>,
    currency: Option<&str>,
    plane: &str,
) -> ApiResult<i64> {
    let currency = normalized_currency(currency);
    db.transaction(|connection| {
        let mut clauses: Vec<&str> = vec!["settled_at IS NULL", "execution_plane = ?"];
        let mut update_params: Vec<SqlValue> = vec![text(now_iso()), text(plane)];
        if let Some(gateway_code) = gateway_code {
            clauses.push("gateway_code = ?");
            update_params.push(text(gateway_code));
        }
        if let Some(currency) = &currency {
            clauses.push("UPPER(COALESCE(currency, 'LYD')) = ?");
            update_params.push(text(currency.clone()));
        }
        let changed = connection.execute(
            &format!(
                "UPDATE fake_clearing_entries SET settled_at = ? WHERE {}",
                clauses.join(" AND ")
            ),
            params_from_iter(update_params),
        )?;
        let mut pool_clauses: Vec<&str> = vec!["execution_plane = ?"];
        let mut pool_params: Vec<SqlValue> = vec![text(plane)];
        if let Some(gateway_code) = gateway_code {
            pool_clauses.push("gateway_code = ?");
            pool_params.push(text(gateway_code));
        }
        if let Some(currency) = &currency {
            pool_clauses.push("UPPER(COALESCE(currency, 'LYD')) = ?");
            pool_params.push(text(currency.clone()));
        }
        let mut pools = connection
            .prepare_cached(&format!(
                "SELECT id, settled_lyd, pending_settlement_lyd FROM fake_merchant_clearing_pools WHERE {}",
                pool_clauses.join(" AND ")
            ))?
            .query_map(params_from_iter(pool_params), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let now = now_iso();
        for (id, settled, pending) in pools.drain(..) {
            let next_settled = lyd(micros(&settled) + micros(&pending));
            connection
                .prepare_cached(
                    "UPDATE fake_merchant_clearing_pools
                        SET settled_lyd = ?, pending_settlement_lyd = '0.0000', updated_at = ?
                      WHERE id = ? AND execution_plane = ?",
                )?
                .execute(params![next_settled, now, id, plane])?;
        }
        Ok(changed as i64)
    })
}

pub fn mark_clearing_settled(
    db: &Db,
    gateway_code: Option<&str>,
    currency: Option<&str>,
) -> ApiResult<i64> {
    let plane = db.plane().to_owned();
    mark_clearing_settled_in_plane(db, gateway_code, currency, &plane)
}

pub struct NewAccount<'a> {
    pub rail_code: &'a str,
    pub gateway_code: &'a str,
    pub currency: &'a str,
    pub merchant_id: Option<&'a str>,
    pub instrument_type: &'a str,
    pub identifier: &'a str,
    pub holder_name: &'a str,
    pub secret_pin: &'a str,
    pub expiry: Option<&'a str>,
    pub available_balance_lyd: &'a str,
    pub daily_limit_lyd: &'a str,
    pub status: &'a str,
    pub static_otp: Option<&'a str>,
    pub notes: Option<&'a str>,
}

pub fn create_account_in_plane(db: &Db, input: &NewAccount<'_>, plane: &str) -> ApiResult<Account> {
    ensure_default_accounts_in_plane(db, plane)?;
    let identifier = input.identifier.trim();
    let today = db.business_date();
    db.transaction(|connection| {
        let existing: Option<String> = if let Some(merchant_id) = input.merchant_id {
            connection
                .query_row(
                    "SELECT id FROM fake_accounts WHERE execution_plane = ? AND rail_code = ? AND identifier = ? AND (merchant_id = ? OR merchant_id IS NULL)",
                    params![plane, input.rail_code, identifier, merchant_id],
                    |row| row.get(0),
                )
                .optional()?
        } else {
            connection
                .query_row(
                    "SELECT id FROM fake_accounts WHERE execution_plane = ? AND rail_code = ? AND identifier = ? AND merchant_id IS NULL",
                    params![plane, input.rail_code, identifier],
                    |row| row.get(0),
                )
                .optional()?
        };
        if existing.is_some() {
            return Err(ApiError::new(
                409,
                "FAKE_ACCOUNT_EXISTS",
                "An account with this rail and identifier already exists",
            ));
        }
        let id = uuid_v7();
        let now = now_iso();
        connection.execute(
            "INSERT INTO fake_accounts (
                id, rail_code, gateway_code, execution_plane, merchant_id, instrument_type, identifier,
                holder_name, secret_pin, expiry, currency, available_balance_lyd,
                reserved_balance_lyd, daily_limit_lyd, daily_spent_lyd, daily_spent_date, status,
                static_otp, preset_fault, notes, created_at, updated_at
             ) VALUES (?,?,?,?,?,?,?,?,?,?, ?, ?, '0.0000', ?, '0.0000', ?, ?, ?, NULL, ?, ?, ?)",
            params![
                id,
                input.rail_code,
                input.gateway_code,
                plane,
                input.merchant_id,
                input.instrument_type,
                identifier,
                input.holder_name.trim(),
                input.secret_pin,
                input.expiry.unwrap_or("12/28"),
                input.currency,
                lyd(micros(input.available_balance_lyd)),
                lyd(micros(input.daily_limit_lyd)),
                today,
                input.status,
                input.static_otp,
                input.notes,
                now,
                now
            ],
        )?;
        get_account_in(connection, &id)?
            .ok_or_else(|| ApiError::new(500, "FAKE_ACCOUNT_CREATE_FAILED", "account not created"))
    })
}

pub fn create_account(db: &Db, input: &NewAccount<'_>) -> ApiResult<Account> {
    let plane = db.plane().to_owned();
    create_account_in_plane(db, input, &plane)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rich_account(db: &Db, rail: &str) -> Account {
        list_accounts(
            db,
            &AccountFilters {
                rail_code: Some(rail.to_owned()),
                ..AccountFilters::default()
            },
        )
        .expect("list")
        .into_iter()
        .filter_map(|row| {
            get_account(db, row.get("id").and_then(Value::as_str).unwrap_or(""))
                .ok()
                .flatten()
        })
        .find(|account| account.available_balance_lyd == "50000.0000")
        .expect("rich account")
    }

    fn insert_tx(db: &Db, id: &str, rail: &str, reference: &str, amount: &str, fee: &str) {
        let now = now_iso();
        crate::db::insert_transaction(
            db,
            &crate::db::Transaction {
                id: id.to_owned(),
                gateway_code: rail.to_owned(),
                rail_code: rail.to_owned(),
                execution_plane: "SANDBOX".to_owned(),
                env: "SANDBOX".to_owned(),
                our_reference: reference.to_owned(),
                provider_reference: format!("PROV-{reference}"),
                network_reference: None,
                idempotency_key: None,
                requested_amount_wire: amount.to_owned(),
                normalized_amount_lyd: amount.to_owned(),
                settled_amount_lyd: None,
                gateway_fee_lyd: fee.to_owned(),
                currency: "LYD".to_owned(),
                collection_mode: "OTP_PULL".to_owned(),
                customer_identifier_masked: None,
                expected_otp: Some("123456".to_owned()),
                merchant_id: None,
                qr_payload: None,
                deep_link_url: None,
                redirect_url: None,
                account_id: None,
                held_amount_lyd: None,
                status: "INITIATED".to_owned(),
                assigned_fail_phase: None,
                assigned_failure_mode: None,
                inquiry_override_status: None,
                return_url: None,
                cancel_url: None,
                webhook_url: None,
                is_seeded_historical: 0,
                created_at: now.clone(),
                updated_at: now,
            },
        )
        .expect("tx");
    }

    #[test]
    fn seeds_five_personas_per_rail() {
        let db = Db::memory().expect("db");
        let accounts = list_accounts(&db, &AccountFilters::default()).expect("list");
        assert_eq!(accounts.len(), 100);
        let mut rails = std::collections::BTreeSet::new();
        for account in &accounts {
            rails.insert(account["rail_code"].as_str().unwrap_or("").to_owned());
        }
        assert_eq!(rails.len(), 20);
        let sadad: Vec<Value> = accounts
            .into_iter()
            .filter(|account| account["rail_code"] == "sadad")
            .collect();
        assert_eq!(sadad.len(), 5);
        assert_eq!(
            sadad
                .iter()
                .filter(|account| account["status"] == "FROZEN")
                .count(),
            1
        );
    }

    #[test]
    fn reserves_captures_and_credits_the_clearing_pool() {
        let db = Db::memory().expect("db");
        let rich = rich_account(&db, "sadad");
        insert_tx(
            &db,
            "TX-CAPTURE-1",
            "sadad",
            "REF-CAPTURE-1",
            "200.0000",
            "0.0000",
        );
        let hold = reserve_account_funds(
            &db,
            &Reserve {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some(&rich.identifier),
                transaction_id: "TX-CAPTURE-1",
                amount_lyd: "200.0000",
                merchant_id: None,
                currency: None,
                execution_plane: None,
            },
        )
        .expect("reserve");
        assert!(hold.allowed);
        assert_eq!(hold.account.available_balance_lyd, "49800.0000");
        assert_eq!(hold.account.reserved_balance_lyd, "200.0000");

        let captured = capture_hold(&db, "TX-CAPTURE-1", None)
            .expect("capture")
            .expect("account");
        assert_eq!(captured.reserved_balance_lyd, "0.0000");
        assert_eq!(captured.available_balance_lyd, "49800.0000");
        assert_eq!(captured.daily_spent_lyd, "200.0000");

        let pools: Vec<Value> = list_clearing_pools(&db)
            .expect("pools")
            .into_iter()
            .filter(|pool| pool["rail_code"] == "sadad")
            .collect();
        assert_eq!(pools.len(), 1);
        assert_eq!(pools[0]["pending_settlement_lyd"], "200.0000");
        assert_eq!(pools[0]["tx_count"], 1);
    }

    #[test]
    fn declines_insufficient_limit_and_frozen() {
        let db = Db::memory().expect("db");
        let accounts: Vec<Account> = list_accounts(
            &db,
            &AccountFilters {
                rail_code: Some("sadad".to_owned()),
                ..AccountFilters::default()
            },
        )
        .expect("list")
        .into_iter()
        .filter_map(|row| {
            get_account(&db, row.get("id").and_then(Value::as_str).unwrap_or(""))
                .ok()
                .flatten()
        })
        .collect();
        let low = &accounts[2];
        let limited = &accounts[3];
        let frozen = &accounts[4];
        let low_hold = reserve_account_funds(
            &db,
            &Reserve {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some(&low.identifier),
                transaction_id: "TX-LOW",
                amount_lyd: "200.0000",
                merchant_id: None,
                currency: None,
                execution_plane: None,
            },
        )
        .expect("reserve");
        assert!(!low_hold.allowed);
        assert_eq!(low_hold.decline_code, Some("INSUFFICIENT_FUNDS"));
        let limit_hold = reserve_account_funds(
            &db,
            &Reserve {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some(&limited.identifier),
                transaction_id: "TX-LIMIT",
                amount_lyd: "10.0000",
                merchant_id: None,
                currency: None,
                execution_plane: None,
            },
        )
        .expect("reserve");
        assert_eq!(limit_hold.decline_code, Some("LIMIT_EXCEEDED"));
        let frozen_hold = reserve_account_funds(
            &db,
            &Reserve {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some(&frozen.identifier),
                transaction_id: "TX-FROZEN",
                amount_lyd: "10.0000",
                merchant_id: None,
                currency: None,
                execution_plane: None,
            },
        )
        .expect("reserve");
        assert_eq!(frozen_hold.decline_code, Some("ACCOUNT_FROZEN"));
    }

    #[test]
    fn release_returns_the_held_amount() {
        let db = Db::memory().expect("db");
        let rich = rich_account(&db, "mobicash");
        insert_tx(
            &db,
            "TX-RELEASE-1",
            "mobicash",
            "REF-RELEASE-1",
            "125.0000",
            "0.0000",
        );
        reserve_account_funds(
            &db,
            &Reserve {
                rail_code: "mobicash",
                gateway_code: "mobicash",
                identifier: Some(&rich.identifier),
                transaction_id: "TX-RELEASE-1",
                amount_lyd: "125.0000",
                merchant_id: None,
                currency: None,
                execution_plane: None,
            },
        )
        .expect("reserve");
        let released = release_hold(&db, "TX-RELEASE-1", "customer cancelled")
            .expect("release")
            .expect("account");
        assert_eq!(released.available_balance_lyd, "50000.0000");
        assert_eq!(released.reserved_balance_lyd, "0.0000");
    }

    #[test]
    fn refunds_are_capped_at_the_captured_amount() {
        let db = Db::memory().expect("db");
        let rich = rich_account(&db, "onepay");
        insert_tx(
            &db,
            "TX-REFUND-1",
            "onepay",
            "REF-REFUND-1",
            "100.0000",
            "0.0000",
        );
        reserve_account_funds(
            &db,
            &Reserve {
                rail_code: "onepay",
                gateway_code: "onepay",
                identifier: Some(&rich.identifier),
                transaction_id: "TX-REFUND-1",
                amount_lyd: "100.0000",
                merchant_id: None,
                currency: None,
                execution_plane: None,
            },
        )
        .expect("reserve");
        capture_hold(&db, "TX-REFUND-1", None).expect("capture");
        let first = refund_transaction(&db, "TX-REFUND-1", Some("40.0000"), "refund")
            .expect("refund")
            .expect("account");
        assert_eq!(first.available_balance_lyd, "49940.0000");
        let error = refund_transaction(&db, "TX-REFUND-1", Some("70.0000"), "refund")
            .expect_err("must exceed");
        assert!(error.message.contains("exceed the captured"));
        let second = refund_transaction(&db, "TX-REFUND-1", Some("60.0000"), "refund")
            .expect("refund")
            .expect("account");
        assert_eq!(second.available_balance_lyd, "50000.0000");
    }

    #[test]
    fn auto_enrols_an_unknown_identifier() {
        let db = Db::memory().expect("db");
        let account = find_or_auto_create_account(
            &db,
            &AutoCreate {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some("0915559999"),
                merchant_id: None,
                currency: None,
            },
        )
        .expect("account");
        assert_eq!(account.available_balance_lyd, "2500.0000");
        assert_eq!(account.status, "ACTIVE");
        let adjusted = adjust_account(
            &db,
            &AdjustAccount {
                account_id: &account.id,
                available_balance_lyd: Some("77.5000"),
                delta_lyd: None,
                daily_limit_lyd: None,
                daily_spent_lyd: None,
                status: None,
                static_otp: Some(Some("424242")),
                preset_fault: None,
                actor: None,
                reason: Some("test"),
            },
        )
        .expect("adjust");
        assert_eq!(adjusted.available_balance_lyd, "77.5000");
        assert_eq!(adjusted.static_otp.as_deref(), Some("424242"));
        assert!(!list_account_movements(&db, &account.id, 100)
            .expect("movements")
            .is_empty());
    }

    #[test]
    fn a_stale_daily_spent_date_is_rolled_to_the_configured_business_date() {
        let db = Db::memory().expect("db");
        let rich = rich_account(&db, "sadad");
        db.execute(
            "UPDATE fake_accounts SET daily_spent_lyd = '12.0000', daily_spent_date = '1999-01-01' WHERE id = ?",
            vec![crate::sql_compat::SqlValue::Text(rich.id.clone())],
        )
        .expect("seed stale date");
        let adjusted = adjust_account(
            &db,
            &AdjustAccount {
                account_id: &rich.id,
                available_balance_lyd: None,
                delta_lyd: None,
                daily_limit_lyd: None,
                daily_spent_lyd: None,
                status: None,
                static_otp: None,
                preset_fault: None,
                actor: None,
                reason: Some("daily rollover"),
            },
        )
        .expect("adjust");
        let today = db.business_date();
        assert_eq!(adjusted.daily_spent_lyd, "0.0000");
        assert_eq!(adjusted.daily_spent_date.as_deref(), Some(today.as_str()));
    }

    #[test]
    fn merchant_reset_removes_only_that_merchants_accounts() {
        let db = Db::memory().expect("db");
        let merchant_a = "11111111-1111-4111-8111-111111111111";
        let merchant_b = "22222222-2222-4222-8222-222222222222";
        let account_a = find_or_auto_create_account(
            &db,
            &AutoCreate {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some("0917770001"),
                merchant_id: Some(merchant_a),
                currency: None,
            },
        )
        .expect("a");
        let account_b = find_or_auto_create_account(
            &db,
            &AutoCreate {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some("0917770002"),
                merchant_id: Some(merchant_b),
                currency: None,
            },
        )
        .expect("b");
        let removed = reset_accounts(&db, Some(merchant_a)).expect("reset");
        assert_eq!(removed, 101);
        let remaining = list_accounts(&db, &AccountFilters::default()).expect("list");
        assert!(!remaining
            .iter()
            .any(|account| account["id"] == Value::String(account_a.id.clone())));
        assert!(remaining
            .iter()
            .any(|account| account["id"] == Value::String(account_b.id.clone())));
    }

    #[test]
    fn accounts_reserve_and_refund_are_currency_isolated() {
        let db = Db::memory().expect("db");
        let usd = find_or_auto_create_account(
            &db,
            &AutoCreate {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some("CUR-ISO-1"),
                merchant_id: None,
                currency: Some("USD"),
            },
        )
        .expect("usd account");
        assert_eq!(usd.currency, "USD");
        let conflict = find_or_auto_create_account(
            &db,
            &AutoCreate {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some("CUR-ISO-1"),
                merchant_id: None,
                currency: Some("LYD"),
            },
        )
        .expect_err("other-currency identifier refused");
        assert_eq!(conflict.status, 409);
        assert_eq!(conflict.code, "CURRENCY_MISMATCH");
        let lyd = find_or_auto_create_account(
            &db,
            &AutoCreate {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some("CUR-ISO-2"),
                merchant_id: None,
                currency: Some("LYD"),
            },
        )
        .expect("lyd account");
        assert_eq!(lyd.currency, "LYD");
        assert_ne!(usd.id, lyd.id);

        // A LYD transaction uses the LYD account, never the USD one with the same identifier.
        insert_tx(
            &db,
            "TX-CUR-LYD",
            "sadad",
            "REF-CUR-LYD",
            "100.0000",
            "0.0000",
        );
        let hold = reserve_account_funds(
            &db,
            &Reserve {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some("CUR-ISO-2"),
                transaction_id: "TX-CUR-LYD",
                amount_lyd: "50.0000",
                merchant_id: None,
                currency: Some("LYD"),
                execution_plane: Some("SANDBOX"),
            },
        )
        .expect("lyd reserve");
        assert!(hold.allowed);
        assert_eq!(hold.account.id, lyd.id);
        let usd_after = get_account(&db, &usd.id).expect("lookup").expect("usd");
        assert_eq!(usd_after.available_balance_lyd, "2500.0000");

        // A USD transaction selects the USD account.
        insert_tx(
            &db,
            "TX-CUR-USD",
            "sadad",
            "REF-CUR-USD",
            "100.0000",
            "0.0000",
        );
        db.execute(
            "UPDATE fake_transactions SET currency = 'USD' WHERE id = 'TX-CUR-USD'",
            vec![],
        )
        .expect("usd tx currency");
        let hold_usd = reserve_account_funds(
            &db,
            &Reserve {
                rail_code: "sadad",
                gateway_code: "sadad",
                identifier: Some("CUR-ISO-1"),
                transaction_id: "TX-CUR-USD",
                amount_lyd: "25.0000",
                merchant_id: None,
                currency: Some("USD"),
                execution_plane: Some("SANDBOX"),
            },
        )
        .expect("usd reserve");
        assert!(hold_usd.allowed);
        assert_eq!(hold_usd.account.id, usd.id);

        capture_hold(&db, "TX-CUR-USD", None).expect("capture usd");
        // A legacy/mismatched transaction currency on the USD-bound account is refused at refund.
        db.execute(
            "UPDATE fake_transactions SET currency = 'LYD' WHERE id = 'TX-CUR-USD'",
            vec![],
        )
        .expect("mismatch currency");
        let error = refund_transaction(&db, "TX-CUR-USD", Some("5.0000"), "mismatch")
            .expect_err("currency mismatch refused");
        assert_eq!(error.status, 409);
        assert_eq!(error.code, "CURRENCY_MISMATCH");
    }

    #[test]
    fn clearing_statements_refuse_mixed_currencies_and_filter_one_currency() {
        let db = Db::memory().expect("db");
        let now = now_iso();
        for (id, tx, currency, amount, fee) in [
            ("cl-usd", "TX-CL-USD", "USD", "40.0000", "0.5000"),
            ("cl-lyd", "TX-CL-LYD", "LYD", "100.0000", "1.5000"),
        ] {
            db.execute(
                "INSERT INTO fake_clearing_entries (
                    id, transaction_id, gateway_code, rail_code, execution_plane, account_id,
                    our_reference, provider_reference, currency, status, entry_type,
                    amount_lyd, gateway_fee_lyd, settled_at, created_at
                 ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,NULL,?)",
                params![
                    id,
                    tx,
                    "edfali",
                    "edfali",
                    "SANDBOX",
                    Option::<String>::None,
                    format!("REF-{tx}"),
                    format!("PRV-{tx}"),
                    currency,
                    "CAPTURED",
                    "CAPTURE",
                    amount,
                    fee,
                    now
                ],
            )
            .expect("insert clearing entry");
        }
        fn filters(currency: Option<&str>) -> ClearingFilters<'_> {
            ClearingFilters {
                from: None,
                to: None,
                gateway_code: Some("edfali"),
                merchant_id: None,
                include_settled: false,
                include_included: false,
                currency,
            }
        }
        let error = generate_clearing_statement(&db, &filters(None))
            .expect_err("mixed currencies need a filter");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "CURRENCY_FILTER_REQUIRED");
        let usd = generate_clearing_statement(&db, &filters(Some("USD"))).expect("usd statement");
        assert_eq!(usd.rows.len(), 1);
        assert_eq!(usd.gross_lyd, "40.0000");
        assert_eq!(usd.fees_lyd, "0.5000");
    }

    #[test]
    fn clearing_statements_total_and_settle() {
        let db = Db::memory().expect("db");
        let rich = rich_account(&db, "mobicash");
        insert_tx(
            &db,
            "TX-CLEARING-1",
            "mobicash",
            "REF-CLEARING-1",
            "100.0000",
            "1.5000",
        );
        reserve_account_funds(
            &db,
            &Reserve {
                rail_code: "mobicash",
                gateway_code: "mobicash",
                identifier: Some(&rich.identifier),
                transaction_id: "TX-CLEARING-1",
                amount_lyd: "100.0000",
                merchant_id: None,
                currency: None,
                execution_plane: None,
            },
        )
        .expect("reserve");
        capture_hold(&db, "TX-CLEARING-1", None).expect("capture");
        refund_transaction(&db, "TX-CLEARING-1", Some("25.0000"), "refund").expect("refund");
        let statement = generate_clearing_statement(
            &db,
            &ClearingFilters {
                from: None,
                to: None,
                gateway_code: Some("mobicash"),
                merchant_id: None,
                include_settled: false,
                include_included: false,
                currency: None,
            },
        )
        .expect("statement");
        assert_eq!(statement.gross_lyd, "100.0000");
        assert_eq!(statement.refunds_lyd, "25.0000");
        assert_eq!(statement.net_lyd, "75.0000");
        assert_eq!(statement.fees_lyd, "1.5000");
        assert_eq!(statement.csv.split('\n').count(), 3);
        let settled = mark_clearing_settled(&db, Some("mobicash"), None).expect("settle");
        assert_eq!(settled, 2);
        let empty = generate_clearing_statement(
            &db,
            &ClearingFilters {
                from: None,
                to: None,
                gateway_code: Some("mobicash"),
                merchant_id: None,
                include_settled: false,
                include_included: false,
                currency: None,
            },
        )
        .expect("statement");
        assert!(empty.rows.is_empty());
    }
}
