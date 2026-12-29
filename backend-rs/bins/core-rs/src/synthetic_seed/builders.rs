//! Shared generator helpers: names, allocation, dates, journal posting and GL accounts.
//!
//! Port of `core-back/prisma/syntheticSeeder/builders.ts`. The important part is that the synthetic
//! ledger goes through the engine's own template vocabulary: [`post_template`] validates the
//! template (`validate_template`), resolves every account exactly like `LedgerPoster.resolveAccountId`
//! (explicit id → context override → scoped lookup → platform-wide fallback → error) and writes the
//! entry together with its lines into the in-memory graph.
//!
//! The TypeScript seeder caches positive account resolutions for the whole run; the Rust context
//! keeps the same `accountCache` and clears it when `ensure_system_accounts` creates an account.

use std::collections::BTreeMap;

use crate::synthetic_seed::ledger::{initial_shard_width, AccountType, Direction};
use chrono::{Duration, NaiveDateTime};
use rust_decimal::Decimal;

use crate::synthetic_seed::catalog::{
    self, BusinessCategory, ADDRESSES_EN, BANKS, BUSINESS_CATEGORIES, BUSINESS_SUFFIXES, CITIES,
    FIRST_NAMES_AR, FIRST_NAMES_EN, LAST_NAMES_AR, LAST_NAMES_EN, STREETS,
};
use crate::synthetic_seed::context::SeederContext;
use crate::synthetic_seed::dataset::Row;
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::ledger_templates::{self, Template};
use crate::synthetic_seed::money::money;
use crate::synthetic_seed::timeline::{clamp_to_end, tripoli_date_time, tripoli_day, tripoli_hour};

/// Adds days in UTC (`addDays`).
#[must_use]
pub fn add_days(date: NaiveDateTime, days: i64) -> NaiveDateTime {
    date + Duration::days(days)
}

/// Adds minutes (`addMinutes`).
#[must_use]
pub fn add_minutes(date: NaiveDateTime, minutes: i64) -> NaiveDateTime {
    date + Duration::minutes(minutes)
}

/// Adds seconds (`seconds` in generator 04).
#[must_use]
pub fn add_seconds(date: NaiveDateTime, seconds: f64) -> NaiveDateTime {
    date + Duration::milliseconds((seconds * 1_000.0).round() as i64)
}

/// A bilingual name (`randomName`).
#[must_use]
pub fn random_name(ctx: &mut SeederContext) -> (String, String) {
    let index = ctx.rng.int(0, FIRST_NAMES_AR.len() as i64 - 1) as usize;
    let last = ctx.rng.int(0, LAST_NAMES_AR.len() as i64 - 1) as usize;
    let ar = format!(
        "{} {}",
        FIRST_NAMES_AR.get(index).copied().unwrap_or_default(),
        LAST_NAMES_AR.get(last).copied().unwrap_or_default()
    );
    let en = format!(
        "{} {}",
        FIRST_NAMES_EN.get(index).copied().unwrap_or_default(),
        LAST_NAMES_EN.get(last).copied().unwrap_or_default()
    );
    (ar, en)
}

/// A bilingual business name (`randomBusinessName`).
#[must_use]
pub fn random_business_name(ctx: &mut SeederContext) -> (String, String) {
    let (name_ar, name_en) = random_name(ctx);
    let suffix = ctx
        .rng
        .pick(&BUSINESS_SUFFIXES)
        .copied()
        .unwrap_or(BUSINESS_SUFFIXES[0]);
    let city = ctx.rng.pick(&CITIES).copied().unwrap_or(CITIES[0]);
    (
        format!("{name_ar} {} - {}", suffix.ar, city.ar),
        format!("{name_en} {} - {}", suffix.en, city.en),
    )
}

/// A bilingual address (`randomAddress`).
#[must_use]
pub fn random_address(ctx: &mut SeederContext) -> (String, String) {
    let street = ctx.rng.pick(&STREETS).copied().unwrap_or_default();
    let address = ctx.rng.pick(&ADDRESSES_EN).copied().unwrap_or_default();
    let city = ctx.rng.pick(&CITIES).copied().unwrap_or(CITIES[0]);
    (
        format!("{street}، {}", city.ar),
        format!("{address}, {}", city.en),
    )
}

/// A bank (`randomBank`).
#[must_use]
pub fn random_bank(ctx: &mut SeederContext) -> catalog::Bank {
    ctx.rng.pick(&BANKS).copied().unwrap_or(BANKS[0])
}

/// A weighted category (`randomCategory`).
#[must_use]
pub fn random_category(ctx: &mut SeederContext) -> BusinessCategory {
    let total: f64 = BUSINESS_CATEGORIES.iter().map(|entry| entry.weight).sum();
    let mut roll = ctx.rng.next() * total;
    for category in &BUSINESS_CATEGORIES {
        roll -= category.weight;
        if roll <= 0.0 {
            return *category;
        }
    }
    BUSINESS_CATEGORIES[0]
}

/// A phone number.
#[must_use]
pub fn random_phone(ctx: &mut SeederContext) -> String {
    catalog::pick_phone(&mut ctx.rng)
}

/// A tax id.
#[must_use]
pub fn random_tax_id(ctx: &mut SeederContext) -> String {
    catalog::pick_tax_id(&mut ctx.rng)
}

/// Percent chance.
#[must_use]
pub fn chance(ctx: &mut SeederContext, percent: f64) -> bool {
    ctx.rng.chance(percent)
}

/// A real SHA-256 hex digest keyed by the synthetic seed (`sha256Like`).
#[must_use]
pub fn sha256_like(ctx: &SeederContext, value: &str) -> String {
    pg_crypto::sha256_hex(format!("{}:{value}", ctx.config.seed_key).as_bytes())
}

/// `slug(value)`: lower-case, non `[a-z0-9]` runs become `.`, trim dots.
#[must_use]
pub fn slug(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut last_dot = true; // trims leading dots
    for character in value.chars() {
        let lower = character.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            last_dot = false;
        } else if !last_dot {
            out.push('.');
            last_dot = true;
        }
    }
    while out.ends_with('.') {
        out.pop();
    }
    out
}

/// `JOIN_REQUEST_CHECKLIST_KEYS` (`lib/joinRequestOnboarding.ts:4-12`).
pub const JOIN_REQUEST_CHECKLIST_KEYS: [&str; 7] = [
    "Identity Verified",
    "Business Existence Verified",
    "Beneficial Owners Identified",
    "Screening Result Reviewed",
    "Category And Volume Consistent",
    "Payout Account Ownership Verified",
    "Risk Tier Assigned",
];

/// `DEFAULT_REQUIRED_KYB_DOCUMENTS`.
pub const DEFAULT_REQUIRED_KYB_DOCUMENTS: [&str; 4] = [
    "COMMERCIAL_REGISTRY",
    "TAX_CERTIFICATE",
    "BANK_LETTER",
    "PROOF_OF_ADDRESS",
];

/// `requiredDocumentsFromSetting`.
#[must_use]
pub fn required_documents_from_setting(
    value: Option<&serde_json::Value>,
    business_category: Option<&str>,
) -> Vec<String> {
    let Some(serde_json::Value::Object(setting)) = value else {
        return DEFAULT_REQUIRED_KYB_DOCUMENTS
            .iter()
            .map(|entry| (*entry).to_string())
            .collect();
    };
    let category = business_category.unwrap_or("").trim().to_ascii_uppercase();
    if !category.is_empty() {
        if let Some(serde_json::Value::Object(by_category)) = setting
            .get("byCategory")
            .or_else(|| setting.get("by_category"))
        {
            if let Some(serde_json::Value::Array(configured)) = by_category.get(&category) {
                return configured
                    .iter()
                    .map(|entry| match entry {
                        serde_json::Value::String(text) => text.clone(),
                        other => other.to_string(),
                    })
                    .collect();
            }
        }
    }
    if let Some(serde_json::Value::Array(default)) = setting.get("default") {
        return default
            .iter()
            .map(|entry| match entry {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect();
    }
    DEFAULT_REQUIRED_KYB_DOCUMENTS
        .iter()
        .map(|entry| (*entry).to_string())
        .collect()
}

fn normalize_identity(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '-')
        .collect::<String>()
        .to_ascii_uppercase()
}

/// `nationalIdHash`.
#[must_use]
pub fn national_id_hash(value: Option<&str>) -> Option<String> {
    let normalized = normalize_identity(value.unwrap_or(""));
    if normalized.is_empty() {
        return None;
    }
    Some(pg_crypto::sha256_hex(
        format!("kyb-national-id:{normalized}").as_bytes(),
    ))
}

/// `payoutAccountHash`: IBAN/account + bank, normalised.
#[must_use]
pub fn payout_account_hash(value: Option<&serde_json::Value>) -> Option<String> {
    let Some(serde_json::Value::Object(source)) = value else {
        return None;
    };
    let text = |key: &str| source.get(key).and_then(serde_json::Value::as_str);
    let account = text("iban")
        .or_else(|| text("accountNumber"))
        .or_else(|| text("account"))
        .or_else(|| text("account_number"))
        .unwrap_or("")
        .trim()
        .to_string();
    if account.is_empty() {
        return None;
    }
    let bank = text("bank")
        .or_else(|| text("bankName"))
        .or_else(|| text("bank_name"))
        .unwrap_or("")
        .trim();
    Some(pg_crypto::sha256_hex(
        format!(
            "payout-account:{}:{}",
            normalize_identity(bank),
            normalize_identity(&account)
        )
        .as_bytes(),
    ))
}

/// The posting context (`LedgerPostContext`).
#[derive(Debug, Clone, Default)]
pub struct PostingContext {
    pub merchant_id: Option<String>,
    pub gateway_id: Option<String>,
    pub credential_set_id: Option<String>,
    pub env: Option<String>,
    pub currency: Option<String>,
    /// Explicit account ids (`context.accounts`), keyed by the `SCREAMING_SNAKE_CASE` type.
    pub accounts: BTreeMap<String, String>,
}

impl PostingContext {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_merchant(mut self, merchant_id: impl Into<String>) -> Self {
        self.merchant_id = Some(merchant_id.into());
        self
    }

    #[must_use]
    pub fn with_gateway(mut self, gateway_id: impl Into<String>) -> Self {
        self.gateway_id = Some(gateway_id.into());
        self
    }

    #[must_use]
    pub fn with_credential_set(mut self, credential_set_id: impl Into<String>) -> Self {
        self.credential_set_id = Some(credential_set_id.into());
        self
    }

    #[must_use]
    pub fn with_env(mut self, env: impl Into<String>) -> Self {
        self.env = Some(env.into());
        self
    }

    #[must_use]
    pub fn with_currency(mut self, currency: impl Into<String>) -> Self {
        self.currency = Some(currency.into());
        self
    }

    #[must_use]
    pub fn with_account(mut self, account_type: &str, account_id: impl Into<String>) -> Self {
        self.accounts
            .insert(account_type.to_string(), account_id.into());
        self
    }

    fn account(&self, account_type: AccountType) -> Option<&str> {
        self.accounts.get(account_type.as_str()).map(String::as_str)
    }
}

/// Posts a balanced journal entry from explicit account ids (`postLedger`).
pub fn post_ledger(
    ctx: &mut SeederContext,
    ref_type: &'static str,
    ref_id: &str,
    description: &str,
    at: NaiveDateTime,
    lines: &[(String, Direction, Decimal)],
) -> Result<String, SyntheticSeedError> {
    let mut debit = Decimal::ZERO;
    let mut credit = Decimal::ZERO;
    for (_, direction, amount) in lines {
        if *amount <= Decimal::ZERO {
            return Err(SyntheticSeedError::generation(format!(
                "Synthetic journal {ref_type}/{ref_id} has a non-positive line {amount}"
            )));
        }
        if *direction == Direction::Debit {
            debit += *amount;
        } else {
            credit += *amount;
        }
    }
    if debit != credit {
        return Err(SyntheticSeedError::generation(format!(
            "Unbalanced synthetic journal {ref_type}/{ref_id}: debit {debit} != credit {credit}"
        )));
    }
    push_entry(ctx, ref_type, ref_id, description, at, lines)
}

fn push_entry(
    ctx: &mut SeederContext,
    ref_type: &'static str,
    ref_id: &str,
    description: &str,
    at: NaiveDateTime,
    lines: &[(String, Direction, Decimal)],
) -> Result<String, SyntheticSeedError> {
    let key = format!("{ref_type}:{ref_id}");
    if ctx.meta.journal_keys.contains(&key) {
        return Err(SyntheticSeedError::generation(format!(
            "Duplicate synthetic journal {key}"
        )));
    }
    ctx.meta.journal_keys.insert(key);
    let entry_id = ctx.next_id("journal-entry")?;
    let at = clamp_to_end(&ctx.timeline, at);
    let entry = Row::new()
        .set("id", entry_id.clone())
        .set("createdAt", at)
        .set("updatedAt", at)
        .set("refType", ref_type)
        .set("refId", ref_id.to_string())
        .set("description", description.to_string());
    crate::push_row!(ctx.dataset.journal_entries, entry);
    for (account_id, direction, amount) in lines {
        let line_id = ctx.next_id("journal-line")?;
        crate::push_row!(
            ctx.dataset.journal_lines,
            Row::new()
                .set("id", line_id)
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("entryId", entry_id.clone())
                .set("glAccountId", account_id.clone())
                .set(
                    "direction",
                    if *direction == Direction::Debit {
                        "DEBIT"
                    } else {
                        "CREDIT"
                    },
                )
                .set("amount", money(*amount)),
        );
    }
    Ok(entry_id)
}

/// Resolves one account exactly like `LedgerPoster.resolveAccountId`.
pub fn resolve_ledger_account(
    ctx: &mut SeederContext,
    account_type: AccountType,
    context: &PostingContext,
) -> Result<String, SyntheticSeedError> {
    if let Some(id) = context.account(account_type) {
        return Ok(id.to_string());
    }
    let scoping_merchant = account_type.is_merchant_scoped();
    let scoping_gateway = account_type.is_gateway_scoped();
    let owner_id = if scoping_merchant {
        context.merchant_id.as_deref()
    } else {
        None
    };
    let gateway_id = if scoping_gateway {
        context.gateway_id.as_deref()
    } else {
        None
    };
    let credential_set_id = if scoping_gateway {
        context.credential_set_id.as_deref()
    } else {
        None
    };
    let env = if scoping_gateway {
        context.env.as_deref()
    } else {
        None
    };
    let currency = context.currency.as_deref().unwrap_or("LYD");
    let cache_key = format!(
        "{}|{}|{}|{}|{}|{}",
        account_type.as_str(),
        owner_id.unwrap_or(""),
        gateway_id.unwrap_or(""),
        credential_set_id.unwrap_or(""),
        env.unwrap_or(""),
        currency
    );
    if let Some(cached) = ctx.meta.account_cache.get(&cache_key) {
        return Ok(cached.clone());
    }
    let same_currency = |account: &crate::synthetic_seed::context::GlRef| {
        account
            .currency
            .as_deref()
            .is_none_or(|value| value == currency)
    };
    let scoped = ctx.refs.gl_accounts.iter().find(|account| {
        account.account_type == account_type.as_str()
            && owner_id.is_none_or(|value| account.owner_id.as_deref() == Some(value))
            && gateway_id.is_none_or(|value| account.gateway_id.as_deref() == Some(value))
            && credential_set_id
                .is_none_or(|value| account.credential_set_id.as_deref() == Some(value))
            && env.is_none_or(|value| account.env.as_deref() == Some(value))
            && same_currency(account)
    });
    let platform = ctx.refs.gl_accounts.iter().find(|account| {
        account.account_type == account_type.as_str()
            && account.owner_id.is_none()
            && account.gateway_id.is_none()
            && account.credential_set_id.is_none()
            && account.env.is_none()
            && same_currency(account)
    });
    let resolved = scoped.or(platform).ok_or_else(|| {
        SyntheticSeedError::generation(format!(
            "GL_ACCOUNT_NOT_FOUND: no {} account matched the synthetic posting context",
            account_type.as_str()
        ))
    })?;
    let id = resolved.id.clone();
    ctx.meta.account_cache.insert(cache_key, id.clone());
    Ok(id)
}

/// Posts an engine journal template (`postTemplate`).
pub fn post_template(
    ctx: &mut SeederContext,
    template: &Template,
    ref_id: &str,
    context: &PostingContext,
    at: NaiveDateTime,
) -> Result<String, SyntheticSeedError> {
    ledger_templates::validate_template(template)?;
    if at > ctx.timeline.end {
        return Err(SyntheticSeedError::generation(format!(
            "Synthetic journal {}/{} is dated in the future ({at})",
            template.ref_type, ref_id
        )));
    }
    if ref_id.is_empty() || ref_id == "scenario" {
        return Err(SyntheticSeedError::generation(format!(
            "Synthetic journal {} has no reference id",
            template.ref_type
        )));
    }
    let mut lines: Vec<(String, Direction, Decimal)> = Vec::with_capacity(template.lines.len());
    for entry in &template.lines {
        let account_id = resolve_ledger_account(ctx, entry.account, context)?;
        lines.push((account_id, entry.direction, money_decimal(entry.amount)?));
    }
    push_entry(
        ctx,
        template.ref_type,
        ref_id,
        template.description,
        at,
        &lines,
    )
}

fn money_decimal(value: Decimal) -> Result<Decimal, SyntheticSeedError> {
    use rust_decimal::RoundingStrategy;
    Ok(value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero))
}

/// The platform accounts the ledger needs (`SystemAccounts`).
#[derive(Debug, Clone, Default)]
pub struct SystemAccounts {
    pub treasury: String,
    pub platform_income: String,
    pub gateway_fee_expense: String,
    pub provider_fee_expense: String,
    pub gateway_fee_accrual: String,
    pub commission_receivable: String,
    pub aml_hold: String,
    pub chargeback_reserve: String,
    pub suspense: String,
    pub clearing: BTreeMap<String, String>,
}

fn new_gl_account(
    ctx: &mut SeederContext,
    account_type: &str,
    gateway_id: Option<&str>,
    env: Option<&str>,
    owner_id: Option<&str>,
    credential_set_id: Option<&str>,
    seed_key: &str,
    at: NaiveDateTime,
) -> Result<String, SyntheticSeedError> {
    let id = ctx.next_id("gl")?;
    let width = AccountType::parse(account_type)
        .map(initial_shard_width)
        .unwrap_or(1)
        .clamp(1, 256) as i32;
    crate::push_row!(
        ctx.dataset.gl_accounts,
        Row::new()
            .set("id", id.clone())
            .set("createdAt", at)
            .set("updatedAt", at)
            .set("accountType", account_type.to_string())
            .set("ownerId", owner_id.map(str::to_string))
            .set("gatewayId", gateway_id.map(str::to_string))
            .set("credentialSetId", credential_set_id.map(str::to_string))
            .set("env", env.map(str::to_string))
            .set("currency", "LYD")
            .set("shardCount", width)
            .set("seedKey", seed_key.to_string()),
    );
    ctx.refs
        .gl_accounts
        .push(crate::synthetic_seed::context::GlRef {
            id: id.clone(),
            account_type: account_type.to_string(),
            gateway_id: gateway_id.map(str::to_string),
            env: env.map(str::to_string),
            owner_id: owner_id.map(str::to_string),
            credential_set_id: credential_set_id.map(str::to_string),
            shard_count: width as u32,
            currency: Some("LYD".to_string()),
        });
    ctx.meta.account_cache.clear();
    Ok(id)
}

/// Ensures the GL accounts the ledger templates need (`ensureSystemAccounts`).
pub fn ensure_system_accounts(
    ctx: &mut SeederContext,
) -> Result<SystemAccounts, SyntheticSeedError> {
    let mut ids = BTreeMap::new();
    for account_type in [
        "TREASURY",
        "PLATFORM_INCOME",
        "GATEWAY_FEE_EXPENSE",
        "PROVIDER_FEE_EXPENSE",
        "GATEWAY_FEE_ACCRUAL",
        "COMMISSION_RECEIVABLE",
        "AML_HOLD",
        "CHARGEBACK_RESERVE",
        "SUSPENSE",
        "GATEWAY_CLEARING",
    ] {
        let existing_id = ctx
            .refs
            .gl_accounts
            .iter()
            .find(|account| {
                account.account_type == account_type
                    && account.gateway_id.is_none()
                    && account.env.is_none()
                    && account.owner_id.is_none()
                    && account.credential_set_id.is_none()
                    && account
                        .currency
                        .as_deref()
                        .is_none_or(|value| value == "LYD")
            })
            .map(|account| account.id.clone());
        let id = match existing_id {
            Some(id) => id,
            None => new_gl_account(
                ctx,
                account_type,
                None,
                None,
                None,
                None,
                &format!(
                    "synthetic:{}:{}:{account_type}:platform",
                    ctx.config.namespace, ctx.config.seed_key
                ),
                ctx.timeline.start,
            )?,
        };
        ids.insert(account_type, id);
    }
    let take = |key: &str| ids.get(key).cloned().unwrap_or_default();
    Ok(SystemAccounts {
        treasury: take("TREASURY"),
        platform_income: take("PLATFORM_INCOME"),
        gateway_fee_expense: take("GATEWAY_FEE_EXPENSE"),
        provider_fee_expense: take("PROVIDER_FEE_EXPENSE"),
        gateway_fee_accrual: take("GATEWAY_FEE_ACCRUAL"),
        commission_receivable: take("COMMISSION_RECEIVABLE"),
        aml_hold: take("AML_HOLD"),
        chargeback_reserve: take("CHARGEBACK_RESERVE"),
        suspense: take("SUSPENSE"),
        clearing: BTreeMap::new(),
    })
}

/// Creates a merchant wallet GL account (`createWalletAccount`).
pub fn create_wallet_account(
    ctx: &mut SeederContext,
    merchant_id: &str,
    at: NaiveDateTime,
    wallet_index: usize,
) -> Result<String, SyntheticSeedError> {
    let seed_key = format!(
        "synthetic:{}:{}:wallet:{merchant_id}:{wallet_index}",
        ctx.config.namespace, ctx.config.seed_key
    );
    new_gl_account(
        ctx,
        "MERCHANT_WALLET",
        None,
        None,
        Some(merchant_id),
        None,
        &seed_key,
        at,
    )
}

/// The id of the first platform-wide account of a type (`systemAccountId`).
pub fn system_account_id(
    ctx: &SeederContext,
    account_type: &str,
) -> Result<String, SyntheticSeedError> {
    ctx.refs
        .gl_accounts
        .iter()
        .find(|account| account.account_type == account_type)
        .map(|account| account.id.clone())
        .ok_or_else(|| {
            SyntheticSeedError::generation(format!("Missing system GL account {account_type}"))
        })
}

/// Debit-positive balance of an account from the in-memory lines (`accountBalance`).
#[must_use]
pub fn account_balance(ctx: &SeederContext, gl_account_id: &str) -> Decimal {
    let mut total = Decimal::ZERO;
    for line in &ctx.dataset.journal_lines {
        if line.text("glAccountId") != Some(gl_account_id) {
            continue;
        }
        let Some(amount) = line.amount("amount") else {
            continue;
        };
        total += if line.text("direction") == Some("DEBIT") {
            amount
        } else {
            -amount
        };
    }
    total
}

/// Splits a profile volume across owners (`allocateVolume`).
#[must_use]
pub fn allocate_volume(
    ctx: &mut SeederContext,
    total: usize,
    count: usize,
    min_each: usize,
    max_each: usize,
    weights: &[f64],
) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    let mut result = vec![min_each; count];
    let mut remaining = total.saturating_sub(count.saturating_mul(min_each));
    let weight_of = |index: usize| weights.get(index).copied().unwrap_or(1.0).max(0.0);
    let mut eligible: Vec<usize> = (0..count).filter(|index| weight_of(*index) > 0.0).collect();
    let mut guard: usize = 0;
    let guard_limit = total.saturating_mul(20).saturating_add(1_000);
    while remaining > 0 && !eligible.is_empty() && guard < guard_limit {
        guard += 1;
        let weight_total: f64 = eligible.iter().map(|index| weight_of(*index)).sum();
        if weight_total <= 0.0 {
            break;
        }
        let mut roll = ctx.rng.next() * weight_total;
        let mut chosen = *eligible.last().unwrap_or(&0);
        for index in &eligible {
            roll -= weight_of(*index);
            if roll <= 0.0 {
                chosen = *index;
                break;
            }
        }
        if result.get(chosen).copied().unwrap_or(max_each) >= max_each {
            eligible.retain(|index| *index != chosen);
            continue;
        }
        if let Some(slot) = result.get_mut(chosen) {
            *slot += 1;
        }
        remaining -= 1;
    }
    result
}

/// A uniform instant in `[from, to]`, clamped to the simulation clock (`between`).
#[must_use]
pub fn between(ctx: &mut SeederContext, from: NaiveDateTime, to: NaiveDateTime) -> NaiveDateTime {
    let end = to.min(ctx.timeline.end);
    let begin = from.min(end);
    let delta_ms = (end - begin).num_milliseconds();
    if delta_ms <= 0 {
        return begin;
    }
    let offset = (ctx.rng.next() * delta_ms as f64).floor() as i64;
    begin + Duration::milliseconds(offset.min(delta_ms))
}

/// The latest of a list of optional instants.
#[must_use]
pub fn max_date(values: &[Option<NaiveDateTime>]) -> Option<NaiveDateTime> {
    values.iter().flatten().copied().max()
}

/// The earliest of a list of optional instants.
#[must_use]
pub fn min_date(values: &[Option<NaiveDateTime>]) -> Option<NaiveDateTime> {
    values.iter().flatten().copied().min()
}

/// A deterministic Fisher-Yates shuffle (`shuffle`).
#[must_use]
pub fn shuffle<T: Clone>(ctx: &mut SeederContext, values: &[T]) -> Vec<T> {
    let mut copy = values.to_vec();
    if copy.len() < 2 {
        return copy;
    }
    for index in (1..copy.len()).rev() {
        let swap = (ctx.rng.next() * (index + 1) as f64).floor() as usize;
        let swap = swap.min(index);
        copy.swap(index, swap);
    }
    copy
}

/// The Tripoli business-time helper used by the merchant generator.
#[must_use]
pub fn at_business_time(ctx: &mut SeederContext, day: chrono::NaiveDate) -> Option<NaiveDateTime> {
    let hour = crate::synthetic_seed::timeline::business_hour(&mut ctx.rng, Some(day)).min(20);
    tripoli_date_time(
        day,
        hour.max(8),
        ctx.rng.int(0, 59) as u32,
        ctx.rng.int(0, 59) as u32,
    )
}

/// Formats a decimal as a money string (`formatMoney`).
#[must_use]
pub fn format_money(value: Decimal) -> String {
    money(value)
}

/// The Tripoli hour of an instant (re-exported for generators).
#[must_use]
pub fn local_hour(value: NaiveDateTime) -> u32 {
    tripoli_hour(value)
}

/// The Tripoli day of an instant (re-exported for generators).
#[must_use]
pub fn local_day(value: NaiveDateTime) -> chrono::NaiveDate {
    tripoli_day(value)
}

/// Mutates one already-generated row by id (`join.screeningId = …`, `version.approvalRequestId = …`).
///
/// Returns `false` when the collection or the row does not exist; a generator that requires the row
/// turns that into a typed error itself.
pub fn update_row_by_id(
    ctx: &mut SeederContext,
    collection: &str,
    id: &str,
    update: impl FnOnce(&mut crate::synthetic_seed::dataset::Row),
) -> bool {
    let Some(rows) = ctx.dataset.collection_mut(collection) else {
        return false;
    };
    let Some(row) = rows.iter_mut().find(|row| row.id() == Some(id)) else {
        return false;
    };
    update(row);
    true
}

/// A journal template with the engine's reference type overridden.
///
/// The seeder's `postTemplate` call sites pass `refType: "ADJUSTMENT"`/`"DISPUTE_OUTCOME"` so every
/// adjustment or dispute posting is grouped under its domain record even when the scenario's own
/// reference type is `PAYMENT_ATTEMPT` (`builders.ts` `execJournal`).
#[must_use]
pub fn with_ref_type(template: &Template, ref_type: &'static str) -> Template {
    Template {
        ref_type,
        description: template.description,
        lines: template.lines.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::{GlRef, RailRef, SeedReferences};

    fn dec(value: &str) -> Decimal {
        Decimal::from_str_exact(value).expect("decimal")
    }

    fn context() -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        let config = crate::synthetic_seed::config::SyntheticSeedConfig {
            profile: SyntheticProfile::Compact,
            seed_key: "builders".to_string(),
            namespace: "synthv1".to_string(),
            volumes: PROFILES.compact,
            now,
        };
        let refs = SeedReferences {
            gateways: vec![],
            versions: vec![],
            rails: vec![RailRef {
                id: "rail".to_string(),
                code: "test".to_string(),
                collection_mode: "OTP_PULL".to_string(),
            }],
            gl_accounts: vec![],
            ..SeedReferences::default()
        };
        SeederContext::build(config, refs)
    }

    #[test]
    fn slug_matches_the_typescript_expression() {
        assert_eq!(slug("Mohamed  Retail & Co."), "mohamed.retail.co");
        assert_eq!(slug("--Tripoli--"), "tripoli");
    }

    #[test]
    fn allocation_respects_bounds_and_sums() {
        let mut ctx = context();
        let counts = allocate_volume(&mut ctx, 20, 4, 1, 8, &[1.0; 4]);
        assert_eq!(counts.iter().sum::<usize>(), 20);
        assert!(counts.iter().all(|value| (1..=8).contains(value)));
        let forced = allocate_volume(&mut ctx, 2, 4, 1, 8, &[1.0; 4]);
        assert_eq!(forced, vec![1, 1, 1, 1]);
    }

    #[test]
    fn posting_creates_a_balanced_entry() {
        let mut ctx = context();
        let accounts = ensure_system_accounts(&mut ctx).expect("accounts");
        let context = PostingContext::new()
            .with_currency("LYD")
            .with_account("TREASURY", accounts.treasury.clone())
            .with_account("PLATFORM_INCOME", accounts.platform_income.clone());
        let template = Template {
            ref_type: "TEST",
            description: "test",
            lines: vec![
                crate::synthetic_seed::ledger_templates::TemplateLine {
                    direction: Direction::Debit,
                    amount: dec("10"),
                    account: AccountType::Treasury,
                },
                crate::synthetic_seed::ledger_templates::TemplateLine {
                    direction: Direction::Credit,
                    amount: dec("10"),
                    account: AccountType::PlatformIncome,
                },
            ],
        };
        let end = ctx.timeline.end;
        let entry = post_template(&mut ctx, &template, "ref-1", &context, end).expect("posting");
        assert!(ctx
            .dataset
            .journal_entries
            .iter()
            .any(|row| row.id() == Some(entry.as_str())));
        assert_eq!(ctx.dataset.journal_lines.len(), 2);
        assert!(post_template(&mut ctx, &template, "ref-1", &context, end).is_err());
    }

    #[test]
    fn system_accounts_are_created_once() {
        let mut ctx = context();
        let first = ensure_system_accounts(&mut ctx).expect("accounts");
        let second = ensure_system_accounts(&mut ctx).expect("accounts");
        assert_eq!(first.treasury, second.treasury);
        assert_eq!(ctx.dataset.gl_accounts.len(), 10);
    }

    #[test]
    fn account_resolution_uses_the_context_override() {
        let mut ctx = context();
        let accounts = ensure_system_accounts(&mut ctx).expect("accounts");
        let context = PostingContext::new()
            .with_account("TREASURY", accounts.treasury.clone())
            .with_currency("LYD");
        assert_eq!(
            resolve_ledger_account(&mut ctx, AccountType::Treasury, &context).expect("resolved"),
            accounts.treasury
        );
        let missing = PostingContext::new().with_currency("USD");
        assert!(resolve_ledger_account(&mut ctx, AccountType::Treasury, &missing).is_err());
    }

    #[test]
    fn dates_and_hashes_are_stable() {
        let ctx = context();
        let digest = sha256_like(&ctx, "value");
        assert_eq!(digest.len(), 64);
        assert_eq!(digest, sha256_like(&ctx, "value"));
        let at = ctx.timeline.start;
        assert_eq!(add_days(at, 1) - at, Duration::days(1));
        assert_eq!(add_seconds(at, 1.5) - at, Duration::milliseconds(1_500));
    }

    #[test]
    fn gl_account_scoping_strings_are_known() {
        let mut ctx = context();
        let accounts = ensure_system_accounts(&mut ctx).expect("accounts");
        assert_eq!(accounts.aml_hold.len(), 36);
        assert!(system_account_id(&ctx, "TREASURY").is_ok());
        assert!(system_account_id(&ctx, "NOPE").is_err());
    }

    #[test]
    fn wallet_account_is_owned_by_the_merchant() {
        let mut ctx = context();
        let start = ctx.timeline.start;
        let id = create_wallet_account(&mut ctx, "merchant-1", start, 0).expect("wallet account");
        let account: &GlRef = ctx
            .refs
            .gl_accounts
            .iter()
            .find(|entry| entry.id == id)
            .expect("account");
        assert_eq!(account.account_type, "MERCHANT_WALLET");
        assert_eq!(account.owner_id.as_deref(), Some("merchant-1"));
        assert_eq!(account.shard_count, 64);
    }
}
