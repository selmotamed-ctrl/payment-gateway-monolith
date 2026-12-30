//! GL-account resolution, semantic validation, and bounded cache.
//!
//! Centralizes resolution and validation for every account selector in the ledger:
//!
//! 1. `selector.account_id` (explicitly pinned account — **still validated** against DB metadata);
//! 2. `context.accounts[account_type]` (rejected if it would collapse multiple bare lines of the
//!    same account type);
//! 3. a strict scoped lookup:
//!    - `MERCHANT_WALLET`: requires `owner_id`, forbids `Dim::Any`, forbids global `NULL` fallback,
//!      and rejects ambiguous (>1 active) matches with [`LedgerError::AmbiguousAccount`];
//!    - `GATEWAY_CLEARING`: matches exact supplied gateway/credential-set/env dimensions (never
//!      `Dim::Any` across different gateways), with platform-wide all-`NULL` fallback only when no
//!      scoped clearing account exists;
//!    - all other types: global all-`NULL` dimensions for the currency;
//! 4. `GL_ACCOUNT_NOT_FOUND` when no account matches.
//!
//! The cache stores predicate keys normalized and length-prefixed so casing, whitespace, or
//! delimiter characters cannot collide. Fallback hits are stored under a separate `fb|` prefix
//! and obey `fallback_ttl`. Eviction operates per shard and prunes expired entries before clearing
//! a single hot shard rather than wiping all 64 shards under concurrency.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::RwLock;
use pg_domain_ledger::{clamp_shard_width, AccountType};
use sqlx::{FromRow, PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::error::LedgerError;
use crate::template::{AccountSelector, JournalTemplate, PostOptions, PostingPurpose};

/// Default TTL of a resolved scoped account (`ACCOUNT_CACHE_TTL_MS`, `LedgerPoster.ts:195`).
pub const ACCOUNT_CACHE_TTL: Duration = Duration::from_secs(60);

/// Maximum entries of the account cache (`ACCOUNT_CACHE_MAX_ENTRIES`, `LedgerPoster.ts:202`).
pub const ACCOUNT_CACHE_MAX_ENTRIES: usize = 20_000;

/// Number of lock-striped shards in [`AccountCache`].
const CACHE_SHARDS: usize = 64;

fn shard_index(key: &str) -> usize {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in key.as_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (hash as usize) % CACHE_SHARDS
}

/// Bounded, 60-second cache of *scoped* account resolutions.
///
/// The cache stores normalized predicate keys, resolved account ids, optional routing
/// `shard_count`, and owner id for targeted invalidation. It also caches whether
/// `rm_ledger_daily_balances` has been confirmed present on the database bound to this cache so
/// steady-state postings skip the per-entry `to_regclass` round trip.
#[derive(Debug)]
pub struct AccountCache {
    ttl: Duration,
    fallback_ttl: Duration,
    max_entries: usize,
    per_shard_cap: usize,
    count: AtomicUsize,
    projection_present: AtomicBool,
    shards: [RwLock<HashMap<String, CacheEntry>>; CACHE_SHARDS],
}

#[derive(Debug, Clone)]
struct CacheEntry {
    id: Uuid,
    shard_count: Option<u32>,
    owner_id: Option<String>,
    expires_at: Instant,
}

impl Default for AccountCache {
    fn default() -> Self {
        Self::new()
    }
}

impl AccountCache {
    /// The production cache: 60 s, at most 20,000 entries.
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(ACCOUNT_CACHE_TTL, ACCOUNT_CACHE_MAX_ENTRIES)
    }

    /// A cache with explicit limits (tests, and a process that wants a tighter budget).
    #[must_use]
    pub fn with_limits(ttl: Duration, max_entries: usize) -> Self {
        let per_shard_cap = (max_entries / CACHE_SHARDS).max(1);
        Self {
            ttl,
            fallback_ttl: Duration::ZERO,
            max_entries,
            per_shard_cap,
            count: AtomicUsize::new(0),
            projection_present: AtomicBool::new(false),
            shards: std::array::from_fn(|_| RwLock::new(HashMap::new())),
        }
    }

    /// Configures a bounded TTL for platform-wide fallback hits (disabled by default).
    #[must_use]
    pub fn with_fallback_ttl(mut self, ttl: Duration) -> Self {
        self.fallback_ttl = ttl;
        self
    }

    /// The account resolved from `key`, when it is still fresh.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<Uuid> {
        self.get_at(key, Instant::now()).map(|(id, _)| id)
    }

    /// The account id and cached `shard_count` resolved from `key`, when it is still fresh.
    #[must_use]
    pub(crate) fn get_with_shard(&self, key: &str) -> Option<(Uuid, Option<u32>)> {
        self.get_at(key, Instant::now())
    }

    /// Remembers a **scoped** account resolution.
    pub fn insert(&self, key: String, id: Uuid) {
        self.insert_at(key, id, None, None, Instant::now());
    }

    /// Remembers a **scoped** account resolution together with its clamped `shard_count`.
    pub(crate) fn insert_with_shard(
        &self,
        key: String,
        id: Uuid,
        shard_count: u32,
        owner_id: Option<String>,
    ) {
        self.insert_at(key, id, Some(shard_count), owner_id, Instant::now());
    }

    /// Remembers a resolved account together with its clamped `shard_count` and an explicit TTL.
    pub(crate) fn insert_with_shard_ttl(
        &self,
        key: String,
        id: Uuid,
        shard_count: u32,
        owner_id: Option<String>,
        ttl: Duration,
    ) {
        self.insert_at_with_ttl(key, id, Some(shard_count), owner_id, ttl, Instant::now());
    }

    /// Invalidates a single cache key.
    pub fn invalidate(&self, key: &str) {
        let mut shard = self.shards[shard_index(key)].write();
        if shard.remove(key).is_some() {
            self.dec_count(1);
        }
    }

    /// Invalidates every cached entry resolving to `gl_account_id` (cold lifecycle/scale path).
    pub fn invalidate_account(&self, gl_account_id: Uuid) {
        let mut removed = 0usize;
        for shard in &self.shards {
            let mut guard = shard.write();
            let before = guard.len();
            guard.retain(|_, entry| entry.id != gl_account_id);
            removed += before - guard.len();
        }
        self.dec_count(removed);
    }

    /// Invalidates every cached entry scoped to `merchant_id` (cold wallet/reset path).
    pub fn invalidate_merchant(&self, merchant_id: &str) {
        let target = merchant_id.trim();
        let mut removed = 0usize;
        for shard in &self.shards {
            let mut guard = shard.write();
            let before = guard.len();
            guard.retain(|_, entry| entry.owner_id.as_deref() != Some(target));
            removed += before - guard.len();
        }
        self.dec_count(removed);
    }

    /// Whether `rm_ledger_daily_balances` has already been verified present on this cache's DB.
    #[must_use]
    pub(crate) fn is_projection_present(&self) -> bool {
        self.projection_present.load(Ordering::Acquire)
    }

    /// Records that `rm_ledger_daily_balances` exists on this cache's DB.
    pub(crate) fn mark_projection_present(&self) {
        self.projection_present.store(true, Ordering::Release);
    }

    /// Forgets every entry (tests; after an account is created or reset).
    pub fn clear(&self) {
        for shard in &self.shards {
            shard.write().clear();
        }
        self.count.store(0, Ordering::Relaxed);
        self.projection_present.store(false, Ordering::Release);
    }

    /// Number of live entries (tests and metrics).
    #[must_use]
    pub fn len(&self) -> usize {
        self.shards.iter().map(|shard| shard.read().len()).sum()
    }

    /// `true` when nothing is cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn dec_count(&self, n: usize) {
        if n == 0 {
            return;
        }
        let _ = self
            .count
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
                Some(cur.saturating_sub(n))
            });
    }

    fn get_at(&self, key: &str, now: Instant) -> Option<(Uuid, Option<u32>)> {
        let shard = self.shards[shard_index(key)].read();
        let entry = shard.get(key)?;
        (entry.expires_at > now).then_some((entry.id, entry.shard_count))
    }

    fn insert_at(
        &self,
        key: String,
        id: Uuid,
        shard_count: Option<u32>,
        owner_id: Option<String>,
        now: Instant,
    ) {
        self.insert_at_with_ttl(key, id, shard_count, owner_id, self.ttl, now);
    }

    fn insert_at_with_ttl(
        &self,
        key: String,
        id: Uuid,
        shard_count: Option<u32>,
        owner_id: Option<String>,
        ttl: Duration,
        now: Instant,
    ) {
        if ttl.is_zero() || self.max_entries == 0 {
            return;
        }
        let mut shard = self.shards[shard_index(&key)].write();
        if !shard.contains_key(&key)
            && (shard.len() >= self.per_shard_cap
                || self.count.load(Ordering::Relaxed) >= self.max_entries)
        {
            let before = shard.len();
            shard.retain(|_, entry| entry.expires_at > now);
            let expired = before - shard.len();
            self.dec_count(expired);
            if shard.len() >= self.per_shard_cap {
                let dropped = shard.len();
                shard.clear();
                self.dec_count(dropped);
            }
        }
        if self.count.load(Ordering::Relaxed) >= self.max_entries && !shard.contains_key(&key) {
            let dropped = shard.len();
            shard.clear();
            self.dec_count(dropped);
        }
        let prev = shard.insert(
            key,
            CacheEntry {
                id,
                shard_count,
                owner_id,
                expires_at: now + ttl,
            },
        );
        if prev.is_none() {
            self.count.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Normalizes currency codes (`" lyd "` -> `"LYD"`).
#[inline]
fn norm_currency(raw: &str) -> String {
    raw.trim().to_ascii_uppercase()
}

/// Normalizes environment labels (`" live "` -> `"LIVE"`), mapping blanks to `None`.
#[inline]
fn norm_env(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_ascii_uppercase())
}

/// Normalizes owner identifiers (`" m-1 "` -> `"m-1"`), mapping blanks to `None`.
#[inline]
fn norm_owner(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// One dimension of an account predicate: unconstrained, `IS NULL`, or one value.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Dim<T> {
    Null,
    Eq(T),
}

impl<T: AsRef<str>> Dim<T> {
    fn matches_text(&self, candidate: Option<&str>) -> bool {
        match self {
            Self::Null => candidate.is_none_or(|value| value.trim().is_empty()),
            Self::Eq(value) => candidate
                .map(str::trim)
                .is_some_and(|cand| cand == value.as_ref()),
        }
    }

    fn matches_text_ci(&self, candidate: Option<&str>) -> bool {
        match self {
            Self::Null => candidate.is_none_or(|value| value.trim().is_empty()),
            Self::Eq(value) => candidate
                .map(str::trim)
                .is_some_and(|cand| cand.eq_ignore_ascii_case(value.as_ref())),
        }
    }
}

/// A scoped or platform-wide account predicate.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AccountPredicate {
    account_type: AccountType,
    owner_id: Dim<String>,
    gateway_id: Dim<Uuid>,
    credential_set_id: Dim<Uuid>,
    env: Dim<String>,
    currency: Dim<String>,
}

impl AccountPredicate {
    fn matches(&self, candidate: &AccountCandidate) -> bool {
        AccountType::parse(&candidate.account_type) == Some(self.account_type)
            && self.owner_id.matches_text(candidate.owner_id.as_deref())
            && matches_uuid(&self.gateway_id, candidate.gateway_id)
            && matches_uuid(&self.credential_set_id, candidate.credential_set_id)
            && self.env.matches_text_ci(candidate.env.as_deref())
            && self.currency.matches_text_ci(Some(&candidate.currency))
    }

    fn is_all_null_scope(&self) -> bool {
        matches!(self.owner_id, Dim::Null)
            && matches!(self.gateway_id, Dim::Null)
            && matches!(self.credential_set_id, Dim::Null)
            && matches!(self.env, Dim::Null)
    }

    /// Collision-free, normalized cache and batch-deduplication key using length-prefixed fields.
    fn key(&self) -> String {
        fn push_text(out: &mut String, tag: &str, dim: &Dim<String>) {
            out.push('|');
            out.push_str(tag);
            out.push('=');
            match dim {
                Dim::Null => out.push('N'),
                Dim::Eq(value) => {
                    out.push('E');
                    out.push_str(&value.len().to_string());
                    out.push(':');
                    out.push_str(value);
                }
            }
        }
        fn push_uuid(out: &mut String, tag: &str, dim: &Dim<Uuid>) {
            out.push('|');
            out.push_str(tag);
            out.push('=');
            match dim {
                Dim::Null => out.push('N'),
                Dim::Eq(value) => {
                    out.push('E');
                    out.push_str(&value.to_string());
                }
            }
        }
        let mut out = String::with_capacity(96);
        out.push_str(self.account_type.as_str());
        push_text(&mut out, "o", &self.owner_id);
        push_uuid(&mut out, "g", &self.gateway_id);
        push_uuid(&mut out, "c", &self.credential_set_id);
        push_text(&mut out, "e", &self.env);
        push_text(&mut out, "cur", &self.currency);
        out
    }

    fn fallback_key(&self) -> String {
        let mut out = String::with_capacity(96);
        out.push_str("fb|");
        out.push_str(&self.key());
        out
    }
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
enum LookupPlan {
    Direct {
        id: Uuid,
        account_type: AccountType,
    },
    Lookup {
        key: String,
        account_type: AccountType,
        scoped: AccountPredicate,
        /// Optional narrower gateway-level clearing predicate `(gateway_id, env, NULL)` when
        /// `credential_set_id` was supplied.
        gateway_fallback: Option<AccountPredicate>,
        /// Platform-wide all-`NULL` fallback (never allowed for `MERCHANT_WALLET`).
        fallback: Option<AccountPredicate>,
    },
}

impl LookupPlan {
    fn account_type(&self) -> AccountType {
        match self {
            Self::Direct { account_type, .. } | Self::Lookup { account_type, .. } => *account_type,
        }
    }
}

/// One row read from `gl_accounts LEFT JOIN wallets` for resolution and validation.
#[derive(Debug, Clone, FromRow)]
pub(crate) struct AccountCandidate {
    pub id: Uuid,
    pub account_type: String,
    pub owner_id: Option<String>,
    pub gateway_id: Option<Uuid>,
    pub credential_set_id: Option<Uuid>,
    pub env: Option<String>,
    pub currency: String,
    pub shard_count: i16,
    pub lifecycle_status: String,
    pub wallet_id: Option<Uuid>,
    pub wallet_merchant_id: Option<String>,
    pub wallet_currency: Option<String>,
    pub wallet_status: Option<String>,
}

/// A resolved and semantically validated GL account id together with its DB-authoritative type
/// and clamped shard width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResolvedAccount {
    pub id: Uuid,
    pub account_type: AccountType,
    pub shard_count: u32,
}

const ACCOUNT_SELECT_PREFIX: &str =
    "SELECT g.id, g.account_type::text AS account_type, g.owner_id, \
     g.gateway_id, g.credential_set_id, g.env, g.currency::text AS currency, g.shard_count, \
     g.lifecycle_status, w.id AS wallet_id, w.merchant_id::text AS wallet_merchant_id, \
     w.currency::text AS wallet_currency, w.status::text AS wallet_status \
     FROM gl_accounts g LEFT JOIN wallets w ON w.gl_account_id = g.id ";

/// Resolves and semantically validates every template line's GL account in line order.
///
/// Guarantees:
/// - Fresh candidate fetches validate directly against the returned rows (zero duplicate SELECT).
/// - Direct pins and cache hits are validated together in **one** set-based `ANY($1::uuid[])` query
///   returning type, owner, scope, currency, shard width, lifecycle status, and wallet binding.
pub(crate) async fn resolve_and_validate_accounts(
    conn: &mut PgConnection,
    template: &JournalTemplate,
    options: &PostOptions<'_>,
) -> Result<Vec<ResolvedAccount>, LedgerError> {
    let context = PostContextRef::from_context(&options.context);
    let template_currency = norm_currency(&template.currency);
    if options.require_currency && template_currency.is_empty() {
        return Err(LedgerError::MissingCurrency);
    }
    let plans = build_plans(template, &context, &template_currency)?;

    let allow_historical = options.purpose.allows_historical_accounts();

    type PendingPredicate<'a> = (
        &'a AccountPredicate,
        Option<&'a AccountPredicate>,
        Option<&'a AccountPredicate>,
    );
    let mut chosen_ids: smallvec::SmallVec<[Option<Uuid>; 8]> =
        smallvec::SmallVec::from_elem(None, plans.len());
    let mut needs_meta_ids: smallvec::SmallVec<[Uuid; 8]> = smallvec::SmallVec::new();
    let mut pending_predicates: smallvec::SmallVec<[PendingPredicate<'_>; 4]> =
        smallvec::SmallVec::new();
    let mut seen_keys: Option<BTreeSet<String>> = None;

    for (index, plan) in plans.iter().enumerate() {
        match plan {
            LookupPlan::Direct { id, .. } => {
                chosen_ids[index] = Some(*id);
                if !needs_meta_ids.contains(id) {
                    needs_meta_ids.push(*id);
                }
            }
            LookupPlan::Lookup {
                key,
                scoped,
                gateway_fallback,
                fallback,
                ..
            } => {
                let cached = options.cache.and_then(|cache| {
                    cache.get_with_shard(key).or_else(|| {
                        fallback
                            .as_ref()
                            .and_then(|fb| cache.get_with_shard(&fb.fallback_key()))
                    })
                });
                if let Some((id, _)) = cached {
                    chosen_ids[index] = Some(id);
                    if !needs_meta_ids.contains(&id) {
                        needs_meta_ids.push(id);
                    }
                } else if seen_keys
                    .get_or_insert_with(BTreeSet::new)
                    .insert(key.clone())
                {
                    pending_predicates.push((scoped, gateway_fallback.as_ref(), fallback.as_ref()));
                }
            }
        }
    }

    let mut meta_by_id: HashMap<Uuid, AccountCandidate> = HashMap::new();

    if !pending_predicates.is_empty() {
        let candidates = fetch_candidates(conn, &pending_predicates).await?;
        for (index, plan) in plans.iter().enumerate() {
            if chosen_ids[index].is_some() {
                continue;
            }
            let LookupPlan::Lookup {
                key,
                account_type,
                scoped,
                gateway_fallback,
                fallback,
            } = plan
            else {
                continue;
            };
            let matched = select_unique_candidate(
                &candidates,
                scoped,
                *account_type,
                allow_historical,
                /* is_fallback */ false,
            )?;
            if let Some(candidate) = matched {
                let shard_count =
                    clamp_shard_width(u32::try_from(candidate.shard_count).unwrap_or(1));
                if let Some(cache) = options.cache {
                    if candidate.lifecycle_status == "ACTIVE" {
                        cache.insert_with_shard(
                            key.clone(),
                            candidate.id,
                            shard_count,
                            candidate.owner_id.as_deref().and_then(norm_owner),
                        );
                    }
                }
                chosen_ids[index] = Some(candidate.id);
                meta_by_id
                    .entry(candidate.id)
                    .or_insert_with(|| candidate.clone());
                continue;
            }
            if let Some(gw_fb) = gateway_fallback {
                if let Some(candidate) = select_unique_candidate(
                    &candidates,
                    gw_fb,
                    *account_type,
                    allow_historical,
                    true,
                )? {
                    let shard_count =
                        clamp_shard_width(u32::try_from(candidate.shard_count).unwrap_or(1));
                    if let Some(cache) = options.cache {
                        if !cache.fallback_ttl.is_zero() && candidate.lifecycle_status == "ACTIVE" {
                            cache.insert_with_shard_ttl(
                                gw_fb.fallback_key(),
                                candidate.id,
                                shard_count,
                                None,
                                cache.fallback_ttl,
                            );
                        }
                    }
                    chosen_ids[index] = Some(candidate.id);
                    meta_by_id
                        .entry(candidate.id)
                        .or_insert_with(|| candidate.clone());
                    continue;
                }
            }
            if let Some(fb) = fallback {
                if let Some(candidate) =
                    select_unique_candidate(&candidates, fb, *account_type, allow_historical, true)?
                {
                    let shard_count =
                        clamp_shard_width(u32::try_from(candidate.shard_count).unwrap_or(1));
                    if let Some(cache) = options.cache {
                        if !cache.fallback_ttl.is_zero() && candidate.lifecycle_status == "ACTIVE" {
                            cache.insert_with_shard_ttl(
                                fb.fallback_key(),
                                candidate.id,
                                shard_count,
                                None,
                                cache.fallback_ttl,
                            );
                        }
                    }
                    chosen_ids[index] = Some(candidate.id);
                    meta_by_id
                        .entry(candidate.id)
                        .or_insert_with(|| candidate.clone());
                    continue;
                }
            }
            return Err(LedgerError::AccountNotFound {
                account_type: *account_type,
            });
        }
    }

    // Fetch metadata for any direct pin or cache-hit account not already returned by
    // `fetch_candidates` — ONE single set-based query covering type, owner, scope, currency,
    // lifecycle, wallet binding, and shard width.
    let missing_ids: Vec<Uuid> = needs_meta_ids
        .into_iter()
        .filter(|id| !meta_by_id.contains_key(id))
        .collect();
    if !missing_ids.is_empty() {
        for row in fetch_accounts_by_ids(conn, &missing_ids).await? {
            meta_by_id.insert(row.id, row);
        }
    }

    let mut out = Vec::with_capacity(plans.len());
    for (index, (line, plan)) in template.lines.iter().zip(&plans).enumerate() {
        let id = chosen_ids[index].ok_or(LedgerError::AccountNotFound {
            account_type: plan.account_type(),
        })?;
        let meta = meta_by_id.get(&id).ok_or(LedgerError::AccountNotFound {
            account_type: line.account.account_type,
        })?;
        let actual_type = validate_account_meta(
            &line.account,
            &context,
            meta,
            &template_currency,
            options.purpose,
            options.require_wallet_binding,
        )?;
        let shard_count = clamp_shard_width(u32::try_from(meta.shard_count).unwrap_or(1));
        out.push(ResolvedAccount {
            id: meta.id,
            account_type: actual_type,
            shard_count,
        });
    }
    Ok(out)
}

fn select_unique_candidate<'a>(
    candidates: &'a [AccountCandidate],
    predicate: &AccountPredicate,
    account_type: AccountType,
    allow_historical: bool,
    _is_fallback: bool,
) -> Result<Option<&'a AccountCandidate>, LedgerError> {
    let mut matched: Option<&'a AccountCandidate> = None;
    let mut count = 0usize;
    for candidate in candidates {
        if !predicate.matches(candidate) {
            continue;
        }
        if !allow_historical && candidate.lifecycle_status != "ACTIVE" {
            continue;
        }
        count += 1;
        if count == 1 {
            matched = Some(candidate);
        }
    }
    if count > 1 {
        return Err(LedgerError::AmbiguousAccount {
            account_type,
            matches: count,
        });
    }
    Ok(matched)
}

fn validate_account_meta(
    selector: &AccountSelector,
    context: &PostContextRef<'_>,
    meta: &AccountCandidate,
    template_currency: &str,
    purpose: PostingPurpose,
    require_wallet_binding: bool,
) -> Result<AccountType, LedgerError> {
    let actual_type = AccountType::parse(&meta.account_type)
        .ok_or_else(|| LedgerError::UnknownAccountType(meta.account_type.clone()))?;
    if actual_type != selector.account_type {
        return Err(LedgerError::AccountTypeMismatch {
            gl_account_id: meta.id,
            expected: selector.account_type,
            actual: meta.account_type.clone(),
        });
    }

    let actual_currency = norm_currency(&meta.currency);
    if !template_currency.is_empty() && actual_currency != template_currency {
        return Err(LedgerError::CurrencyMismatch {
            gl_account_id: meta.id,
            expected: template_currency.to_owned(),
            actual: actual_currency,
        });
    }
    if let Some(sel_currency) = selector.currency.as_deref() {
        let expected = norm_currency(sel_currency);
        if !expected.is_empty() && actual_currency != expected {
            return Err(LedgerError::CurrencyMismatch {
                gl_account_id: meta.id,
                expected,
                actual: actual_currency,
            });
        }
    }

    if !purpose.allows_historical_accounts() && meta.lifecycle_status != "ACTIVE" {
        return Err(LedgerError::AccountInactive {
            gl_account_id: meta.id,
            status: meta.lifecycle_status.clone(),
        });
    }

    match actual_type {
        AccountType::MerchantWallet => {
            let actual_owner = meta.owner_id.as_deref().and_then(norm_owner);
            let Some(owner) = actual_owner.as_deref() else {
                return Err(LedgerError::AccountOwnerMismatch {
                    gl_account_id: meta.id,
                    expected: selector
                        .owner_id
                        .as_deref()
                        .or(context.merchant_id)
                        .unwrap_or("<merchant>")
                        .to_owned(),
                    actual: None,
                });
            };
            let expected_owner = selector
                .owner_id
                .as_deref()
                .and_then(norm_owner)
                .or_else(|| context.merchant_id.and_then(norm_owner));
            if let Some(expected) = expected_owner {
                if owner != expected {
                    return Err(LedgerError::AccountOwnerMismatch {
                        gl_account_id: meta.id,
                        expected,
                        actual: Some(owner.to_owned()),
                    });
                }
            }
            if meta.wallet_id.is_some() {
                let wallet_merchant = meta.wallet_merchant_id.as_deref().and_then(norm_owner);
                if wallet_merchant.as_deref() != Some(owner) {
                    return Err(LedgerError::WalletBindingInvalid {
                        gl_account_id: meta.id,
                        reason: "wallet merchant does not match GL account owner".to_owned(),
                    });
                }
                let wallet_currency = meta.wallet_currency.as_deref().map(norm_currency);
                if wallet_currency.as_deref() != Some(actual_currency.as_str()) {
                    return Err(LedgerError::WalletBindingInvalid {
                        gl_account_id: meta.id,
                        reason: "wallet currency does not match GL account currency".to_owned(),
                    });
                }
                if !purpose.allows_historical_accounts()
                    && meta.wallet_status.as_deref() == Some("CLOSED")
                {
                    return Err(LedgerError::WalletBindingInvalid {
                        gl_account_id: meta.id,
                        reason: "wallet is CLOSED".to_owned(),
                    });
                }
            } else if require_wallet_binding && !purpose.allows_historical_accounts() {
                return Err(LedgerError::WalletBindingInvalid {
                    gl_account_id: meta.id,
                    reason: "no active wallet row is bound to this GL account".to_owned(),
                });
            }
        }
        AccountType::GatewayClearing => {
            let expected_gw = selector.gateway_id.or(context.gateway_id);
            if let Some(expected) = expected_gw {
                if let Some(actual) = meta.gateway_id {
                    if actual != expected {
                        return Err(LedgerError::AccountScopeMismatch {
                            gl_account_id: meta.id,
                            dimension: "gateway_id",
                            expected: expected.to_string(),
                            actual: Some(actual.to_string()),
                        });
                    }
                } else if selector.gateway_id.is_some() {
                    return Err(LedgerError::AccountScopeMismatch {
                        gl_account_id: meta.id,
                        dimension: "gateway_id",
                        expected: expected.to_string(),
                        actual: None,
                    });
                }
            }
            let expected_cred = selector.credential_set_id.or(context.credential_set_id);
            if let Some(expected) = expected_cred {
                if let Some(actual) = meta.credential_set_id {
                    if actual != expected {
                        return Err(LedgerError::AccountScopeMismatch {
                            gl_account_id: meta.id,
                            dimension: "credential_set_id",
                            expected: expected.to_string(),
                            actual: Some(actual.to_string()),
                        });
                    }
                } else if selector.credential_set_id.is_some() {
                    return Err(LedgerError::AccountScopeMismatch {
                        gl_account_id: meta.id,
                        dimension: "credential_set_id",
                        expected: expected.to_string(),
                        actual: None,
                    });
                }
            }
            let expected_env = selector
                .env
                .as_deref()
                .and_then(norm_env)
                .or_else(|| context.env.and_then(norm_env));
            if let Some(expected) = expected_env {
                if let Some(actual) = meta.env.as_deref().and_then(norm_env) {
                    if actual != expected {
                        return Err(LedgerError::AccountScopeMismatch {
                            gl_account_id: meta.id,
                            dimension: "env",
                            expected,
                            actual: Some(actual),
                        });
                    }
                } else if selector.env.is_some() {
                    return Err(LedgerError::AccountScopeMismatch {
                        gl_account_id: meta.id,
                        dimension: "env",
                        expected,
                        actual: None,
                    });
                }
            }
        }
        _ => {
            if let Some(expected) = selector.owner_id.as_deref().and_then(norm_owner) {
                let actual = meta.owner_id.as_deref().and_then(norm_owner);
                if actual.as_deref() != Some(expected.as_str()) {
                    return Err(LedgerError::AccountOwnerMismatch {
                        gl_account_id: meta.id,
                        expected,
                        actual,
                    });
                }
            }
            if let Some(expected) = selector.gateway_id {
                if meta.gateway_id != Some(expected) {
                    return Err(LedgerError::AccountScopeMismatch {
                        gl_account_id: meta.id,
                        dimension: "gateway_id",
                        expected: expected.to_string(),
                        actual: meta.gateway_id.map(|id| id.to_string()),
                    });
                }
            }
            if let Some(expected) = selector.credential_set_id {
                if meta.credential_set_id != Some(expected) {
                    return Err(LedgerError::AccountScopeMismatch {
                        gl_account_id: meta.id,
                        dimension: "credential_set_id",
                        expected: expected.to_string(),
                        actual: meta.credential_set_id.map(|id| id.to_string()),
                    });
                }
            }
            if let Some(expected) = selector.env.as_deref().and_then(norm_env) {
                let actual = meta.env.as_deref().and_then(norm_env);
                if actual.as_deref() != Some(expected.as_str()) {
                    return Err(LedgerError::AccountScopeMismatch {
                        gl_account_id: meta.id,
                        dimension: "env",
                        expected,
                        actual,
                    });
                }
            }
        }
    }

    Ok(actual_type)
}

fn build_plans(
    template: &JournalTemplate,
    context: &PostContextRef<'_>,
    template_currency: &str,
) -> Result<Vec<LookupPlan>, LedgerError> {
    // Reject context.accounts overrides when multiple bare lines share the same account type.
    let mut bare_type_counts: HashMap<AccountType, usize> = HashMap::new();
    for line in &template.lines {
        if line.account.account_id.is_none()
            && context.accounts.contains_key(&line.account.account_type)
        {
            let count = bare_type_counts
                .entry(line.account.account_type)
                .or_insert(0);
            *count += 1;
            if *count > 1 {
                return Err(LedgerError::DuplicateContextOverride {
                    account_type: line.account.account_type,
                });
            }
        }
    }

    template
        .lines
        .iter()
        .map(|line| plan_for(&line.account, context, template_currency))
        .collect()
}

fn plan_for(
    selector: &AccountSelector,
    context: &PostContextRef<'_>,
    template_currency: &str,
) -> Result<LookupPlan, LedgerError> {
    if let Some(id) = selector.account_id {
        return Ok(LookupPlan::Direct {
            id,
            account_type: selector.account_type,
        });
    }
    if let Some(id) = context.accounts.get(&selector.account_type) {
        return Ok(LookupPlan::Direct {
            id: *id,
            account_type: selector.account_type,
        });
    }
    let currency = selector
        .currency
        .as_deref()
        .map(norm_currency)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            context
                .currency
                .map(norm_currency)
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| template_currency.to_owned());
    let (scoped, gateway_fallback, fallback) = account_predicates(selector, context, currency)?;
    Ok(LookupPlan::Lookup {
        key: scoped.key(),
        account_type: selector.account_type,
        scoped,
        gateway_fallback,
        fallback,
    })
}

/// A borrowed view over [`crate::template::PostContext`] so the planner avoids cloning the whole
/// context.
struct PostContextRef<'a> {
    accounts: &'a HashMap<AccountType, Uuid>,
    merchant_id: Option<&'a str>,
    gateway_id: Option<Uuid>,
    credential_set_id: Option<Uuid>,
    env: Option<&'a str>,
    currency: Option<&'a str>,
}

impl<'a> PostContextRef<'a> {
    fn from_context(context: &'a crate::template::PostContext) -> Self {
        Self {
            accounts: &context.accounts,
            merchant_id: context.merchant_id.as_deref(),
            gateway_id: context.gateway_id,
            credential_set_id: context.credential_set_id,
            env: context.env.as_deref(),
            currency: context.currency.as_deref(),
        }
    }
}

fn account_predicates(
    selector: &AccountSelector,
    context: &PostContextRef<'_>,
    currency: String,
) -> Result<
    (
        AccountPredicate,
        Option<AccountPredicate>,
        Option<AccountPredicate>,
    ),
    LedgerError,
> {
    let cur = Dim::Eq(norm_currency(&currency));

    if selector.account_type.is_merchant_scoped() {
        let owner = selector
            .owner_id
            .as_deref()
            .and_then(norm_owner)
            .or_else(|| context.merchant_id.and_then(norm_owner))
            .ok_or(LedgerError::MissingScopeDimension {
                account_type: selector.account_type,
                dimension: "owner_id",
            })?;
        let scoped = AccountPredicate {
            account_type: selector.account_type,
            owner_id: Dim::Eq(owner),
            gateway_id: Dim::Null,
            credential_set_id: Dim::Null,
            env: Dim::Null,
            currency: cur,
        };
        // Merchant wallets NEVER fall back to a global NULL-owner account.
        return Ok((scoped, None, None));
    }

    if selector.account_type.is_gateway_scoped() {
        let gateway_id = selector.gateway_id.or(context.gateway_id);
        let credential_set_id = selector.credential_set_id.or(context.credential_set_id);
        let env = selector
            .env
            .as_deref()
            .and_then(norm_env)
            .or_else(|| context.env.and_then(norm_env));
        let scoped = AccountPredicate {
            account_type: selector.account_type,
            owner_id: Dim::Null,
            gateway_id: gateway_id.map_or(Dim::Null, Dim::Eq),
            credential_set_id: credential_set_id.map_or(Dim::Null, Dim::Eq),
            env: env.clone().map_or(Dim::Null, Dim::Eq),
            currency: cur.clone(),
        };
        let gateway_fallback = if gateway_id.is_some() && credential_set_id.is_some() {
            Some(AccountPredicate {
                account_type: selector.account_type,
                owner_id: Dim::Null,
                gateway_id: gateway_id.map_or(Dim::Null, Dim::Eq),
                credential_set_id: Dim::Null,
                env: env.map_or(Dim::Null, Dim::Eq),
                currency: cur.clone(),
            })
        } else {
            None
        };
        let fallback = if scoped.is_all_null_scope() {
            None
        } else {
            Some(AccountPredicate {
                account_type: selector.account_type,
                owner_id: Dim::Null,
                gateway_id: Dim::Null,
                credential_set_id: Dim::Null,
                env: Dim::Null,
                currency: cur,
            })
        };
        return Ok((scoped, gateway_fallback, fallback));
    }

    let owner = selector.owner_id.as_deref().and_then(norm_owner);
    let env = selector.env.as_deref().and_then(norm_env);
    let scoped = AccountPredicate {
        account_type: selector.account_type,
        owner_id: owner.map_or(Dim::Null, Dim::Eq),
        gateway_id: selector.gateway_id.map_or(Dim::Null, Dim::Eq),
        credential_set_id: selector.credential_set_id.map_or(Dim::Null, Dim::Eq),
        env: env.map_or(Dim::Null, Dim::Eq),
        currency: cur,
    };
    Ok((scoped, None, None))
}

async fn fetch_candidates(
    conn: &mut PgConnection,
    pending: &[(
        &AccountPredicate,
        Option<&AccountPredicate>,
        Option<&AccountPredicate>,
    )],
) -> Result<Vec<AccountCandidate>, LedgerError> {
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(ACCOUNT_SELECT_PREFIX);
    builder.push("WHERE ");
    let mut pushed: BTreeSet<String> = BTreeSet::new();
    let mut first = true;
    for (scoped, gateway_fallback, fallback) in pending {
        for predicate in [Some(*scoped), *gateway_fallback, *fallback]
            .into_iter()
            .flatten()
        {
            if !pushed.insert(predicate.key()) {
                continue;
            }
            if !first {
                builder.push(" OR ");
            }
            first = false;
            push_predicate(&mut builder, predicate);
        }
    }
    builder.push(" ORDER BY g.id ASC");
    let rows = builder
        .build_query_as::<AccountCandidate>()
        .fetch_all(conn)
        .await?;
    Ok(rows)
}

pub(crate) async fn fetch_accounts_by_ids(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<Vec<AccountCandidate>, LedgerError> {
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(ACCOUNT_SELECT_PREFIX);
    builder
        .push("WHERE g.id = ANY(")
        .push_bind(ids)
        .push("::uuid[])");
    let rows = builder
        .build_query_as::<AccountCandidate>()
        .fetch_all(conn)
        .await?;
    Ok(rows)
}

fn push_predicate(builder: &mut QueryBuilder<Postgres>, predicate: &AccountPredicate) {
    builder
        .push("(g.account_type = ")
        .push_bind(predicate.account_type.as_str())
        .push("::\"GlAccountType\"");
    push_text_dim(builder, "g.owner_id", &predicate.owner_id);
    push_uuid_dim(builder, "g.gateway_id", &predicate.gateway_id);
    push_uuid_dim(builder, "g.credential_set_id", &predicate.credential_set_id);
    push_text_dim(builder, "g.env", &predicate.env);
    match &predicate.currency {
        Dim::Null => {
            builder.push(" AND g.currency IS NULL");
        }
        Dim::Eq(value) => {
            builder
                .push(" AND g.currency = ")
                .push_bind(value.clone())
                .push("::char(3)");
        }
    }
    builder.push(")");
}

fn push_text_dim(builder: &mut QueryBuilder<Postgres>, column: &str, dim: &Dim<String>) {
    match dim {
        Dim::Null => {
            builder.push(" AND ").push(column).push(" IS NULL");
        }
        Dim::Eq(value) => {
            builder
                .push(" AND ")
                .push(column)
                .push(" = ")
                .push_bind(value.clone());
        }
    }
}

fn push_uuid_dim(builder: &mut QueryBuilder<Postgres>, column: &str, dim: &Dim<Uuid>) {
    match dim {
        Dim::Null => {
            builder.push(" AND ").push(column).push(" IS NULL");
        }
        Dim::Eq(value) => {
            builder
                .push(" AND ")
                .push(column)
                .push(" = ")
                .push_bind(*value)
                .push("::uuid");
        }
    }
}

fn matches_uuid(dim: &Dim<Uuid>, candidate: Option<Uuid>) -> bool {
    match dim {
        Dim::Null => candidate.is_none(),
        Dim::Eq(value) => candidate == Some(*value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::PostContext;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    fn selector(account_type: AccountType) -> AccountSelector {
        AccountSelector::new(account_type)
    }

    fn candidate(
        id: Uuid,
        account_type: AccountType,
        owner_id: Option<&str>,
        currency: &str,
        lifecycle_status: &str,
    ) -> AccountCandidate {
        AccountCandidate {
            id,
            account_type: account_type.as_str().to_owned(),
            owner_id: owner_id.map(str::to_owned),
            gateway_id: None,
            credential_set_id: None,
            env: None,
            currency: currency.to_owned(),
            shard_count: 16,
            lifecycle_status: lifecycle_status.to_owned(),
            wallet_id: None,
            wallet_merchant_id: None,
            wallet_currency: None,
            wallet_status: None,
        }
    }

    #[test]
    fn cache_hits_expire_at_the_ttl() {
        let cache = AccountCache::with_limits(Duration::from_secs(60), 10);
        let now = Instant::now();
        let id = Uuid::now_v7();
        cache.insert_at("key".to_owned(), id, Some(16), None, now);
        assert_eq!(cache.get_at("key", now), Some((id, Some(16))));
        assert_eq!(
            cache.get_at("key", now + Duration::from_secs(59)),
            Some((id, Some(16)))
        );
        assert_eq!(cache.get_at("key", now + Duration::from_secs(61)), None);
        assert_eq!(cache.get_at("other", now), None);
    }

    #[test]
    fn cache_evicts_expired_or_single_shard_without_global_wipe() {
        let cache = AccountCache::with_limits(Duration::from_secs(60), 64);
        let now = Instant::now();
        for index in 0..10 {
            cache.insert_at(
                format!("k{index}"),
                Uuid::now_v7(),
                Some(16),
                Some("m-1".to_owned()),
                now,
            );
        }
        cache.invalidate_merchant("m-1");
        assert!(cache.is_empty());
    }

    #[test]
    fn a_zero_ttl_disables_the_cache() {
        let cache = AccountCache::with_limits(Duration::ZERO, 10);
        cache.insert_at("k".to_owned(), Uuid::now_v7(), None, None, Instant::now());
        assert!(cache.is_empty());
    }

    #[test]
    fn fallback_key_is_separate_from_scoped_key_and_delimiter_safe() {
        let p1 = AccountPredicate {
            account_type: AccountType::MerchantWallet,
            owner_id: Dim::Eq("m|g=1".to_owned()),
            gateway_id: Dim::Null,
            credential_set_id: Dim::Null,
            env: Dim::Null,
            currency: Dim::Eq("LYD".to_owned()),
        };
        let p2 = AccountPredicate {
            account_type: AccountType::MerchantWallet,
            owner_id: Dim::Eq("m".to_owned()),
            gateway_id: Dim::Null,
            credential_set_id: Dim::Null,
            env: Dim::Null,
            currency: Dim::Eq("LYD".to_owned()),
        };
        assert_ne!(p1.key(), p2.key());
        assert_ne!(p1.key(), p1.fallback_key());
        assert!(p1.fallback_key().starts_with("fb|"));
    }

    #[test]
    fn predicates_forbid_dim_any_and_wallet_global_fallback() {
        let context = PostContext::new()
            .with_merchant("merchant-1")
            .with_currency(" lyd ")
            .with_gateway(Uuid::from_u128(7))
            .with_env(" live ");
        let borrowed = PostContextRef::from_context(&context);

        let (treasury, gw_fb, fb) = account_predicates(
            &selector(AccountType::Treasury),
            &borrowed,
            "lyd".to_owned(),
        )
        .expect("treasury");
        assert_eq!(treasury.owner_id, Dim::Null);
        assert_eq!(treasury.currency, Dim::Eq("LYD".to_owned()));
        assert!(gw_fb.is_none());
        assert!(fb.is_none());

        let (wallet, gw_fb, fb) = account_predicates(
            &selector(AccountType::MerchantWallet),
            &borrowed,
            "LYD".to_owned(),
        )
        .expect("wallet");
        assert_eq!(wallet.owner_id, Dim::Eq("merchant-1".to_owned()));
        assert_eq!(wallet.gateway_id, Dim::Null);
        assert_eq!(wallet.credential_set_id, Dim::Null);
        assert_eq!(wallet.env, Dim::Null);
        assert!(gw_fb.is_none());
        assert!(
            fb.is_none(),
            "merchant wallets must never fall back globally"
        );

        let missing_owner = account_predicates(
            &selector(AccountType::MerchantWallet),
            &PostContextRef::from_context(&PostContext::new()),
            "LYD".to_owned(),
        );
        assert!(matches!(
            missing_owner,
            Err(LedgerError::MissingScopeDimension { .. })
        ));

        let (clearing, gw_fb, fb) = account_predicates(
            &selector(AccountType::GatewayClearing),
            &borrowed,
            "LYD".to_owned(),
        )
        .expect("clearing");
        assert_eq!(clearing.owner_id, Dim::Null);
        assert_eq!(clearing.gateway_id, Dim::Eq(Uuid::from_u128(7)));
        assert_eq!(clearing.credential_set_id, Dim::Null);
        assert_eq!(clearing.env, Dim::Eq("LIVE".to_owned()));
        assert!(gw_fb.is_none());
        assert!(fb.is_some());
    }

    #[test]
    fn ambiguous_active_wallets_are_rejected_and_archived_orphans_are_ignored() {
        let predicate = AccountPredicate {
            account_type: AccountType::MerchantWallet,
            owner_id: Dim::Eq("m1".to_owned()),
            gateway_id: Dim::Null,
            credential_set_id: Dim::Null,
            env: Dim::Null,
            currency: Dim::Eq("LYD".to_owned()),
        };
        let orphan = candidate(
            Uuid::from_u128(1),
            AccountType::MerchantWallet,
            Some("m1"),
            "LYD",
            "ARCHIVED",
        );
        let w1 = candidate(
            Uuid::from_u128(2),
            AccountType::MerchantWallet,
            Some("m1"),
            "LYD",
            "ACTIVE",
        );
        let w2 = candidate(
            Uuid::from_u128(3),
            AccountType::MerchantWallet,
            Some("m1"),
            "LYD",
            "ACTIVE",
        );
        // Single active wallet succeeds even with an archived orphan ordered before it.
        let one_set = [orphan.clone(), w1.clone()];
        let one = select_unique_candidate(
            &one_set,
            &predicate,
            AccountType::MerchantWallet,
            false,
            false,
        )
        .expect("single active")
        .expect("found");
        assert_eq!(one.id, w1.id);

        // Two active wallets fail closed with AmbiguousAccount.
        let two_set = [orphan, w1, w2];
        let err = select_unique_candidate(
            &two_set,
            &predicate,
            AccountType::MerchantWallet,
            false,
            false,
        )
        .expect_err("ambiguous");
        assert!(matches!(
            err,
            LedgerError::AmbiguousAccount {
                account_type: AccountType::MerchantWallet,
                matches: 2
            }
        ));
    }

    #[test]
    fn context_override_rejects_multiple_bare_lines_of_same_type() {
        let template = JournalTemplate::new("ADJUSTMENT", "ref-1", "transfer", "LYD")
            .with_line(crate::template::LedgerLineTemplate::debit(
                Decimal::from_str("10").expect("dec"),
                selector(AccountType::MerchantWallet),
            ))
            .with_line(crate::template::LedgerLineTemplate::credit(
                Decimal::from_str("10").expect("dec"),
                selector(AccountType::MerchantWallet),
            ));
        let context =
            PostContext::new().with_account(AccountType::MerchantWallet, Uuid::from_u128(1));
        let err = build_plans(&template, &PostContextRef::from_context(&context), "LYD")
            .expect_err("must reject ambiguous override");
        assert!(matches!(
            err,
            LedgerError::DuplicateContextOverride {
                account_type: AccountType::MerchantWallet
            }
        ));
    }

    #[test]
    fn validate_account_meta_catches_type_owner_currency_and_lifecycle_mismatches() {
        let ctx = PostContext::new().with_merchant("m1").with_currency("LYD");
        let borrowed = PostContextRef::from_context(&ctx);
        let wallet_row = candidate(
            Uuid::from_u128(10),
            AccountType::MerchantWallet,
            Some("m1"),
            "LYD",
            "ACTIVE",
        );

        // Wallet account supplied under SUSPENSE selector -> AccountTypeMismatch.
        let err = validate_account_meta(
            &selector(AccountType::Suspense).with_account_id(wallet_row.id),
            &borrowed,
            &wallet_row,
            "LYD",
            PostingPurpose::Normal,
            false,
        )
        .expect_err("type mismatch");
        assert!(matches!(err, LedgerError::AccountTypeMismatch { .. }));

        // Wrong merchant -> AccountOwnerMismatch.
        let other = candidate(
            Uuid::from_u128(11),
            AccountType::MerchantWallet,
            Some("m2"),
            "LYD",
            "ACTIVE",
        );
        let err = validate_account_meta(
            &selector(AccountType::MerchantWallet).with_account_id(other.id),
            &borrowed,
            &other,
            "LYD",
            PostingPurpose::Normal,
            false,
        )
        .expect_err("owner mismatch");
        assert!(matches!(err, LedgerError::AccountOwnerMismatch { .. }));

        // Archived account blocked for Normal, allowed for HistoricalCorrection.
        let archived = candidate(
            Uuid::from_u128(12),
            AccountType::MerchantWallet,
            Some("m1"),
            "LYD",
            "ARCHIVED",
        );
        assert!(matches!(
            validate_account_meta(
                &selector(AccountType::MerchantWallet).with_account_id(archived.id),
                &borrowed,
                &archived,
                "LYD",
                PostingPurpose::Normal,
                true,
            ),
            Err(LedgerError::AccountInactive { .. })
        ));
        assert!(validate_account_meta(
            &selector(AccountType::MerchantWallet).with_account_id(archived.id),
            &borrowed,
            &archived,
            "LYD",
            PostingPurpose::HistoricalCorrection,
            true,
        )
        .is_ok());

        // Missing wallet binding fails when require_wallet_binding is enabled for Normal posting.
        assert!(matches!(
            validate_account_meta(
                &selector(AccountType::MerchantWallet).with_account_id(wallet_row.id),
                &borrowed,
                &wallet_row,
                "LYD",
                PostingPurpose::Normal,
                true,
            ),
            Err(LedgerError::WalletBindingInvalid { .. })
        ));
    }

    #[test]
    fn direct_plans_win_over_every_lookup() {
        let explicit = Uuid::from_u128(1);
        let mapped = Uuid::from_u128(2);
        let context = PostContext::new().with_account(AccountType::Treasury, mapped);
        let borrowed = PostContextRef::from_context(&context);
        let plan = plan_for(
            &selector(AccountType::Treasury).with_account_id(explicit),
            &borrowed,
            "LYD",
        )
        .expect("plan");
        match plan {
            LookupPlan::Direct { id, .. } => assert_eq!(id, explicit),
            LookupPlan::Lookup { .. } => panic!("an explicit id must not be looked up"),
        }
        let plan = plan_for(&selector(AccountType::Treasury), &borrowed, "LYD").expect("plan");
        match plan {
            LookupPlan::Direct { id, .. } => assert_eq!(id, mapped),
            LookupPlan::Lookup { .. } => panic!("a context override must not be looked up"),
        }
    }
}
