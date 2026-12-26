//! Velocity rules: scope matching, the Redis window key and the exceeded predicate.
//!
//! Port of `core-back/engine/guards/AttemptGuardPipeline.ts:214-292` (`ACTIVE_ATTEMPT_STATUSES`,
//! `isTerminalStatus`, `matchesScope`, `velocityScopeKey`), the evaluation loop at `:1163-1338` and
//! the `CachePort.incrWindowCounter` contract the TypeScript store implements
//! (`core-back/lib/storageEngine/redisCacheAndVelocityAdapter.ts`).
//!
//! The guard has two window backends, exactly like TS:
//!
//! 1. the velocity store (Redis `pgcache:vel:<ruleId>:<scopeKey>:<windowSeconds>`), reached through
//!    the [`VelocityCounter`] seam; the counter increments and answers the window in one call;
//! 2. the SQL fallback ([`crate::pipeline`] `collect_scoped_window_stats`), used when no store is
//!    configured — the default of [`crate::pipeline::run_guard`].
//!
//! A rule counts the attempts of its **scope**, so counters never mix one merchant's volume into
//! another's.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use uuid::Uuid;

/// `ACTIVE_ATTEMPT_STATUSES`: the attempts a window counts.
pub const ACTIVE_ATTEMPT_STATUSES: [&str; 7] = [
    "CREATED",
    "INITIATING",
    "AWAITING_CUSTOMER",
    "AUTHORIZING",
    "VERIFYING",
    "SUCCEEDED",
    "UNKNOWN",
];

/// `isTerminalStatus`: `FAILED`, `EXPIRED`, `CANCELLED`, `BLOCKED`.
#[must_use]
pub fn is_terminal_status(status: &str) -> bool {
    matches!(status, "FAILED" | "EXPIRED" | "CANCELLED" | "BLOCKED")
}

/// `VelocityScopeType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VelocityScopeType {
    EndClientIp,
    EndClientPhone,
    EndClientCard,
    Merchant,
    Application,
    Rail,
    Link,
}

impl VelocityScopeType {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EndClientIp => "END_CLIENT_IP",
            Self::EndClientPhone => "END_CLIENT_PHONE",
            Self::EndClientCard => "END_CLIENT_CARD",
            Self::Merchant => "MERCHANT",
            Self::Application => "APPLICATION",
            Self::Rail => "RAIL",
            Self::Link => "LINK",
        }
    }

    /// Parse a scope type; unknown input is refused (the TS default branch matches nothing).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "END_CLIENT_IP" => Some(Self::EndClientIp),
            "END_CLIENT_PHONE" => Some(Self::EndClientPhone),
            "END_CLIENT_CARD" => Some(Self::EndClientCard),
            "MERCHANT" => Some(Self::Merchant),
            "APPLICATION" => Some(Self::Application),
            "RAIL" => Some(Self::Rail),
            "LINK" => Some(Self::Link),
            _ => None,
        }
    }
}

/// `VelocityAction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VelocityAction {
    Reject,
    Flag,
}

impl VelocityAction {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reject => "REJECT",
            Self::Flag => "FLAG",
        }
    }

    /// Parse an action value.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "REJECT" => Some(Self::Reject),
            "FLAG" => Some(Self::Flag),
            _ => None,
        }
    }
}

/// A `velocity_rules` row (`VelocityRuleRow`).
#[derive(Debug, Clone, PartialEq)]
pub struct VelocityRule {
    pub id: Uuid,
    pub scope_type: VelocityScopeType,
    pub scope_value: Option<String>,
    pub window_seconds: i32,
    pub max_count: Option<i32>,
    pub max_amount: Option<Decimal>,
    pub action: VelocityAction,
    pub active: bool,
    pub version: i32,
    pub effective_from: NaiveDateTime,
    pub effective_to: Option<NaiveDateTime>,
}

impl VelocityRule {
    /// `rule.active && effective_from <= now && (effective_to is null || effective_to > now)`.
    #[must_use]
    pub fn is_effective(&self, now: NaiveDateTime) -> bool {
        if !self.active {
            return false;
        }
        if self.effective_from > now {
            return false;
        }
        if self.effective_to.is_some_and(|until| until <= now) {
            return false;
        }
        true
    }
}

/// The context a scope is compared against (`matchesScope`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VelocityScope {
    pub merchant_id: Uuid,
    pub application_id: Uuid,
    pub link_id: Uuid,
    pub rail_code: String,
    pub client_ip: Option<String>,
    pub client_phone: Option<String>,
    pub card_alias: Option<String>,
    pub currency: String,
}

/// `matchesScope`: a rule with no `scope_value` applies to every subject of that type that
/// carries the subject attribute (`END_CLIENT_*` rules never match when that client fact is
/// absent).
#[must_use]
pub fn matches_scope(rule: &VelocityRule, scope: &VelocityScope) -> bool {
    match rule.scope_type {
        VelocityScopeType::Merchant => rule
            .scope_value
            .as_ref()
            .is_none_or(|value| *value == scope.merchant_id.to_string()),
        VelocityScopeType::Application => rule
            .scope_value
            .as_ref()
            .is_none_or(|value| *value == scope.application_id.to_string()),
        VelocityScopeType::Link => rule
            .scope_value
            .as_ref()
            .is_none_or(|value| *value == scope.link_id.to_string()),
        VelocityScopeType::Rail => rule
            .scope_value
            .as_ref()
            .is_none_or(|value| *value == scope.rail_code),
        VelocityScopeType::EndClientIp => scope
            .client_ip
            .as_ref()
            .is_some_and(|ip| rule.scope_value.as_ref().is_none_or(|value| ip == value)),
        VelocityScopeType::EndClientPhone => scope
            .client_phone
            .as_ref()
            .is_some_and(|phone| rule.scope_value.as_ref().is_none_or(|value| phone == value)),
        VelocityScopeType::EndClientCard => scope
            .card_alias
            .as_ref()
            .is_some_and(|alias| rule.scope_value.as_ref().is_none_or(|value| alias == value)),
    }
}

/// `velocityScopeKey`: `<subject>:<currency>`, and `None` when the subject has no value (an
/// `END_CLIENT_*` rule without the corresponding client fact cannot use the counter store).
#[must_use]
pub fn velocity_scope_key(scope_type: VelocityScopeType, scope: &VelocityScope) -> Option<String> {
    let suffix = format!(":{}", scope.currency);
    let subject = match scope_type {
        VelocityScopeType::Merchant => scope.merchant_id.to_string(),
        VelocityScopeType::Application => scope.application_id.to_string(),
        VelocityScopeType::Link => scope.link_id.to_string(),
        VelocityScopeType::Rail => scope.rail_code.clone(),
        VelocityScopeType::EndClientIp => scope.client_ip.clone()?,
        VelocityScopeType::EndClientPhone => scope.client_phone.clone()?,
        VelocityScopeType::EndClientCard => scope.card_alias.clone()?,
    };
    Some(format!("{subject}{suffix}"))
}

/// One velocity evaluation (`VelocityEvaluation`).
#[derive(Debug, Clone, PartialEq)]
pub struct VelocityEvaluation {
    pub rule: VelocityRule,
    pub count: i64,
    pub total_amount: Decimal,
    pub exceeded: bool,
}

/// The SQL-fallback predicate (`:1252-1258`): a count at the ceiling or an amount that the next
/// attempt would push over the ceiling.
#[must_use]
pub fn window_exceeded(
    rule: &VelocityRule,
    count: i64,
    total_amount: Decimal,
    attempt_amount: Decimal,
) -> bool {
    let count_exceeded = rule
        .max_count
        .is_some_and(|maximum| count >= i64::from(maximum));
    let amount_exceeded = rule
        .max_amount
        .is_some_and(|maximum| total_amount + attempt_amount > maximum);
    count_exceeded || amount_exceeded
}

/// The window a counter store answers for one rule.
#[derive(Debug, Clone, PartialEq)]
pub struct VelocityWindowStat {
    pub count: i64,
    pub amount: Decimal,
}

/// The answer of a counter store for one evaluated rule (`evaluation.windowStats[...]`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VelocityWindowResult {
    pub stats: BTreeMap<String, VelocityWindowStat>,
    pub violated_rule_ids: Vec<String>,
    pub flagged_rule_ids: Vec<String>,
}

impl VelocityWindowResult {
    /// `evaluation.violatedRuleIds.includes(id) || evaluation.flaggedRuleIds.includes(id)`.
    #[must_use]
    pub fn exceeded(&self, rule_id: &str) -> bool {
        self.violated_rule_ids.iter().any(|id| id == rule_id)
            || self.flagged_rule_ids.iter().any(|id| id == rule_id)
    }

    /// The stat of the rule, defaulting to a zero window (`:1227`).
    #[must_use]
    pub fn stat(&self, rule_id: &str) -> VelocityWindowStat {
        self.stats
            .get(rule_id)
            .cloned()
            .unwrap_or(VelocityWindowStat {
                count: 0,
                amount: Decimal::ZERO,
            })
    }
}

/// One increment request handed to a [`VelocityCounter`].
#[derive(Debug, Clone, PartialEq)]
pub struct VelocityCounterRequest {
    pub rule_id: String,
    pub scope_key: String,
    pub window_seconds: i64,
    /// `maxCount ?? Number.MAX_SAFE_INTEGER` in TS; `None` keeps the store's boundless count.
    pub max_count: Option<i64>,
    pub max_amount: Option<Decimal>,
}

/// The future a counter store returns.
pub type VelocityFuture<'a> =
    Pin<Box<dyn Future<Output = Result<VelocityWindowResult, String>> + Send + 'a>>;

/// The Redis velocity store seam (`CachePort.incrWindowCounter`).
///
/// The policy on a store failure is the deployment's (`REDIS_VELOCITY_FAILURE_POLICY`): a caller
/// that cannot get an answer must decide between the SQL fallback and a refusal; the guard never
/// treats a failed counter as "not exceeded" silently.
pub trait VelocityCounter: Sync {
    /// Increments the window and answers the counters of the requested rules.
    fn incr_window<'a>(
        &'a self,
        request: &'a VelocityCounterRequest,
        amount: Decimal,
        now_ms: i64,
    ) -> VelocityFuture<'a>;
}

/// Builds the counter request of one rule (`:1205-1226`).
#[must_use]
pub fn counter_request(rule: &VelocityRule, scope_key: String) -> VelocityCounterRequest {
    VelocityCounterRequest {
        rule_id: rule.id.to_string(),
        scope_key,
        window_seconds: i64::from(rule.window_seconds.max(1)),
        max_count: rule.max_count.map(i64::from),
        max_amount: rule.max_amount,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn now() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-11-28 12:00:00", "%Y-%m-%d %H:%M:%S").expect("date")
    }

    fn scope() -> VelocityScope {
        VelocityScope {
            merchant_id: Uuid::from_u128(1),
            application_id: Uuid::from_u128(2),
            link_id: Uuid::from_u128(3),
            rail_code: "edfali".to_owned(),
            client_ip: Some("1.2.3.4".to_owned()),
            client_phone: Some("0912345678".to_owned()),
            card_alias: Some("411111".to_owned()),
            currency: "LYD".to_owned(),
        }
    }

    fn rule(scope_type: VelocityScopeType, scope_value: Option<&str>) -> VelocityRule {
        VelocityRule {
            id: Uuid::from_u128(9),
            scope_type,
            scope_value: scope_value.map(str::to_owned),
            window_seconds: 300,
            max_count: Some(3),
            max_amount: Some("5000".parse().expect("money")),
            action: VelocityAction::Reject,
            active: true,
            version: 1,
            effective_from: now() - Duration::days(1),
            effective_to: None,
        }
    }

    #[test]
    fn active_and_terminal_statuses() {
        assert_eq!(ACTIVE_ATTEMPT_STATUSES.len(), 7);
        assert!(ACTIVE_ATTEMPT_STATUSES.contains(&"SUCCEEDED"));
        assert!(!ACTIVE_ATTEMPT_STATUSES.contains(&"BLOCKED"));
        for terminal in ["FAILED", "EXPIRED", "CANCELLED", "BLOCKED"] {
            assert!(is_terminal_status(terminal), "{terminal}");
        }
        for live in ["CREATED", "AUTHORIZING", "SUCCEEDED", "UNKNOWN"] {
            assert!(!is_terminal_status(live), "{live}");
        }
    }

    #[test]
    fn scope_values_compare_and_null_applies_to_all() {
        let scope = scope();
        assert!(matches_scope(
            &rule(VelocityScopeType::Merchant, None),
            &scope
        ));
        assert!(matches_scope(
            &rule(
                VelocityScopeType::Merchant,
                Some(scope.merchant_id.to_string().as_str())
            ),
            &scope
        ));
        assert!(!matches_scope(
            &rule(
                VelocityScopeType::Merchant,
                Some(Uuid::from_u128(7).to_string().as_str())
            ),
            &scope
        ));
        assert!(matches_scope(
            &rule(VelocityScopeType::Rail, Some("edfali")),
            &scope
        ));
        assert!(!matches_scope(
            &rule(VelocityScopeType::Rail, Some("sadad")),
            &scope
        ));
        assert!(matches_scope(
            &rule(VelocityScopeType::EndClientIp, Some("1.2.3.4")),
            &scope
        ));
        assert!(!matches_scope(
            &rule(VelocityScopeType::EndClientIp, Some("5.6.7.8")),
            &scope
        ));
        // An END_CLIENT rule whose client fact is absent does not match (even with no scope_value).
        let mut anonymous = scope.clone();
        anonymous.client_ip = None;
        anonymous.client_phone = None;
        anonymous.card_alias = None;
        assert!(!matches_scope(
            &rule(VelocityScopeType::EndClientPhone, Some("0912345678")),
            &anonymous
        ));
        assert!(!matches_scope(
            &rule(VelocityScopeType::EndClientIp, None),
            &anonymous
        ));
        assert!(!matches_scope(
            &rule(VelocityScopeType::EndClientPhone, None),
            &anonymous
        ));
        assert!(!matches_scope(
            &rule(VelocityScopeType::EndClientCard, None),
            &anonymous
        ));
        assert!(matches_scope(
            &rule(VelocityScopeType::EndClientIp, None),
            &scope
        ));
    }

    #[test]
    fn scope_keys_carry_the_currency() {
        let scope = scope();
        assert_eq!(
            velocity_scope_key(VelocityScopeType::Merchant, &scope).as_deref(),
            Some("00000000-0000-0000-0000-000000000001:LYD")
        );
        assert_eq!(
            velocity_scope_key(VelocityScopeType::Rail, &scope).as_deref(),
            Some("edfali:LYD")
        );
        let mut no_card = scope.clone();
        no_card.card_alias = None;
        assert_eq!(
            velocity_scope_key(VelocityScopeType::EndClientCard, &no_card),
            None
        );
    }

    #[test]
    fn window_predicate_matches_the_ts_count_and_amount_rules() {
        let rule = rule(VelocityScopeType::Merchant, None);
        let amount: Decimal = "100".parse().expect("money");
        // count >= maxCount
        assert!(window_exceeded(&rule, 3, Decimal::ZERO, amount));
        assert!(!window_exceeded(&rule, 2, Decimal::ZERO, amount));
        // total + amount > maxAmount
        assert!(window_exceeded(
            &rule,
            0,
            "4950".parse().expect("money"),
            "100".parse().expect("money")
        ));
        assert!(!window_exceeded(
            &rule,
            0,
            "4900".parse().expect("money"),
            "100".parse().expect("money")
        ));
        let mut no_amount = rule;
        no_amount.max_amount = None;
        no_amount.max_count = None;
        assert!(!window_exceeded(&no_amount, 100, Decimal::ZERO, amount));
    }

    #[test]
    fn rule_effectiveness() {
        let mut rule = rule(VelocityScopeType::Merchant, None);
        assert!(rule.is_effective(now()));
        rule.active = false;
        assert!(!rule.is_effective(now()));
        rule.active = true;
        rule.effective_from = now() + Duration::seconds(1);
        assert!(!rule.is_effective(now()));
        rule.effective_from = now() - Duration::days(1);
        rule.effective_to = Some(now());
        assert!(!rule.is_effective(now()));
        rule.effective_to = Some(now() + Duration::seconds(1));
        assert!(rule.is_effective(now()));
    }

    #[test]
    fn counter_request_floors_the_window() {
        let mut rule = rule(VelocityScopeType::Merchant, None);
        rule.window_seconds = 0;
        let request = counter_request(&rule, "m:LYD".to_owned());
        assert_eq!(request.window_seconds, 1);
        assert_eq!(request.max_count, Some(3));
        assert_eq!(request.rule_id, rule.id.to_string());
        assert_eq!(request.scope_key, "m:LYD");
    }

    #[test]
    fn window_result_defaults_and_exceeded() {
        let mut result = VelocityWindowResult::default();
        result.violated_rule_ids.push("rule-1".to_owned());
        result.flagged_rule_ids.push("rule-2".to_owned());
        result.stats.insert(
            "rule-1".to_owned(),
            VelocityWindowStat {
                count: 4,
                amount: "10".parse().expect("money"),
            },
        );
        assert!(result.exceeded("rule-1"));
        assert!(result.exceeded("rule-2"));
        assert!(!result.exceeded("rule-3"));
        assert_eq!(result.stat("rule-1").count, 4);
        assert_eq!(result.stat("rule-3").count, 0);
        assert_eq!(result.stat("rule-3").amount, Decimal::ZERO);
    }
}
