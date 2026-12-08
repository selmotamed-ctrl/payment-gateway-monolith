//! The ordered AML rule evaluator.
//!
//! Port of `core-back/engine/guards/AmlRuleEngine.ts` (453 lines). The engine is pure: the rule
//! rows, the 24-hour window statistics and the merchant facts are loaded by
//! [`crate::pipeline`], which then asks [`evaluate_aml_rules`] for the hits, the effective action
//! and the severity escalations.
//!
//! Rules are evaluated in the order the database returns them (`listActiveAmlRules` has no
//! `orderBy`, so the order is the physical row order); the first hit supplies the `rule_id` and
//! `rule_version` recorded on the AML case, exactly like `AttemptGuardPipeline.ts:784-785`.
//!
//! Money is `rust_decimal::Decimal`; a rule parameter is read through
//! [`crate::money::money_from_json`], never through a float.

#![forbid(unsafe_code)]

use chrono::{Duration, NaiveDateTime};
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::money::{money_from_json, money_text, truncate_money};
use crate::screening::{ScreeningListType, ScreeningResultCode};

/// `Severity` (Prisma `AmlSeverity` / `AmlBaseSeverity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
            Self::Critical => "CRITICAL",
        }
    }

    /// The TS `SEVERITY_ORDER` rank.
    #[must_use]
    pub fn rank(self) -> u8 {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
            Self::Critical => 3,
        }
    }

    /// Parse a database/base-severity value; unknown input is `None`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "LOW" => Some(Self::Low),
            "MEDIUM" => Some(Self::Medium),
            "HIGH" => Some(Self::High),
            "CRITICAL" => Some(Self::Critical),
            _ => None,
        }
    }

    /// Inverse of [`Self::rank`].
    #[must_use]
    pub fn from_rank(rank: u8) -> Self {
        match rank {
            0 => Self::Low,
            1 => Self::Medium,
            2 => Self::High,
            _ => Self::Critical,
        }
    }
}

/// `AmlAction` (Prisma `AmlRuleAction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AmlAction {
    Flag,
    CaseOnly,
    Hold,
    Block,
}

impl AmlAction {
    /// The TS union name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flag => "FLAG",
            Self::CaseOnly => "CASE_ONLY",
            Self::Hold => "HOLD",
            Self::Block => "BLOCK",
        }
    }

    /// The TS `ACTION_ORDER` rank.
    #[must_use]
    pub fn rank(self) -> u8 {
        match self {
            Self::Flag => 0,
            Self::CaseOnly => 1,
            Self::Hold => 2,
            Self::Block => 3,
        }
    }

    /// Parse a rule/action value.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "FLAG" => Some(Self::Flag),
            "CASE_ONLY" => Some(Self::CaseOnly),
            "HOLD" => Some(Self::Hold),
            "BLOCK" => Some(Self::Block),
            _ => None,
        }
    }
}

/// `AmlRuleType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmlRuleType {
    SingleAmount,
    CumulativeWindow,
    Structuring,
    RiskTier,
    CounterpartyCountry,
    Rail,
    MerchantDirectAmount,
}

impl AmlRuleType {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SingleAmount => "SINGLE_AMOUNT",
            Self::CumulativeWindow => "CUMULATIVE_WINDOW",
            Self::Structuring => "STRUCTURING",
            Self::RiskTier => "RISK_TIER",
            Self::CounterpartyCountry => "COUNTERPARTY_COUNTRY",
            Self::Rail => "RAIL",
            Self::MerchantDirectAmount => "MERCHANT_DIRECT_AMOUNT",
        }
    }

    /// Parse a rule-type value.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "SINGLE_AMOUNT" => Some(Self::SingleAmount),
            "CUMULATIVE_WINDOW" => Some(Self::CumulativeWindow),
            "STRUCTURING" => Some(Self::Structuring),
            "RISK_TIER" => Some(Self::RiskTier),
            "COUNTERPARTY_COUNTRY" => Some(Self::CounterpartyCountry),
            "RAIL" => Some(Self::Rail),
            "MERCHANT_DIRECT_AMOUNT" => Some(Self::MerchantDirectAmount),
            _ => None,
        }
    }
}

/// `RiskTier`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskTier {
    Low,
    Standard,
    High,
}

impl RiskTier {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::Standard => "STANDARD",
            Self::High => "HIGH",
        }
    }

    /// The TS `RISK_TIER_ORDER` rank.
    #[must_use]
    pub fn rank(self) -> u8 {
        match self {
            Self::Low => 0,
            Self::Standard => 1,
            Self::High => 2,
        }
    }

    /// Parse a risk-tier value.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "LOW" => Some(Self::Low),
            "STANDARD" => Some(Self::Standard),
            "HIGH" => Some(Self::High),
            _ => None,
        }
    }
}

/// `SettlementTarget`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementTarget {
    PlatformClearing,
    MerchantDirect,
    ProviderHeld,
}

impl SettlementTarget {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PlatformClearing => "PLATFORM_CLEARING",
            Self::MerchantDirect => "MERCHANT_DIRECT",
            Self::ProviderHeld => "PROVIDER_HELD",
        }
    }

    /// Parse a settlement target; unknown input is `None` (the caller then falls back to
    /// `PLATFORM_CLEARING`, `repositories.ts:517-520`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "PLATFORM_CLEARING" => Some(Self::PlatformClearing),
            "MERCHANT_DIRECT" => Some(Self::MerchantDirect),
            "PROVIDER_HELD" => Some(Self::ProviderHeld),
            _ => None,
        }
    }
}

/// `AmlSubjectType` restricted to the values the guard and the AML engine use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AmlSubjectType {
    Merchant,
    EndClient,
    PaymentAttempt,
}

impl AmlSubjectType {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merchant => "MERCHANT",
            Self::EndClient => "END_CLIENT",
            Self::PaymentAttempt => "PAYMENT_ATTEMPT",
        }
    }
}

/// An `aml_rules` row (`AmlRuleDefinition`).
#[derive(Debug, Clone, PartialEq)]
pub struct AmlRuleDefinition {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub rule_type: AmlRuleType,
    pub scope: Map<String, Value>,
    pub params: Map<String, Value>,
    pub action: AmlAction,
    pub base_severity: Severity,
    pub active: bool,
    pub version: i32,
    pub effective_from: NaiveDateTime,
    pub effective_to: Option<NaiveDateTime>,
}

/// `AmlWindowStats`: the 24-hour merchant window.
#[derive(Debug, Clone, PartialEq)]
pub struct AmlWindowStats {
    pub count: i64,
    pub total_amount: Decimal,
    pub amounts: Vec<Decimal>,
}

impl AmlWindowStats {
    /// An empty window (a merchant with no attempt in the last 24 hours).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            count: 0,
            total_amount: Decimal::ZERO,
            amounts: Vec::new(),
        }
    }
}

/// `AmlEvaluationContext`.
#[derive(Debug, Clone)]
pub struct AmlEvaluationContext {
    pub subject_type: AmlSubjectType,
    pub subject_id: String,
    pub merchant_id: Uuid,
    pub amount: Decimal,
    pub currency: String,
    pub rail_code: Option<String>,
    pub risk_tier: RiskTier,
    pub settlement_target: SettlementTarget,
    pub counterparty_country: Option<String>,
    pub window_stats: std::sync::Arc<AmlWindowStats>,
    pub expected_monthly_volume: Option<Decimal>,
    pub open_case_count: i64,
    pub velocity_flagged: bool,
    pub screening_result: Option<ScreeningResultCode>,
    pub screening_list_type: Option<ScreeningListType>,
    pub now: NaiveDateTime,
}

/// One rule hit (`AmlRuleHit`).
#[derive(Debug, Clone, PartialEq)]
pub struct AmlRuleHit {
    pub rule_id: Uuid,
    pub rule_code: String,
    pub rule_name: String,
    pub rule_version: i32,
    pub rule_type: AmlRuleType,
    pub action: AmlAction,
    pub severity: Severity,
    pub reason: String,
    pub details: Map<String, Value>,
}

/// `SeverityInput`: one escalation applied to the severity.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeverityInput {
    pub source: String,
    pub effect: String,
    pub from: Option<Severity>,
    pub to: Severity,
}

/// `AmlEvaluationResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct AmlEvaluationResult {
    pub hits: Vec<AmlRuleHit>,
    pub action: Option<AmlAction>,
    pub effective_action: Option<AmlAction>,
    pub severity: Option<Severity>,
    pub severity_inputs: Vec<SeverityInput>,
    pub correlated_escalation: bool,
    pub requires_case: bool,
    pub requires_hold: bool,
    pub blocks: bool,
}

/// `raiseSeverity`.
#[must_use]
pub fn raise_severity(severity: Severity, steps: u8) -> Severity {
    Severity::from_rank(
        severity
            .rank()
            .saturating_add(steps)
            .min(Severity::Critical.rank()),
    )
}

/// `maxSeverity`.
#[must_use]
pub fn max_severity(left: Severity, right: Severity) -> Severity {
    if left.rank() >= right.rank() {
        left
    } else {
        right
    }
}

/// `slaHoursForSeverity` (`AmlRuleEngine.ts:95-106` and `MerchantScreeningService.ts:110-111`).
#[must_use]
pub fn sla_hours_for_severity(severity: Severity) -> i64 {
    match severity {
        Severity::Critical => 4,
        Severity::High => 24,
        Severity::Medium => 72,
        Severity::Low => 120,
    }
}

/// `slaDueAt`.
#[must_use]
pub fn sla_due_at(severity: Severity, from: NaiveDateTime) -> NaiveDateTime {
    from + Duration::hours(sla_hours_for_severity(severity))
}

/// `isRuleEffective`.
#[must_use]
pub fn is_rule_effective(rule: &AmlRuleDefinition, now: NaiveDateTime) -> bool {
    if !rule.active {
        return false;
    }
    if rule.effective_from > now {
        return false;
    }
    if rule.effective_to.is_some_and(|until| until <= now) {
        return false;
    }
    true
}

/// The amount band a `STRUCTURING` rule watches.
#[derive(Debug, Clone, PartialEq)]
pub struct StructuringBand {
    pub lower: Decimal,
    pub upper: Decimal,
    pub band_percent: Decimal,
    pub min_count: Decimal,
}

/// The bands of every effective `STRUCTURING` rule (`structuringBands`), which is what the window
/// query needs to load individual amounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmountBand {
    pub lower: Decimal,
    pub upper: Decimal,
}

fn param_money(params: &Map<String, Value>, key: &str) -> Option<Decimal> {
    let raw = params.get(key)?;
    if raw.is_null() {
        return None;
    }
    if let Value::String(text) = raw {
        if text.is_empty() {
            return None;
        }
    }
    money_from_json(raw)
}

fn param_number(params: &Map<String, Value>, key: &str, fallback: Decimal) -> Decimal {
    let Some(raw) = params.get(key) else {
        return fallback;
    };
    match raw {
        Value::Null => fallback,
        Value::String(text) if text.is_empty() => fallback,
        Value::String(text) => text
            .trim()
            .parse::<Decimal>()
            .map(|value| value.normalize())
            .unwrap_or(fallback),
        Value::Number(number) => number
            .to_string()
            .parse::<Decimal>()
            .map(|value| value.normalize())
            .unwrap_or(fallback),
        _ => fallback,
    }
}

fn param_strings(params: &Map<String, Value>, key: &str) -> Vec<String> {
    let Some(raw) = params.get(key) else {
        return Vec::new();
    };
    match raw {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Value::String(text) => Some(text.to_uppercase()),
                Value::Number(number) => Some(number.to_string().to_uppercase()),
                Value::Bool(flag) => Some(flag.to_string().to_uppercase()),
                _ => None,
            })
            .collect(),
        Value::String(text) if !text.is_empty() => vec![text.to_uppercase()],
        _ => Vec::new(),
    }
}

/// A JSON number for `details` without a floating point round trip.
fn number_json(value: Decimal) -> Value {
    let normalized = value.normalize();
    if normalized.fract().is_zero() {
        match i64::try_from(normalized) {
            Ok(integer) => Value::from(integer),
            Err(_) => Value::String(normalized.to_string()),
        }
    } else {
        Value::String(normalized.to_string())
    }
}

fn decimal_json(value: Option<Decimal>) -> Value {
    match value {
        Some(amount) => Value::String(money_text(&amount)),
        None => Value::Null,
    }
}

/// `structuringBand`.
#[must_use]
pub fn structuring_band(params: &Map<String, Value>) -> Option<StructuringBand> {
    let threshold = param_money(params, "threshold")?;
    let band_percent = param_number(params, "band_percent", Decimal::from(10));
    let min_count = param_number(params, "min_count", Decimal::from(2));
    let floored = band_percent.floor();
    let remaining = (Decimal::from(100) - floored).clamp(Decimal::ZERO, Decimal::from(100));
    let lower = truncate_money(threshold * remaining / Decimal::from(100));
    Some(StructuringBand {
        lower,
        upper: threshold,
        band_percent,
        min_count,
    })
}

/// `structuringBands`: the bands of the effective `STRUCTURING` rules.
#[must_use]
pub fn structuring_bands(rules: &[AmlRuleDefinition], now: NaiveDateTime) -> Vec<AmountBand> {
    rules
        .iter()
        .filter(|rule| rule.rule_type == AmlRuleType::Structuring && is_rule_effective(rule, now))
        .filter_map(|rule| structuring_band(&rule.params))
        .filter(|band| band.lower < band.upper)
        .map(|band| AmountBand {
            lower: band.lower,
            upper: band.upper,
        })
        .collect()
}

fn base_hit(rule: &AmlRuleDefinition) -> AmlRuleHit {
    AmlRuleHit {
        rule_id: rule.id,
        rule_code: rule.code.clone(),
        rule_name: rule.name.clone(),
        rule_version: rule.version,
        rule_type: rule.rule_type,
        action: rule.action,
        severity: rule.base_severity,
        reason: String::new(),
        details: Map::new(),
    }
}

fn evaluate_rule(rule: &AmlRuleDefinition, context: &AmlEvaluationContext) -> Option<AmlRuleHit> {
    let params = &rule.params;
    match rule.rule_type {
        AmlRuleType::SingleAmount => {
            let min_amount = param_money(params, "min_amount")?;
            let currency = params
                .get("currency")
                .and_then(Value::as_str)
                .map(str::to_uppercase);
            if currency.is_some_and(|expected| expected != context.currency.to_uppercase()) {
                return None;
            }
            if context.amount < min_amount {
                return None;
            }
            let mut hit = base_hit(rule);
            hit.reason = format!(
                "Single amount {} {} threshold reached",
                context.currency,
                money_text(&min_amount)
            );
            hit.details.insert(
                "min_amount".to_owned(),
                Value::String(money_text(&min_amount)),
            );
            hit.details.insert(
                "amount".to_owned(),
                Value::String(money_text(&context.amount)),
            );
            hit.details.insert(
                "currency".to_owned(),
                Value::String(context.currency.clone()),
            );
            Some(hit)
        }
        AmlRuleType::CumulativeWindow => {
            let max_amount = param_money(params, "max_amount");
            let max_count = match params.get("max_count") {
                None | Some(Value::Null) => None,
                Some(_) => Some(param_number(params, "max_count", Decimal::ZERO)),
            };
            let exceeded_amount =
                max_amount.is_some_and(|max| context.window_stats.total_amount > max);
            let exceeded_count =
                max_count.is_some_and(|max| Decimal::from(context.window_stats.count) > max);
            if !exceeded_amount && !exceeded_count {
                return None;
            }
            let mut hit = base_hit(rule);
            hit.reason = "Cumulative window threshold exceeded".to_owned();
            hit.details.insert(
                "window_seconds".to_owned(),
                number_json(param_number(params, "window_seconds", Decimal::ZERO)),
            );
            hit.details.insert(
                "observed_count".to_owned(),
                Value::from(context.window_stats.count),
            );
            hit.details.insert(
                "observed_amount".to_owned(),
                Value::String(money_text(&context.window_stats.total_amount)),
            );
            hit.details.insert(
                "max_count".to_owned(),
                max_count.map_or(Value::Null, number_json),
            );
            hit.details
                .insert("max_amount".to_owned(), decimal_json(max_amount));
            Some(hit)
        }
        AmlRuleType::Structuring => {
            let band = structuring_band(params)?;
            let clustered = context
                .window_stats
                .amounts
                .iter()
                .filter(|amount| (band.lower..band.upper).contains(*amount))
                .count();
            if Decimal::from(clustered) < band.min_count {
                return None;
            }
            let mut hit = base_hit(rule);
            hit.reason =
                "Structuring pattern detected: repeated amounts just below the reporting threshold"
                    .to_owned();
            hit.details.insert(
                "threshold".to_owned(),
                Value::String(money_text(&band.upper)),
            );
            hit.details
                .insert("band_percent".to_owned(), number_json(band.band_percent));
            hit.details
                .insert("observed_count".to_owned(), Value::from(clustered as i64));
            hit.details
                .insert("min_count".to_owned(), number_json(band.min_count));
            hit.details.insert(
                "window_seconds".to_owned(),
                number_json(param_number(params, "window_seconds", Decimal::ZERO)),
            );
            Some(hit)
        }
        AmlRuleType::RiskTier => {
            let tier_raw = params.get("tier").and_then(Value::as_str)?;
            let tier = RiskTier::parse(tier_raw)?;
            let min_amount = param_money(params, "min_amount");
            if min_amount.is_some_and(|min| context.amount < min) {
                return None;
            }
            if context.risk_tier.rank() < tier.rank() {
                return None;
            }
            let mut hit = base_hit(rule);
            hit.reason = format!(
                "Merchant risk tier {} matched rule tier {}",
                context.risk_tier.as_str(),
                tier.as_str()
            );
            hit.details
                .insert("tier".to_owned(), Value::String(tier.as_str().to_owned()));
            hit.details
                .insert("min_amount".to_owned(), decimal_json(min_amount));
            hit.details.insert(
                "amount".to_owned(),
                Value::String(money_text(&context.amount)),
            );
            Some(hit)
        }
        AmlRuleType::CounterpartyCountry => {
            let countries = param_strings(params, "countries");
            let mode = params
                .get("mode")
                .and_then(Value::as_str)
                .map(str::to_uppercase)
                .unwrap_or_else(|| "DENY".to_owned());
            let country = context
                .counterparty_country
                .as_ref()
                .map(|value| value.to_uppercase())?;
            if country.is_empty() {
                return None;
            }
            let listed = countries.contains(&country);
            let allowed_mode = mode == "ALLOW";
            if allowed_mode && listed {
                return None;
            }
            if !allowed_mode && !listed {
                return None;
            }
            let mut hit = base_hit(rule);
            hit.reason = if mode == "ALLOW" {
                format!("Counterparty country {country} is outside the allowed list")
            } else {
                format!("Counterparty country {country} is denied by rule")
            };
            hit.details
                .insert("country".to_owned(), Value::String(country));
            hit.details.insert("mode".to_owned(), Value::String(mode));
            hit.details.insert(
                "countries".to_owned(),
                Value::Array(countries.into_iter().map(Value::String).collect()),
            );
            Some(hit)
        }
        AmlRuleType::Rail => {
            let rail_codes = param_strings(params, "rail_codes");
            if rail_codes.is_empty() {
                return None;
            }
            let rail = context
                .rail_code
                .as_ref()
                .map(|value| value.to_uppercase())?;
            if !rail_codes.contains(&rail) {
                return None;
            }
            let min_amount = param_money(params, "min_amount");
            if min_amount.is_some_and(|min| context.amount < min) {
                return None;
            }
            let mut hit = base_hit(rule);
            hit.reason = format!("Rail {rail} matched a rail specific AML rule");
            hit.details.insert("rail".to_owned(), Value::String(rail));
            hit.details
                .insert("min_amount".to_owned(), decimal_json(min_amount));
            Some(hit)
        }
        AmlRuleType::MerchantDirectAmount => {
            let min_amount = param_money(params, "min_amount")?;
            if context.settlement_target != SettlementTarget::MerchantDirect {
                return None;
            }
            if context.amount < min_amount {
                return None;
            }
            let mut hit = base_hit(rule);
            hit.action = AmlAction::CaseOnly;
            hit.reason =
                "Merchant direct settlement threshold reached; platform holds no cash".to_owned();
            hit.details.insert(
                "min_amount".to_owned(),
                Value::String(money_text(&min_amount)),
            );
            hit.details.insert(
                "amount".to_owned(),
                Value::String(money_text(&context.amount)),
            );
            Some(hit)
        }
    }
}

/// `resolveEffectiveAction`: the strongest action, and `HOLD` becomes `CASE_ONLY` for a
/// merchant-direct settlement because the platform holds no cash.
#[must_use]
pub fn resolve_effective_action(
    hits: &[AmlRuleHit],
    settlement_target: SettlementTarget,
) -> Option<AmlAction> {
    let mut action: Option<AmlAction> = None;
    for hit in hits {
        match action {
            None => action = Some(hit.action),
            Some(current) if hit.action.rank() > current.rank() => action = Some(hit.action),
            Some(_) => {}
        }
    }
    let action = action?;
    if action == AmlAction::Hold && settlement_target == SettlementTarget::MerchantDirect {
        return Some(AmlAction::CaseOnly);
    }
    Some(action)
}

/// `evaluateAmlRules`.
#[must_use]
pub fn evaluate_aml_rules(
    rules: &[AmlRuleDefinition],
    context: &AmlEvaluationContext,
) -> AmlEvaluationResult {
    let mut hits = Vec::new();
    for rule in rules {
        if !is_rule_effective(rule, context.now) {
            continue;
        }
        if let Some(hit) = evaluate_rule(rule, context) {
            hits.push(hit);
        }
    }

    let mut severity_inputs = Vec::new();
    let mut severity: Option<Severity> = if hits.is_empty() {
        None
    } else {
        Some(Severity::Low)
    };
    for hit in &hits {
        severity = match severity {
            None => Some(hit.severity),
            Some(current) => Some(max_severity(current, hit.severity)),
        };
    }

    let correlated_escalation = context.velocity_flagged && !hits.is_empty();
    if correlated_escalation {
        if let Some(from) = severity {
            severity_inputs.push(SeverityInput {
                source: "VELOCITY_FLAG_CORRELATION".to_owned(),
                effect: "Velocity FLAG correlated with an AML rule hit".to_owned(),
                from: Some(from),
                to: Severity::Critical,
            });
            severity = Some(Severity::Critical);
        }
    }

    if let Some(current) = severity.filter(|_| context.risk_tier == RiskTier::High) {
        let raised = raise_severity(current, 1);
        if raised != current {
            severity_inputs.push(SeverityInput {
                source: "MERCHANT_RISK_TIER_HIGH".to_owned(),
                effect: "Merchant risk tier HIGH".to_owned(),
                from: Some(current),
                to: raised,
            });
            severity = Some(raised);
        }
    }

    let volume_multiple = Decimal::from(3);
    let volume_breach = context
        .expected_monthly_volume
        .filter(|expected| *expected > Decimal::ZERO)
        .map(|expected| expected * volume_multiple)
        .filter(|threshold| context.amount > *threshold);
    if let Some(current) = severity.filter(|_| volume_breach.is_some()) {
        let raised = raise_severity(current, 1);
        severity_inputs.push(SeverityInput {
            source: "VOLUME_MULTIPLE_EXCEEDED".to_owned(),
            effect: format!("Amount exceeds {volume_multiple}x declared expected monthly volume"),
            from: Some(current),
            to: raised,
        });
        severity = Some(raised);
    }

    if let Some(current) = severity.filter(|_| context.open_case_count > 0) {
        let raised = raise_severity(current, 1);
        severity_inputs.push(SeverityInput {
            source: "OPEN_CASE_EXISTS".to_owned(),
            effect: "Subject already has an open compliance case".to_owned(),
            from: Some(current),
            to: raised,
        });
        severity = Some(raised);
    }

    let confirmed_sanctions = context.screening_result == Some(ScreeningResultCode::ConfirmedMatch)
        && context.screening_list_type == Some(ScreeningListType::Sanctions);
    if let Some(current) = severity.filter(|_| confirmed_sanctions) {
        severity_inputs.push(SeverityInput {
            source: "SCREENING_CONFIRMED_SANCTIONS".to_owned(),
            effect: "Confirmed sanctions match".to_owned(),
            from: Some(current),
            to: Severity::Critical,
        });
        severity = Some(Severity::Critical);
    }

    let potential_pep = context.screening_result == Some(ScreeningResultCode::PotentialMatch)
        && context.screening_list_type == Some(ScreeningListType::Pep);
    if let Some(current) =
        severity.filter(|current| potential_pep && current.rank() < Severity::High.rank())
    {
        severity_inputs.push(SeverityInput {
            source: "SCREENING_POTENTIAL_PEP".to_owned(),
            effect: "Potential PEP match".to_owned(),
            from: Some(current),
            to: Severity::High,
        });
        severity = Some(Severity::High);
    }

    let action = if hits.is_empty() {
        None
    } else {
        resolve_effective_action(&hits, context.settlement_target)
    };
    AmlEvaluationResult {
        requires_case: !hits.is_empty(),
        requires_hold: action == Some(AmlAction::Hold),
        blocks: action == Some(AmlAction::Block),
        hits,
        action,
        effective_action: action,
        severity,
        severity_inputs,
        correlated_escalation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screening::{ScreeningListType, ScreeningResultCode};

    fn now() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-11-28 12:00:00", "%Y-%m-%d %H:%M:%S").expect("date")
    }

    fn rule(
        code: &str,
        rule_type: AmlRuleType,
        action: AmlAction,
        severity: Severity,
        params: Value,
    ) -> AmlRuleDefinition {
        AmlRuleDefinition {
            id: Uuid::now_v7(),
            code: code.to_owned(),
            name: code.to_owned(),
            rule_type,
            scope: Map::new(),
            params: match params {
                Value::Object(map) => map,
                _ => Map::new(),
            },
            action,
            base_severity: severity,
            active: true,
            version: 1,
            effective_from: now() - Duration::days(1),
            effective_to: None,
        }
    }

    fn context(amount: &str, target: SettlementTarget) -> AmlEvaluationContext {
        AmlEvaluationContext {
            subject_type: AmlSubjectType::PaymentAttempt,
            subject_id: "link-1".to_owned(),
            merchant_id: Uuid::nil(),
            amount: amount.parse().expect("amount"),
            currency: "LYD".to_owned(),
            rail_code: Some("edfali".to_owned()),
            risk_tier: RiskTier::Standard,
            settlement_target: target,
            counterparty_country: Some("LY".to_owned()),
            window_stats: std::sync::Arc::new(AmlWindowStats::empty()),
            expected_monthly_volume: None,
            open_case_count: 0,
            velocity_flagged: false,
            screening_result: None,
            screening_list_type: None,
            now: now(),
        }
    }

    #[test]
    fn severity_helpers_match_the_ts_tables() {
        assert_eq!(raise_severity(Severity::Low, 1), Severity::Medium);
        assert_eq!(raise_severity(Severity::High, 2), Severity::Critical);
        assert_eq!(
            max_severity(Severity::High, Severity::Medium),
            Severity::High
        );
        assert_eq!(sla_hours_for_severity(Severity::Critical), 4);
        assert_eq!(sla_hours_for_severity(Severity::High), 24);
        assert_eq!(sla_hours_for_severity(Severity::Medium), 72);
        assert_eq!(sla_hours_for_severity(Severity::Low), 120);
        assert_eq!(
            sla_due_at(Severity::High, now()) - now(),
            Duration::hours(24)
        );
    }

    #[test]
    fn rule_effectiveness_respects_the_window() {
        let mut rule = rule(
            "R1",
            AmlRuleType::SingleAmount,
            AmlAction::Flag,
            Severity::Medium,
            serde_json::json!({"min_amount": "10"}),
        );
        assert!(is_rule_effective(&rule, now()));
        rule.active = false;
        assert!(!is_rule_effective(&rule, now()));
        rule.active = true;
        rule.effective_from = now() + Duration::minutes(1);
        assert!(!is_rule_effective(&rule, now()));
        rule.effective_from = now() - Duration::days(1);
        rule.effective_to = Some(now());
        assert!(!is_rule_effective(&rule, now()));
        rule.effective_to = Some(now() + Duration::minutes(1));
        assert!(is_rule_effective(&rule, now()));
    }

    #[test]
    fn single_amount_and_currency_scope() {
        let scoped = rule(
            "SINGLE_LYD",
            AmlRuleType::SingleAmount,
            AmlAction::Flag,
            Severity::Medium,
            serde_json::json!({"min_amount": "1000", "currency": "lyd"}),
        );
        let other_currency = rule(
            "SINGLE_USD",
            AmlRuleType::SingleAmount,
            AmlAction::Flag,
            Severity::Medium,
            serde_json::json!({"min_amount": "1000", "currency": "USD"}),
        );
        let rules = vec![scoped, other_currency];
        let ctx = context("999.9999", SettlementTarget::PlatformClearing);
        assert!(evaluate_aml_rules(&rules, &ctx).hits.is_empty());
        let ctx = context("1000.0000", SettlementTarget::PlatformClearing);
        let result = evaluate_aml_rules(&rules, &ctx);
        assert_eq!(result.hits.len(), 1);
        assert_eq!(result.hits[0].rule_code, "SINGLE_LYD");
        assert_eq!(
            result.hits[0].details["min_amount"],
            Value::String("1000.0000".to_owned())
        );
        assert_eq!(result.effective_action, Some(AmlAction::Flag));
    }

    #[test]
    fn cumulative_window_counts_and_amounts() {
        let rule = rule(
            "CUM",
            AmlRuleType::CumulativeWindow,
            AmlAction::Block,
            Severity::High,
            serde_json::json!({"max_count": 2, "window_seconds": 86_400}),
        );
        let mut ctx = context("10", SettlementTarget::PlatformClearing);
        ctx.window_stats = std::sync::Arc::new(AmlWindowStats {
            count: 2,
            total_amount: Decimal::from(20),
            amounts: Vec::new(),
        });
        assert!(evaluate_aml_rules(std::slice::from_ref(&rule), &ctx)
            .hits
            .is_empty());
        std::sync::Arc::make_mut(&mut ctx.window_stats).count = 3;
        let result = evaluate_aml_rules(&[rule], &ctx);
        assert_eq!(result.hits.len(), 1);
        assert!(result.blocks);
        assert_eq!(result.hits[0].details["observed_count"], Value::from(3));
    }

    #[test]
    fn structuring_band_counts_only_amounts_just_below_the_threshold() {
        let rule = rule(
            "STRUCT",
            AmlRuleType::Structuring,
            AmlAction::Hold,
            Severity::High,
            serde_json::json!({"threshold": "10000", "band_percent": 10, "min_count": 2}),
        );
        let band = structuring_band(&rule.params).expect("band");
        assert_eq!(money_text(&band.lower), "9000.0000");
        assert_eq!(money_text(&band.upper), "10000.0000");
        let mut ctx = context("10", SettlementTarget::PlatformClearing);
        ctx.window_stats = std::sync::Arc::new(AmlWindowStats {
            count: 3,
            total_amount: Decimal::ZERO,
            amounts: vec![
                "9000.0000".parse().expect("amount"),
                "9500.0000".parse().expect("amount"),
                "10000.0000".parse().expect("amount"),
            ],
        });
        let result = evaluate_aml_rules(&[rule], &ctx);
        assert_eq!(result.hits.len(), 1);
        assert_eq!(result.hits[0].details["observed_count"], Value::from(2));
        assert!(result.requires_hold);
    }

    #[test]
    fn risk_tier_country_rail_and_merchant_direct() {
        let tier_rule = rule(
            "TIER",
            AmlRuleType::RiskTier,
            AmlAction::Flag,
            Severity::Medium,
            serde_json::json!({"tier": "HIGH"}),
        );
        let ctx = context("10", SettlementTarget::PlatformClearing);
        assert!(evaluate_aml_rules(std::slice::from_ref(&tier_rule), &ctx)
            .hits
            .is_empty());
        let mut high = context("10", SettlementTarget::PlatformClearing);
        high.risk_tier = RiskTier::High;
        assert_eq!(
            evaluate_aml_rules(std::slice::from_ref(&tier_rule), &high)
                .hits
                .len(),
            1
        );

        let country_rule = rule(
            "COUNTRY",
            AmlRuleType::CounterpartyCountry,
            AmlAction::Block,
            Severity::High,
            serde_json::json!({"countries": ["KP", "IR"], "mode": "DENY"}),
        );
        let mut sanctioned = context("10", SettlementTarget::PlatformClearing);
        sanctioned.counterparty_country = Some("ir".to_owned());
        assert!(evaluate_aml_rules(std::slice::from_ref(&country_rule), &sanctioned).blocks);
        assert!(evaluate_aml_rules(
            std::slice::from_ref(&country_rule),
            &context("10", SettlementTarget::PlatformClearing)
        )
        .hits
        .is_empty());

        let rail_rule = rule(
            "RAIL",
            AmlRuleType::Rail,
            AmlAction::Flag,
            Severity::Medium,
            serde_json::json!({"rail_codes": ["edfali"], "min_amount": "100"}),
        );
        assert!(evaluate_aml_rules(
            std::slice::from_ref(&rail_rule),
            &context("99", SettlementTarget::PlatformClearing)
        )
        .hits
        .is_empty());
        assert_eq!(
            evaluate_aml_rules(
                std::slice::from_ref(&rail_rule),
                &context("100", SettlementTarget::PlatformClearing)
            )
            .hits
            .len(),
            1
        );

        let direct_rule = rule(
            "DIRECT",
            AmlRuleType::MerchantDirectAmount,
            AmlAction::Block,
            Severity::High,
            serde_json::json!({"min_amount": "50"}),
        );
        let result = evaluate_aml_rules(
            std::slice::from_ref(&direct_rule),
            &context("60", SettlementTarget::MerchantDirect),
        );
        assert_eq!(result.hits[0].action, AmlAction::CaseOnly);
        assert!(!result.blocks);
        assert!(evaluate_aml_rules(
            std::slice::from_ref(&direct_rule),
            &context("60", SettlementTarget::PlatformClearing)
        )
        .hits
        .is_empty());
    }

    #[test]
    fn hold_becomes_case_only_for_merchant_direct() {
        let hold_rule = rule(
            "HOLD",
            AmlRuleType::SingleAmount,
            AmlAction::Hold,
            Severity::High,
            serde_json::json!({"min_amount": "10"}),
        );
        let platform = evaluate_aml_rules(
            std::slice::from_ref(&hold_rule),
            &context("20", SettlementTarget::PlatformClearing),
        );
        assert_eq!(platform.effective_action, Some(AmlAction::Hold));
        assert!(platform.requires_hold);
        let direct = evaluate_aml_rules(
            &[hold_rule],
            &context("20", SettlementTarget::MerchantDirect),
        );
        assert_eq!(direct.effective_action, Some(AmlAction::CaseOnly));
        assert!(!direct.requires_hold);
        assert!(direct.requires_case);
    }

    #[test]
    fn strongest_action_wins_across_rules() {
        let flag = rule(
            "F",
            AmlRuleType::SingleAmount,
            AmlAction::Flag,
            Severity::Low,
            serde_json::json!({"min_amount": "1"}),
        );
        let block = rule(
            "B",
            AmlRuleType::SingleAmount,
            AmlAction::Block,
            Severity::High,
            serde_json::json!({"min_amount": "1"}),
        );
        let result = evaluate_aml_rules(
            &[flag, block],
            &context("2", SettlementTarget::PlatformClearing),
        );
        assert_eq!(result.effective_action, Some(AmlAction::Block));
        assert!(result.blocks);
        assert_eq!(result.severity, Some(Severity::High));
    }

    #[test]
    fn severity_escalations_follow_the_ts_order() {
        let flag = rule(
            "F",
            AmlRuleType::SingleAmount,
            AmlAction::Flag,
            Severity::Low,
            serde_json::json!({"min_amount": "1"}),
        );
        let mut ctx = context("100", SettlementTarget::PlatformClearing);
        ctx.velocity_flagged = true;
        let result = evaluate_aml_rules(std::slice::from_ref(&flag), &ctx);
        assert!(result.correlated_escalation);
        assert_eq!(result.severity, Some(Severity::Critical));
        assert_eq!(
            result.severity_inputs[0].source,
            "VELOCITY_FLAG_CORRELATION"
        );

        let mut ctx = context("100", SettlementTarget::PlatformClearing);
        ctx.risk_tier = RiskTier::High;
        ctx.open_case_count = 1;
        ctx.expected_monthly_volume = Some(Decimal::from(1));
        let result = evaluate_aml_rules(std::slice::from_ref(&flag), &ctx);
        assert_eq!(result.severity, Some(Severity::Critical));
        assert_eq!(result.severity_inputs.len(), 3);
        assert_eq!(result.severity_inputs[0].source, "MERCHANT_RISK_TIER_HIGH");
        assert_eq!(result.severity_inputs[1].source, "VOLUME_MULTIPLE_EXCEEDED");
        assert_eq!(result.severity_inputs[2].source, "OPEN_CASE_EXISTS");

        let mut ctx = context("100", SettlementTarget::PlatformClearing);
        ctx.screening_result = Some(ScreeningResultCode::PotentialMatch);
        ctx.screening_list_type = Some(ScreeningListType::Pep);
        let result = evaluate_aml_rules(std::slice::from_ref(&flag), &ctx);
        assert_eq!(result.severity, Some(Severity::High));
        assert_eq!(result.severity_inputs[0].source, "SCREENING_POTENTIAL_PEP");
    }

    #[test]
    fn no_effective_rule_produces_no_decision() {
        let mut rule = rule(
            "OLD",
            AmlRuleType::SingleAmount,
            AmlAction::Block,
            Severity::Critical,
            serde_json::json!({"min_amount": "1"}),
        );
        rule.effective_to = Some(now() - Duration::days(1));
        let result =
            evaluate_aml_rules(&[rule], &context("100", SettlementTarget::PlatformClearing));
        assert!(result.hits.is_empty());
        assert!(result.effective_action.is_none());
        assert!(result.severity.is_none());
        assert!(!result.requires_case);
    }
}
