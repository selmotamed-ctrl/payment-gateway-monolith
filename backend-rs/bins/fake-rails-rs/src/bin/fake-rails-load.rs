//! Reproducible Fake Rails provider load / soak harness.
//!
//! Drives real HTTP provider endpoints (`POST /providers/<gateway>/v1/verify` followed by
//! `POST /providers/<gateway>/v1/confirm`) against a Fake Rails process, spawning an isolated
//! PostgreSQL-backed `fake-rails-rs` child on a fresh schema when `--spawn` is passed, and
//! verifies account / clearing / transaction invariants afterwards.
//!
//! Example:
//!
//! ```text
//! cargo run -p fake-rails-rs --bin fake-rails-load -- \
//!   --spawn --binary target/debug/fake-rails-rs \
//!   --database-url postgresql://postgres@127.0.0.1:55434/campaign_verify3 \
//!   --run-id smoke1 --concurrency 32 --warmup-secs 2 --duration-secs 5
//! ```

#![forbid(unsafe_code)]

use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clap::Parser;
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::postgres::PgConnection;
use sqlx::{Connection as _, Row};

const DEFAULT_ADMIN_PASSWORD: &str = "Kq7Mx2Vp9Zt4Lw8Rb3Nf6";
const DEFAULT_JWT_SECRET: &str = "jwt-Rk7Qm2Xv9Lp4Zn8Bc3Wd6Th1Yg5Js0Af";
const DEFAULT_SEEDER_SECRET: &str = "sd-Hv3Tn8Yq1Dz6Mk4Pw9Xc2Lb7Rg5Fj0Ua";
const DEFAULT_CONTROL_TOKEN: &str = "ctrl-Kq7Mx2Vp9Zt4Lw8Rb3Nf6";

#[derive(Parser, Debug)]
#[command(
    name = "fake-rails-load",
    about = "Fake Rails provider TPS/soak harness"
)]
struct Args {
    /// Target a running Fake Rails base URL (for example http://127.0.0.1:4104).
    #[arg(long)]
    url: Option<String>,
    /// Spawn a fresh fake-rails-rs child against a private PostgreSQL schema.
    #[arg(long)]
    spawn: bool,
    /// Path to the fake-rails-rs binary when --spawn is used (defaults to the sibling binary).
    #[arg(long)]
    binary: Option<String>,
    /// PostgreSQL base URL for --spawn or for post-run invariant checks.
    #[arg(long)]
    database_url: Option<String>,
    /// Optional PID for idle/load CPU and RSS sampling of an externally started process.
    #[arg(long)]
    pid: Option<u32>,
    /// TCP port for the spawned child (defaults to a free loopback port).
    #[arg(long)]
    port: Option<u16>,
    /// Gateway code to exercise (edfali is the OTP_PULL family).
    #[arg(long, default_value = "edfali")]
    gateway: String,
    /// Phone number prefix for generated customer numbers (sadad requires `091`, edfali `098`).
    #[arg(long, default_value = "098")]
    phone_prefix: String,
    /// Concurrent workers issuing verify -> confirm journeys.
    #[arg(long, default_value_t = 64)]
    concurrency: usize,
    /// Measured phase duration in seconds.
    #[arg(long, default_value_t = 10)]
    duration_secs: u64,
    /// Warmup duration in seconds (not counted in the reported histogram).
    #[arg(long, default_value_t = 3)]
    warmup_secs: u64,
    /// Idle observation window before warmup, in seconds.
    #[arg(long, default_value_t = 2)]
    idle_secs: u64,
    /// Prefix for generated references/accounts (defaults to a timestamp suffix).
    #[arg(long)]
    run_id: Option<String>,
    /// Amount sent to verify/confirm for each journey.
    #[arg(long, default_value = "1.00")]
    amount: String,
    /// Starting LYD balance expected for each generated account in the invariant check.
    #[arg(long, default_value = "2500.0000")]
    initial_balance: String,
    /// Pre-seed the generated worker accounts in PostgreSQL with `initial_balance` as both the
    /// available balance and the daily limit before traffic starts. This keeps long soak runs
    /// within their balance/limit invariants without mutating accounts mid-flight.
    #[arg(long)]
    prepare_accounts: bool,
    /// Skip persisting step events when spawning (server-side FAKE_RAILS_SKIP_STEP_EVENTS).
    #[arg(long)]
    skip_step_events: bool,
    /// Patch the target gateway scenario to zero simulated latency/failures (clean capacity
    /// mode) through the control API before measuring. Requires the spawned child's control token
    /// or an external server configured with DEFAULT_CONTROL_TOKEN.
    #[arg(long)]
    clean_scenario: bool,
    /// Patch only `bypassMagicTriggers: true` through the control API (keeps the scenario's
    /// configured latency/failures while avoiding deterministic OTP/phone magic collisions).
    #[arg(long)]
    bypass_magic: bool,
    /// ntex worker threads for the spawned child (FAKE_RAILS_WORKERS).
    #[arg(long)]
    workers: Option<usize>,
    /// Optional output directory for summary.json and latencies_us.txt.
    #[arg(long)]
    out_dir: Option<std::path::PathBuf>,
    /// Keep a spawned child and its schema alive for debugging.
    #[arg(long)]
    keep: bool,
    /// Fail (exit 1) if any request error is observed in addition to invariant checks.
    #[arg(long)]
    fail_on_error: bool,
}

struct ChildGuard {
    child: Option<Child>,
    keep: bool,
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            if !self.keep {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
    }
}

struct SchemaGuard {
    schema: String,
    base_url: String,
    keep: bool,
    cleaned: bool,
}

impl Drop for SchemaGuard {
    fn drop(&mut self) {
        if self.keep || self.cleaned || self.base_url.is_empty() {
            return;
        }
        // Fallback cleanup for early `?` returns (wait_ready, control patch, invariant query
        // errors): spawn only happens on a Tokio thread, so build a small runtime on a plain
        // thread to drop the throwaway schema instead of leaking it.
        let base_url = self.base_url.clone();
        let schema = self.schema.clone();
        let _ = std::thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async move {
                if let Ok(mut connection) = PgConnection::connect(base_url.as_str()).await {
                    let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                        "DROP SCHEMA IF EXISTS \"{}\" CASCADE",
                        schema.replace('"', "")
                    )))
                    .execute(&mut connection)
                    .await;
                }
            });
        })
        .join();
    }
}

struct Meta {
    connection: PgConnection,
}

impl Meta {
    async fn connect(base_url: &str, schema: Option<&str>, app_name: &str) -> Result<Self, String> {
        let mut url = url::Url::parse(base_url).map_err(|error| error.to_string())?;
        url.query_pairs_mut()
            .append_pair("application_name", app_name);
        let mut connection = PgConnection::connect(url.as_str())
            .await
            .map_err(|error| format!("connect harness metadata PostgreSQL: {error}"))?;
        if let Some(schema) = schema {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "SET search_path TO \"{}\"",
                schema.replace('"', "")
            )))
            .execute(&mut connection)
            .await
            .map_err(|error| format!("set harness search_path: {error}"))?;
        }
        Ok(Self { connection })
    }
}

fn sibling_binary() -> Result<String, String> {
    let current = std::env::current_exe().map_err(|error| error.to_string())?;
    let sibling = current
        .parent()
        .map(|parent| parent.join("fake-rails-rs"))
        .ok_or_else(|| "cannot locate sibling fake-rails-rs binary".to_owned())?;
    if !sibling.is_file() {
        return Err(format!(
            "sibling fake-rails-rs binary not found at {}; pass --binary",
            sibling.display()
        ));
    }
    Ok(sibling.to_string_lossy().into_owned())
}

fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    drop(listener);
    Ok(port)
}

fn is_magic_phone_suffix(value: u64) -> bool {
    matches!(value % 10_000, 9901 | 9902 | 9905 | 9906 | 9907)
}

/// Picks a unique 098xxxxxxx account range for the run that never ends in one of the chaos
/// engine's magic phone suffixes (9901/9902/9905/9906/9907), so a default-scenario run does not
/// accidentally inject a deterministic failure. `--clean-scenario` also bypasses magic triggers.
fn safe_account_base(run_id: &str, concurrency: usize) -> u64 {
    let span = concurrency as u64;
    let max_base = 10_000_000u64.saturating_sub(span);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&run_id, &mut hasher);
    let mut base = std::hash::Hasher::finish(&hasher) % (max_base + 1);
    let mut attempts = 0u64;
    while (0..span).any(|offset| is_magic_phone_suffix(base + offset)) {
        base += 1;
        if base > max_base {
            base = 1;
        }
        attempts += 1;
        if attempts > 20_000_000 {
            break;
        }
    }
    base
}

fn build_schema_url(base_url: &str, schema: &str, app_name: &str) -> Result<String, String> {
    let mut url = url::Url::parse(base_url).map_err(|error| error.to_string())?;
    url.query_pairs_mut()
        .append_pair("options", &format!("-c search_path={schema}"))
        .append_pair("application_name", app_name);
    Ok(url.to_string())
}

#[derive(Debug, Default, Clone)]
struct ProcessSample {
    utime_ticks: Option<u64>,
    stime_ticks: Option<u64>,
    rss_kb: Option<u64>,
    vm_hwm_kb: Option<u64>,
    at: Option<Instant>,
}

fn read_process_sample(pid: u32) -> ProcessSample {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok();
    let mut sample = ProcessSample {
        at: Some(Instant::now()),
        ..ProcessSample::default()
    };
    if let Some(stat) = stat {
        if let Some(close) = stat.rfind(')') {
            let rest = &stat[close + 2..];
            let fields: Vec<&str> = rest.split_whitespace().collect();
            if fields.len() > 12 {
                sample.utime_ticks = fields[11].parse::<u64>().ok();
                sample.stime_ticks = fields[12].parse::<u64>().ok();
            }
        }
    }
    if let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                sample.rss_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|value| value.parse::<u64>().ok());
            } else if let Some(rest) = line.strip_prefix("VmHWM:") {
                sample.vm_hwm_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|value| value.parse::<u64>().ok());
            }
        }
    }
    sample
}

fn cpu_percent(before: &ProcessSample, after: &ProcessSample) -> Option<f64> {
    let (Some(a), Some(b)) = (before.at, after.at) else {
        return None;
    };
    let wall = b.duration_since(a).as_secs_f64();
    if wall <= 0.0 {
        return None;
    }
    let before_ticks = before.utime_ticks? + before.stime_ticks.unwrap_or(0);
    let after_ticks = after.utime_ticks? + after.stime_ticks.unwrap_or(0);
    let delta = after_ticks.saturating_sub(before_ticks) as f64;
    Some((delta / 100.0 / wall) * 100.0)
}

struct SamplerShared {
    stop: AtomicBool,
    peak_rss_kb: AtomicU64,
    peak_db_connections: AtomicU64,
    peak_cpu_centi_percent: AtomicU64,
    samples: Mutex<Vec<Value>>,
}

fn start_sampler(
    pid: Option<u32>,
    meta_url: String,
    schema: Option<String>,
    app_name: String,
) -> Arc<SamplerShared> {
    let shared = Arc::new(SamplerShared {
        stop: AtomicBool::new(false),
        peak_rss_kb: AtomicU64::new(0),
        peak_db_connections: AtomicU64::new(0),
        peak_cpu_centi_percent: AtomicU64::new(0),
        samples: Mutex::new(Vec::new()),
    });
    let task_shared = shared.clone();
    tokio::spawn(async move {
        let mut meta_conn = Meta::connect(&meta_url, schema.as_deref(), "fr-load-sampler")
            .await
            .ok();
        let mut previous = pid.map(read_process_sample);
        let mut previous_at = Instant::now();
        while !task_shared.stop.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if task_shared.stop.load(Ordering::Relaxed) {
                break;
            }
            let now = Instant::now();
            let mut entry = serde_json::Map::new();
            entry.insert(
                "t".to_owned(),
                json!(now.duration_since(previous_at).as_secs_f64()),
            );
            previous_at = now;
            if let Some(pid) = pid {
                let sample = read_process_sample(pid);
                if let Some(rss) = sample.rss_kb {
                    task_shared.peak_rss_kb.fetch_max(rss, Ordering::Relaxed);
                    entry.insert("rss_kb".to_owned(), json!(rss));
                }
                if let Some(prev) = &previous {
                    if let Some(value) = cpu_percent(prev, &sample) {
                        let centi = (value * 100.0).round().max(0.0) as u64;
                        task_shared
                            .peak_cpu_centi_percent
                            .fetch_max(centi, Ordering::Relaxed);
                        entry.insert("cpu_percent".to_owned(), json!(value));
                    }
                }
                previous = Some(sample);
            }
            if let Some(conn) = meta_conn.as_mut() {
                let query =
                    "SELECT count(*)::int8 FROM pg_stat_activity WHERE application_name = $1";
                if let Ok(row) = sqlx::query(sqlx::AssertSqlSafe(query))
                    .bind(&app_name)
                    .fetch_one(&mut conn.connection)
                    .await
                {
                    let count: i64 = row.try_get(0).unwrap_or(0);
                    task_shared
                        .peak_db_connections
                        .fetch_max(count.max(0) as u64, Ordering::Relaxed);
                    entry.insert("db_connections".to_owned(), json!(count));
                }
            }
            if let Ok(mut guard) = task_shared.samples.lock() {
                guard.push(Value::Object(entry));
            }
        }
    });
    shared
}

async fn finish_sampler(shared: Arc<SamplerShared>) -> Value {
    shared.stop.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(350)).await;
    let samples = shared
        .samples
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    json!({
        "peak_rss_kb": shared.peak_rss_kb.load(Ordering::Relaxed),
        "peak_db_connections": shared.peak_db_connections.load(Ordering::Relaxed),
        "peak_cpu_percent": shared.peak_cpu_centi_percent.load(Ordering::Relaxed) as f64 / 100.0,
        "samples": samples,
    })
}

struct Histogram {
    micros: Vec<u64>,
}

impl Histogram {
    fn new() -> Self {
        Self { micros: Vec::new() }
    }

    fn record(&mut self, duration: Duration) {
        let micros = duration.as_micros();
        self.micros.push(u64::try_from(micros).unwrap_or(u64::MAX));
    }

    fn percentile_ms(&self, p: f64) -> Option<f64> {
        if self.micros.is_empty() {
            return None;
        }
        let mut sorted = self.micros.clone();
        sorted.sort_unstable();
        let rank = ((p / 100.0) * (sorted.len() - 1) as f64).round() as usize;
        Some(sorted[rank.min(sorted.len() - 1)] as f64 / 1000.0)
    }

    fn summary(&self) -> Value {
        let mut sorted = self.micros.clone();
        sorted.sort_unstable();
        json!({
            "count": sorted.len(),
            "min_ms": sorted.first().copied().unwrap_or(0) as f64 / 1000.0,
            "p50_ms": self.percentile_ms(50.0).unwrap_or(0.0),
            "p95_ms": self.percentile_ms(95.0).unwrap_or(0.0),
            "p99_ms": self.percentile_ms(99.0).unwrap_or(0.0),
            "max_ms": sorted.last().copied().unwrap_or(0) as f64 / 1000.0,
        })
    }
}

struct Stats {
    requests: AtomicU64,
    successes: AtomicU64,
    errors: AtomicU64,
    journeys: AtomicU64,
    error_samples: Mutex<Vec<String>>,
    latencies: Mutex<Histogram>,
    verify_latencies: Mutex<Histogram>,
    confirm_latencies: Mutex<Histogram>,
}

impl Stats {
    fn new() -> Self {
        Self {
            requests: AtomicU64::new(0),
            successes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            journeys: AtomicU64::new(0),
            error_samples: Mutex::new(Vec::new()),
            latencies: Mutex::new(Histogram::new()),
            verify_latencies: Mutex::new(Histogram::new()),
            confirm_latencies: Mutex::new(Histogram::new()),
        }
    }

    fn record_error(&self, message: String) {
        self.errors.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut samples) = self.error_samples.lock() {
            if samples.len() < 25 {
                samples.push(message);
            }
        }
    }

    fn record_request(&self, phase: &str, elapsed: Duration, ok: bool) {
        self.requests.fetch_add(1, Ordering::Relaxed);
        if ok {
            self.successes.fetch_add(1, Ordering::Relaxed);
        }
        if let Ok(mut latency) = self.latencies.lock() {
            latency.record(elapsed);
        }
        if let Ok(mut histogram) = if phase == "verify" {
            self.verify_latencies.lock()
        } else {
            self.confirm_latencies.lock()
        } {
            histogram.record(elapsed);
        }
    }
}

async fn issue_json(
    client: &reqwest::Client,
    url: &str,
    body: &Value,
) -> Result<(u16, Value), String> {
    let response = client
        .post(url)
        .json(body)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let bytes = response.bytes().await.map_err(|error| error.to_string())?;
    let value = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    Ok((status, value))
}

async fn run_phase(
    args: &Args,
    url: &str,
    measure: bool,
    seconds: u64,
    stats: &Arc<Stats>,
    run_id: &str,
    counter: &Arc<AtomicU64>,
) -> Duration {
    if seconds == 0 {
        return Duration::ZERO;
    }
    let client = reqwest::Client::builder()
        .pool_max_idle_per_host(args.concurrency.saturating_mul(2).max(8))
        .timeout(Duration::from_secs(15))
        .build()
        .expect("build HTTP client");
    let stop = Arc::new(AtomicBool::new(false));
    let started = Arc::new(tokio::sync::Notify::new());
    let mut handles = Vec::with_capacity(args.concurrency);
    let gateway = args.gateway.clone();
    let phone_prefix = args.phone_prefix.clone();
    let amount = args.amount.clone();
    let verify_url = format!("{url}/providers/{gateway}/v1/verify");
    let confirm_url = format!("{url}/providers/{gateway}/v1/confirm");
    // Provider contracts for OTP_PULL rails validate customer_mobile as `09[0-9]{8}`. Give each
    // worker a unique valid number in the 098xxxxxxx range (away from seeded 091… personas) and
    // away from the chaos magic suffixes.
    let base = safe_account_base(run_id, args.concurrency);
    for worker in 0..args.concurrency {
        let client = client.clone();
        let stop = stop.clone();
        let started = started.clone();
        let stats = stats.clone();
        let counter = counter.clone();
        let verify_url = verify_url.clone();
        let confirm_url = confirm_url.clone();
        let amount = amount.clone();
        let run_id = run_id.to_owned();
        let phone_prefix = phone_prefix.clone();
        let identifier = format!("{phone_prefix}{:07}", base + worker as u64);
        handles.push(tokio::spawn(async move {
            started.notified().await;
            while !stop.load(Ordering::Relaxed) {
                let reference =
                    format!("LOAD-{run_id}-{}", counter.fetch_add(1, Ordering::Relaxed));
                let verify_body = json!({
                    "reference": reference,
                    "amount": amount,
                    "phone": identifier,
                    "currency": "LYD",
                });
                let verify_started = Instant::now();
                let verify = issue_json(&client, &verify_url, &verify_body).await;
                let verify_elapsed = verify_started.elapsed();
                match verify {
                    Ok((status, body)) => {
                        let ok = status == 200
                            && body
                                .get("status")
                                .and_then(Value::as_str)
                                .is_some_and(|value| value == "AWAITING_CUSTOMER");
                        if measure {
                            stats.record_request("verify", verify_elapsed, ok);
                        }
                        if !ok {
                            stats.record_error(format!(
                                "verify {reference}: status={status} body={body}"
                            ));
                            continue;
                        }
                        let otp = body
                            .get("otp")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let confirm_body = json!({"reference": reference, "otp": otp});
                        let confirm_started = Instant::now();
                        let confirm = issue_json(&client, &confirm_url, &confirm_body).await;
                        let confirm_elapsed = confirm_started.elapsed();
                        match confirm {
                            Ok((status, body)) => {
                                let ok = status == 200
                                    && body
                                        .get("status")
                                        .and_then(Value::as_str)
                                        .is_some_and(|value| value == "PAID");
                                if measure {
                                    stats.record_request("confirm", confirm_elapsed, ok);
                                }
                                if ok {
                                    stats.journeys.fetch_add(1, Ordering::Relaxed);
                                } else {
                                    stats.record_error(format!(
                                        "confirm {reference}: status={status} body={body}"
                                    ));
                                }
                            }
                            Err(error) => {
                                if measure {
                                    stats.record_request("confirm", confirm_elapsed, false);
                                }
                                stats.record_error(format!("confirm {reference}: {error}"));
                            }
                        }
                    }
                    Err(error) => {
                        if measure {
                            stats.record_request("verify", verify_elapsed, false);
                        }
                        stats.record_error(format!("verify {reference}: {error}"));
                    }
                }
            }
        }));
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    let phase_started = Instant::now();
    started.notify_waiters();
    tokio::time::sleep(Duration::from_secs(seconds)).await;
    stop.store(true, Ordering::Relaxed);
    for handle in handles {
        let _ = handle.await;
    }
    phase_started.elapsed()
}

async fn prepare_accounts(
    meta: &mut Meta,
    args: &Args,
    account_base: &u64,
    run_id: &str,
) -> Result<(), String> {
    let initial = Decimal::from_str_exact(&args.initial_balance)
        .map_err(|error| format!("invalid --initial-balance: {error}"))?;
    if initial <= Decimal::ZERO {
        return Err("--initial-balance must be positive".to_owned());
    }
    let now = chrono::Utc::now();
    let today = now.format("%Y-%m-%d").to_string();
    let timestamp = now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let conn = &mut meta.connection;
    for worker in 0..args.concurrency {
        let identifier = format!("{}{:07}", args.phone_prefix, account_base + worker as u64);
        let id = format!("load-{run_id}-{worker:04}");
        sqlx::query(
            "INSERT INTO fake_accounts (
                id, rail_code, gateway_code, execution_plane, merchant_id, instrument_type,
                identifier, holder_name, secret_pin, expiry, currency, available_balance_lyd,
                reserved_balance_lyd, daily_limit_lyd, daily_spent_lyd, daily_spent_date,
                status, static_otp, preset_fault, notes, created_at, updated_at
             ) VALUES ($1,$2,$3,'SANDBOX',NULL,'MOBILE_WALLET',$4,$5,'1234','12/28','LYD',$6,
               0,$6,0,$7,'ACTIVE',NULL,NULL,'Prepared for load/soak harness',$8,$8)
             ON CONFLICT DO NOTHING",
        )
        .bind(&id)
        .bind(&args.gateway)
        .bind(&args.gateway)
        .bind(&identifier)
        .bind(format!("Load Account {identifier}"))
        .bind(initial)
        .bind(&today)
        .bind(&timestamp)
        .execute(&mut *conn)
        .await
        .map_err(|error| format!("prepare account {identifier}: {error}"))?;
        sqlx::query(
            "UPDATE fake_accounts
                SET available_balance_lyd = $1, reserved_balance_lyd = 0, daily_limit_lyd = $1,
                    daily_spent_lyd = 0, daily_spent_date = $2, status = 'ACTIVE',
                    updated_at = $3
              WHERE rail_code = $4 AND execution_plane = 'SANDBOX' AND identifier = $5
                AND merchant_id IS NULL",
        )
        .bind(initial)
        .bind(&today)
        .bind(&timestamp)
        .bind(&args.gateway)
        .bind(&identifier)
        .execute(&mut *conn)
        .await
        .map_err(|error| format!("fund prepared account {identifier}: {error}"))?;
    }
    Ok(())
}

async fn wait_ready(url: &str) -> Result<(), String> {
    let client = reqwest::Client::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut last = String::new();
    while Instant::now() < deadline {
        match client.get(format!("{url}/ready")).send().await {
            Ok(response) => {
                let status = response.status().as_u16();
                let body = response.text().await.unwrap_or_default();
                if status == 200 {
                    return Ok(());
                }
                last = format!("status={status} body={body}");
            }
            Err(error) => last = error.to_string(),
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    Err(format!("Fake Rails never became ready: {last}"))
}

async fn query_connection_count(meta: &mut Meta, app_name: &str) -> Result<i64, String> {
    let row =
        sqlx::query("SELECT count(*)::int8 FROM pg_stat_activity WHERE application_name = $1")
            .bind(app_name)
            .fetch_one(&mut meta.connection)
            .await
            .map_err(|error| error.to_string())?;
    row.try_get(0).map_err(|error| error.to_string())
}

async fn scalar_i64(conn: &mut PgConnection, sql: &str, bind: &str) -> Result<i64, String> {
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(bind)
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| format!("scalar query failed ({sql}): {error}"))?;
    row.try_get(0).map_err(|error| error.to_string())
}

struct InvariantSpec<'a> {
    run_id: &'a str,
    gateway: &'a str,
    phone_prefix: &'a str,
    expected_journeys: u64,
    errors: u64,
    initial_balance: &'a str,
    account_base: u64,
    concurrency: usize,
}

async fn check_invariants(meta: &mut Meta, spec: &InvariantSpec<'_>) -> Result<Value, String> {
    let InvariantSpec {
        run_id,
        gateway,
        phone_prefix,
        expected_journeys,
        errors,
        initial_balance,
        account_base,
        concurrency,
    } = *spec;
    let conn = &mut meta.connection;
    let reference_pattern = format!("LOAD-{run_id}-%");
    let first_account = format!("{phone_prefix}{:07}", account_base);
    let last_account = format!("{phone_prefix}{:07}", account_base + concurrency as u64 - 1);

    let tx_row = sqlx::query(
        "SELECT count(*)::int8 AS total,
                count(*) FILTER (WHERE status = 'PAID')::int8 AS paid
         FROM fake_transactions WHERE our_reference LIKE $1",
    )
    .bind(&reference_pattern)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| format!("tx invariant query: {error}"))?;
    let tx_total: i64 = tx_row.try_get("total").unwrap_or(0);
    let tx_paid: i64 = tx_row.try_get("paid").unwrap_or(0);

    let duplicate_captures = scalar_i64(
        conn,
        "SELECT count(*)::int8 FROM (
            SELECT transaction_id FROM fake_clearing_entries
            WHERE our_reference LIKE $1 AND entry_type = 'CAPTURE'
            GROUP BY transaction_id HAVING count(*) > 1
         ) duplicates",
        &reference_pattern,
    )
    .await?;
    let paid_without_capture = scalar_i64(
        conn,
        "SELECT count(*)::int8 FROM fake_transactions t
         WHERE t.our_reference LIKE $1 AND t.status = 'PAID'
           AND NOT EXISTS (
             SELECT 1 FROM fake_clearing_entries e
             WHERE e.transaction_id = t.id AND e.entry_type = 'CAPTURE'
           )",
        &reference_pattern,
    )
    .await?;
    let captures = scalar_i64(
        conn,
        "SELECT count(*)::int8 FROM fake_clearing_entries
         WHERE our_reference LIKE $1 AND entry_type = 'CAPTURE'",
        &reference_pattern,
    )
    .await?;
    let held_holds = scalar_i64(
        conn,
        "SELECT count(*)::int8 FROM fake_account_holds h
         JOIN fake_transactions t ON t.id = h.transaction_id
         WHERE t.our_reference LIKE $1 AND h.state = 'HELD'",
        &reference_pattern,
    )
    .await?;

    let account_row = sqlx::query(
        "SELECT
            count(*)::int8 AS accounts,
            COALESCE(SUM(CASE WHEN a.available_balance_lyd < 0 OR a.reserved_balance_lyd < 0 THEN 1 ELSE 0 END), 0)::int8 AS negative,
            COALESCE(SUM(CASE WHEN a.reserved_balance_lyd <> COALESCE(h.held, 0) THEN 1 ELSE 0 END), 0)::int8 AS reserved_mismatch,
            COALESCE(SUM(CASE WHEN a.available_balance_lyd + a.reserved_balance_lyd + COALESCE(c.captured, 0) <> $2::numeric THEN 1 ELSE 0 END), 0)::int8 AS balance_mismatch
         FROM fake_accounts a
         LEFT JOIN (
            SELECT account_id, SUM(amount_lyd) AS held
            FROM fake_account_holds WHERE state = 'HELD' GROUP BY account_id
         ) h ON h.account_id = a.id
         LEFT JOIN (
            SELECT account_id, SUM(amount_lyd) AS captured
            FROM fake_clearing_entries WHERE entry_type = 'CAPTURE' GROUP BY account_id
         ) c ON c.account_id = a.id
         WHERE a.identifier >= $1 AND a.identifier <= $3",
    )
    .bind(&first_account)
    .bind(Decimal::from_str_exact(initial_balance).map_err(|error| error.to_string())?)
    .bind(&last_account)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| format!("account invariant query: {error}"))?;
    let accounts: i64 = account_row.try_get("accounts").unwrap_or(0);
    let negative_accounts: i64 = account_row.try_get("negative").unwrap_or(0);
    let reserved_mismatch: i64 = account_row.try_get("reserved_mismatch").unwrap_or(0);
    let balance_mismatch: i64 = account_row.try_get("balance_mismatch").unwrap_or(0);

    let pool_row = sqlx::query(
        "SELECT
            count(*)::int8 AS pools,
            COALESCE(SUM(CASE WHEN p.pending_settlement_lyd <> COALESCE(e.net, 0) THEN 1 ELSE 0 END), 0)::int8 AS pending_mismatch,
            COALESCE(SUM(CASE WHEN p.accumulated_gateway_fee_lyd <> COALESCE(e.fees, 0) THEN 1 ELSE 0 END), 0)::int8 AS fee_mismatch,
            COALESCE(SUM(CASE WHEN p.tx_count <> COALESCE(e.captures, 0) THEN 1 ELSE 0 END), 0)::int8 AS count_mismatch
         FROM fake_merchant_clearing_pools p
         LEFT JOIN (
            SELECT gateway_code, rail_code, execution_plane, currency,
                   SUM(CASE WHEN entry_type = 'CAPTURE' THEN amount_lyd WHEN entry_type = 'REFUND' THEN -amount_lyd ELSE 0 END) AS net,
                   SUM(CASE WHEN entry_type = 'CAPTURE' THEN gateway_fee_lyd ELSE 0 END) AS fees,
                   count(*) FILTER (WHERE entry_type = 'CAPTURE')::int8 AS captures
            FROM fake_clearing_entries GROUP BY gateway_code, rail_code, execution_plane, currency
         ) e ON e.gateway_code = p.gateway_code AND e.rail_code = p.rail_code
            AND e.execution_plane = p.execution_plane AND e.currency = p.currency
         WHERE p.execution_plane = 'SANDBOX' AND p.gateway_code = $1",
    )
    .bind(gateway)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| format!("clearing pool invariant query: {error}"))?;
    let pools: i64 = pool_row.try_get("pools").unwrap_or(0);
    let pool_pending_mismatch: i64 = pool_row.try_get("pending_mismatch").unwrap_or(0);
    let pool_fee_mismatch: i64 = pool_row.try_get("fee_mismatch").unwrap_or(0);
    let pool_count_mismatch: i64 = pool_row.try_get("count_mismatch").unwrap_or(0);

    let journeys_match = if errors == 0 {
        tx_paid as u64 == expected_journeys
            && captures as u64 == expected_journeys
            && tx_total as u64 == expected_journeys
            && held_holds == 0
    } else {
        tx_paid as u64 == captures as u64
    };
    let passed = duplicate_captures == 0
        && paid_without_capture == 0
        && negative_accounts == 0
        && reserved_mismatch == 0
        && balance_mismatch == 0
        && pool_pending_mismatch == 0
        && pool_fee_mismatch == 0
        && pool_count_mismatch == 0
        && journeys_match;
    Ok(json!({
        "passed": passed,
        "checks": {
            "transactions_total": tx_total,
            "transactions_paid": tx_paid,
            "expected_journeys": expected_journeys,
            "captures": captures,
            "duplicate_captures": duplicate_captures,
            "paid_without_capture": paid_without_capture,
            "accounts": accounts,
            "negative_accounts": negative_accounts,
            "reserved_mismatch": reserved_mismatch,
            "balance_mismatch": balance_mismatch,
            "pools": pools,
            "pool_pending_mismatch": pool_pending_mismatch,
            "pool_fee_mismatch": pool_fee_mismatch,
            "pool_count_mismatch": pool_count_mismatch,
            "held_holds": held_holds,
            "journeys_match": journeys_match,
        }
    }))
}

#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args = Args::parse();
    if args.concurrency == 0 || args.concurrency > 1024 {
        eprintln!("--concurrency must be 1..=1024");
        std::process::exit(2);
    }
    if args.phone_prefix.len() != 3 || !args.phone_prefix.chars().all(|ch| ch.is_ascii_digit()) {
        eprintln!("--phone-prefix must be exactly 3 ASCII digits (for example 098 or 091)");
        std::process::exit(2);
    }
    let run_id = args.run_id.clone().unwrap_or_else(|| {
        format!(
            "{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis())
                .unwrap_or_default()
        )
    });
    let run_id: String = run_id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
        .collect();
    if run_id.is_empty() {
        return Err("run id is empty".into());
    }

    let base_database_url = args.database_url.clone().unwrap_or_default();
    let mut schema_guard: Option<SchemaGuard> = None;
    let mut spawned_child: Option<ChildGuard> = None;
    let mut spawned_pid = args.pid;
    let app_name = format!("fr-load-{run_id}");
    let target_url;

    if args.spawn {
        if base_database_url.is_empty() {
            return Err("--spawn requires --database-url".into());
        }
        let schema = format!(
            "fr_load_{}",
            uuid::Uuid::new_v4().simple().to_string()[..16].to_owned()
        );
        let admin_meta = Meta::connect(&base_database_url, None, "fr-load-admin").await?;
        let mut admin = admin_meta.connection;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE SCHEMA \"{schema}\"")))
            .execute(&mut admin)
            .await?;
        drop(admin);
        schema_guard = Some(SchemaGuard {
            schema: schema.clone(),
            base_url: base_database_url.clone(),
            keep: args.keep,
            cleaned: false,
        });
        let schema_url = build_schema_url(&base_database_url, &schema, &app_name)?;
        let port = args.port.unwrap_or(free_port()?);
        let binary = match &args.binary {
            Some(path) => path.clone(),
            None => sibling_binary()?,
        };
        let mut command = Command::new(&binary);
        command
            .env("FAKE_RAILS_ENABLED", "true")
            .env("FAKE_RAILS_STORE", "postgres")
            .env("FAKE_RAILS_DATABASE_URL", &schema_url)
            .env("FAKE_RAILS_EXECUTION_PLANE", "SANDBOX")
            .env("FAKE_RAILS_HOST", "127.0.0.1")
            .env("PORT", port.to_string())
            .env("FAKE_RAILS_PORT", port.to_string())
            .env("FAKE_RAILS_ADMIN_USER", "operator.kq7")
            .env("FAKE_RAILS_ADMIN_PASSWORD", DEFAULT_ADMIN_PASSWORD)
            .env("FAKE_RAILS_JWT_SECRET", DEFAULT_JWT_SECRET)
            .env("FAKE_RAILS_SEEDER_TOKEN", DEFAULT_SEEDER_SECRET)
            .env("FAKE_RAILS_TIMEZONE", "UTC")
            .env("FAKE_RAILS_CONTROL_TOKEN", DEFAULT_CONTROL_TOKEN)
            .env("FAKE_RAILS_LOG_LEVEL", "warn")
            .env("RUST_LOG", "warn")
            .env_remove("DOTENV_PATH")
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        if args.skip_step_events {
            command.env("FAKE_RAILS_SKIP_STEP_EVENTS", "true");
        }
        if let Some(workers) = args.workers {
            command.env("FAKE_RAILS_WORKERS", workers.to_string());
        }
        let child = command.spawn()?;
        spawned_pid = Some(child.id());
        spawned_child = Some(ChildGuard {
            child: Some(child),
            keep: args.keep,
        });
        target_url = format!("http://127.0.0.1:{port}");
    } else {
        let mut url = args
            .url
            .clone()
            .ok_or("pass --url <base> or --spawn --database-url <url>")?;
        if url.ends_with('/') {
            url.pop();
        }
        target_url = url;
    }

    println!(
        "fake-rails-load run={run_id} target={target_url} concurrency={} duration={}s warmup={}s gateway={}",
        args.concurrency, args.duration_secs, args.warmup_secs, args.gateway
    );

    let schema = schema_guard.as_ref().map(|guard| guard.schema.clone());
    let mut meta = if base_database_url.is_empty() {
        None
    } else {
        Some(Meta::connect(&base_database_url, schema.as_deref(), "fr-load-meta").await?)
    };
    wait_ready(&target_url).await?;
    if args.clean_scenario || args.bypass_magic {
        let patch = if args.clean_scenario {
            json!({
                "enabled": true,
                "overallFailureChancePercent": 0.0,
                "latencyMs": {"min": 0.0, "max": 0.0},
                "bypassMagicTriggers": true
            })
        } else {
            json!({"bypassMagicTriggers": true})
        };
        let client = reqwest::Client::new();
        let scenario_url = format!("{target_url}/control/v1/scenarios/{}", args.gateway);
        let response = client
            .put(&scenario_url)
            .header("x-fake-rails-control-token", DEFAULT_CONTROL_TOKEN)
            .header("content-type", "application/json")
            .json(&patch)
            .send()
            .await
            .map_err(|error| format!("scenario patch request failed: {error}"))?;
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        if status != 200 {
            return Err(format!("scenario patch failed: status={status} body={body}").into());
        }
    }

    let account_base = safe_account_base(&run_id, args.concurrency);
    if args.prepare_accounts {
        let meta = meta
            .as_mut()
            .ok_or("--prepare-accounts requires --database-url")?;
        prepare_accounts(meta, &args, &account_base, &run_id).await?;
    }

    let connections_baseline = match meta.as_mut() {
        Some(meta) => query_connection_count(meta, &app_name).await?,
        None => -1,
    };

    // Idle observation window (CPU on one core, RSS, server DB connections).
    let idle_before = spawned_pid.map(|pid| (read_process_sample(pid), Instant::now()));
    tokio::time::sleep(Duration::from_secs(args.idle_secs.max(1))).await;
    let idle_after = spawned_pid.map(|pid| (read_process_sample(pid), Instant::now()));
    let idle_cpu_percent = match (&idle_before, &idle_after) {
        (Some((before, _)), Some((after, _))) => cpu_percent(before, after),
        _ => None,
    };
    let idle_rss_kb = idle_after.as_ref().and_then(|(sample, _)| sample.rss_kb);
    let idle_vm_hwm_kb = idle_after.as_ref().and_then(|(sample, _)| sample.vm_hwm_kb);
    let connections_idle = match meta.as_mut() {
        Some(meta) => query_connection_count(meta, &app_name).await?,
        None => -1,
    };

    let sampler = if base_database_url.is_empty() {
        None
    } else {
        Some(start_sampler(
            spawned_pid,
            base_database_url.clone(),
            schema.clone(),
            app_name.clone(),
        ))
    };

    let counter = Arc::new(AtomicU64::new(1));
    let warmup_stats = Arc::new(Stats::new());
    let _ = run_phase(
        &args,
        &target_url,
        false,
        args.warmup_secs,
        &warmup_stats,
        &run_id,
        &counter,
    )
    .await;
    let warmup_errors = warmup_stats.errors.load(Ordering::Relaxed);
    let warmup_journeys = warmup_stats.journeys.load(Ordering::Relaxed);
    if warmup_errors > 0 {
        let samples = warmup_stats
            .error_samples
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        eprintln!("warmup errors: {}", samples.join(" | "));
    }

    let measure_stats = Arc::new(Stats::new());
    let elapsed = run_phase(
        &args,
        &target_url,
        true,
        args.duration_secs,
        &measure_stats,
        &run_id,
        &counter,
    )
    .await;
    let elapsed_secs = elapsed.as_secs_f64().max(0.000_001);

    let sampler_summary = match sampler {
        Some(shared) => Some(finish_sampler(shared).await),
        None => None,
    };
    let connections_after = match meta.as_mut() {
        Some(meta) => query_connection_count(meta, &app_name).await.unwrap_or(-1),
        None => -1,
    };

    let requests = measure_stats.requests.load(Ordering::Relaxed);
    let successes = measure_stats.successes.load(Ordering::Relaxed);
    let measure_errors = measure_stats.errors.load(Ordering::Relaxed);
    let journeys = measure_stats.journeys.load(Ordering::Relaxed);
    let request_tps = requests as f64 / elapsed_secs;
    let success_tps = successes as f64 / elapsed_secs;
    let journey_tps = journeys as f64 / elapsed_secs;
    let latencies = measure_stats
        .latencies
        .lock()
        .map(|guard| guard.summary())
        .unwrap_or(Value::Null);
    let verify_latencies = measure_stats
        .verify_latencies
        .lock()
        .map(|guard| guard.summary())
        .unwrap_or(Value::Null);
    let confirm_latencies = measure_stats
        .confirm_latencies
        .lock()
        .map(|guard| guard.summary())
        .unwrap_or(Value::Null);
    let error_samples = measure_stats
        .error_samples
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();

    let total_journeys = warmup_journeys + journeys;
    let total_errors = warmup_errors + measure_errors;
    let invariant_result = match meta.as_mut() {
        Some(meta) => Some(
            check_invariants(
                meta,
                &InvariantSpec {
                    run_id: &run_id,
                    gateway: &args.gateway,
                    phone_prefix: &args.phone_prefix,
                    expected_journeys: total_journeys,
                    errors: total_errors,
                    initial_balance: &args.initial_balance,
                    account_base,
                    concurrency: args.concurrency,
                },
            )
            .await?,
        ),
        None => None,
    };
    let invariant_ok = invariant_result
        .as_ref()
        .map(|value| value["passed"].as_bool().unwrap_or(false));

    let summary = json!({
        "run_id": run_id,
        "target_url": target_url,
        "gateway": args.gateway,
        "concurrency": args.concurrency,
        "duration_secs": args.duration_secs,
        "warmup_secs": args.warmup_secs,
        "measured_elapsed_secs": elapsed_secs,
        "requests": requests,
        "successful_requests": successes,
        "errors": measure_errors,
        "journeys": journeys,
        "warmup_journeys": warmup_journeys,
        "warmup_errors": warmup_errors,
        "provider_requests_per_sec": request_tps,
        "successful_provider_requests_per_sec": success_tps,
        "journeys_per_sec": journey_tps,
        "latency_ms": latencies,
        "verify_latency_ms": verify_latencies,
        "confirm_latency_ms": confirm_latencies,
        "error_samples": error_samples,
        "process": {
            "pid": spawned_pid,
            "idle_cpu_percent": idle_cpu_percent,
            "idle_rss_kb": idle_rss_kb,
            "idle_vm_hwm_kb": idle_vm_hwm_kb,
            "load": sampler_summary,
        },
        "database_connections": {
            "baseline_idle": connections_baseline,
            "idle": connections_idle,
            "after_load": connections_after,
        },
        "invariants": invariant_result,
        "invariants_passed": invariant_ok,
        "target_section_18_1": {
            "provider_tps_target": 500.0,
            "p99_ms_target": 250.0,
            "provider_tps_met": request_tps >= 500.0,
            "p99_met": latencies
                .get("p99_ms")
                .and_then(Value::as_f64)
                .is_some_and(|p99| p99 <= 250.0),
        },
    });
    let pretty = serde_json::to_string_pretty(&summary)?;
    println!("{pretty}");
    if let Some(dir) = &args.out_dir {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join("summary.json"), format!("{pretty}\n"))?;
        let samples: Vec<String> = measure_stats
            .latencies
            .lock()
            .map(|guard| {
                guard
                    .micros
                    .iter()
                    .map(|micros| micros.to_string())
                    .collect()
            })
            .unwrap_or_default();
        std::fs::write(dir.join("latencies_us.txt"), samples.join("\n"))?;
    }

    let mut failed = false;
    if invariant_ok == Some(false) {
        eprintln!("INVARIANT CHECK FAILED");
        failed = true;
    }
    if args.fail_on_error && total_errors > 0 {
        eprintln!("request errors observed: {total_errors}");
        failed = true;
    }

    drop(meta);
    if let Some(mut guard) = spawned_child.take() {
        if args.keep {
            guard.keep = true;
            let _ = guard.child.take();
        }
    }
    if let Some(mut guard) = schema_guard.take() {
        if !guard.keep && !base_database_url.is_empty() {
            if let Ok(meta) = Meta::connect(&base_database_url, None, "fr-load-admin").await {
                let mut admin = meta.connection;
                let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                    "DROP SCHEMA IF EXISTS \"{}\" CASCADE",
                    guard.schema.replace('"', "")
                )))
                .execute(&mut admin)
                .await;
            }
        }
        guard.cleaned = true;
    }
    if failed {
        std::process::exit(1);
    }
    Ok(())
}
