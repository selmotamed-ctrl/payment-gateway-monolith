//! Load scenarios and an open-loop/closed-loop runner.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::config::BenchConfig;
use crate::http::{BenchHttp, HttpOutcome};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    LinkCreate,
    CheckoutPage,
    CheckoutInitiate,
    CheckoutConfirm,
    CheckoutE2e,
    Mixed,
}

impl Scenario {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LinkCreate => "link-create",
            Self::CheckoutPage => "checkout-page",
            Self::CheckoutInitiate => "checkout-initiate",
            Self::CheckoutConfirm => "checkout-confirm",
            Self::CheckoutE2e => "checkout-e2e",
            Self::Mixed => "mixed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunSettings {
    pub scenario: Scenario,
    pub stages: Vec<f64>,
    pub duration: Duration,
    pub warmup: Duration,
    pub max_concurrency: usize,
    pub closed_loop: bool,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct BenchContext {
    pub config: Arc<BenchConfig>,
    pub http: BenchHttp,
    pub token: String,
    pub links: Arc<Vec<String>>,
    pub run_id: String,
    pub checkout_base: String,
    pub merchant_base: String,
    pub counter: Arc<AtomicU64>,
    pub mixed_counter: Arc<AtomicU64>,
}

impl BenchContext {
    fn next_number(&self) -> u64 {
        self.counter.fetch_add(1, Ordering::Relaxed)
    }

    fn next_mixed_number(&self) -> u64 {
        self.mixed_counter.fetch_add(1, Ordering::Relaxed)
    }

    fn next_link(&self) -> Result<String> {
        if self.links.is_empty() {
            bail!("no payment links in the fixture; run `pg-bench fixtures` first");
        }
        let index = self.next_number() as usize % self.links.len();
        Ok(self.links[index].clone())
    }

    fn customer_phone(&self, number: u64) -> String {
        safe_customer_phone(number)
    }

    fn idempotency_key(&self, label: &str, number: u64) -> String {
        format!("bench-{}-{label}-{number}-{}", self.run_id, Uuid::new_v4())
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct StageResult {
    pub target_rate: f64,
    pub achieved_rate: f64,
    pub success: u64,
    pub failure: u64,
    pub dropped: u64,
    #[serde(default)]
    pub cutoff: u64,
    pub duration_s: f64,
    #[serde(default)]
    pub closed_loop: bool,
    #[serde(default)]
    pub target_concurrency: u32,
    #[serde(default)]
    pub started_at: i64,
    #[serde(default)]
    pub finished_at: i64,
    pub measurement_started_at_ms: i64,
    pub p50_ms: f64,
    pub p90_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub p999_ms: f64,
    pub max_ms: f64,
    pub statuses: BTreeMap<String, u64>,
    pub errors: BTreeMap<String, u64>,
    pub payment_statuses: BTreeMap<String, u64>,
}

#[derive(Debug, Default)]
pub struct Stats {
    success: AtomicU64,
    failure: AtomicU64,
    dropped: AtomicU64,
    cutoff: AtomicU64,
    inflight: AtomicUsize,
    max_inflight: AtomicUsize,
    latencies_us: Mutex<Vec<u64>>,
    statuses: Mutex<BTreeMap<String, u64>>,
    errors: Mutex<BTreeMap<String, u64>>,
    payment_statuses: Mutex<BTreeMap<String, u64>>,
}

impl Stats {
    fn record(&self, outcome: &Outcome, elapsed: Duration) {
        if outcome.success {
            self.success.fetch_add(1, Ordering::Relaxed);
        } else {
            self.failure.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(status) = outcome.status {
            *self
                .statuses
                .lock()
                .expect("status map")
                .entry(status.to_string())
                .or_insert(0) += 1;
        }
        if let Some(code) = &outcome.code {
            *self
                .errors
                .lock()
                .expect("error map")
                .entry(code.clone())
                .or_insert(0) += 1;
        }
        if let Some(status) = &outcome.payment_status {
            *self
                .payment_statuses
                .lock()
                .expect("payment status map")
                .entry(status.clone())
                .or_insert(0) += 1;
        }
        let micros = elapsed.as_micros().min(u128::from(u64::MAX)) as u64;
        self.latencies_us.lock().expect("latency map").push(micros);
    }

    fn finish(&self, target_rate: f64, duration: Duration) -> StageResult {
        let success = self.success.load(Ordering::Relaxed);
        let failure = self.failure.load(Ordering::Relaxed);
        let dropped = self.dropped.load(Ordering::Relaxed);
        let mut latencies = self.latencies_us.lock().expect("latency map").clone();
        latencies.sort_unstable();
        let pct = |p: f64| -> f64 {
            if latencies.is_empty() {
                return 0.0;
            }
            let index = ((latencies.len() as f64 - 1.0) * p).round() as usize;
            latencies[index.min(latencies.len() - 1)] as f64 / 1_000.0
        };
        let duration_s = duration.as_secs_f64().max(0.001);
        StageResult {
            target_rate,
            achieved_rate: (success + failure) as f64 / duration_s,
            success,
            failure,
            dropped,
            cutoff: self.cutoff.load(Ordering::Relaxed),
            duration_s,
            closed_loop: false,
            target_concurrency: 0,
            started_at: 0,
            finished_at: 0,
            measurement_started_at_ms: 0,
            p50_ms: pct(0.50),
            p90_ms: pct(0.90),
            p95_ms: pct(0.95),
            p99_ms: pct(0.99),
            p999_ms: pct(0.999),
            max_ms: latencies
                .last()
                .map_or(0.0, |value| *value as f64 / 1_000.0),
            statuses: self.statuses.lock().expect("status map").clone(),
            errors: self.errors.lock().expect("error map").clone(),
            payment_statuses: self
                .payment_statuses
                .lock()
                .expect("payment status map")
                .clone(),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Outcome {
    success: bool,
    status: Option<u16>,
    code: Option<String>,
    payment_status: Option<String>,
}

impl Outcome {
    fn failed(status: Option<u16>, code: Option<String>) -> Self {
        Self {
            success: false,
            status,
            code,
            payment_status: None,
        }
    }

    fn from_http(response: &HttpOutcome, success: bool) -> Self {
        Self {
            success,
            status: Some(response.status),
            code: response.code().map(str::to_owned),
            payment_status: response
                .data()
                .get("status")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }
}

/// Run every configured stage, discarding a warm-up stage.
pub async fn run(context: Arc<BenchContext>, settings: &RunSettings) -> Result<Vec<StageResult>> {
    if settings.scenario != Scenario::LinkCreate && context.links.is_empty() {
        bail!("the selected scenario needs a link pool; run `pg-bench fixtures --links N` first");
    }
    if settings.scenario == Scenario::CheckoutE2e
        && context.config.fake_rails_seeder_token.is_none()
    {
        bail!(
            "checkout-e2e needs FAKE_RAILS_SEEDER_TOKEN to derive the deterministic OTP; \
             set it in the deployment env"
        );
    }
    if settings.warmup > Duration::ZERO {
        let warm = settings.stages.first().copied().unwrap_or(1.0);
        if settings.closed_loop {
            eprintln!(
                "warm-up {:.0}s at concurrency {:.0}",
                settings.warmup.as_secs_f64(),
                warm
            );
        } else {
            eprintln!(
                "warm-up {:.0}s at {:.1} ops/s",
                settings.warmup.as_secs_f64(),
                warm
            );
        }
        let _ = run_stage(Arc::clone(&context), settings, warm, settings.warmup, false).await?;
    }
    let mut results = Vec::new();
    for stage in &settings.stages {
        if settings.closed_loop {
            eprintln!(
                "stage concurrency {:.0} for {:.0}s",
                stage,
                settings.duration.as_secs_f64()
            );
        } else {
            eprintln!(
                "stage target {:.1} ops/s for {:.0}s",
                stage,
                settings.duration.as_secs_f64()
            );
        }
        let result = run_stage(
            Arc::clone(&context),
            settings,
            *stage,
            settings.duration,
            true,
        )
        .await?;
        eprintln!(
            "  achieved {:.2}/s success={} failure={} dropped={} p95={:.1}ms p99={:.1}ms",
            result.achieved_rate,
            result.success,
            result.failure,
            result.dropped,
            result.p95_ms,
            result.p99_ms
        );
        results.push(result);
    }
    Ok(results)
}

async fn run_stage(
    context: Arc<BenchContext>,
    settings: &RunSettings,
    rate: f64,
    duration: Duration,
    record: bool,
) -> Result<StageResult> {
    let stats = Arc::new(Stats::default());
    let semaphore = Arc::new(Semaphore::new(settings.max_concurrency.max(1)));
    let deadline = Instant::now() + duration;
    let deadline_timer = tokio::time::Instant::from_std(deadline);
    let stage_started = epoch_millis();
    let mut tasks = Vec::new();

    if settings.closed_loop || rate <= 0.0 {
        let workers = if settings.closed_loop {
            rate.max(1.0).round() as usize
        } else {
            settings.max_concurrency.max(1)
        };
        for _ in 0..workers {
            let context = Arc::clone(&context);
            let stats = Arc::clone(&stats);
            let scenario = settings.scenario;
            let timeout = settings.timeout;
            tasks.push(tokio::spawn(async move {
                while Instant::now() < deadline {
                    let started = Instant::now();
                    match tokio::time::timeout_at(
                        deadline_timer,
                        execute_one(&context, scenario, timeout),
                    )
                    .await
                    {
                        Ok(outcome) if Instant::now() < deadline => {
                            if record {
                                stats.record(&outcome, started.elapsed());
                            }
                        }
                        _ => {
                            stats.cutoff.fetch_add(1, Ordering::Relaxed);
                            break;
                        }
                    }
                }
            }));
        }
        // The open-loop branch spends the stage window spawning at the target rate; the
        // closed-loop branch must let its workers run until the same deadline before aborting the
        // one request each worker still has in flight.
        tokio::time::sleep_until(deadline_timer).await;
    } else {
        let interval = Duration::from_secs_f64(1.0 / rate);
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                () = tokio::time::sleep_until(deadline_timer) => break,
                _ = ticker.tick() => {}
            }
            let Ok(permit) = Arc::clone(&semaphore).try_acquire_owned() else {
                stats.dropped.fetch_add(1, Ordering::Relaxed);
                continue;
            };
            let context = Arc::clone(&context);
            let stats = Arc::clone(&stats);
            let scenario = settings.scenario;
            let timeout = settings.timeout;
            stats.inflight.fetch_add(1, Ordering::Relaxed);
            let current = stats.inflight.load(Ordering::Relaxed);
            stats.max_inflight.fetch_max(current, Ordering::Relaxed);
            tasks.push(tokio::spawn(async move {
                let started = Instant::now();
                match tokio::time::timeout_at(
                    deadline_timer,
                    execute_one(&context, scenario, timeout),
                )
                .await
                {
                    Ok(outcome) if Instant::now() < deadline => {
                        if record {
                            stats.record(&outcome, started.elapsed());
                        }
                    }
                    _ => {
                        stats.dropped.fetch_add(1, Ordering::Relaxed);
                    }
                }
                stats.inflight.fetch_sub(1, Ordering::Relaxed);
                drop(permit);
            }));
        }
    }

    // Each task owns its deadline accounting, so a completion cannot also be
    // counted as a cutoff. Await only the completion/cancellation bookkeeping.
    for task in tasks {
        let _ = task.await;
    }
    let mut result = stats.finish(rate, duration);
    result.closed_loop = settings.closed_loop;
    result.target_concurrency = if settings.closed_loop {
        rate.max(1.0).round() as u32
    } else {
        0
    };
    result.started_at = stage_started / 1_000;
    result.finished_at = epoch_millis() / 1_000;
    result.measurement_started_at_ms = stage_started;
    Ok(result)
}

fn epoch_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |value| value.as_millis() as i64)
}

async fn execute_one(context: &BenchContext, scenario: Scenario, timeout: Duration) -> Outcome {
    let result = match scenario {
        Scenario::LinkCreate => link_create(context).await,
        Scenario::CheckoutPage => checkout_page(context).await,
        Scenario::CheckoutInitiate => checkout_initiate(context, timeout).await,
        Scenario::CheckoutConfirm => checkout_confirm(context, timeout).await,
        Scenario::CheckoutE2e => checkout_e2e(context, timeout).await,
        Scenario::Mixed => {
            let number = context.next_mixed_number();
            if number.is_multiple_of(2) {
                link_create(context).await
            } else {
                checkout_e2e(context, timeout).await
            }
        }
    };
    match result {
        Ok(outcome) => outcome,
        Err(error) => Outcome::failed(None, Some(error.to_string())),
    }
}

async fn link_create(context: &BenchContext) -> Result<Outcome> {
    let number = context.next_number();
    let token = &context.token;
    if token.is_empty() {
        bail!("link-create needs a merchant API token");
    }
    let body = json!({
        "title": format!("pg-bench {} {}", context.run_id, number),
        "amount": context.config.amount,
        "currency": context.config.currency,
        "infiniteUse": true,
        "maxUses": 1_000_000,
        "allowedRails": [context.config.rail_code],
        "idempotencyKey": context.idempotency_key("link", number),
    });
    let response = context
        .http
        .post_json(
            &format!("{}/api/v1/external/links", context.merchant_base),
            &[("authorization".to_owned(), format!("Bearer {token}"))],
            &body,
        )
        .await?;
    let key = response.data().get("key").and_then(Value::as_str);
    Ok(Outcome::from_http(
        &response,
        key.is_some() && response.is_success(),
    ))
}

async fn checkout_page(context: &BenchContext) -> Result<Outcome> {
    let link = context.next_link()?;
    checkout_page_for(context, &link).await
}

async fn checkout_page_for(context: &BenchContext, link: &str) -> Result<Outcome> {
    let response = context
        .http
        .get(&format!("{}/api/v1/pay/{link}", context.checkout_base), &[])
        .await?;
    let visible = response
        .data()
        .get("visibleRails")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let code = if response.is_success() && visible == 0 {
        Some("NO_VISIBLE_RAILS".to_owned())
    } else {
        response.code().map(str::to_owned)
    };
    Ok(Outcome {
        success: response.is_success() && visible > 0,
        status: Some(response.status),
        code,
        payment_status: response
            .data()
            .get("status")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

async fn initiate(
    context: &BenchContext,
    timeout: Duration,
) -> Result<(String, String, String, HttpOutcome)> {
    let link = context.next_link()?;
    let (attempt_id, reference, response) = initiate_for(context, &link, timeout).await?;
    Ok((link, attempt_id, reference, response))
}

async fn initiate_for(
    context: &BenchContext,
    link: &str,
    timeout: Duration,
) -> Result<(String, String, HttpOutcome)> {
    let number = context.next_number();
    let body = json!({
        "railCode": context.config.rail_code,
        "formData": {
            "customer_mobile": context.customer_phone(number),
            // The seeded rail catalogue exposes the OTP descriptor at initiate time. It is
            // ignored by confirmation; a format-valid placeholder keeps the field validator
            // satisfied while the actual OTP is derived from the gateway reference.
            "otp": "0000",
        },
        "idempotencyKey": context.idempotency_key("initiate", number),
    });
    let response = context
        .http
        .request(
            reqwest::Method::POST,
            &format!("{}/api/v1/pay/{link}/initiate", context.checkout_base),
            &[],
            Some(&body),
            timeout,
        )
        .await?;
    let attempt_id = response
        .data()
        .get("attemptId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let reference = response
        .data()
        .get("reference")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok((attempt_id, reference, response))
}

async fn checkout_initiate(context: &BenchContext, timeout: Duration) -> Result<Outcome> {
    let (_link, _attempt_id, _reference, response) = initiate(context, timeout).await?;
    Ok(Outcome::from_http(&response, response.is_success()))
}

async fn checkout_confirm(context: &BenchContext, timeout: Duration) -> Result<Outcome> {
    let link = context.next_link()?;
    let (attempt_id, reference, initiated) = initiate_for(context, &link, timeout).await?;
    if !initiated.is_success() || attempt_id.is_empty() {
        return Ok(Outcome::from_http(&initiated, false));
    }
    confirm_attempt(context, &link, &attempt_id, &reference, timeout).await
}

async fn checkout_e2e(context: &BenchContext, timeout: Duration) -> Result<Outcome> {
    let link = context.next_link()?;
    let page = checkout_page_for(context, &link).await?;
    if !page.success {
        return Ok(page);
    }
    let (attempt_id, reference, initiated) = initiate_for(context, &link, timeout).await?;
    if !initiated.is_success() || attempt_id.is_empty() {
        return Ok(Outcome::from_http(&initiated, false));
    }
    confirm_attempt(context, &link, &attempt_id, &reference, timeout).await
}

async fn confirm_attempt(
    context: &BenchContext,
    link: &str,
    attempt_id: &str,
    reference: &str,
    timeout: Duration,
) -> Result<Outcome> {
    let seeder = context
        .config
        .fake_rails_seeder_token
        .as_deref()
        .context("missing FAKE_RAILS_SEEDER_TOKEN")?;
    let otp_length = if context.config.rail_code == "edfali" {
        4
    } else {
        6
    };
    let otp = derive_otp(seeder, &context.config.rail_code, reference, otp_length);
    let body = json!({
        "otp": otp,
        "idempotencyKey": context.idempotency_key("confirm", context.next_number()),
    });
    let response = context
        .http
        .request(
            reqwest::Method::POST,
            &format!(
                "{}/api/v1/pay/{link}/logs/{attempt_id}/confirm",
                context.checkout_base
            ),
            &[],
            Some(&body),
            timeout,
        )
        .await?;
    let status = response
        .data()
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();
    let success = response.is_success()
        && (status == "SUCCEEDED"
            || status == "PARTIALLY_REFUNDED"
            || status == "REFUNDED"
            || status == "DISPUTED");
    Ok(Outcome {
        success,
        status: Some(response.status),
        code: if success {
            None
        } else {
            response
                .code()
                .map(str::to_owned)
                .or_else(|| Some(format!("PAYMENT_{status}")))
        },
        payment_status: if status.is_empty() {
            None
        } else {
            Some(status)
        },
    })
}

/// Fake Rails derives the OTP from `SHA-256(seeder:rail:reference)`; mirror it locally so the
/// benchmark does not add a control-plane call between initiate and confirm.
#[must_use]
pub fn derive_otp(seed: &str, rail_code: &str, reference: &str, length: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("{seed}:{rail_code}:{reference}").as_bytes());
    let digest = hex::encode(hasher.finalize());
    let numeric = u64::from_str_radix(&digest[..16], 16)
        .unwrap_or(0)
        .to_string();
    let mut padded = numeric;
    while padded.len() < length {
        padded.insert(0, '0');
    }
    padded[..length.min(padded.len())].to_owned()
}

fn safe_customer_phone(number: u64) -> String {
    format!("091{:06}0", number % 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otp_is_digits_of_the_requested_length() {
        let otp = derive_otp("secret", "edfali", "PA-1", 4);
        assert_eq!(otp.len(), 4);
        assert!(otp.chars().all(|ch| ch.is_ascii_digit()));
    }

    #[test]
    fn safe_customer_phone_never_hits_magic_suffixes() {
        for n in [0, 990, 991, 9901, 9905, 9909, 1_009_901] {
            let phone = safe_customer_phone(n);
            assert_eq!(phone.len(), 10);
            assert!(phone.ends_with('0'));
            assert!(!(9901..=9909).any(|suffix| phone.ends_with(&suffix.to_string())));
        }
    }
}
