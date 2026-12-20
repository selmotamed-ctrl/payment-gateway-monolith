//! 64-shard in-memory transaction & account store for `FAKE_RAILS_IN_MEMORY_TX` fast-test mode.
//!
//! Keeps hot-path rail transactions, holds, and account balances off SQLite while preserving
//! all lookup semantics (`our_reference`, `provider_reference`, `network_reference`), bounded
//! memory per shard, and account eligibility/limit/OTP checks.

#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock, RwLock};

use serde_json::Value;

use crate::accounts::{
    adhoc_instrument_spec, decline_for_status, normalized_currency, Account, HoldResult, Reserve,
};
use crate::db::{now_iso, uuid_v7, Transaction};
use crate::error::{ApiError, ApiResult};
use crate::money::{lyd, micros};
use crate::refunds::{RefundRequestIdentity, RefundScope, StoredRefund};

pub const NUM_SHARDS: usize = 64;
pub const MAX_SHARD_ENTRIES: usize = 4096;
const MAX_IN_MEMORY_HOLDS: usize = 65_536;
const MAX_IN_MEMORY_REFUNDS: usize = 65_536;

fn refund_map_key(
    execution_plane: &str,
    gateway_code: &str,
    transaction_id: &str,
    request: &RefundRequestIdentity,
) -> String {
    format!(
        "{execution_plane}\0{gateway_code}\0{transaction_id}\0{}",
        request.identity
    )
}

/// Replays or rejects a memory-mode refund identity before the transaction/account mutation.
pub fn replay_refund_in(
    refunds: &mut HashMap<String, StoredRefund>,
    execution_plane: &str,
    gateway_code: &str,
    transaction_id: &str,
    request: &RefundRequestIdentity,
) -> ApiResult<Option<StoredRefund>> {
    let key = refund_map_key(execution_plane, gateway_code, transaction_id, request);
    let Some(stored) = refunds.get(&key) else {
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
    Ok(Some(stored.clone()))
}

/// Fails before any transaction/account mutation when the bounded in-memory refund table is full.
pub fn ensure_refund_capacity(
    refunds: &HashMap<String, StoredRefund>,
    scope: &RefundScope,
) -> ApiResult<()> {
    let key = refund_map_key(
        &scope.execution_plane,
        &scope.gateway_code,
        &scope.transaction_id,
        &scope.request,
    );
    if !refunds.contains_key(&key) && refunds.len() >= MAX_IN_MEMORY_REFUNDS {
        return Err(ApiError::new(
            503,
            "FAKE_REFUND_CACHE_FULL",
            "The in-memory refund idempotency store is full; use the PostgreSQL store for production-like tests",
        ));
    }
    Ok(())
}

/// Persists one completed memory-mode refund response keyed by the same identity as the durable
/// PostgreSQL `fake_refunds` table.
pub fn persist_refund_in(
    refunds: &mut HashMap<String, StoredRefund>,
    scope: &RefundScope,
    stored: StoredRefund,
) -> ApiResult<()> {
    let key = refund_map_key(
        &scope.execution_plane,
        &scope.gateway_code,
        &scope.transaction_id,
        &scope.request,
    );
    if refunds.contains_key(&key) {
        return Ok(());
    }
    if refunds.len() >= MAX_IN_MEMORY_REFUNDS {
        return Err(ApiError::new(
            503,
            "FAKE_REFUND_CACHE_FULL",
            "The in-memory refund idempotency store is full; use the PostgreSQL store for production-like tests",
        ));
    }
    refunds.insert(key, stored);
    Ok(())
}

fn fast_accounts_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("FAKE_RAILS_FAST_ACCOUNTS")
            .ok()
            .is_some_and(|value| {
                let trimmed = value.trim();
                trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
            })
    })
}

fn fnv1a_hash(bytes: &[u8]) -> usize {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash as usize
}

#[inline]
fn shard_index(key: &str) -> usize {
    fnv1a_hash(key.as_bytes()) & (NUM_SHARDS - 1)
}

#[inline]
fn make_ref_key(gateway_code: &str, execution_plane: &str, reference: &str) -> String {
    let mut key =
        String::with_capacity(gateway_code.len() + execution_plane.len() + reference.len() + 2);
    key.push_str(gateway_code);
    key.push('\0');
    key.push_str(execution_plane);
    key.push('\0');
    key.push_str(reference);
    key
}

fn is_terminal_status(status: &str) -> bool {
    matches!(
        status.to_ascii_uppercase().as_str(),
        "PAID"
            | "SUCCEEDED"
            | "FAILED"
            | "CANCELLED"
            | "EXPIRED"
            | "REFUNDED"
            | "SETTLED"
            | "DECLINED"
            | "TIMEOUT"
    )
}

#[derive(Default)]
struct TxShard {
    by_our_ref: HashMap<String, Transaction>,
    order: VecDeque<String>,
}

struct EvictedRefs {
    id: String,
    provider_key: String,
    network_key: Option<String>,
}

impl TxShard {
    fn insert_or_update(&mut self, our_key: String, tx: Transaction) -> Vec<EvictedRefs> {
        let is_new = !self.by_our_ref.contains_key(&our_key);
        self.by_our_ref.insert(our_key.clone(), tx);
        if is_new {
            self.order.push_back(our_key);
        }
        self.evict_if_needed()
    }

    fn evict_if_needed(&mut self) -> Vec<EvictedRefs> {
        let mut evicted = Vec::new();
        if self.by_our_ref.len() <= MAX_SHARD_ENTRIES {
            return evicted;
        }
        let max_checks = self.order.len();
        let mut checked = 0;
        while self.by_our_ref.len() > MAX_SHARD_ENTRIES && checked < max_checks {
            checked += 1;
            let Some(candidate_key) = self.order.pop_front() else {
                break;
            };
            let should_evict = self
                .by_our_ref
                .get(&candidate_key)
                .is_some_and(|tx| is_terminal_status(&tx.status));
            if should_evict {
                if let Some(removed) = self.by_our_ref.remove(&candidate_key) {
                    evicted.push(EvictedRefs {
                        id: removed.id,
                        provider_key: make_ref_key(
                            &removed.gateway_code,
                            &removed.execution_plane,
                            &removed.provider_reference,
                        ),
                        network_key: removed.network_reference.as_deref().map(|nr| {
                            make_ref_key(&removed.gateway_code, &removed.execution_plane, nr)
                        }),
                    });
                }
            } else if self.by_our_ref.contains_key(&candidate_key) {
                self.order.push_back(candidate_key);
            }
        }
        evicted
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoldState {
    Held,
    Captured,
    Released,
    Refunded,
}

#[derive(Debug, Clone)]
struct InMemoryHold {
    account_id: String,
    amount_micros: i64,
    refunded_micros: i64,
    state: HoldState,
}

pub struct AccountCache {
    inner: RwLock<AccountCacheInner>,
}

struct AccountCacheInner {
    accounts_by_id: HashMap<String, Account>,
    id_order: Vec<String>,
    by_rail_ident: HashMap<(String, String, Option<String>, String, String), String>,
    by_gateway_ident: HashMap<(String, String, Option<String>, String, String), String>,
    holds: HashMap<String, InMemoryHold>,
}

impl AccountCache {
    pub fn from_accounts(accounts: Vec<Account>) -> Self {
        let mut inner = AccountCacheInner {
            accounts_by_id: HashMap::with_capacity(accounts.len()),
            id_order: Vec::with_capacity(accounts.len()),
            by_rail_ident: HashMap::with_capacity(accounts.len()),
            by_gateway_ident: HashMap::with_capacity(accounts.len()),
            holds: HashMap::new(),
        };
        for account in accounts {
            inner.insert_account(account);
        }
        Self {
            inner: RwLock::new(inner),
        }
    }

    pub fn reserve_account_funds(&self, today: &str, input: &Reserve<'_>) -> ApiResult<HoldResult> {
        let mut inner = self.inner.write().map_err(|_| {
            ApiError::new(
                500,
                "ACCOUNT_CACHE_LOCK_POISONED",
                "In-memory account cache lock is poisoned",
            )
        })?;
        let account_id = inner.find_or_auto_create_account(today, input)?;
        let mut account = inner
            .accounts_by_id
            .get(&account_id)
            .cloned()
            .ok_or_else(|| {
                ApiError::new(500, "FAKE_ACCOUNT_NOT_FOUND", "in-memory account missing")
            })?;
        if account.daily_spent_date.as_deref() != Some(today) {
            account.daily_spent_lyd = "0.0000".to_owned();
            account.daily_spent_date = Some(today.to_owned());
            account.updated_at = now_iso();
            inner
                .accounts_by_id
                .insert(account.id.clone(), account.clone());
        }
        if let Some(decline) = decline_for_status(&account) {
            return Ok(decline);
        }
        let requested = micros(input.amount_lyd);
        let available = micros(&account.available_balance_lyd);
        let reserved = micros(&account.reserved_balance_lyd);
        let remaining_daily = micros(&account.daily_limit_lyd) - micros(&account.daily_spent_lyd);
        if !inner.holds.contains_key(input.transaction_id) {
            if available < requested {
                return Ok(HoldResult {
                    allowed: false,
                    decline_code: Some("INSUFFICIENT_FUNDS"),
                    decline_message: Some(format!(
                        "Account {} available balance ({} LYD) is less than requested ({} LYD)",
                        account.identifier, account.available_balance_lyd, input.amount_lyd
                    )),
                    account,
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
                    account,
                });
            }
            account.available_balance_lyd = lyd(available - requested);
            account.reserved_balance_lyd = lyd(reserved + requested);
            account.updated_at = now_iso();
            inner
                .accounts_by_id
                .insert(account.id.clone(), account.clone());
            if inner.holds.len() >= MAX_IN_MEMORY_HOLDS {
                inner.holds.retain(|_, h| h.state == HoldState::Held);
            }
            inner.holds.insert(
                input.transaction_id.to_owned(),
                InMemoryHold {
                    account_id: account.id.clone(),
                    amount_micros: requested,
                    refunded_micros: 0,
                    state: HoldState::Held,
                },
            );
        }
        Ok(HoldResult {
            allowed: true,
            decline_code: None,
            decline_message: None,
            account,
        })
    }

    pub fn apply_account_outcome(&self, today: &str, transaction_id: &str, status: &str) {
        let Ok(mut inner) = self.inner.write() else {
            return;
        };
        let Some(hold) = inner.holds.get_mut(transaction_id) else {
            return;
        };
        let account_id = hold.account_id.clone();
        let held_micros = hold.amount_micros;
        match status {
            "PAID" | "SUCCEEDED" => {
                if hold.state != HoldState::Held {
                    return;
                }
                hold.state = HoldState::Captured;
                if let Some(account) = inner.accounts_by_id.get_mut(&account_id) {
                    if account.daily_spent_date.as_deref() != Some(today) {
                        account.daily_spent_lyd = "0.0000".to_owned();
                        account.daily_spent_date = Some(today.to_owned());
                    }
                    let reserved = micros(&account.reserved_balance_lyd);
                    let next_reserved = reserved.saturating_sub(held_micros);
                    let next_spent = micros(&account.daily_spent_lyd) + held_micros;
                    account.reserved_balance_lyd = lyd(next_reserved);
                    account.daily_spent_lyd = lyd(next_spent);
                    account.updated_at = now_iso();
                }
            }
            "FAILED" | "CANCELLED" => {
                if hold.state != HoldState::Held {
                    return;
                }
                hold.state = HoldState::Released;
                if let Some(account) = inner.accounts_by_id.get_mut(&account_id) {
                    let available = micros(&account.available_balance_lyd);
                    let reserved = micros(&account.reserved_balance_lyd);
                    account.available_balance_lyd = lyd(available + held_micros);
                    account.reserved_balance_lyd = lyd(reserved.saturating_sub(held_micros));
                    account.updated_at = now_iso();
                }
            }
            "REFUNDED" => {
                if hold.state != HoldState::Captured {
                    return;
                }
                let credit = (held_micros - hold.refunded_micros).max(0);
                if credit <= 0 {
                    return;
                }
                hold.refunded_micros += credit;
                hold.state = HoldState::Refunded;
                if let Some(account) = inner.accounts_by_id.get_mut(&account_id) {
                    let available = micros(&account.available_balance_lyd);
                    account.available_balance_lyd = lyd(available + credit);
                    account.updated_at = now_iso();
                }
            }
            _ => {}
        }
    }

    /// Credits one partial or full refund to the captured test-customer account without
    /// exceeding the original captured hold amount. `FAKE_RAILS_IN_MEMORY_TX=true` mode uses
    /// this for every refund outcome, matching `refund_transaction_conn`'s clearing-ledger math.
    pub fn apply_account_refund(&self, transaction_id: &str, amount_lyd: &str) {
        let Ok(mut inner) = self.inner.write() else {
            return;
        };
        let requested = micros(amount_lyd).max(0);
        if requested <= 0 {
            return;
        }
        let Some(hold) = inner.holds.get(transaction_id) else {
            return;
        };
        if hold.state != HoldState::Captured {
            return;
        }
        let credit = requested.min((hold.amount_micros - hold.refunded_micros).max(0));
        if credit <= 0 {
            return;
        }
        let account_id = hold.account_id.clone();
        if let Some(hold) = inner.holds.get_mut(transaction_id) {
            hold.refunded_micros += credit;
            if hold.refunded_micros >= hold.amount_micros {
                hold.state = HoldState::Refunded;
            }
        }
        if let Some(account) = inner.accounts_by_id.get_mut(&account_id) {
            let available = micros(&account.available_balance_lyd);
            account.available_balance_lyd = lyd(available + credit);
            account.updated_at = now_iso();
        }
    }
}

impl AccountCacheInner {
    fn insert_account(&mut self, account: Account) {
        let id = account.id.clone();
        let plane = account.execution_plane.clone();
        let currency =
            normalized_currency(Some(&account.currency)).unwrap_or_else(|| "LYD".to_owned());
        self.by_rail_ident.insert(
            (
                account.rail_code.clone(),
                account.identifier.clone(),
                account.merchant_id.clone(),
                plane.clone(),
                currency.clone(),
            ),
            id.clone(),
        );
        self.by_gateway_ident.insert(
            (
                account.gateway_code.clone(),
                account.identifier.clone(),
                account.merchant_id.clone(),
                plane,
                currency,
            ),
            id.clone(),
        );
        if !self.accounts_by_id.contains_key(&id) {
            self.id_order.push(id.clone());
        }
        self.accounts_by_id.insert(id, account);
    }

    fn materialize_for_merchant(&mut self, source_id: &str, merchant_id: &str) -> Option<String> {
        let source = self.accounts_by_id.get(source_id)?.clone();
        let now = now_iso();
        let new_id = uuid_v7();
        let cloned = Account {
            id: new_id.clone(),
            merchant_id: Some(merchant_id.to_owned()),
            created_at: now.clone(),
            updated_at: now,
            ..source
        };
        self.insert_account(cloned);
        Some(new_id)
    }

    fn find_or_auto_create_account(
        &mut self,
        today: &str,
        input: &Reserve<'_>,
    ) -> ApiResult<String> {
        let merchant_id = input
            .merchant_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let clean: String = input
            .identifier
            .unwrap_or_default()
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        let plane = input.execution_plane.unwrap_or("SANDBOX").to_owned();
        let currency = normalized_currency(input.currency).unwrap_or_else(|| "LYD".to_owned());
        if !clean.is_empty() {
            if let Some(id) = self
                .by_rail_ident
                .get(&(
                    input.rail_code.to_owned(),
                    clean.clone(),
                    merchant_id.clone(),
                    plane.clone(),
                    currency.clone(),
                ))
                .cloned()
            {
                return Ok(id);
            }
            let wrong_currency = self.accounts_by_id.values().any(|acc| {
                acc.rail_code == input.rail_code
                    && acc.identifier == clean
                    && acc.execution_plane == plane
                    && normalized_currency(Some(&acc.currency)).unwrap_or_else(|| "LYD".to_owned())
                        != currency
                    && (acc.merchant_id == merchant_id
                        || (merchant_id.is_some() && acc.merchant_id.is_none()))
            });
            if wrong_currency {
                return Err(ApiError::new(
                    409,
                    "CURRENCY_MISMATCH",
                    format!(
                        "The account identifier '{clean}' belongs to a different currency account"
                    ),
                )
                .with_details(serde_json::json!({
                    "identifier": clean,
                    "requestedCurrency": currency,
                })));
            }
            if let Some(ref m_id) = merchant_id {
                if let Some(global_id) = self
                    .by_rail_ident
                    .get(&(
                        input.rail_code.to_owned(),
                        clean.clone(),
                        None,
                        plane.clone(),
                        currency.clone(),
                    ))
                    .cloned()
                {
                    if let Some(new_id) = self.materialize_for_merchant(&global_id, m_id) {
                        return Ok(new_id);
                    }
                }
            }
            if let Some(id) = self
                .by_gateway_ident
                .get(&(
                    input.gateway_code.to_owned(),
                    clean.clone(),
                    merchant_id.clone(),
                    plane.clone(),
                    currency.clone(),
                ))
                .cloned()
            {
                return Ok(id);
            }
            if let Some(ref m_id) = merchant_id {
                if let Some(global_id) = self
                    .by_gateway_ident
                    .get(&(
                        input.gateway_code.to_owned(),
                        clean.clone(),
                        None,
                        plane.clone(),
                        currency.clone(),
                    ))
                    .cloned()
                {
                    if let Some(new_id) = self.materialize_for_merchant(&global_id, m_id) {
                        return Ok(new_id);
                    }
                }
            }
            if fast_accounts_enabled() {
                let reused = self
                    .id_order
                    .iter()
                    .find(|id| {
                        self.accounts_by_id.get(*id).is_some_and(|acc| {
                            acc.rail_code == input.rail_code
                                && acc.execution_plane == plane
                                && normalized_currency(Some(&acc.currency))
                                    .unwrap_or_else(|| "LYD".to_owned())
                                    == currency
                                && acc.status == "ACTIVE"
                                && acc.merchant_id == merchant_id
                        })
                    })
                    .cloned()
                    .or_else(|| {
                        merchant_id.as_ref().and_then(|_| {
                            self.id_order
                                .iter()
                                .find(|id| {
                                    self.accounts_by_id.get(*id).is_some_and(|acc| {
                                        acc.rail_code == input.rail_code
                                            && acc.execution_plane == plane
                                            && normalized_currency(Some(&acc.currency))
                                                .unwrap_or_else(|| "LYD".to_owned())
                                                == currency
                                            && acc.status == "ACTIVE"
                                            && acc.merchant_id.is_none()
                                    })
                                })
                                .cloned()
                        })
                    });
                if let Some(id) = reused {
                    return Ok(id);
                }
            }
            let now = now_iso();
            let id = uuid_v7();
            let (instrument_type, pin) = adhoc_instrument_spec(input.rail_code);
            let created = Account {
                id: id.clone(),
                rail_code: input.rail_code.to_owned(),
                execution_plane: plane.clone(),
                gateway_code: input.gateway_code.to_owned(),
                merchant_id,
                instrument_type: instrument_type.to_owned(),
                identifier: clean.clone(),
                holder_name: format!("Ad-hoc Test Account ({clean})"),
                secret_pin: pin.to_owned(),
                expiry: Some("12/28".to_owned()),
                currency: currency.clone(),
                available_balance_lyd: "2500.0000".to_owned(),
                reserved_balance_lyd: "0.0000".to_owned(),
                daily_limit_lyd: "5000.0000".to_owned(),
                daily_spent_lyd: "0.0000".to_owned(),
                daily_spent_date: Some(today.to_owned()),
                status: "ACTIVE".to_owned(),
                static_otp: None,
                preset_fault: None,
                notes: Some("Auto-created on checkout".to_owned()),
                created_at: now.clone(),
                updated_at: now,
            };
            self.insert_account(created);
            return Ok(id);
        }

        let fallback = self
            .id_order
            .iter()
            .find(|id| {
                self.accounts_by_id.get(*id).is_some_and(|acc| {
                    (acc.rail_code == input.rail_code || acc.gateway_code == input.gateway_code)
                        && acc.execution_plane == plane
                        && normalized_currency(Some(&acc.currency))
                            .unwrap_or_else(|| "LYD".to_owned())
                            == currency
                        && acc.status == "ACTIVE"
                        && acc.merchant_id == merchant_id
                })
            })
            .cloned()
            .or_else(|| {
                merchant_id.as_ref().and_then(|_| {
                    self.id_order
                        .iter()
                        .find(|id| {
                            self.accounts_by_id.get(*id).is_some_and(|acc| {
                                (acc.rail_code == input.rail_code
                                    || acc.gateway_code == input.gateway_code)
                                    && acc.execution_plane == plane
                                    && normalized_currency(Some(&acc.currency))
                                        .unwrap_or_else(|| "LYD".to_owned())
                                        == currency
                                    && acc.status == "ACTIVE"
                                    && acc.merchant_id.is_none()
                            })
                        })
                        .cloned()
                })
            });
        fallback.ok_or_else(|| {
            ApiError::new(
                409,
                "FAKE_ACCOUNT_NOT_FOUND",
                format!("No fake account available for rail={}", input.rail_code),
            )
        })
    }
}

pub struct ShardedTxStore {
    tx_shards: Vec<RwLock<TxShard>>,
    by_provider_ref: Vec<RwLock<HashMap<String, String>>>,
    by_network_ref: Vec<RwLock<HashMap<String, String>>>,
    by_id: Vec<RwLock<HashMap<String, String>>>,
    refunds: Mutex<HashMap<String, StoredRefund>>,
    pub in_memory_accounts: AccountCache,
}

impl ShardedTxStore {
    #[must_use]
    pub fn new(accounts: Vec<Account>) -> Self {
        let mut tx_shards = Vec::with_capacity(NUM_SHARDS);
        let mut by_provider_ref = Vec::with_capacity(NUM_SHARDS);
        let mut by_network_ref = Vec::with_capacity(NUM_SHARDS);
        let mut by_id = Vec::with_capacity(NUM_SHARDS);
        for _ in 0..NUM_SHARDS {
            tx_shards.push(RwLock::new(TxShard::default()));
            by_provider_ref.push(RwLock::new(HashMap::new()));
            by_network_ref.push(RwLock::new(HashMap::new()));
            by_id.push(RwLock::new(HashMap::new()));
        }
        Self {
            tx_shards,
            by_provider_ref,
            by_network_ref,
            by_id,
            refunds: Mutex::new(HashMap::new()),
            in_memory_accounts: AccountCache::from_accounts(accounts),
        }
    }

    /// Locks the in-memory refund identity table. Holding this guard while checking replay,
    /// applying the transaction patch/account effect and persisting the refund response makes
    /// memory-mode idempotency atomic like the PostgreSQL `fake_refunds` transaction.
    pub fn lock_refund_mutation(&self) -> ApiResult<MutexGuard<'_, HashMap<String, StoredRefund>>> {
        self.refunds.lock().map_err(|_| {
            ApiError::new(
                500,
                "REFUND_STORE_LOCK_POISONED",
                "The in-memory refund store lock is poisoned",
            )
        })
    }

    pub fn get_by_reference(
        &self,
        gateway_code: &str,
        execution_plane: &str,
        reference: &str,
    ) -> Option<Transaction> {
        let ref_key = make_ref_key(gateway_code, execution_plane, reference);
        let idx = shard_index(&ref_key);
        if let Ok(shard) = self.tx_shards[idx].read() {
            if let Some(tx) = shard.by_our_ref.get(&ref_key) {
                return Some(tx.clone());
            }
        }
        if let Some(our_key) = self.by_provider_ref[idx]
            .read()
            .ok()
            .and_then(|map| map.get(&ref_key).cloned())
        {
            let our_idx = shard_index(&our_key);
            if let Ok(shard) = self.tx_shards[our_idx].read() {
                if let Some(tx) = shard.by_our_ref.get(&our_key) {
                    return Some(tx.clone());
                }
            }
        }
        if let Some(our_key) = self.by_network_ref[idx]
            .read()
            .ok()
            .and_then(|map| map.get(&ref_key).cloned())
        {
            let our_idx = shard_index(&our_key);
            if let Ok(shard) = self.tx_shards[our_idx].read() {
                if let Some(tx) = shard.by_our_ref.get(&our_key) {
                    return Some(tx.clone());
                }
            }
        }
        None
    }

    pub fn upsert(&self, tx: Transaction) {
        let our_key = make_ref_key(&tx.gateway_code, &tx.execution_plane, &tx.our_reference);
        let provider_key = make_ref_key(
            &tx.gateway_code,
            &tx.execution_plane,
            &tx.provider_reference,
        );
        let network_key = tx
            .network_reference
            .as_deref()
            .map(|nr| make_ref_key(&tx.gateway_code, &tx.execution_plane, nr));
        let id = tx.id.clone();

        let evicted = {
            let Ok(mut shard) = self.tx_shards[shard_index(&our_key)].write() else {
                return;
            };
            shard.insert_or_update(our_key.clone(), tx)
        };

        if let Ok(mut map) = self.by_provider_ref[shard_index(&provider_key)].write() {
            map.insert(provider_key, our_key.clone());
        }
        if let Some(net_key) = network_key {
            if let Ok(mut map) = self.by_network_ref[shard_index(&net_key)].write() {
                map.insert(net_key, our_key.clone());
            }
        }
        if let Ok(mut map) = self.by_id[shard_index(&id)].write() {
            map.insert(id, our_key);
        }

        self.cleanup_evicted(evicted);
    }

    pub fn apply_patch(
        &self,
        gateway_code: &str,
        execution_plane: &str,
        our_reference: &str,
        patch: &[(&str, Value)],
    ) -> ApiResult<Option<Transaction>> {
        self.apply_patch_checked(
            gateway_code,
            execution_plane,
            our_reference,
            None,
            None,
            patch,
        )
    }

    /// Compare-and-swap variant of [`Self::apply_patch`]: when the patch updates `status`, the
    /// current status (and, for status+settled patches, the current settled amount) must match
    /// the values read before handler execution, mirroring `apply_patch_conn` on PostgreSQL.
    pub fn apply_patch_checked(
        &self,
        gateway_code: &str,
        execution_plane: &str,
        our_reference: &str,
        expected_status: Option<&str>,
        expected_settled: Option<&str>,
        patch: &[(&str, Value)],
    ) -> ApiResult<Option<Transaction>> {
        if patch.is_empty() {
            return Ok(self.get_by_reference(gateway_code, execution_plane, our_reference));
        }
        let our_key = make_ref_key(gateway_code, execution_plane, our_reference);
        let idx = shard_index(&our_key);
        let mut new_provider_key: Option<String> = None;
        let mut new_network_key: Option<String> = None;
        let updated = {
            let mut shard = self.tx_shards[idx].write().map_err(|_| {
                ApiError::new(
                    500,
                    "TX_STORE_LOCK_POISONED",
                    "In-memory transaction shard lock is poisoned",
                )
            })?;
            let Some(tx) = shard.by_our_ref.get_mut(&our_key) else {
                return Ok(None);
            };
            if let Some(expected) = expected_status {
                let updates_status = patch.iter().any(|(name, _)| *name == "status");
                if updates_status {
                    let includes_settled =
                        patch.iter().any(|(name, _)| *name == "settled_amount_lyd");
                    if tx.status != expected
                        || (includes_settled
                            && tx.settled_amount_lyd.as_deref() != expected_settled)
                    {
                        return Err(ApiError::new(
                            409,
                            "INVALID_STATE",
                            "Concurrent transaction state transition rejected; refresh the transaction status",
                        ));
                    }
                }
            }
            apply_patch_to_tx(tx, patch)?;
            for &(column, _) in patch {
                if column == "provider_reference" {
                    new_provider_key = Some(make_ref_key(
                        &tx.gateway_code,
                        &tx.execution_plane,
                        &tx.provider_reference,
                    ));
                } else if column == "network_reference" {
                    new_network_key = tx
                        .network_reference
                        .as_deref()
                        .map(|nr| make_ref_key(&tx.gateway_code, &tx.execution_plane, nr));
                }
            }
            tx.clone()
        };

        if let Some(prov_key) = new_provider_key {
            if let Ok(mut map) = self.by_provider_ref[shard_index(&prov_key)].write() {
                map.insert(prov_key, our_key.clone());
            }
        }
        if let Some(net_key) = new_network_key {
            if let Ok(mut map) = self.by_network_ref[shard_index(&net_key)].write() {
                map.insert(net_key, our_key);
            }
        }
        Ok(Some(updated))
    }

    pub fn reserve_account_funds(&self, today: &str, input: &Reserve<'_>) -> ApiResult<HoldResult> {
        self.in_memory_accounts.reserve_account_funds(today, input)
    }

    pub fn apply_account_outcome(&self, today: &str, transaction_id: &str, status: &str) {
        self.in_memory_accounts
            .apply_account_outcome(today, transaction_id, status);
    }

    pub fn apply_account_refund(&self, transaction_id: &str, amount_lyd: &str) {
        self.in_memory_accounts
            .apply_account_refund(transaction_id, amount_lyd);
    }

    fn cleanup_evicted(&self, evicted: Vec<EvictedRefs>) {
        for item in evicted {
            if let Ok(mut map) = self.by_id[shard_index(&item.id)].write() {
                map.remove(&item.id);
            }
            if let Ok(mut map) = self.by_provider_ref[shard_index(&item.provider_key)].write() {
                map.remove(&item.provider_key);
            }
            if let Some(net_key) = item.network_key {
                if let Ok(mut map) = self.by_network_ref[shard_index(&net_key)].write() {
                    map.remove(&net_key);
                }
            }
        }
    }
}

fn opt_str(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

fn req_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn apply_patch_to_tx(tx: &mut Transaction, patch: &[(&str, Value)]) -> ApiResult<()> {
    for (column, value) in patch {
        match *column {
            "gateway_code" => tx.gateway_code = req_str(value),
            "rail_code" => tx.rail_code = req_str(value),
            "execution_plane" => tx.execution_plane = req_str(value),
            "env" => tx.env = req_str(value),
            "our_reference" => tx.our_reference = req_str(value),
            "provider_reference" => tx.provider_reference = req_str(value),
            "network_reference" => tx.network_reference = opt_str(value),
            "idempotency_key" => tx.idempotency_key = opt_str(value),
            "requested_amount_wire" => tx.requested_amount_wire = req_str(value),
            "normalized_amount_lyd" => tx.normalized_amount_lyd = req_str(value),
            "settled_amount_lyd" => tx.settled_amount_lyd = opt_str(value),
            "gateway_fee_lyd" => tx.gateway_fee_lyd = req_str(value),
            "currency" => tx.currency = req_str(value),
            "collection_mode" => tx.collection_mode = req_str(value),
            "customer_identifier_masked" => tx.customer_identifier_masked = opt_str(value),
            "expected_otp" => tx.expected_otp = opt_str(value),
            "merchant_id" => tx.merchant_id = opt_str(value),
            "qr_payload" => tx.qr_payload = opt_str(value),
            "deep_link_url" => tx.deep_link_url = opt_str(value),
            "redirect_url" => tx.redirect_url = opt_str(value),
            "account_id" => tx.account_id = opt_str(value),
            "held_amount_lyd" => tx.held_amount_lyd = opt_str(value),
            "status" => tx.status = req_str(value),
            "assigned_fail_phase" => tx.assigned_fail_phase = opt_str(value),
            "assigned_failure_mode" => tx.assigned_failure_mode = opt_str(value),
            "inquiry_override_status" => tx.inquiry_override_status = opt_str(value),
            "return_url" => tx.return_url = opt_str(value),
            "cancel_url" => tx.cancel_url = opt_str(value),
            "webhook_url" => tx.webhook_url = opt_str(value),
            "is_seeded_historical" => {
                tx.is_seeded_historical = value.as_i64().unwrap_or(0);
            }
            other => {
                return Err(ApiError::new(
                    500,
                    "INVALID_UPDATE_COLUMN",
                    format!("unknown transaction column '{other}'"),
                ));
            }
        }
    }
    tx.updated_at = now_iso();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_tx(our_ref: &str, status: &str) -> Transaction {
        let now = now_iso();
        Transaction {
            id: uuid_v7(),
            gateway_code: "moamalat".to_owned(),
            rail_code: "moamalat".to_owned(),
            execution_plane: "SANDBOX".to_owned(),
            env: "sandbox".to_owned(),
            our_reference: our_ref.to_owned(),
            provider_reference: format!("PROV-{our_ref}"),
            network_reference: Some(format!("NET-{our_ref}")),
            idempotency_key: None,
            requested_amount_wire: "10.0000".to_owned(),
            normalized_amount_lyd: "10.0000".to_owned(),
            settled_amount_lyd: None,
            gateway_fee_lyd: "0.0000".to_owned(),
            currency: "LYD".to_owned(),
            collection_mode: "REDIRECT".to_owned(),
            customer_identifier_masked: None,
            expected_otp: Some("123456".to_owned()),
            merchant_id: None,
            qr_payload: None,
            deep_link_url: None,
            redirect_url: None,
            account_id: None,
            held_amount_lyd: None,
            status: status.to_owned(),
            assigned_fail_phase: None,
            assigned_failure_mode: None,
            inquiry_override_status: None,
            return_url: None,
            cancel_url: None,
            webhook_url: None,
            is_seeded_historical: 0,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    fn sample_account(identifier: &str, available: &str, limit: &str, status: &str) -> Account {
        let now = now_iso();
        Account {
            id: uuid_v7(),
            rail_code: "moamalat".to_owned(),
            execution_plane: "SANDBOX".to_owned(),
            gateway_code: "moamalat".to_owned(),
            merchant_id: None,
            instrument_type: "CARD".to_owned(),
            identifier: identifier.to_owned(),
            holder_name: "Test User".to_owned(),
            secret_pin: "123".to_owned(),
            expiry: Some("12/28".to_owned()),
            currency: "LYD".to_owned(),
            available_balance_lyd: available.to_owned(),
            reserved_balance_lyd: "0.0000".to_owned(),
            daily_limit_lyd: limit.to_owned(),
            daily_spent_lyd: "0.0000".to_owned(),
            daily_spent_date: Some("2026-12-07".to_owned()),
            status: status.to_owned(),
            static_otp: Some("654321".to_owned()),
            preset_fault: None,
            notes: None,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    #[test]
    fn upsert_lookup_and_apply_patch_work_across_references() {
        let store = ShardedTxStore::new(vec![]);
        let tx = sample_tx("REF-1", "PENDING");
        store.upsert(tx.clone());

        assert_eq!(
            store
                .get_by_reference("moamalat", "SANDBOX", "REF-1")
                .unwrap()
                .id,
            tx.id
        );
        assert_eq!(
            store
                .get_by_reference("moamalat", "SANDBOX", "PROV-REF-1")
                .unwrap()
                .id,
            tx.id
        );
        assert_eq!(
            store
                .get_by_reference("moamalat", "SANDBOX", "NET-REF-1")
                .unwrap()
                .id,
            tx.id
        );
        assert!(store
            .get_by_reference("sadad", "SANDBOX", "REF-1")
            .is_none());
        assert!(store
            .get_by_reference("moamalat", "LIVE", "REF-1")
            .is_none());

        let updated = store
            .apply_patch(
                "moamalat",
                "SANDBOX",
                "REF-1",
                &[
                    ("status", json!("PAID")),
                    ("network_reference", json!("NET-UPDATED")),
                ],
            )
            .expect("patch")
            .expect("present");
        assert_eq!(updated.status, "PAID");
        assert_eq!(
            store
                .get_by_reference("moamalat", "SANDBOX", "NET-UPDATED")
                .unwrap()
                .status,
            "PAID"
        );
    }

    #[test]
    fn shard_evicts_terminal_entries_above_limit() {
        let store = ShardedTxStore::new(vec![]);
        // Force 4100 terminal entries into shard 0 by picking keys that hash to shard 0.
        let mut inserted = Vec::new();
        let mut i = 0usize;
        while inserted.len() < MAX_SHARD_ENTRIES + 5 {
            let ref_id = format!("EVICT-{i}");
            let key = make_ref_key("moamalat", "SANDBOX", &ref_id);
            if shard_index(&key) == 0 {
                store.upsert(sample_tx(&ref_id, "PAID"));
                inserted.push(ref_id);
            }
            i += 1;
        }
        let shard_len = store.tx_shards[0].read().unwrap().by_our_ref.len();
        assert_eq!(shard_len, MAX_SHARD_ENTRIES);
        assert!(store
            .get_by_reference("moamalat", "SANDBOX", &inserted[0])
            .is_none());
        assert!(store
            .get_by_reference("moamalat", "SANDBOX", inserted.last().unwrap())
            .is_some());
    }

    #[test]
    fn account_cache_enforces_status_balance_limit_and_outcome() {
        let store = ShardedTxStore::new(vec![
            sample_account("ACC-OK", "100.0000", "50.0000", "ACTIVE"),
            sample_account("ACC-FRZ", "100.0000", "50.0000", "FROZEN"),
        ]);

        let frozen = store
            .reserve_account_funds(
                "2026-12-07",
                &Reserve {
                    rail_code: "moamalat",
                    gateway_code: "moamalat",
                    identifier: Some("ACC-FRZ"),
                    transaction_id: "tx-frz",
                    amount_lyd: "10.0000",
                    merchant_id: None,
                    currency: None,
                    execution_plane: None,
                },
            )
            .expect("frozen");
        assert!(!frozen.allowed);
        assert_eq!(frozen.decline_code, Some("ACCOUNT_FROZEN"));

        let over_limit = store
            .reserve_account_funds(
                "2026-12-07",
                &Reserve {
                    rail_code: "moamalat",
                    gateway_code: "moamalat",
                    identifier: Some("ACC-OK"),
                    transaction_id: "tx-lim",
                    amount_lyd: "60.0000",
                    merchant_id: None,
                    currency: None,
                    execution_plane: None,
                },
            )
            .expect("limit");
        assert!(!over_limit.allowed);
        assert_eq!(over_limit.decline_code, Some("LIMIT_EXCEEDED"));

        let ok = store
            .reserve_account_funds(
                "2026-12-07",
                &Reserve {
                    rail_code: "moamalat",
                    gateway_code: "moamalat",
                    identifier: Some("ACC-OK"),
                    transaction_id: "tx-ok",
                    amount_lyd: "30.0000",
                    merchant_id: None,
                    currency: None,
                    execution_plane: None,
                },
            )
            .expect("ok");
        assert!(ok.allowed);
        assert_eq!(ok.account.available_balance_lyd, "70.0000");
        assert_eq!(ok.account.reserved_balance_lyd, "30.0000");
        assert_eq!(ok.account.static_otp.as_deref(), Some("654321"));

        store.apply_account_outcome("2026-12-07", "tx-ok", "PAID");

        let next = store
            .reserve_account_funds(
                "2026-12-07",
                &Reserve {
                    rail_code: "moamalat",
                    gateway_code: "moamalat",
                    identifier: Some("ACC-OK"),
                    transaction_id: "tx-ok-2",
                    amount_lyd: "25.0000",
                    merchant_id: None,
                    currency: None,
                    execution_plane: None,
                },
            )
            .expect("next");
        assert!(!next.allowed);
        assert_eq!(next.decline_code, Some("LIMIT_EXCEEDED"));
    }
}
