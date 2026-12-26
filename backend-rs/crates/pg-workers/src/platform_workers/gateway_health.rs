//! Route-health sampling, the circuit breaker and its read-only recovery probes.
//!
//! Port of `core-back/engine/routeHealth/{GatewayHealthWorker,decision,policy,RouteHealthProbeService}.ts`
//! (`project-design/parts/01-core-back/14-route-health-and-circuit-breaker.md`).
//!
//! ## What one tick does
//!
//! 1. Expire admin overrides whose `health_override_expires_at` has passed (row-locked, event + audit,
//!    the three override cases cleared) and remind the reviewers of an override older than
//!    `overrideReviewHours` with ONE keyed `route.health.override_review:<id>` case.
//! 2. Rebuild the last hour of five-minute `gateway_health_samples` from the **attempts** (late terminal
//!    transitions are reflected without a second event source): delete the window, re-insert the
//!    buckets. Classification is passive (the attempt's own terminal outcome), never a probe.
//! 3. Recompute every route's counts since its last computed transition, run the pure policy
//!    ([`decide_route_health`]) and write `health_computed_state`; `health_state` only moves when no
//!    override is active. DEGRADED/OPEN_BREAKER open one keyed case (`route.health:<id>`), an override
//!    that disagrees with automation opens `route.health.override_conflict:<id>`, and recovery clears
//!    them. Every change inserts a `route_health_events` row and a system audit row.
//! 4. Half-open probes for due routes through the injected [`RouteHealthProbe`]. The default
//!    [`RouteHealthProbeService`] is read-only (it never records a credential-set verdict) and reuses
//!    the declared `CREDENTIAL_CHECK` flow or the authenticated base-URL probe of the pinned version;
//!    a route that needs a merchant-owned credential has no platform probe and is left to a person.
//!
//! The policy is the `route_health.policy` Platform Setting, parsed with the TS clamps and cached for
//! five seconds so a bad setting can never stop the worker. `mode: OFF` disables only the sampling part
//! (overrides still expire and are reviewed), exactly like `GatewayHealthWorker.tick`.
//!
//! Canary traffic is a **routing** input, not a worker decision: [`canary_selected`] is the stable
//! membership used by the visible-rails resolver, and the sample table keeps the per-route health the
//! resolver and the admin read model consume.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use pg_types::generated::enums::{HealthState, RouteHealthProbeMethod, RouteHealthProbeStatus};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tracing::warn;
use uuid::Uuid;

use crate::cases::{
    clear_keyed_case, raise_keyed_case, write_system_audit, CaseKind, KeyedCaseInput,
    MonitorPriority, SystemAudit,
};
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The Platform Setting key (`ROUTE_HEALTH_POLICY_KEY`).
pub const ROUTE_HEALTH_POLICY_KEY: &str = "route_health.policy";
/// Local cache TTL of the policy (`POLICY_CACHE_MS`).
pub const POLICY_CACHE_MS: u64 = 5_000;
/// `DEFAULT_GATEWAY_HEALTH_INTERVAL_MS` = `probeIntervalSeconds * 1000`.
pub const DEFAULT_GATEWAY_HEALTH_INTERVAL_MS: u64 = 60_000;
/// The five-minute bucket of the TS default policy.
pub const DEFAULT_SAMPLE_BUCKET_SECONDS: i64 = 300;
/// The one-hour lookback floor of the sampling query (`Math.max(3600, …)`).
pub const MIN_LOOKBACK_SECONDS: i64 = 3_600;

// ------------------------------------------------------------------------------------------------
// Policy (`policy.ts`)
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteHealthMode {
    Off,
    Shadow,
    Enforce,
}

impl RouteHealthMode {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "OFF" => Some(Self::Off),
            "SHADOW" => Some(Self::Shadow),
            "ENFORCE" => Some(Self::Enforce),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Shadow => "SHADOW",
            Self::Enforce => "ENFORCE",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RouteHealthPolicy {
    pub enabled: bool,
    pub mode: RouteHealthMode,
    pub sample_bucket_seconds: i64,
    pub window_seconds: i64,
    pub min_outcomes: i64,
    pub degrade_error_rate: f64,
    pub open_error_rate: f64,
    pub degrade_consecutive: i64,
    pub open_consecutive: i64,
    pub recover_degraded_probes: i64,
    pub recover_open_probes: i64,
    pub open_cooldown_seconds: i64,
    pub probe_interval_seconds: i64,
    pub probe_backoff_max_seconds: i64,
    pub canary_percent: f64,
    /// `canaryMaxAmount` as the normalized 4-decimal string (money stays `Decimal`).
    pub canary_max_amount: Option<String>,
    pub degraded_recover_min_outcomes: i64,
    pub degraded_recover_error_rate: f64,
    pub override_default_expiry_days: i64,
    pub override_max_expiry_days: i64,
    pub override_review_hours: i64,
}

impl Default for RouteHealthPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: RouteHealthMode::Enforce,
            sample_bucket_seconds: 300,
            window_seconds: 900,
            min_outcomes: 10,
            degrade_error_rate: 0.3,
            open_error_rate: 0.6,
            degrade_consecutive: 3,
            open_consecutive: 6,
            recover_degraded_probes: 2,
            recover_open_probes: 3,
            open_cooldown_seconds: 300,
            probe_interval_seconds: 60,
            probe_backoff_max_seconds: 900,
            canary_percent: 5.0,
            canary_max_amount: None,
            degraded_recover_min_outcomes: 10,
            degraded_recover_error_rate: 0.1,
            override_default_expiry_days: 7,
            override_max_expiry_days: 30,
            override_review_hours: 24,
        }
    }
}

/// JS `clamp(value, fallback, min, max)`: booleans, `null`, empty strings and non-finite numbers fall
/// back to the default.
fn clamp_number(value: Option<&Value>, fallback: f64, min: f64, max: f64) -> f64 {
    let Some(value) = value else {
        return fallback;
    };
    let number = match value {
        Value::Bool(_) => return fallback,
        Value::Null => return fallback,
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return fallback;
            }
            trimmed.parse::<f64>().ok()
        }
        _ => None,
    };
    match number {
        Some(number) if number.is_finite() => number.clamp(min, max),
        _ => fallback,
    }
}

fn clamp_int(value: Option<&Value>, fallback: i64, min: i64, max: i64) -> i64 {
    let clamped = clamp_number(value, fallback as f64, min as f64, max as f64);
    clamped.round() as i64
}

fn flag(value: Option<&Value>, fallback: bool) -> bool {
    match value {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(text)) if text == "true" => true,
        Some(Value::String(text)) if text == "false" => false,
        _ => fallback,
    }
}

fn canary_maximum(value: Option<&Value>) -> Option<String> {
    let text = match value {
        Some(Value::String(text)) if !text.is_empty() => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => return None,
    };
    let amount: Decimal = text.trim().parse().ok()?;
    if !amount.is_sign_positive() || amount.is_zero() {
        return None;
    }
    Some(format!("{amount:.4}"))
}

/// `parseRouteHealthPolicy` (`policy.ts:65-100`): unknown keys are ignored and malformed values fall
/// back to the defaults so a bad setting never stops the worker.
#[must_use]
pub fn parse_route_health_policy(value: &Value) -> RouteHealthPolicy {
    let fallback = RouteHealthPolicy::default();
    let raw = value.as_object();
    let get = |key: &str| raw.and_then(|map| map.get(key));
    let max_expiry_days = clamp_int(
        get("overrideMaxExpiryDays"),
        fallback.override_max_expiry_days,
        1,
        30,
    );
    let probe_interval_seconds = clamp_int(
        get("probeIntervalSeconds"),
        fallback.probe_interval_seconds,
        10,
        86_400,
    );
    let probe_backoff_max_seconds = probe_interval_seconds.max(clamp_int(
        get("probeBackoffMaxSeconds"),
        fallback.probe_backoff_max_seconds,
        60,
        86_400,
    ));
    let mode = get("mode")
        .and_then(Value::as_str)
        .and_then(RouteHealthMode::parse)
        .unwrap_or(fallback.mode);
    RouteHealthPolicy {
        enabled: flag(get("enabled"), fallback.enabled),
        mode,
        sample_bucket_seconds: clamp_int(
            get("sampleBucketSeconds"),
            fallback.sample_bucket_seconds,
            60,
            3_600,
        ),
        window_seconds: clamp_int(get("windowSeconds"), fallback.window_seconds, 300, 86_400),
        min_outcomes: clamp_int(get("minOutcomes"), fallback.min_outcomes, 1, 100_000),
        degrade_error_rate: clamp_number(
            get("degradeErrorRate"),
            fallback.degrade_error_rate,
            0.0,
            1.0,
        ),
        open_error_rate: clamp_number(get("openErrorRate"), fallback.open_error_rate, 0.0, 1.0),
        degrade_consecutive: clamp_int(
            get("degradeConsecutive"),
            fallback.degrade_consecutive,
            1,
            1_000,
        ),
        open_consecutive: clamp_int(get("openConsecutive"), fallback.open_consecutive, 1, 1_000),
        recover_degraded_probes: clamp_int(
            get("recoverDegradedProbes"),
            fallback.recover_degraded_probes,
            1,
            100,
        ),
        recover_open_probes: clamp_int(
            get("recoverOpenProbes"),
            fallback.recover_open_probes,
            1,
            100,
        ),
        open_cooldown_seconds: clamp_int(
            get("openCooldownSeconds"),
            fallback.open_cooldown_seconds,
            0,
            86_400,
        ),
        probe_interval_seconds,
        probe_backoff_max_seconds,
        canary_percent: clamp_number(get("canaryPercent"), fallback.canary_percent, 0.0, 100.0),
        canary_max_amount: canary_maximum(get("canaryMaxAmount")),
        degraded_recover_min_outcomes: clamp_int(
            get("degradedRecoverMinOutcomes"),
            fallback.degraded_recover_min_outcomes,
            1,
            100_000,
        ),
        degraded_recover_error_rate: clamp_number(
            get("degradedRecoverErrorRate"),
            fallback.degraded_recover_error_rate,
            0.0,
            1.0,
        ),
        override_default_expiry_days: clamp_int(
            get("overrideDefaultExpiryDays"),
            fallback.override_default_expiry_days,
            1,
            30,
        )
        .min(max_expiry_days),
        override_max_expiry_days: max_expiry_days,
        override_review_hours: clamp_int(
            get("overrideReviewHours"),
            fallback.override_review_hours,
            1,
            720,
        ),
    }
}

// ------------------------------------------------------------------------------------------------
// Attempt outcome classification (`decision.ts`)
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptOutcomeClass {
    Success,
    DefinitiveFailure,
    Ambiguous,
    RateLimited,
    Ignored,
}

impl AttemptOutcomeClass {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "SUCCESS",
            Self::DefinitiveFailure => "DEFINITIVE_FAILURE",
            Self::Ambiguous => "AMBIGUOUS",
            Self::RateLimited => "RATE_LIMITED",
            Self::Ignored => "IGNORED",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RouteHealthCounts {
    pub successes: i64,
    pub definitive_failures: i64,
    pub ambiguous_unknowns: i64,
    pub rate_limits_429: i64,
    pub ignored_outcomes: i64,
}

impl RouteHealthCounts {
    #[must_use]
    pub fn counted(self) -> i64 {
        self.successes + self.definitive_failures + self.ambiguous_unknowns
    }

    #[must_use]
    pub fn errors(self) -> i64 {
        self.definitive_failures + self.ambiguous_unknowns
    }

    /// `counts = addOutcome(counts, class)`.
    pub fn add(&mut self, class: AttemptOutcomeClass) {
        match class {
            AttemptOutcomeClass::Success => self.successes += 1,
            AttemptOutcomeClass::DefinitiveFailure => self.definitive_failures += 1,
            AttemptOutcomeClass::Ambiguous => self.ambiguous_unknowns += 1,
            AttemptOutcomeClass::RateLimited => self.rate_limits_429 += 1,
            AttemptOutcomeClass::Ignored => self.ignored_outcomes += 1,
        }
    }

    /// The JSON evidence of a `route_health_events` row.
    #[must_use]
    pub fn to_json(self) -> Value {
        json!({
            "successes": self.successes,
            "definitiveFailures": self.definitive_failures,
            "ambiguousUnknowns": self.ambiguous_unknowns,
            "rateLimits429": self.rate_limits_429,
            "ignoredOutcomes": self.ignored_outcomes,
        })
    }
}

/// `classifyAttemptOutcome` (`decision.ts:17-48`): customer errors never count; 429 is stored
/// separately and never trips the breaker.
#[must_use]
pub fn classify_attempt_outcome(
    status: &str,
    canonical_error: Option<&str>,
    substatus: Option<&str>,
    error_map: Option<(&str, Option<bool>)>,
) -> AttemptOutcomeClass {
    let status = status.to_ascii_uppercase();
    match status.as_str() {
        "SUCCEEDED" | "PARTIALLY_REFUNDED" | "REFUNDED" | "DISPUTED" => {
            return AttemptOutcomeClass::Success
        }
        "UNKNOWN" => return AttemptOutcomeClass::Ambiguous,
        "EXPIRED" | "CANCELLED" | "BLOCKED" => return AttemptOutcomeClass::Ignored,
        "FAILED" => {}
        _ => return AttemptOutcomeClass::Ignored,
    }
    let error = canonical_error
        .or(substatus)
        .unwrap_or_default()
        .to_ascii_uppercase();
    if error.contains("429") || error.contains("RATE_LIMIT") {
        return AttemptOutcomeClass::RateLimited;
    }
    if error.contains("RETRYABLE_OTP")
        || error.contains("TERMINAL_DECLINE")
        || error.contains("LIMIT_EXCEEDED")
    {
        return AttemptOutcomeClass::Ignored;
    }
    if let Some((classification, counts_toward_breaker)) = error_map {
        if counts_toward_breaker != Some(true) {
            return AttemptOutcomeClass::Ignored;
        }
        return match classification.to_ascii_uppercase().as_str() {
            "AMBIGUOUS" => AttemptOutcomeClass::Ambiguous,
            "GATEWAY_FAULT" => AttemptOutcomeClass::DefinitiveFailure,
            _ => AttemptOutcomeClass::Ignored,
        };
    }
    if error.starts_with("HTTP 5")
        || error.contains("TIMEOUT")
        || error.contains("NETWORK")
        || error.contains("CONNECTION")
    {
        return AttemptOutcomeClass::DefinitiveFailure;
    }
    if error.contains("TRUSTED_SUCCESS")
        || error.contains("CONFLICTING_TRUSTED")
        || error.contains("AMBIGUOUS")
    {
        return AttemptOutcomeClass::Ambiguous;
    }
    AttemptOutcomeClass::Ignored
}

#[derive(Debug, Clone, PartialEq)]
pub struct RouteHealthDecision {
    pub state: HealthState,
    pub reason: String,
    pub changed: bool,
}

/// `decideRouteHealth` (`decision.ts:82-125`): evidence is evaluated only for the current state's run.
#[must_use]
pub fn decide_route_health(
    current: HealthState,
    counts: RouteHealthCounts,
    consecutive_failures: i64,
    probe_successes: i64,
    probe_failures: i64,
    policy: &RouteHealthPolicy,
) -> RouteHealthDecision {
    let counted = counts.counted();
    let errors = counts.errors();
    let rate = if counted > 0 {
        errors as f64 / counted as f64
    } else {
        0.0
    };
    let open_by_traffic = consecutive_failures >= policy.open_consecutive
        || (counted >= policy.min_outcomes && rate >= policy.open_error_rate);
    let degrade_by_traffic = consecutive_failures >= policy.degrade_consecutive
        || (counted >= policy.min_outcomes && rate >= policy.degrade_error_rate);
    let recovered_by_traffic = counted >= policy.degraded_recover_min_outcomes
        && rate <= policy.degraded_recover_error_rate;
    let decision = |state: HealthState, reason: &str, changed: bool| RouteHealthDecision {
        state,
        reason: reason.to_owned(),
        changed,
    };
    match current {
        HealthState::OpenBreaker => {
            if probe_successes >= policy.recover_open_probes {
                decision(HealthState::Healthy, "PROBES_RECOVERED", true)
            } else {
                decision(HealthState::OpenBreaker, "OPEN_BREAKER", false)
            }
        }
        HealthState::Degraded => {
            if probe_failures > 0 {
                return decision(HealthState::OpenBreaker, "PROBE_FAILED", true);
            }
            // Fresh traffic failure outranks a probe counter left over from an earlier recovery.
            if open_by_traffic {
                return decision(HealthState::OpenBreaker, "TRAFFIC_OPEN_THRESHOLD", true);
            }
            if probe_successes >= policy.recover_degraded_probes {
                return decision(HealthState::Healthy, "PROBES_RECOVERED", true);
            }
            if recovered_by_traffic {
                return decision(HealthState::Healthy, "CANARY_RECOVERED", true);
            }
            decision(HealthState::Degraded, "DEGRADED", false)
        }
        HealthState::Healthy => {
            if open_by_traffic {
                decision(HealthState::OpenBreaker, "TRAFFIC_OPEN_THRESHOLD", true)
            } else if degrade_by_traffic {
                decision(HealthState::Degraded, "TRAFFIC_DEGRADE_THRESHOLD", true)
            } else {
                decision(HealthState::Healthy, "HEALTHY", false)
            }
        }
    }
}

/// `bucketStart` (`GatewayHealthWorker.ts:80-83`) in epoch milliseconds.
#[must_use]
pub fn bucket_start_ms(at_ms: i64, bucket_seconds: i64) -> i64 {
    let size = bucket_seconds.max(1) * 1_000;
    if size <= 0 {
        return at_ms;
    }
    at_ms.div_euclid(size) * size
}

/// `percentile` (`GatewayHealthWorker.ts:74-78`): nearest-rank of the sorted sample, `None` when empty.
#[must_use]
pub fn percentile(values: &[i64], fraction: f64) -> Option<i32> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let index = ((fraction * sorted.len() as f64).floor() as usize).min(sorted.len() - 1);
    Some(
        i32::try_from(sorted[index]).unwrap_or(if sorted[index] < 0 {
            i32::MIN
        } else {
            i32::MAX
        }),
    )
}

/// `canarySelected` (`decision.ts:127-138`): stable membership of the degraded-route canary.
#[must_use]
pub fn canary_selected(route_id: &str, canary_key: Option<&str>, percent: f64) -> bool {
    let Some(canary_key) = canary_key.filter(|key| !key.is_empty()) else {
        return false;
    };
    if percent <= 0.0 {
        return false;
    }
    if percent >= 100.0 {
        return true;
    }
    let mut hash: u32 = 2_166_136_261;
    for unit in format!("{route_id}:{canary_key}").encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16_777_619);
    }
    f64::from(hash) % 100.0 < percent
}

// ------------------------------------------------------------------------------------------------
// Probes (`RouteHealthProbeService.ts`)
// ------------------------------------------------------------------------------------------------

/// A credential verification verdict (`CredentialCheckResult`), reduced to what the probe records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialVerdict {
    /// `VERIFIED` or anything else (`FAILING`).
    pub status: String,
    /// `FLOW` when the version defines the `CREDENTIAL_CHECK` phase, `PROBE` otherwise.
    pub method: String,
    pub reason: Option<String>,
    pub http_status: Option<i32>,
}

/// The credential verification engine (`CredentialCheckService.verify`) as a port.
///
/// It decrypts the credential set and performs the authenticated probe, so it lives with the flow
/// engine (`pg-flow-engine` adapters) rather than in this crate. The port must be **read-only**: the
/// probe never records a credential-set verdict (`persist: false`).
#[async_trait]
pub trait CredentialCheckPort: Send + Sync {
    async fn verify(
        &self,
        credential_set_id: Uuid,
        gateway_version_id: Option<Uuid>,
    ) -> Result<CredentialVerdict, String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteHealthProbeResult {
    pub route_id: Uuid,
    pub credential_set_id: Option<Uuid>,
    pub gateway_version_id: Option<Uuid>,
    pub method: RouteHealthProbeMethod,
    pub status: RouteHealthProbeStatus,
    pub reason: Option<String>,
    pub http_status: Option<i32>,
    pub latency_ms: i64,
}

impl RouteHealthProbeResult {
    fn skipped(route_id: Uuid, reason: &str) -> Self {
        Self {
            route_id,
            credential_set_id: None,
            gateway_version_id: None,
            method: RouteHealthProbeMethod::None,
            status: RouteHealthProbeStatus::Skipped,
            reason: Some(reason.to_owned()),
            http_status: None,
            latency_ms: 0,
        }
    }
}

/// The read-only route probe (`RouteHealthProbeService.probe`).
#[async_trait]
pub trait RouteHealthProbe: Send + Sync {
    async fn probe(
        &self,
        route_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<RouteHealthProbeResult, WorkerError>;
}

/// The TypeScript probe service: resolves the route, the platform credential set and the pinned
/// gateway version, then delegates the authenticated check to [`CredentialCheckPort`].
pub struct RouteHealthProbeService {
    pool: PgPool,
    credential_check: Option<Arc<dyn CredentialCheckPort>>,
    env: String,
}

impl RouteHealthProbeService {
    #[must_use]
    pub fn new(
        pool: PgPool,
        credential_check: Option<Arc<dyn CredentialCheckPort>>,
        env: impl Into<String>,
    ) -> Self {
        Self {
            pool,
            credential_check,
            env: env.into(),
        }
    }
}

const PROBE_ROUTE_SQL: &str = "SELECT id, gateway_id, credential_policy::text AS credential_policy
   FROM rail_routes WHERE id = $1::uuid";

const PROBE_CREDENTIAL_SQL: &str = "SELECT c.id
   FROM credential_sets c
  WHERE c.gateway_id = $1::uuid AND c.env::text = $2 AND c.status = 'VERIFIED'
    AND c.owner_type = 'PLATFORM'
    AND (c.expires_at IS NULL OR c.expires_at > $3)
  ORDER BY c.last_verified_at DESC NULLS LAST, c.updated_at DESC
  LIMIT 1";

const PROBE_VERSION_SQL: &str = "SELECT active_version_id FROM gateways WHERE id = $1::uuid";

#[async_trait]
impl RouteHealthProbe for RouteHealthProbeService {
    async fn probe(
        &self,
        route_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<RouteHealthProbeResult, WorkerError> {
        let started = Instant::now();
        let route = sqlx::query(PROBE_ROUTE_SQL)
            .bind(route_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(probe_error)?;
        let Some(route) = route else {
            return Ok(RouteHealthProbeResult::skipped(route_id, "ROUTE_NOT_FOUND"));
        };
        let gateway_id: Uuid = route.try_get("gateway_id").map_err(probe_error)?;
        let credential_policy: String = route.try_get("credential_policy").map_err(probe_error)?;
        let Some(credential_check) = &self.credential_check else {
            return Ok(RouteHealthProbeResult::skipped(
                route_id,
                "PROBE_NOT_CONFIGURED",
            ));
        };
        if credential_policy == "MERCHANT_REQUIRED" {
            return Ok(RouteHealthProbeResult::skipped(
                route_id,
                "MERCHANT_CREDENTIAL_REQUIRED",
            ));
        }
        let credential_set: Option<Uuid> = sqlx::query_scalar(PROBE_CREDENTIAL_SQL)
            .bind(gateway_id)
            .bind(self.env.as_str())
            .bind(now.naive_utc())
            .fetch_optional(&self.pool)
            .await
            .map_err(probe_error)?;
        let Some(credential_set_id) = credential_set else {
            return Ok(RouteHealthProbeResult::skipped(
                route_id,
                "NO_VERIFIED_CREDENTIAL",
            ));
        };
        let gateway_version: Option<Uuid> =
            sqlx::query_scalar::<_, Option<Uuid>>(PROBE_VERSION_SQL)
                .bind(gateway_id)
                .fetch_one(&self.pool)
                .await
                .map_err(probe_error)?;
        let result = credential_check
            .verify(credential_set_id, gateway_version)
            .await;
        let latency_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
        let mut result = match result {
            Ok(verdict) => RouteHealthProbeResult {
                route_id,
                credential_set_id: Some(credential_set_id),
                gateway_version_id: gateway_version,
                method: if verdict.method == "FLOW" {
                    RouteHealthProbeMethod::CredentialCheck
                } else {
                    RouteHealthProbeMethod::BaseUrl
                },
                status: if verdict.status == "VERIFIED" {
                    RouteHealthProbeStatus::Passed
                } else {
                    RouteHealthProbeStatus::Failed
                },
                reason: verdict.reason,
                http_status: verdict.http_status,
                latency_ms,
            },
            Err(error) => RouteHealthProbeResult {
                route_id,
                credential_set_id: Some(credential_set_id),
                gateway_version_id: gateway_version,
                method: RouteHealthProbeMethod::BaseUrl,
                status: RouteHealthProbeStatus::Failed,
                reason: Some(error),
                http_status: None,
                latency_ms,
            },
        };
        result.reason = result.reason.map(|reason| {
            if reason.chars().count() > 1_000 {
                reason.chars().take(997).collect::<String>() + "..."
            } else {
                reason
            }
        });
        Ok(result)
    }
}

fn probe_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("route health probe: {error}"))
}

// ------------------------------------------------------------------------------------------------
// SQL
// ------------------------------------------------------------------------------------------------

/// The passive sample query (`GatewayHealthWorker.ts:127-153`).
pub const HEALTH_ROWS_SQL: &str = "SELECT a.route_id::text AS route_id,
        CASE WHEN a.first_terminal_at IS NULL AND a.first_unknown_at IS NOT NULL
             THEN 'UNKNOWN' ELSE a.status::text END AS status,
        COALESCE(a.canonical_error, a.substatus) AS canonical_error,
        a.substatus,
        a.first_terminal_at,
        a.first_unknown_at,
        (EXTRACT(EPOCH FROM (COALESCE(a.first_terminal_at, a.first_unknown_at) - a.created_at)) * 1000)::double precision AS duration_ms,
        em.classification::text AS classification,
        em.counts_toward_breaker
   FROM payment_attempts a
   LEFT JOIN LATERAL (
     SELECT em.classification::text AS classification, em.counts_toward_breaker
       FROM error_maps em
      WHERE em.gateway_version_id = a.gateway_version_id
        AND em.canonical_error = COALESCE(a.canonical_error, a.substatus)
      ORDER BY em.gateway_code ASC
      LIMIT 1
   ) em ON true
  WHERE a.env::text = $1
    AND ((a.first_terminal_at IS NOT NULL AND a.first_terminal_at >= $2)
      OR (a.first_terminal_at IS NULL AND a.first_unknown_at IS NOT NULL AND a.first_unknown_at >= $2))
  ORDER BY COALESCE(a.first_terminal_at, a.first_unknown_at) ASC";

pub const SAMPLES_DELETE_SQL: &str =
    "DELETE FROM gateway_health_samples WHERE window_start >= $1 AND window_start < $2";

pub const SAMPLES_INSERT_SQL: &str = "INSERT INTO gateway_health_samples
   (id, created_at, updated_at, route_id, window_start, successes, definitive_failures,
    ambiguous_unknowns, rate_limits_429, ignored_outcomes, p50_ms, p95_ms, p99_ms)
 SELECT gen_random_uuid(), now(), now(), route_id, window_start, successes, definitive_failures,
        ambiguous_unknowns, rate_limits_429, ignored_outcomes, p50_ms, p95_ms, p99_ms
   FROM unnest(
       $1::uuid[], $2::timestamp[], $3::int4[], $4::int4[], $5::int4[], $6::int4[], $7::int4[],
       $8::int4[], $9::int4[], $10::int4[]
   ) AS t(
       route_id, window_start, successes, definitive_failures,
       ambiguous_unknowns, rate_limits_429, ignored_outcomes, p50_ms, p95_ms, p99_ms
   )
 ON CONFLICT (route_id, window_start) DO UPDATE SET
     updated_at = now(),
     successes = EXCLUDED.successes,
     definitive_failures = EXCLUDED.definitive_failures,
     ambiguous_unknowns = EXCLUDED.ambiguous_unknowns,
     rate_limits_429 = EXCLUDED.rate_limits_429,
     ignored_outcomes = EXCLUDED.ignored_outcomes,
     p50_ms = EXCLUDED.p50_ms,
     p95_ms = EXCLUDED.p95_ms,
     p99_ms = EXCLUDED.p99_ms";

pub const ROUTES_SQL: &str =
    "SELECT id, status::text AS status, health_state::text AS health_state,
        health_computed_state::text AS health_computed_state, health_computed_reason,
        health_computed_at, health_override_state::text AS health_override_state,
        health_override_reason, health_override_expires_at, health_consecutive_failures,
        health_probe_successes, health_probe_failures, health_last_probe_at, health_next_probe_at
   FROM rail_routes
  ORDER BY id ASC";

pub const EXPIRED_OVERRIDES_SQL: &str = "SELECT id FROM rail_routes
  WHERE health_override_state IS NOT NULL AND health_override_expires_at IS NOT NULL
    AND health_override_expires_at <= $1
  ORDER BY id ASC";

pub const LOCK_ROUTE_SQL: &str = "SELECT health_state::text AS health_state,
        health_computed_state::text AS health_computed_state,
        health_computed_reason, health_override_state::text AS health_override_state,
        health_override_expires_at, health_computed_at, health_next_probe_at
   FROM rail_routes WHERE id = $1::uuid FOR UPDATE";

pub const EXPIRE_OVERRIDE_SQL: &str = "UPDATE rail_routes SET
     health_override_state = NULL, health_override_reason = NULL, health_override_set_at = NULL,
     health_override_set_by = NULL, health_override_expires_at = NULL, health_override_approval_id = NULL,
     health_state = $2::\"HealthState\", health_reason = $3, health_changed_at = $4,
     health_probe_successes = 0, health_probe_failures = 0,
     health_next_probe_at = $5,
     updated_at = now()
   WHERE id = $1::uuid";

pub const EVENT_INSERT_SQL: &str = "INSERT INTO route_health_events
   (id, route_id, from_state, to_state, source, reason, evidence_json)
   VALUES (gen_random_uuid(), $1::uuid, $2::\"HealthState\", $3::\"HealthState\",
           $4::\"RouteHealthEventSource\", $5, $6::jsonb)";

pub const APPLY_DECISION_SQL: &str = "UPDATE rail_routes SET
     health_computed_state = $2::\"HealthState\", health_computed_reason = $3, health_computed_at = $4,
     health_state = CASE WHEN $5::boolean THEN health_state ELSE $6::\"HealthState\" END,
     health_reason = CASE WHEN $5::boolean THEN health_reason ELSE $7 END,
     health_changed_at = CASE WHEN $8::boolean THEN $4 ELSE health_changed_at END,
     health_consecutive_failures = $9, health_probe_successes = $10, health_probe_failures = $11,
     health_next_probe_at = $12, updated_at = now()
   WHERE id = $1::uuid";

pub const DUE_PROBES_SQL: &str = "SELECT rr.id FROM rail_routes rr
  JOIN gateways g ON g.id = rr.gateway_id
  WHERE rr.status = 'ACTIVE'
    AND g.status = 'LIVE'
    AND (rr.health_next_probe_at <= $1
         OR (rr.health_next_probe_at IS NULL AND rr.health_computed_state <> 'HEALTHY'))
  ORDER BY rr.id ASC";

pub const PROBE_ROUTE_STATE_SQL: &str = "SELECT health_state::text AS health_state,
        health_computed_state::text AS health_computed_state, health_computed_reason,
        health_override_state::text AS health_override_state, health_computed_at,
        health_consecutive_failures
   FROM rail_routes WHERE id = $1::uuid";

pub const PROBE_INSERT_SQL: &str = "INSERT INTO route_health_probes
   (id, created_at, route_id, credential_set_id, gateway_version_id, method, status, reason,
    http_status, latency_ms)
 VALUES (gen_random_uuid(), $1, $2::uuid, $3::uuid, $4::uuid, $5::\"RouteHealthProbeMethod\",
         $6::\"RouteHealthProbeStatus\", $7, $8, $9)";

pub const PROBE_UPDATE_SQL: &str = "UPDATE rail_routes SET health_last_probe_at = $2,
        health_next_probe_at = $3, health_probe_successes = $4, health_probe_failures = $5,
        updated_at = now()
  WHERE id = $1::uuid";

pub const REVIEW_DUE_SQL: &str = "SELECT id, health_state::text AS health_state,
        health_override_reason, health_override_expires_at
   FROM rail_routes
  WHERE health_override_state IS NOT NULL AND health_override_set_at <= $1
    AND (health_override_expires_at IS NULL OR health_override_expires_at > $2)
  ORDER BY id ASC";

// ------------------------------------------------------------------------------------------------
// Worker
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct GatewayHealthConfig {
    pub interval_ms: u64,
    /// `EXECUTION_PLANE` for the attempt filter and the credential lookup.
    pub env: String,
    /// TEST override; production reads the Platform Setting.
    pub policy: Option<RouteHealthPolicy>,
}

impl Default for GatewayHealthConfig {
    fn default() -> Self {
        Self {
            interval_ms: DEFAULT_GATEWAY_HEALTH_INTERVAL_MS,
            env: "LIVE".to_owned(),
            policy: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecisionSource {
    Traffic,
    Probe,
}

impl DecisionSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Traffic => "TRAFFIC",
            Self::Probe => "PROBE",
        }
    }
}

#[derive(Debug, Clone)]
struct RouteRow {
    id: Uuid,
    /// Unused by the decision but kept so the row shape documents the TS `select`.
    health_state: HealthState,
    computed: HealthState,
    computed_reason: Option<String>,
    computed_at: Option<NaiveDateTime>,
    override_state: Option<HealthState>,
    override_expires_at: Option<NaiveDateTime>,
    consecutive_failures: i64,
    probe_successes: i64,
    probe_failures: i64,
}

impl RouteRow {
    fn override_active(&self, now: NaiveDateTime) -> bool {
        self.override_state.is_some()
            && self.override_expires_at.is_none_or(|expires| expires > now)
    }
}

#[derive(Debug, Clone)]
struct HealthRow {
    route_id: String,
    status: String,
    canonical_error: Option<String>,
    substatus: Option<String>,
    first_terminal_at: Option<NaiveDateTime>,
    first_unknown_at: Option<NaiveDateTime>,
    duration_ms: Option<f64>,
    classification: Option<String>,
    counts_toward_breaker: Option<bool>,
}

#[derive(Debug, Clone, Copy)]
struct ClassifiedOutcome {
    at: NaiveDateTime,
    class: AttemptOutcomeClass,
}

/// One `(route, five-minute bucket)` sample being rebuilt.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct BucketKey {
    route_id: String,
    window_start: NaiveDateTime,
}

#[derive(Debug, Clone, Default)]
struct BucketSample {
    counts: RouteHealthCounts,
    durations: Vec<i64>,
}

/// The route-health worker (`GatewayHealthWorker`).
pub struct GatewayHealthWorker {
    pool: PgPool,
    config: GatewayHealthConfig,
    probe: Option<Arc<dyn RouteHealthProbe>>,
    policy_cache: parking_lot::Mutex<Option<(RouteHealthPolicy, Instant)>>,
}

/// A gateway is only unhealthy on its own when every active route under it is open (or none of
/// its active routes is healthy); with no active routes it stays healthy so an unused gateway
/// does not trip the breaker.
fn derive_gateway_health(active_count: i64, healthy_count: i64, open_count: i64) -> &'static str {
    if active_count > 0 && open_count == active_count {
        "OPEN_BREAKER"
    } else if active_count > 0 && healthy_count == 0 {
        "DEGRADED"
    } else {
        "HEALTHY"
    }
}

impl GatewayHealthWorker {
    #[must_use]
    pub fn new(
        pool: PgPool,
        config: GatewayHealthConfig,
        probe: Option<Arc<dyn RouteHealthProbe>>,
    ) -> Self {
        Self {
            pool,
            config,
            probe,
            policy_cache: parking_lot::Mutex::new(None),
        }
    }

    /// `readRouteHealthPolicy`: the override, the five-second cache, then the Platform Setting.
    pub async fn policy(&self) -> RouteHealthPolicy {
        if let Some(policy) = &self.config.policy {
            return policy.clone();
        }
        {
            let cache = self.policy_cache.lock();
            if let Some((policy, at)) = cache.as_ref() {
                if at.elapsed() < Duration::from_millis(POLICY_CACHE_MS) {
                    return policy.clone();
                }
            }
        }
        let value: Option<Value> = sqlx::query_scalar(
            "SELECT value_json FROM platform_settings
              WHERE key = $1 AND scope = 'PLATFORM' AND effective_from <= now()
                AND (effective_to IS NULL OR effective_to > now())
              ORDER BY version DESC LIMIT 1",
        )
        .bind(ROUTE_HEALTH_POLICY_KEY)
        .fetch_optional(&self.pool)
        .await
        .unwrap_or_else(|error| {
            warn!(%error, "route health: the policy setting could not be read; using defaults");
            None
        });
        let policy = value
            .as_ref()
            .map_or_else(RouteHealthPolicy::default, parse_route_health_policy);
        *self.policy_cache.lock() = Some((policy.clone(), Instant::now()));
        policy
    }

    /// One tick. Returns the number of routes/overrides the pass touched.
    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        let policy = self.policy().await;
        let now = Utc::now();
        let now_naive = now.naive_utc();
        let mut processed = self.clear_expired_overrides(now, now_naive).await?;
        processed += self.remind_due_overrides(now_naive, &policy).await?;
        if !policy.enabled || policy.mode == RouteHealthMode::Off {
            return Ok(processed);
        }

        let bucket_seconds = policy.sample_bucket_seconds.max(1);
        let lookback_seconds = MIN_LOOKBACK_SECONDS.max(policy.window_seconds + bucket_seconds);
        let raw_since = now_naive - chrono::Duration::seconds(lookback_seconds);
        // Align `since` down to the start of its sample bucket so the fetch covers the full
        // boundary bucket and the delete removes every bucket we are about to rewrite.
        let since_ms = bucket_start_ms(raw_since.and_utc().timestamp_millis(), bucket_seconds);
        let since = DateTime::from_timestamp_millis(since_ms)
            .map(|at| at.naive_utc())
            .unwrap_or(raw_since);
        let rows = sqlx::query(HEALTH_ROWS_SQL)
            .bind(self.config.env.as_str())
            .bind(since)
            .fetch_all(&self.pool)
            .await
            .map_err(health_error)?;
        let mut by_route: BTreeMap<String, Vec<ClassifiedOutcome>> = BTreeMap::new();
        let mut by_bucket: BTreeMap<BucketKey, BucketSample> = BTreeMap::new();
        for row in rows {
            let parsed = HealthRow {
                route_id: row.try_get("route_id").map_err(health_error)?,
                status: row.try_get("status").map_err(health_error)?,
                canonical_error: row.try_get("canonical_error").map_err(health_error)?,
                substatus: row.try_get("substatus").map_err(health_error)?,
                first_terminal_at: row.try_get("first_terminal_at").map_err(health_error)?,
                first_unknown_at: row.try_get("first_unknown_at").map_err(health_error)?,
                duration_ms: row.try_get("duration_ms").map_err(health_error)?,
                classification: row.try_get("classification").map_err(health_error)?,
                counts_toward_breaker: row
                    .try_get("counts_toward_breaker")
                    .map_err(health_error)?,
            };
            let Some(at) = parsed.first_terminal_at.or(parsed.first_unknown_at) else {
                continue;
            };
            let class = classify_attempt_outcome(
                &parsed.status,
                parsed.canonical_error.as_deref(),
                parsed.substatus.as_deref(),
                parsed
                    .classification
                    .as_deref()
                    .map(|classification| (classification, parsed.counts_toward_breaker)),
            );
            let duration = parsed
                .duration_ms
                .map(|value| value.max(0.0).round() as i64);
            by_route
                .entry(parsed.route_id.clone())
                .or_default()
                .push(ClassifiedOutcome { at, class });
            let bucket_ms = bucket_start_ms(at.and_utc().timestamp_millis(), bucket_seconds);
            let bucket = DateTime::from_timestamp_millis(bucket_ms)
                .map(|at| at.naive_utc())
                .unwrap_or(at);
            let entry = by_bucket
                .entry(BucketKey {
                    route_id: parsed.route_id,
                    window_start: bucket,
                })
                .or_default();
            entry.counts.add(class);
            let countable =
                class != AttemptOutcomeClass::Ignored && class != AttemptOutcomeClass::RateLimited;
            if let Some(ms) = duration.filter(|_| countable) {
                entry.durations.push(ms);
            }
        }
        self.replace_samples(since, now_naive, &by_bucket).await?;

        let routes = self.load_routes().await?;
        let window_start = now_naive - chrono::Duration::seconds(policy.window_seconds.max(1));
        let mut counts_by_route: BTreeMap<Uuid, (RouteHealthCounts, i64)> = BTreeMap::new();
        for route in &routes {
            let state_start = match route.computed_at {
                Some(at) => window_start.max(at),
                None => window_start,
            };
            let mut counts = RouteHealthCounts::default();
            let mut streak = 0_i64;
            let outcomes = by_route
                .get(&route.id.to_string())
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            for outcome in outcomes {
                if outcome.at < state_start {
                    continue;
                }
                counts.add(outcome.class);
                match outcome.class {
                    AttemptOutcomeClass::Success => streak = 0,
                    AttemptOutcomeClass::DefinitiveFailure | AttemptOutcomeClass::Ambiguous => {
                        streak += 1
                    }
                    _ => {}
                }
            }
            counts_by_route.insert(route.id, (counts, streak));
        }

        for route in &routes {
            let (counts, streak) = counts_by_route
                .get(&route.id)
                .copied()
                .unwrap_or_else(|| (RouteHealthCounts::default(), 0));
            let decision = decide_route_health(
                route.computed,
                counts,
                streak,
                route.probe_successes,
                route.probe_failures,
                &policy,
            );
            let override_active = route.override_active(now_naive);
            let expected_effective = if override_active {
                route.override_state.unwrap_or(decision.state)
            } else {
                decision.state
            };
            let changed = decision.changed || route.consecutive_failures != streak;
            if !changed && expected_effective == route.health_state {
                continue;
            }
            self.apply_decision(
                route,
                &decision.state,
                &decision.reason,
                counts,
                streak,
                now_naive,
                &policy,
                DecisionSource::Traffic,
                route.probe_successes,
                route.probe_failures,
            )
            .await?;
            processed += 1;
        }

        if let Some(probe) = self.probe.clone() {
            let due = sqlx::query_scalar::<_, Uuid>(DUE_PROBES_SQL)
                .bind(now_naive)
                .fetch_all(&self.pool)
                .await
                .map_err(health_error)?;
            for route_id in due {
                let Some(route) = self.load_route(route_id).await? else {
                    continue;
                };
                if route.computed == HealthState::Healthy && route.override_state.is_none() {
                    continue;
                }
                let result = probe.probe(route_id, now).await?;
                self.record_probe(&route, &result, now_naive, &policy)
                    .await?;
                processed += 1;
            }
        }

        if policy.mode != RouteHealthMode::Shadow {
            processed += self.recompute_gateway_health(now_naive).await?;
        }

        Ok(processed)
    }

    /// Derive each gateway's automatic breaker from its active routes:
    /// - at least one active route and all active routes `OPEN_BREAKER` -> `OPEN_BREAKER`;
    /// - at least one active route and no healthy active route -> `DEGRADED`;
    /// - otherwise `HEALTHY`.
    ///
    /// An unexpired gateway override stays effective and is never overwritten; an expired one is
    /// cleared here. Gateway changes write a `gateway_health_events` row and a system audit row.
    async fn recompute_gateway_health(&self, now_naive: NaiveDateTime) -> Result<u64, WorkerError> {
        let rows = sqlx::query(
            "SELECT g.id, g.health_state::text AS health_state,
                    g.health_computed_state::text AS health_computed_state,
                    g.health_override_state::text AS health_override_state,
                    g.health_override_expires_at,
                    COALESCE(agg.active_count, 0) AS active_count,
                    COALESCE(agg.healthy_count, 0) AS healthy_count,
                    COALESCE(agg.open_count, 0) AS open_count
               FROM gateways g
               LEFT JOIN LATERAL (
                 SELECT count(*) FILTER (WHERE rr.status = 'ACTIVE') AS active_count,
                        count(*) FILTER (
                          WHERE rr.status = 'ACTIVE'
                            AND COALESCE(rr.health_computed_state, rr.health_state) = 'HEALTHY'
                        ) AS healthy_count,
                        count(*) FILTER (
                          WHERE rr.status = 'ACTIVE'
                            AND COALESCE(rr.health_computed_state, rr.health_state) = 'OPEN_BREAKER'
                        ) AS open_count
                   FROM rail_routes rr
                  WHERE rr.gateway_id = g.id
               ) agg ON true
              WHERE g.status IN ('LIVE', 'SUSPENDED')
              ORDER BY g.id ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(health_error)?;
        let mut processed = 0_u64;
        for row in rows {
            let gateway_id: Uuid = row.try_get("id").map_err(health_error)?;
            let current_state: String = row.try_get("health_state").map_err(health_error)?;
            let current_computed: String =
                row.try_get("health_computed_state").map_err(health_error)?;
            let override_state: Option<String> =
                row.try_get("health_override_state").map_err(health_error)?;
            let override_expires: Option<NaiveDateTime> = row
                .try_get("health_override_expires_at")
                .map_err(health_error)?;
            let active_count: i64 = row.try_get("active_count").map_err(health_error)?;
            let healthy_count: i64 = row.try_get("healthy_count").map_err(health_error)?;
            let open_count: i64 = row.try_get("open_count").map_err(health_error)?;
            let computed = derive_gateway_health(active_count, healthy_count, open_count);
            let override_active = override_state.is_some()
                && override_expires.is_none_or(|expires| expires > now_naive);
            let effective = if override_active {
                override_state.as_deref().unwrap_or(computed)
            } else {
                computed
            };
            let expired_override = override_state.is_some() && !override_active;
            let computed_changed = current_computed != computed;
            let effective_changed = current_state != effective;
            if !computed_changed && !effective_changed && !expired_override {
                continue;
            }
            let mut tx = self.pool.begin().await.map_err(health_error)?;
            sqlx::query(
                "UPDATE gateways SET
                   health_computed_state = $2::\"HealthState\",
                   health_computed_reason = $3,
                   health_computed_at = CASE WHEN health_computed_state <> $2::\"HealthState\" THEN $4 ELSE health_computed_at END,
                   health_override_state = CASE WHEN $5::boolean THEN NULL ELSE health_override_state END,
                   health_override_reason = CASE WHEN $5::boolean THEN NULL ELSE health_override_reason END,
                   health_override_set_at = CASE WHEN $5::boolean THEN NULL ELSE health_override_set_at END,
                   health_override_set_by = CASE WHEN $5::boolean THEN NULL ELSE health_override_set_by END,
                   health_override_expires_at = CASE WHEN $5::boolean THEN NULL ELSE health_override_expires_at END,
                   health_override_approval_id = CASE WHEN $5::boolean THEN NULL ELSE health_override_approval_id END,
                   health_state = $6::\"HealthState\",
                   health_reason = $7,
                   health_changed_at = CASE WHEN health_state <> $6::\"HealthState\" THEN $4 ELSE health_changed_at END,
                   updated_at = now()
                 WHERE id = $1::uuid",
            )
            .bind(gateway_id)
            .bind(computed)
            .bind(format!("GATEWAY_ROUTES_{computed}"))
            .bind(now_naive)
            .bind(expired_override)
            .bind(effective)
            .bind(if override_active {
                "ADMIN_OVERRIDE"
            } else {
                "GATEWAY_ROUTES"
            })
            .execute(&mut *tx)
            .await
            .map_err(health_error)?;
            if computed_changed || effective_changed || expired_override {
                sqlx::query(
                    "INSERT INTO gateway_health_events
                       (id, created_at, gateway_id, from_state, to_state, source, reason, evidence_json)
                     VALUES (gen_random_uuid(), $1, $2::uuid, $3::\"HealthState\", $4::\"HealthState\",
                             'TRAFFIC', $5, $6::jsonb)",
                )
                .bind(now_naive)
                .bind(gateway_id)
                .bind(&current_state)
                .bind(effective)
                .bind(format!("GATEWAY_ROUTES_{computed}"))
                .bind(json!({
                    "computed": computed,
                    "effective": effective,
                    "activeRoutes": active_count,
                    "healthyRoutes": healthy_count,
                    "openRoutes": open_count,
                    "overrideActive": override_active,
                    "expiredOverrideCleared": expired_override,
                }))
                .execute(&mut *tx)
                .await
                .map_err(health_error)?;
                let audit = SystemAudit::new(
                    "GATEWAY_HEALTH_CHANGED",
                    "GATEWAY",
                    &gateway_id.to_string(),
                    json!({ "state": current_state, "computed": current_computed }),
                    json!({
                        "state": effective,
                        "computed": computed,
                        "activeRoutes": active_count,
                        "healthyRoutes": healthy_count,
                        "openRoutes": open_count,
                        "overrideActive": override_active,
                    }),
                );
                write_system_audit(&mut tx, &audit).await?;
                processed += 1;
            }
            tx.commit().await.map_err(health_error)?;
        }
        Ok(processed)
    }

    async fn load_routes(&self) -> Result<Vec<RouteRow>, WorkerError> {
        let rows = sqlx::query(ROUTES_SQL)
            .fetch_all(&self.pool)
            .await
            .map_err(health_error)?;
        rows.iter().map(route_from_row).collect()
    }

    async fn load_route(&self, route_id: Uuid) -> Result<Option<RouteRow>, WorkerError> {
        let row = sqlx::query(
            "SELECT id, status::text AS status, health_state::text AS health_state,
                    health_computed_state::text AS health_computed_state, health_computed_reason,
                    health_computed_at, health_override_state::text AS health_override_state,
                    health_override_reason, health_override_expires_at, health_consecutive_failures,
                    health_probe_successes, health_probe_failures, health_last_probe_at,
                    health_next_probe_at
               FROM rail_routes WHERE id = $1::uuid",
        )
        .bind(route_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(health_error)?;
        row.as_ref().map(route_from_row).transpose()
    }

    async fn replace_samples(
        &self,
        since: NaiveDateTime,
        now: NaiveDateTime,
        by_bucket: &BTreeMap<BucketKey, BucketSample>,
    ) -> Result<(), WorkerError> {
        let mut tx = self.pool.begin().await.map_err(health_error)?;
        sqlx::query(SAMPLES_DELETE_SQL)
            .bind(since)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(health_error)?;
        if !by_bucket.is_empty() {
            let count = by_bucket.len();
            let mut route_ids = Vec::with_capacity(count);
            let mut window_starts = Vec::with_capacity(count);
            let mut successes = Vec::with_capacity(count);
            let mut definitive_failures = Vec::with_capacity(count);
            let mut ambiguous_unknowns = Vec::with_capacity(count);
            let mut rate_limits_429 = Vec::with_capacity(count);
            let mut ignored_outcomes = Vec::with_capacity(count);
            let mut p50_ms = Vec::with_capacity(count);
            let mut p95_ms = Vec::with_capacity(count);
            let mut p99_ms = Vec::with_capacity(count);
            for (key, sample) in by_bucket {
                let route_id = Uuid::parse_str(&key.route_id).map_err(|error| {
                    WorkerError::Failed(format!("route health: invalid route id: {error}"))
                })?;
                let counts = sample.counts;
                route_ids.push(route_id);
                window_starts.push(key.window_start);
                successes.push(i32::try_from(counts.successes).unwrap_or(i32::MAX));
                definitive_failures
                    .push(i32::try_from(counts.definitive_failures).unwrap_or(i32::MAX));
                ambiguous_unknowns
                    .push(i32::try_from(counts.ambiguous_unknowns).unwrap_or(i32::MAX));
                rate_limits_429.push(i32::try_from(counts.rate_limits_429).unwrap_or(i32::MAX));
                ignored_outcomes.push(i32::try_from(counts.ignored_outcomes).unwrap_or(i32::MAX));
                p50_ms.push(percentile(&sample.durations, 0.5));
                p95_ms.push(percentile(&sample.durations, 0.95));
                p99_ms.push(percentile(&sample.durations, 0.99));
            }
            sqlx::query(SAMPLES_INSERT_SQL)
                .bind(route_ids)
                .bind(window_starts)
                .bind(successes)
                .bind(definitive_failures)
                .bind(ambiguous_unknowns)
                .bind(rate_limits_429)
                .bind(ignored_outcomes)
                .bind(p50_ms)
                .bind(p95_ms)
                .bind(p99_ms)
                .execute(&mut *tx)
                .await
                .map_err(health_error)?;
        }
        tx.commit().await.map_err(health_error)?;
        Ok(())
    }

    async fn clear_expired_overrides(
        &self,
        now: DateTime<Utc>,
        now_naive: NaiveDateTime,
    ) -> Result<u64, WorkerError> {
        let ids = sqlx::query_scalar::<_, Uuid>(EXPIRED_OVERRIDES_SQL)
            .bind(now_naive)
            .fetch_all(&self.pool)
            .await
            .map_err(health_error)?;
        let mut cleared = 0_u64;
        for route_id in ids {
            let mut tx = self.pool.begin().await.map_err(health_error)?;
            let row = sqlx::query(LOCK_ROUTE_SQL)
                .bind(route_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(health_error)?;
            let Some(row) = row else {
                continue;
            };
            let override_state: Option<String> =
                row.try_get("health_override_state").map_err(health_error)?;
            let expires: Option<NaiveDateTime> = row
                .try_get("health_override_expires_at")
                .map_err(health_error)?;
            if override_state.is_none() || expires.is_none_or(|expires| expires > now_naive) {
                continue;
            }
            let health_state: String = row.try_get("health_state").map_err(health_error)?;
            let computed: String = row.try_get("health_computed_state").map_err(health_error)?;
            let computed_reason: Option<String> = row
                .try_get("health_computed_reason")
                .map_err(health_error)?;
            let computed = HealthState::from_db_str(&computed).unwrap_or(HealthState::Degraded);
            let health_state = HealthState::from_db_str(&health_state).unwrap_or(computed);
            let reason = computed_reason
                .clone()
                .unwrap_or_else(|| "OVERRIDE_EXPIRED".to_owned());
            // `CASE WHEN $2 = 'HEALTHY' THEN NULL ELSE $4 END` of the TS update, computed in Rust so the
            // parameter keeps a single type.
            let next_probe = if computed == HealthState::Healthy {
                None
            } else {
                Some(now_naive)
            };
            sqlx::query(EXPIRE_OVERRIDE_SQL)
                .bind(route_id)
                .bind(computed.as_str())
                .bind(&reason)
                .bind(now_naive)
                .bind(next_probe)
                .execute(&mut *tx)
                .await
                .map_err(health_error)?;
            sqlx::query(EVENT_INSERT_SQL)
                .bind(route_id)
                .bind(health_state.as_str())
                .bind(computed.as_str())
                .bind("EXPIRY")
                .bind("OVERRIDE_EXPIRED")
                .bind(json!({
                    "expiredAt": now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    "computedReason": computed_reason,
                }))
                .execute(&mut *tx)
                .await
                .map_err(health_error)?;
            let audit = SystemAudit::new(
                "ROUTE_HEALTH_OVERRIDE_EXPIRED",
                "RAIL_ROUTE",
                &route_id.to_string(),
                json!({ "effective": health_state.as_str(), "override": override_state }),
                json!({ "effective": computed.as_str(), "reason": "OVERRIDE_EXPIRED" }),
            );
            write_system_audit(&mut tx, &audit).await?;
            tx.commit().await.map_err(health_error)?;
            for prefix in [
                "route.health.override",
                "route.health.override_conflict",
                "route.health.override_review",
            ] {
                let subject = format!("{prefix}:{route_id}");
                self.clear_case(&subject, now_naive, "Override expired")
                    .await?;
            }
            cleared += 1;
        }
        Ok(cleared)
    }

    async fn remind_due_overrides(
        &self,
        now_naive: NaiveDateTime,
        policy: &RouteHealthPolicy,
    ) -> Result<u64, WorkerError> {
        let cutoff = now_naive - chrono::Duration::hours(policy.override_review_hours.max(1));
        let rows = sqlx::query(REVIEW_DUE_SQL)
            .bind(cutoff)
            .bind(now_naive)
            .fetch_all(&self.pool)
            .await
            .map_err(health_error)?;
        let mut due = 0_u64;
        for row in rows {
            let route_id: Uuid = row.try_get("id").map_err(health_error)?;
            let health_state: String = row.try_get("health_state").map_err(health_error)?;
            let reason: Option<String> = row
                .try_get("health_override_reason")
                .map_err(health_error)?;
            let expires: Option<NaiveDateTime> = row
                .try_get("health_override_expires_at")
                .map_err(health_error)?;
            let notes = format!(
                "Route {route_id} has been forced to {health_state} for at least {}h. Reason: {}. Expires: {}.",
                policy.override_review_hours,
                reason.unwrap_or_else(|| "—".to_owned()),
                expires
                    .map(|at| {
                        at.and_utc()
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                    })
                    .unwrap_or_else(|| "—".to_owned()),
            );
            self.open_case(
                &format!("route.health.override_review:{route_id}"),
                MonitorPriority::P2,
                24,
                &notes,
                now_naive,
            )
            .await?;
            due += 1;
        }
        Ok(due)
    }

    #[allow(clippy::too_many_arguments)]
    async fn apply_decision(
        &self,
        route: &RouteRow,
        computed: &HealthState,
        reason: &str,
        counts: RouteHealthCounts,
        streak: i64,
        now_naive: NaiveDateTime,
        policy: &RouteHealthPolicy,
        source: DecisionSource,
        probe_successes: i64,
        probe_failures: i64,
    ) -> Result<(), WorkerError> {
        let shadow = policy.mode == RouteHealthMode::Shadow;
        let computed_changed = *computed != route.computed;
        let next_probe_successes = if computed_changed { 0 } else { probe_successes };
        let next_probe_failures = if computed_changed { 0 } else { probe_failures };
        let (effective, conflict, state_changed, previous_conflict) = {
            let mut tx = self.pool.begin().await.map_err(health_error)?;
            let row = sqlx::query(LOCK_ROUTE_SQL)
                .bind(route.id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(health_error)?;
            let Some(row) = row else {
                return Ok(());
            };
            let current_state: String = row.try_get("health_state").map_err(health_error)?;
            let current_computed: String =
                row.try_get("health_computed_state").map_err(health_error)?;
            let override_state: Option<String> =
                row.try_get("health_override_state").map_err(health_error)?;
            let override_expires: Option<NaiveDateTime> = row
                .try_get("health_override_expires_at")
                .map_err(health_error)?;
            let computed_at: Option<NaiveDateTime> =
                row.try_get("health_computed_at").map_err(health_error)?;
            let current_next_probe: Option<NaiveDateTime> =
                row.try_get("health_next_probe_at").map_err(health_error)?;
            let current_state = HealthState::from_db_str(&current_state).unwrap_or(*computed);
            let current_computed = HealthState::from_db_str(&current_computed).unwrap_or(*computed);
            let override_state = override_state.and_then(|state| HealthState::from_db_str(&state));
            let override_active = override_state.is_some()
                && override_expires.is_none_or(|expires| expires > now_naive);
            let effective = if override_active {
                override_state.unwrap_or(*computed)
            } else {
                *computed
            };
            let conflict = override_active && override_state != Some(*computed);
            let previous_conflict = override_active && override_state != Some(current_computed);
            let effective_changed = effective != current_state;
            let state_changed =
                computed_changed || effective_changed || (*computed != current_computed);
            let probe_target = if override_active && override_state != Some(HealthState::Healthy) {
                override_state.unwrap_or(*computed)
            } else {
                *computed
            };
            let previous_probe_target =
                if override_active && override_state != Some(HealthState::Healthy) {
                    override_state.unwrap_or(current_computed)
                } else {
                    current_computed
                };
            let next_probe = compute_next_probe(
                probe_target,
                previous_probe_target,
                computed_changed,
                current_next_probe,
                now_naive,
                policy,
            );
            let computed_at = if computed_changed {
                Some(now_naive)
            } else {
                computed_at
            };
            sqlx::query(APPLY_DECISION_SQL)
                .bind(route.id)
                .bind(computed.as_str())
                .bind(reason)
                .bind(computed_at)
                .bind(override_active || shadow)
                .bind(effective.as_str())
                .bind(if override_active {
                    "ADMIN_OVERRIDE"
                } else {
                    reason
                })
                .bind(effective_changed && !shadow)
                .bind(i32::try_from(streak).unwrap_or(i32::MAX))
                .bind(i32::try_from(next_probe_successes).unwrap_or(i32::MAX))
                .bind(i32::try_from(next_probe_failures).unwrap_or(i32::MAX))
                .bind(next_probe)
                .execute(&mut *tx)
                .await
                .map_err(health_error)?;
            if computed_changed || effective_changed {
                sqlx::query(EVENT_INSERT_SQL)
                    .bind(route.id)
                    .bind(current_state.as_str())
                    .bind(effective.as_str())
                    .bind(if shadow { "SHADOW" } else { source.as_str() })
                    .bind(reason)
                    .bind(json!({
                        "computed": computed.as_str(),
                        "effective": effective.as_str(),
                        "counts": counts.to_json(),
                        "consecutiveFailures": streak,
                        "overrideActive": override_active,
                    }))
                    .execute(&mut *tx)
                    .await
                    .map_err(health_error)?;
                let audit = SystemAudit::new(
                    if shadow {
                        "ROUTE_HEALTH_SHADOW_DECISION"
                    } else {
                        "ROUTE_HEALTH_CHANGED"
                    },
                    "RAIL_ROUTE",
                    &route.id.to_string(),
                    json!({
                        "state": current_state.as_str(),
                        "computed": current_computed.as_str(),
                        "override": override_state.map(HealthState::as_str),
                    }),
                    json!({
                        "state": effective.as_str(),
                        "computed": computed.as_str(),
                        "reason": reason,
                        "overrideActive": override_active,
                        "counts": counts.to_json(),
                    }),
                );
                write_system_audit(&mut tx, &audit).await?;
            }
            tx.commit().await.map_err(health_error)?;
            (effective, conflict, state_changed, previous_conflict)
        };
        if shadow {
            return Ok(());
        }
        if conflict {
            let notes = format!(
                "Route {} is forced to {} by an admin override while automation computes {} ({}).",
                route.id,
                effective.as_str(),
                computed.as_str(),
                reason
            );
            self.open_case(
                &format!("route.health.override_conflict:{}", route.id),
                MonitorPriority::P2,
                24,
                &notes,
                now_naive,
            )
            .await?;
        } else if state_changed || previous_conflict {
            self.clear_case(
                &format!("route.health.override_conflict:{}", route.id),
                now_naive,
                "Override no longer conflicts",
            )
            .await?;
        }
        if !conflict && matches!(*computed, HealthState::Degraded | HealthState::OpenBreaker) {
            let (priority, sla) = if *computed == HealthState::OpenBreaker {
                (MonitorPriority::P1, 4)
            } else {
                (MonitorPriority::P2, 24)
            };
            let notes = format!("Route {} is {}: {reason}.", route.id, computed.as_str());
            self.open_case(
                &format!("route.health:{}", route.id),
                priority,
                sla,
                &notes,
                now_naive,
            )
            .await?;
        } else if !conflict && state_changed {
            self.clear_case(
                &format!("route.health:{}", route.id),
                now_naive,
                "Route health recovered",
            )
            .await?;
        }
        Ok(())
    }

    async fn record_probe(
        &self,
        route: &RouteRow,
        result: &RouteHealthProbeResult,
        now_naive: NaiveDateTime,
        policy: &RouteHealthPolicy,
    ) -> Result<(), WorkerError> {
        sqlx::query(PROBE_INSERT_SQL)
            .bind(now_naive)
            .bind(result.route_id)
            .bind(result.credential_set_id)
            .bind(result.gateway_version_id)
            .bind(result.method.as_str())
            .bind(result.status.as_str())
            .bind(result.reason.as_deref())
            .bind(result.http_status)
            .bind(i32::try_from(result.latency_ms).unwrap_or(i32::MAX))
            .execute(&self.pool)
            .await
            .map_err(health_error)?;
        let (mut successes, failures) =
            next_probe_counters(result.status, route.probe_successes, route.probe_failures);
        let exponent = u32::try_from(failures.clamp(0, 8)).unwrap_or(0);
        let backoff = policy
            .probe_interval_seconds
            .saturating_mul(2_i64.pow(exponent))
            .min(policy.probe_backoff_max_seconds);
        let next = match result.status {
            RouteHealthProbeStatus::Skipped => {
                now_naive + chrono::Duration::seconds(policy.probe_interval_seconds.max(300))
            }
            RouteHealthProbeStatus::Passed => {
                now_naive + chrono::Duration::seconds(policy.probe_interval_seconds.max(1))
            }
            RouteHealthProbeStatus::Failed => now_naive + chrono::Duration::seconds(backoff.max(1)),
        };
        let mut state = route.computed;
        let mut reason = route
            .computed_reason
            .clone()
            .unwrap_or_else(|| "DEGRADED".to_owned());
        if result.status == RouteHealthProbeStatus::Failed
            && matches!(state, HealthState::Degraded | HealthState::OpenBreaker)
        {
            state = HealthState::OpenBreaker;
            reason = "PROBE_FAILED".to_owned();
            successes = 0;
        } else if result.status == RouteHealthProbeStatus::Passed {
            let decision = decide_route_health(
                state,
                RouteHealthCounts::default(),
                route.consecutive_failures,
                successes,
                0,
                policy,
            );
            state = decision.state;
            reason = decision.reason;
        }
        self.apply_decision(
            route,
            &state,
            &reason,
            RouteHealthCounts::default(),
            route.consecutive_failures,
            now_naive,
            policy,
            DecisionSource::Probe,
            successes,
            failures,
        )
        .await?;
        let next = if state == HealthState::Healthy {
            None
        } else {
            Some(next)
        };
        let (persisted_successes, persisted_failures) = if state == HealthState::Healthy {
            (0, 0)
        } else {
            (successes, failures)
        };
        sqlx::query(PROBE_UPDATE_SQL)
            .bind(route.id)
            .bind(now_naive)
            .bind(next)
            .bind(i32::try_from(persisted_successes).unwrap_or(i32::MAX))
            .bind(i32::try_from(persisted_failures).unwrap_or(i32::MAX))
            .execute(&self.pool)
            .await
            .map_err(health_error)?;
        Ok(())
    }

    async fn open_case(
        &self,
        subject_key: &str,
        priority: MonitorPriority,
        sla_hours: i64,
        notes: &str,
        now: NaiveDateTime,
    ) -> Result<(), WorkerError> {
        let mut tx = self.pool.begin().await.map_err(health_error)?;
        raise_keyed_case(
            &mut tx,
            &KeyedCaseInput {
                kind: CaseKind::ManualReview,
                priority,
                subject_key,
                attempt_id: None,
                reconciliation_item_id: None,
                notes,
                sla_hours,
                now,
                dedupe_on_attempt: false,
                title: None,
            },
        )
        .await?;
        tx.commit().await.map_err(health_error)?;
        Ok(())
    }

    async fn clear_case(
        &self,
        subject_key: &str,
        now: NaiveDateTime,
        detail: &str,
    ) -> Result<(), WorkerError> {
        let mut tx = self.pool.begin().await.map_err(health_error)?;
        clear_keyed_case(&mut tx, CaseKind::ManualReview, subject_key, detail, now).await?;
        tx.commit().await.map_err(health_error)?;
        Ok(())
    }
}

/// Computes the next probe timestamp without resetting an active cooldown/backoff when only
/// `consecutive_failures` changes and the probe target state stays unchanged.
fn compute_next_probe(
    probe_target: HealthState,
    previous_probe_target: HealthState,
    computed_changed: bool,
    current_next_probe: Option<NaiveDateTime>,
    now_naive: NaiveDateTime,
    policy: &RouteHealthPolicy,
) -> Option<NaiveDateTime> {
    match probe_target {
        HealthState::Healthy => None,
        HealthState::OpenBreaker => {
            if computed_changed
                || probe_target != previous_probe_target
                || current_next_probe.is_none()
            {
                Some(now_naive + chrono::Duration::seconds(policy.open_cooldown_seconds.max(0)))
            } else {
                current_next_probe
            }
        }
        HealthState::Degraded => {
            if computed_changed
                || probe_target != previous_probe_target
                || current_next_probe.is_none()
            {
                Some(now_naive + chrono::Duration::seconds(policy.probe_interval_seconds.max(1)))
            } else {
                current_next_probe
            }
        }
    }
}

/// Updates probe recovery/backoff counters; skipped probes preserve prior counters.
fn next_probe_counters(
    status: RouteHealthProbeStatus,
    current_successes: i64,
    current_failures: i64,
) -> (i64, i64) {
    match status {
        RouteHealthProbeStatus::Passed => (current_successes + 1, 0),
        RouteHealthProbeStatus::Failed => (0, current_failures + 1),
        RouteHealthProbeStatus::Skipped => (current_successes, current_failures),
    }
}

fn route_from_row(row: &sqlx::postgres::PgRow) -> Result<RouteRow, WorkerError> {
    let id: Uuid = row.try_get("id").map_err(health_error)?;
    let health_state: String = row.try_get("health_state").map_err(health_error)?;
    let computed: String = row.try_get("health_computed_state").map_err(health_error)?;
    let override_state: Option<String> =
        row.try_get("health_override_state").map_err(health_error)?;
    Ok(RouteRow {
        id,
        health_state: HealthState::from_db_str(&health_state).unwrap_or(HealthState::Healthy),
        computed: HealthState::from_db_str(&computed).unwrap_or(HealthState::Healthy),
        computed_reason: row
            .try_get("health_computed_reason")
            .map_err(health_error)?,
        computed_at: row.try_get("health_computed_at").map_err(health_error)?,
        override_state: override_state.and_then(|state| HealthState::from_db_str(&state)),
        override_expires_at: row
            .try_get("health_override_expires_at")
            .map_err(health_error)?,
        consecutive_failures: i64::from(
            row.try_get::<i32, _>("health_consecutive_failures")
                .map_err(health_error)?,
        ),
        probe_successes: i64::from(
            row.try_get::<i32, _>("health_probe_successes")
                .map_err(health_error)?,
        ),
        probe_failures: i64::from(
            row.try_get::<i32, _>("health_probe_failures")
                .map_err(health_error)?,
        ),
    })
}

#[async_trait]
impl Worker for GatewayHealthWorker {
    fn name(&self) -> &'static str {
        "GatewayHealth"
    }

    fn leader_key(&self) -> &'static str {
        "GatewayHealthWorker"
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(self.config.interval_ms.max(1))
    }

    fn singleton(&self) -> bool {
        true
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Deferred);
        }
        let processed = self.tick_once().await?;
        if processed == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(processed))
        }
    }
}

fn health_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("route health: {error}"))
}

/// The one-time startup line of the worker (used by the runtime; keeps the TS wording).
pub fn startup_notice(policy: &RouteHealthPolicy) -> String {
    format!(
        "route health: mode {}, bucket {}s, window {}s, canary {}%",
        policy.mode.as_str(),
        policy.sample_bucket_seconds,
        policy.window_seconds,
        policy.canary_percent
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_policy_matches_typescript() {
        let policy = RouteHealthPolicy::default();
        assert!(policy.enabled);
        assert_eq!(policy.mode, RouteHealthMode::Enforce);
        assert_eq!(policy.sample_bucket_seconds, 300);
        assert_eq!(policy.window_seconds, 900);
        assert_eq!(policy.min_outcomes, 10);
        assert!((policy.degrade_error_rate - 0.3).abs() < f64::EPSILON);
        assert!((policy.open_error_rate - 0.6).abs() < f64::EPSILON);
        assert_eq!(policy.degrade_consecutive, 3);
        assert_eq!(policy.open_consecutive, 6);
        assert_eq!(policy.recover_degraded_probes, 2);
        assert_eq!(policy.recover_open_probes, 3);
        assert_eq!(policy.open_cooldown_seconds, 300);
        assert_eq!(policy.probe_interval_seconds, 60);
        assert_eq!(policy.probe_backoff_max_seconds, 900);
        assert!((policy.canary_percent - 5.0).abs() < f64::EPSILON);
        assert_eq!(policy.canary_max_amount, None);
        assert_eq!(policy.override_default_expiry_days, 7);
        assert_eq!(policy.override_max_expiry_days, 30);
        assert_eq!(policy.override_review_hours, 24);
    }

    #[test]
    fn malformed_settings_fall_back_field_by_field() {
        let value = json!({
            "enabled": "nope",
            "mode": "SOMETHING",
            "sampleBucketSeconds": "abc",
            "windowSeconds": 10,
            "minOutcomes": true,
            "degradeErrorRate": 4,
            "openErrorRate": -1,
            "degradeConsecutive": 0,
            "openConsecutive": 0,
            "recoverDegradedProbes": 0,
            "recoverOpenProbes": 0,
            "openCooldownSeconds": -5,
            "probeIntervalSeconds": 5,
            "probeBackoffMaxSeconds": 1,
            "canaryPercent": 250,
            "canaryMaxAmount": "0",
            "degradedRecoverMinOutcomes": 0,
            "degradedRecoverErrorRate": 2,
            "overrideDefaultExpiryDays": 90,
            "overrideMaxExpiryDays": 90,
            "overrideReviewHours": 0,
        });
        let policy = parse_route_health_policy(&value);
        assert!(policy.enabled, "a non-boolean keeps the default");
        assert_eq!(policy.mode, RouteHealthMode::Enforce);
        assert_eq!(policy.sample_bucket_seconds, 300);
        assert_eq!(policy.window_seconds, 300, "clamped up to the minimum");
        assert_eq!(policy.min_outcomes, 10, "a boolean falls back");
        assert!((policy.degrade_error_rate - 1.0).abs() < f64::EPSILON);
        assert!((policy.open_error_rate - 0.0).abs() < f64::EPSILON);
        assert_eq!(policy.degrade_consecutive, 1);
        assert_eq!(policy.open_consecutive, 1);
        assert_eq!(policy.recover_degraded_probes, 1);
        assert_eq!(policy.recover_open_probes, 1);
        assert_eq!(policy.open_cooldown_seconds, 0);
        assert_eq!(policy.probe_interval_seconds, 10);
        assert_eq!(policy.probe_backoff_max_seconds, 60);
        assert_eq!(
            policy
                .probe_backoff_max_seconds
                .max(policy.probe_interval_seconds),
            60
        );
        assert!((policy.canary_percent - 100.0).abs() < f64::EPSILON);
        assert_eq!(policy.canary_max_amount, None, "zero is not a maximum");
        assert_eq!(policy.degraded_recover_min_outcomes, 1);
        assert!((policy.degraded_recover_error_rate - 1.0).abs() < f64::EPSILON);
        assert_eq!(policy.override_max_expiry_days, 30);
        assert_eq!(policy.override_default_expiry_days, 30);
        assert_eq!(policy.override_review_hours, 1);
    }

    #[test]
    fn the_canary_maximum_is_normalised_to_four_decimals() {
        let policy = parse_route_health_policy(&json!({ "canaryMaxAmount": "12.5" }));
        assert_eq!(policy.canary_max_amount.as_deref(), Some("12.5000"));
        let policy = parse_route_health_policy(&json!({ "canaryMaxAmount": 3 }));
        assert_eq!(policy.canary_max_amount.as_deref(), Some("3.0000"));
        let policy = parse_route_health_policy(&json!({ "canaryMaxAmount": "-1" }));
        assert_eq!(policy.canary_max_amount, None);
        let policy = parse_route_health_policy(&json!({ "canaryMaxAmount": "abc" }));
        assert_eq!(policy.canary_max_amount, None);
    }

    #[test]
    fn the_policy_backoff_never_undercuts_the_interval() {
        let policy = parse_route_health_policy(&json!({
            "probeIntervalSeconds": 400,
            "probeBackoffMaxSeconds": 120,
        }));
        assert_eq!(policy.probe_interval_seconds, 400);
        assert_eq!(policy.probe_backoff_max_seconds, 400);
    }

    #[test]
    fn outcomes_classify_like_the_typescript_worker() {
        for status in [
            "SUCCEEDED",
            "PARTIALLY_REFUNDED",
            "REFUNDED",
            "DISPUTED",
            "succeeded",
        ] {
            assert_eq!(
                classify_attempt_outcome(status, None, None, None),
                AttemptOutcomeClass::Success,
                "{status}"
            );
        }
        assert_eq!(
            classify_attempt_outcome("UNKNOWN", None, None, None),
            AttemptOutcomeClass::Ambiguous
        );
        for status in ["EXPIRED", "CANCELLED", "BLOCKED", "CREATED"] {
            assert_eq!(
                classify_attempt_outcome(status, None, None, None),
                AttemptOutcomeClass::Ignored,
                "{status}"
            );
        }
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("HTTP 429"), None, None),
            AttemptOutcomeClass::RateLimited
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("RATE_LIMITED_BY_GATEWAY"), None, None),
            AttemptOutcomeClass::RateLimited
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("RETRYABLE_OTP"), None, None),
            AttemptOutcomeClass::Ignored
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("TERMINAL_DECLINE"), None, None),
            AttemptOutcomeClass::Ignored
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("LIMIT_EXCEEDED"), None, None),
            AttemptOutcomeClass::Ignored
        );
        assert_eq!(
            classify_attempt_outcome(
                "FAILED",
                Some("SOMETHING"),
                None,
                Some(("GATEWAY_FAULT", Some(true)))
            ),
            AttemptOutcomeClass::DefinitiveFailure
        );
        assert_eq!(
            classify_attempt_outcome(
                "FAILED",
                Some("SOMETHING"),
                None,
                Some(("AMBIGUOUS", Some(true)))
            ),
            AttemptOutcomeClass::Ambiguous
        );
        assert_eq!(
            classify_attempt_outcome(
                "FAILED",
                Some("SOMETHING"),
                None,
                Some(("GATEWAY_FAULT", Some(false)))
            ),
            AttemptOutcomeClass::Ignored
        );
        assert_eq!(
            classify_attempt_outcome(
                "FAILED",
                Some("SOMETHING"),
                None,
                Some(("CUSTOMER", Some(true)))
            ),
            AttemptOutcomeClass::Ignored
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("HTTP 502"), None, None),
            AttemptOutcomeClass::DefinitiveFailure
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("UPSTREAM_TIMEOUT"), None, None),
            AttemptOutcomeClass::DefinitiveFailure
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("NETWORK_RESET"), None, None),
            AttemptOutcomeClass::DefinitiveFailure
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("CONNECTION_REFUSED"), None, None),
            AttemptOutcomeClass::DefinitiveFailure
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("TRUSTED_SUCCESS_FACTS_FAILED"), None, None),
            AttemptOutcomeClass::Ambiguous
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("CONFLICTING_TRUSTED_FACTS"), None, None),
            AttemptOutcomeClass::Ambiguous
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("AMBIGUOUS_RESULT"), None, None),
            AttemptOutcomeClass::Ambiguous
        );
        assert_eq!(
            classify_attempt_outcome("FAILED", Some("CUSTOMER_DECLINE"), None, None),
            AttemptOutcomeClass::Ignored
        );
        // The substatus is the fallback when no canonical error was stored.
        assert_eq!(
            classify_attempt_outcome("FAILED", None, Some("HTTP 503"), None),
            AttemptOutcomeClass::DefinitiveFailure
        );
    }

    fn counts(successes: i64, failures: i64, ambiguous: i64) -> RouteHealthCounts {
        RouteHealthCounts {
            successes,
            definitive_failures: failures,
            ambiguous_unknowns: ambiguous,
            rate_limits_429: 7,
            ignored_outcomes: 99,
        }
    }

    #[test]
    fn a_healthy_route_degrades_then_opens_from_traffic() {
        let policy = RouteHealthPolicy::default();
        let healthy = decide_route_health(HealthState::Healthy, counts(7, 3, 0), 0, 0, 0, &policy);
        assert_eq!(healthy.state, HealthState::Degraded);
        assert_eq!(healthy.reason, "TRAFFIC_DEGRADE_THRESHOLD");
        assert!(healthy.changed);

        let open = decide_route_health(HealthState::Healthy, counts(4, 6, 0), 0, 0, 0, &policy);
        assert_eq!(open.state, HealthState::OpenBreaker);
        assert_eq!(open.reason, "TRAFFIC_OPEN_THRESHOLD");

        let consecutive = decide_route_health(
            HealthState::Healthy,
            RouteHealthCounts::default(),
            6,
            0,
            0,
            &policy,
        );
        assert_eq!(consecutive.state, HealthState::OpenBreaker);

        let below_minimum =
            decide_route_health(HealthState::Healthy, counts(1, 2, 0), 2, 0, 0, &policy);
        assert_eq!(below_minimum.state, HealthState::Healthy);
        assert!(!below_minimum.changed);
    }

    #[test]
    fn only_probes_recover_an_open_breaker() {
        let policy = RouteHealthPolicy::default();
        let traffic_only = decide_route_health(
            HealthState::OpenBreaker,
            counts(100, 0, 0),
            0,
            2,
            0,
            &policy,
        );
        assert_eq!(traffic_only.state, HealthState::OpenBreaker);
        assert_eq!(traffic_only.reason, "OPEN_BREAKER");
        let probes = decide_route_health(
            HealthState::OpenBreaker,
            RouteHealthCounts::default(),
            0,
            3,
            0,
            &policy,
        );
        assert_eq!(probes.state, HealthState::Healthy);
        assert_eq!(probes.reason, "PROBES_RECOVERED");
    }

    #[test]
    fn a_degraded_route_recovers_from_canary_traffic_or_probes() {
        let policy = RouteHealthPolicy::default();
        let canary = decide_route_health(HealthState::Degraded, counts(10, 1, 0), 0, 0, 0, &policy);
        assert_eq!(canary.state, HealthState::Healthy);
        assert_eq!(canary.reason, "CANARY_RECOVERED");
        let probes = decide_route_health(
            HealthState::Degraded,
            RouteHealthCounts::default(),
            0,
            2,
            0,
            &policy,
        );
        assert_eq!(probes.state, HealthState::Healthy);
        let probe_failed = decide_route_health(
            HealthState::Degraded,
            RouteHealthCounts::default(),
            0,
            0,
            1,
            &policy,
        );
        assert_eq!(probe_failed.state, HealthState::OpenBreaker);
        assert_eq!(probe_failed.reason, "PROBE_FAILED");
        // Fresh traffic failure outranks a leftover probe counter.
        let traffic = decide_route_health(HealthState::Degraded, counts(4, 6, 0), 0, 2, 0, &policy);
        assert_eq!(traffic.state, HealthState::OpenBreaker);
        assert_eq!(traffic.reason, "TRAFFIC_OPEN_THRESHOLD");
        let still = decide_route_health(HealthState::Degraded, counts(5, 1, 0), 1, 0, 0, &policy);
        assert_eq!(still.state, HealthState::Degraded);
        assert!(!still.changed);
    }

    #[test]
    fn buckets_and_percentiles_match_the_typescript_helpers() {
        assert_eq!(bucket_start_ms(1_700_000_123_456, 300), 1_700_000_100_000);
        assert_eq!(bucket_start_ms(0, 300), 0);
        assert_eq!(percentile(&[], 0.5), None);
        assert_eq!(percentile(&[10], 0.5), Some(10));
        assert_eq!(percentile(&[30, 10, 20], 0.5), Some(20));
        assert_eq!(percentile(&[10, 20], 0.95), Some(20));
        assert_eq!(percentile(&[1, 2, 3, 4], 0.0), Some(1));
        assert_eq!(percentile(&[1, 2, 3, 4], 1.0), Some(4));
    }

    #[test]
    fn canary_membership_is_stable_and_bounded() {
        assert!(!canary_selected("route", None, 50.0));
        assert!(!canary_selected("route", Some(""), 50.0));
        assert!(!canary_selected("route", Some("link"), 0.0));
        assert!(canary_selected("route", Some("link"), 100.0));
        // Stable across calls and bounded by the percentage.
        let first = canary_selected("route-1", Some("link-9"), 37.0);
        let second = canary_selected("route-1", Some("link-9"), 37.0);
        assert_eq!(first, second);
        let mut selected = 0;
        for index in 0..1_000 {
            if canary_selected(
                "018f0000-0000-7000-8000-000000000001",
                Some(&format!("link-{index}")),
                10.0,
            ) {
                selected += 1;
            }
        }
        // Roughly ten percent, with a generous band so the test never flakes.
        assert!(selected > 50 && selected < 150, "selected {selected}");
    }

    #[test]
    fn counters_preserve_the_typescript_order() {
        let mut counts = RouteHealthCounts::default();
        for class in [
            AttemptOutcomeClass::Success,
            AttemptOutcomeClass::DefinitiveFailure,
            AttemptOutcomeClass::Ambiguous,
            AttemptOutcomeClass::RateLimited,
            AttemptOutcomeClass::Ignored,
        ] {
            counts.add(class);
        }
        assert_eq!(counts.successes, 1);
        assert_eq!(counts.definitive_failures, 1);
        assert_eq!(counts.ambiguous_unknowns, 1);
        assert_eq!(counts.rate_limits_429, 1);
        assert_eq!(counts.ignored_outcomes, 1);
        assert_eq!(counts.counted(), 3);
        assert_eq!(counts.errors(), 2);
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn a_shadow_policy_still_measures() {
        let mut policy = RouteHealthPolicy::default();
        policy.mode = RouteHealthMode::Shadow;
        let decision = decide_route_health(HealthState::Healthy, counts(1, 9, 0), 0, 0, 0, &policy);
        assert_eq!(decision.state, HealthState::OpenBreaker);
        assert!(decision.changed);
        assert_eq!(
            RouteHealthMode::parse(policy.mode.as_str()),
            Some(policy.mode)
        );
    }

    #[test]
    fn the_startup_notice_is_human_readable() {
        let notice = startup_notice(&RouteHealthPolicy::default());
        assert!(notice.contains("ENFORCE"));
        assert!(notice.contains("300s"));
        assert!(notice.contains("canary 5%"));
    }

    #[test]
    fn gateway_health_is_derived_from_active_routes() {
        assert_eq!(derive_gateway_health(0, 0, 0), "HEALTHY");
        assert_eq!(derive_gateway_health(2, 2, 0), "HEALTHY");
        assert_eq!(derive_gateway_health(2, 1, 1), "HEALTHY");
        assert_eq!(derive_gateway_health(2, 0, 1), "DEGRADED");
        assert_eq!(derive_gateway_health(2, 0, 2), "OPEN_BREAKER");
        assert_eq!(derive_gateway_health(1, 0, 1), "OPEN_BREAKER");
    }

    #[test]
    fn compute_next_probe_preserves_timer_when_target_is_unchanged() {
        let policy = RouteHealthPolicy::default();
        let now = DateTime::from_timestamp(1_700_000_000, 0)
            .expect("now")
            .naive_utc();
        let existing = now + chrono::Duration::seconds(42);
        // Unchanged OPEN_BREAKER target (e.g. only consecutive_failures moved): keep timer.
        assert_eq!(
            compute_next_probe(
                HealthState::OpenBreaker,
                HealthState::OpenBreaker,
                false,
                Some(existing),
                now,
                &policy,
            ),
            Some(existing)
        );
        // Unchanged DEGRADED target: keep timer.
        assert_eq!(
            compute_next_probe(
                HealthState::Degraded,
                HealthState::Degraded,
                false,
                Some(existing),
                now,
                &policy,
            ),
            Some(existing)
        );
        // Transition into OPEN_BREAKER: schedule cooldown.
        assert_eq!(
            compute_next_probe(
                HealthState::OpenBreaker,
                HealthState::Degraded,
                true,
                Some(existing),
                now,
                &policy,
            ),
            Some(now + chrono::Duration::seconds(policy.open_cooldown_seconds))
        );
        // Missing existing timer: schedule cooldown/interval.
        assert_eq!(
            compute_next_probe(
                HealthState::Degraded,
                HealthState::Degraded,
                false,
                None,
                now,
                &policy,
            ),
            Some(now + chrono::Duration::seconds(policy.probe_interval_seconds))
        );
        // Healthy clears probe timer.
        assert_eq!(
            compute_next_probe(
                HealthState::Healthy,
                HealthState::Degraded,
                true,
                Some(existing),
                now,
                &policy,
            ),
            None
        );
    }

    #[test]
    fn skipped_probes_preserve_recovery_and_backoff_counters() {
        assert_eq!(
            next_probe_counters(RouteHealthProbeStatus::Skipped, 1, 3),
            (1, 3)
        );
        assert_eq!(
            next_probe_counters(RouteHealthProbeStatus::Passed, 1, 3),
            (2, 0)
        );
        assert_eq!(
            next_probe_counters(RouteHealthProbeStatus::Failed, 1, 3),
            (0, 4)
        );
    }

    #[test]
    fn samples_insert_sql_upserts_on_conflict() {
        assert!(SAMPLES_INSERT_SQL.contains("ON CONFLICT (route_id, window_start) DO UPDATE"));
    }
}
