//! Direct `pg_ledger::post_entry` throughput, latency, CPU and invariant benchmark.
//!
//! Creates a scratch pair of GL accounts (`TREASURY` and `MERCHANT_WALLET`) in a unique run
//! namespace, drives concurrent `post_entry` transactions across poster stages, measures
//! postings/s, p50/p95/p99 and process CPU ms/posting (S1 & S2), and verifies ledger
//! invariants D1–D5 (`Σdebit = Σcredit`, gapless `shard_seq`, shard parity) after every stage.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use pg_db::pool::{connect_pool, PoolKind, PoolSpec, PoolTuning};
use pg_domain_ledger::AccountType;
use pg_ledger::{
    post_entry, system_equation, verify_shard, AccountCache, AccountSelector, JournalTemplate,
    LedgerLineTemplate, PostContext, PostOptions,
};
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

const CURRENCY: &str = "LYD";

#[derive(Debug, Clone)]
pub struct LedgerConfig {
    pub database_url: String,
    pub posters: Vec<usize>,
    pub duration: Duration,
    pub shards: i16,
}

#[derive(Debug, Clone, Serialize)]
pub struct InvariantCheck {
    pub equation_ok: bool,
    pub equation_drift: String,
    pub debit_credit_equal: bool,
    pub total_debit: String,
    pub total_credit: String,
    pub shards_checked: usize,
    pub shards_ok: bool,
    pub gapless_seq_ok: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LedgerStageReport {
    pub posters: usize,
    pub duration_s: f64,
    pub postings_ok: u64,
    pub failures: u64,
    pub postings_per_sec: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub cpu_ms_total: f64,
    pub cpu_ms_per_posting: f64,
    pub invariants: InvariantCheck,
}

#[derive(Debug, Clone, Serialize)]
pub struct LedgerReport {
    pub run_id: String,
    pub treasury_account_id: Uuid,
    pub wallet_account_id: Uuid,
    pub shard_count: i16,
    pub stages: Vec<LedgerStageReport>,
}

pub fn parse_posters(raw: &str) -> Result<Vec<usize>> {
    let mut out = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let count: usize = part
            .parse()
            .with_context(|| format!("invalid --posters value {part:?}"))?;
        if count == 0 {
            bail!("--posters values must be >= 1");
        }
        out.push(count);
    }
    if out.is_empty() {
        bail!("--posters list is empty");
    }
    Ok(out)
}

pub async fn run(config: LedgerConfig, json_output: bool) -> Result<LedgerReport> {
    let max_posters = config.posters.iter().copied().max().unwrap_or(1);
    let spec = PoolSpec {
        kind: PoolKind::Main,
        url: strip_pool_query_params(&config.database_url),
        tuning: PoolTuning {
            max_connections: (max_posters + 16).clamp(16, 128) as u32,
            acquire_timeout_ms: 30_000,
            ..PoolTuning::default()
        },
    };
    let pool = connect_pool(&spec)
        .await
        .context("failed to connect to PostgreSQL for ledger benchmark")?;

    let run_id = format!("pg-bench-ledger-{}", Uuid::now_v7());
    let treasury_id = Uuid::now_v7();
    let wallet_id = Uuid::now_v7();
    create_scratch_account(
        &pool,
        treasury_id,
        AccountType::Treasury,
        &format!("{run_id}-treasury"),
        config.shards,
    )
    .await?;
    create_scratch_account(
        &pool,
        wallet_id,
        AccountType::MerchantWallet,
        &format!("{run_id}-wallet"),
        config.shards,
    )
    .await?;

    let cache = Arc::new(AccountCache::new());
    let seq_counter = Arc::new(AtomicU64::new(1));
    let mut stages = Vec::with_capacity(config.posters.len());

    for &posters in &config.posters {
        let stage = run_stage(
            &pool,
            &cache,
            &run_id,
            treasury_id,
            wallet_id,
            posters,
            config.duration,
            &seq_counter,
        )
        .await?;
        let invariants_ok = stage.invariants.equation_ok
            && stage.invariants.debit_credit_equal
            && stage.invariants.shards_ok
            && stage.invariants.gapless_seq_ok;
        stages.push(stage);
        if !invariants_ok {
            break;
        }
    }

    let report = LedgerReport {
        run_id,
        treasury_account_id: treasury_id,
        wallet_account_id: wallet_id,
        shard_count: config.shards,
        stages,
    };

    if json_output {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_report(&report);
    }

    for stage in &report.stages {
        if !(stage.invariants.equation_ok
            && stage.invariants.debit_credit_equal
            && stage.invariants.shards_ok
            && stage.invariants.gapless_seq_ok)
        {
            bail!(
                "ledger invariant check failed after posters={} stage: {:?}",
                stage.posters,
                stage.invariants.detail
            );
        }
    }

    Ok(report)
}

async fn create_scratch_account(
    pool: &PgPool,
    id: Uuid,
    account_type: AccountType,
    owner: &str,
    shard_count: i16,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO gl_accounts (id, updated_at, account_type, owner_id, currency, shard_count) \
         VALUES ($1, now(), $2::\"GlAccountType\", $3, $4, $5)",
    )
    .bind(id)
    .bind(account_type.as_str())
    .bind(owner)
    .bind(CURRENCY)
    .bind(shard_count)
    .execute(pool)
    .await
    .with_context(|| format!("failed to insert scratch GL account {owner}"))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_stage(
    pool: &PgPool,
    cache: &Arc<AccountCache>,
    run_id: &str,
    treasury_id: Uuid,
    wallet_id: Uuid,
    posters: usize,
    duration: Duration,
    seq_counter: &Arc<AtomicU64>,
) -> Result<LedgerStageReport> {
    let stop = Arc::new(AtomicBool::new(false));
    let amount = Decimal::new(100, 2);
    let cpu_before = read_process_cpu_ms();
    let started = Instant::now();

    let mut handles = Vec::with_capacity(posters);
    for _ in 0..posters {
        let pool = pool.clone();
        let cache = Arc::clone(cache);
        let run_id = run_id.to_owned();
        let stop = Arc::clone(&stop);
        let seq_counter = Arc::clone(seq_counter);
        handles.push(tokio::spawn(async move {
            let mut latencies_us: Vec<u64> = Vec::with_capacity(1024);
            let mut failures: u64 = 0;
            let mut first_error: Option<String> = None;
            while !stop.load(Ordering::Relaxed) {
                let seq = seq_counter.fetch_add(1, Ordering::Relaxed);
                let ref_id = format!("{run_id}-{seq}");
                let template =
                    JournalTemplate::new("ADJUSTMENT", &ref_id, "pg-bench ledger", CURRENCY)
                        .with_line(LedgerLineTemplate::debit(
                            amount,
                            AccountSelector::new(AccountType::Treasury)
                                .with_account_id(treasury_id),
                        ))
                        .with_line(LedgerLineTemplate::credit(
                            amount,
                            AccountSelector::new(AccountType::MerchantWallet)
                                .with_account_id(wallet_id),
                        ));
                let options = PostOptions::new(PostContext::new().with_currency(CURRENCY))
                    .with_cache(&cache)
                    .with_required_currency();

                let op_start = Instant::now();
                let res = async {
                    let mut tx = pool.begin().await?;
                    let posted = post_entry(&mut tx, &template, &options).await;
                    match posted {
                        Ok(_) => {
                            tx.commit().await?;
                            Ok::<(), anyhow::Error>(())
                        }
                        Err(err) => {
                            let _ = tx.rollback().await;
                            Err(err.into())
                        }
                    }
                }
                .await;

                match res {
                    Ok(()) => {
                        let us = op_start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
                        latencies_us.push(us);
                    }
                    Err(err) => {
                        failures += 1;
                        if first_error.is_none() {
                            first_error = Some(format!("{err:#}"));
                        }
                    }
                }
            }
            (latencies_us, failures, first_error)
        }));
    }

    tokio::time::sleep(duration).await;
    stop.store(true, Ordering::Relaxed);

    let mut all_latencies_us = Vec::new();
    let mut failures = 0u64;
    let mut first_error: Option<String> = None;
    for handle in handles {
        let (lats, fails, err) = handle.await.context("poster task panicked")?;
        all_latencies_us.extend(lats);
        failures += fails;
        if first_error.is_none() {
            first_error = err;
        }
    }
    if failures > 0 {
        if let Some(reason) = &first_error {
            eprintln!(
                "pg-bench ledger: stage posters={posters} had {failures} failure(s); first error: {reason}"
            );
        }
    }

    let elapsed_s = started.elapsed().as_secs_f64().max(1e-6);
    let cpu_after = read_process_cpu_ms();
    let cpu_ms_total = (cpu_after - cpu_before).max(0.0);
    let postings_ok = all_latencies_us.len() as u64;
    let postings_per_sec = postings_ok as f64 / elapsed_s;
    let cpu_ms_per_posting = if postings_ok > 0 {
        cpu_ms_total / postings_ok as f64
    } else {
        0.0
    };

    all_latencies_us.sort_unstable();
    let p50_ms = percentile_ms(&all_latencies_us, 0.50);
    let p95_ms = percentile_ms(&all_latencies_us, 0.95);
    let p99_ms = percentile_ms(&all_latencies_us, 0.99);

    let invariants = verify_invariants(pool, treasury_id, wallet_id).await?;

    Ok(LedgerStageReport {
        posters,
        duration_s: elapsed_s,
        postings_ok,
        failures,
        postings_per_sec,
        p50_ms,
        p95_ms,
        p99_ms,
        cpu_ms_total,
        cpu_ms_per_posting,
        invariants,
    })
}

async fn verify_invariants(
    pool: &PgPool,
    treasury_id: Uuid,
    wallet_id: Uuid,
) -> Result<InvariantCheck> {
    let mut conn = pool.acquire().await?;
    let ids = [treasury_id, wallet_id];

    let eq = system_equation(&mut conn, Some(&ids))
        .await
        .context("system_equation check failed")?;

    let (total_debit, total_credit): (Decimal, Decimal) = sqlx::query_as(
        "SELECT \
           COALESCE(SUM(CASE WHEN direction = 'DEBIT' THEN amount ELSE 0 END), 0), \
           COALESCE(SUM(CASE WHEN direction = 'CREDIT' THEN amount ELSE 0 END), 0) \
         FROM journal_lines \
         WHERE gl_account_id = ANY($1::uuid[])",
    )
    .bind(&ids[..])
    .fetch_one(&mut *conn)
    .await?;
    let debit_credit_equal = total_debit == total_credit;

    let shard_rows: Vec<(Uuid, i16)> = sqlx::query_as(
        "SELECT gl_account_id, shard_id \
         FROM gl_account_shards \
         WHERE gl_account_id = ANY($1::uuid[]) \
         ORDER BY gl_account_id, shard_id",
    )
    .bind(&ids[..])
    .fetch_all(&mut *conn)
    .await?;

    let mut shards_ok = true;
    let mut gapless_seq_ok = true;
    let mut detail: Option<String> = None;

    if !eq.ok {
        detail = Some(format!("equation drift={}", eq.drift));
    } else if !debit_credit_equal {
        detail = Some(format!(
            "debit/credit mismatch: debit={total_debit} credit={total_credit}"
        ));
    }

    for &(gl_account_id, shard_id) in &shard_rows {
        let verdict = verify_shard(&mut conn, gl_account_id, i32::from(shard_id)).await?;
        if verdict.status.is_failure() || !verdict.drift.is_zero() {
            shards_ok = false;
            detail.get_or_insert_with(|| {
                format!(
                    "shard ({gl_account_id}, {shard_id}) failed: status={} drift={}",
                    verdict.status.as_str(),
                    verdict.drift
                )
            });
        }

        let (cnt, min_seq, max_seq, distinct_cnt): (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(MIN(shard_seq), 0), COALESCE(MAX(shard_seq), 0), \
                    COUNT(DISTINCT shard_seq) \
             FROM journal_lines \
             WHERE gl_account_id = $1 AND shard_id = $2",
        )
        .bind(gl_account_id)
        .bind(shard_id)
        .fetch_one(&mut *conn)
        .await?;
        if cnt > 0 && (min_seq != 1 || max_seq != cnt || distinct_cnt != cnt) {
            gapless_seq_ok = false;
            detail.get_or_insert_with(|| {
                format!(
                    "gapless seq failed for ({gl_account_id}, {shard_id}): \
                     cnt={cnt} min={min_seq} max={max_seq} distinct={distinct_cnt}"
                )
            });
        }
    }

    Ok(InvariantCheck {
        equation_ok: eq.ok,
        equation_drift: eq.drift.to_string(),
        debit_credit_equal,
        total_debit: total_debit.to_string(),
        total_credit: total_credit.to_string(),
        shards_checked: shard_rows.len(),
        shards_ok,
        gapless_seq_ok,
        detail,
    })
}

fn strip_pool_query_params(raw_url: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(raw_url) else {
        return raw_url.to_owned();
    };
    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(key, _)| {
            !matches!(
                key.as_ref(),
                "connection_limit" | "pool_max" | "max_connections" | "pool_connect_timeout_ms"
            )
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        let mut serializer = parsed.query_pairs_mut();
        serializer.clear();
        for (k, v) in &kept {
            serializer.append_pair(k, v);
        }
    }
    parsed.to_string()
}

fn percentile_ms(sorted_us: &[u64], p: f64) -> f64 {
    if sorted_us.is_empty() {
        return 0.0;
    }
    let idx = ((sorted_us.len() - 1) as f64 * p).round() as usize;
    sorted_us[idx.min(sorted_us.len() - 1)] as f64 / 1_000.0
}

fn read_process_cpu_ms() -> f64 {
    if let Ok(entries) = std::fs::read_dir("/proc/self/task") {
        let mut total_ns: u64 = 0;
        let mut any_task = false;
        for entry in entries.flatten() {
            let schedstat_path = entry.path().join("schedstat");
            if let Ok(text) = std::fs::read_to_string(schedstat_path) {
                if let Some(ns) = parse_schedstat_ns(&text) {
                    total_ns = total_ns.saturating_add(ns);
                    any_task = true;
                }
            }
        }
        if any_task {
            return total_ns as f64 / 1_000_000.0;
        }
    }
    if let Ok(text) = std::fs::read_to_string("/proc/self/schedstat") {
        if let Some(ns) = parse_schedstat_ns(&text) {
            return ns as f64 / 1_000_000.0;
        }
    }
    if let Ok(text) = std::fs::read_to_string("/proc/self/stat") {
        if let Some(ticks) = parse_proc_stat_cpu_ticks(&text) {
            return ticks as f64 * 10.0;
        }
    }
    0.0
}

fn parse_schedstat_ns(text: &str) -> Option<u64> {
    text.split_whitespace().next()?.parse::<u64>().ok()
}

fn parse_proc_stat_cpu_ticks(text: &str) -> Option<u64> {
    let (_, after_comm) = text.rsplit_once(") ")?;
    let mut fields = after_comm.split_whitespace();
    let utime: u64 = fields.nth(11)?.parse().ok()?;
    let stime: u64 = fields.next()?.parse().ok()?;
    Some(utime.saturating_add(stime))
}

fn print_report(report: &LedgerReport) {
    println!(
        "pg-bench ledger: run={} shards={} treasury={} wallet={}",
        report.run_id, report.shard_count, report.treasury_account_id, report.wallet_account_id
    );
    println!(
        "{:<8} {:>10} {:>8} {:>8} {:>8} {:>8} {:>10} {:>10}",
        "posters", "post/s", "ok", "fail", "p50ms", "p95ms", "p99ms", "cpu_ms/op"
    );
    for stage in &report.stages {
        let inv = if stage.invariants.equation_ok
            && stage.invariants.debit_credit_equal
            && stage.invariants.shards_ok
            && stage.invariants.gapless_seq_ok
        {
            "OK"
        } else {
            "FAIL"
        };
        println!(
            "{:<8} {:>10.1} {:>8} {:>8} {:>8.2} {:>8.2} {:>10.2} {:>10.3} [D1-D5: {} ({} shards)]",
            stage.posters,
            stage.postings_per_sec,
            stage.postings_ok,
            stage.failures,
            stage.p50_ms,
            stage.p95_ms,
            stage.p99_ms,
            stage.cpu_ms_per_posting,
            inv,
            stage.invariants.shards_checked
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_posters_accepts_comma_list_and_rejects_zero() {
        assert_eq!(
            parse_posters("1,8,16,32,64").expect("posters"),
            vec![1, 8, 16, 32, 64]
        );
        assert!(parse_posters("0,8").is_err());
        assert!(parse_posters("").is_err());
    }

    #[test]
    fn percentile_ms_computes_expected_quantiles() {
        let samples = vec![1_000, 2_000, 3_000, 4_000, 5_000];
        assert!((percentile_ms(&samples, 0.50) - 3.0).abs() < 0.001);
        assert!((percentile_ms(&samples, 0.99) - 5.0).abs() < 0.001);
        assert_eq!(percentile_ms(&[], 0.50), 0.0);
    }

    #[test]
    fn proc_cpu_parsers_extract_expected_values() {
        assert_eq!(parse_schedstat_ns("123456789 999 42\n"), Some(123_456_789));
        let stat = "42 (pg-bench) S 1 42 42 0 -1 4194304 100 0 0 0 15 25 0 0 20 0 1 0 12345";
        assert_eq!(parse_proc_stat_cpu_ticks(stat), Some(40));
    }

    #[test]
    fn strip_pool_query_params_removes_pool_overrides() {
        assert_eq!(
            strip_pool_query_params(
                "postgres://user:pass@localhost:5432/pg?sslmode=disable&connection_limit=10&pool_max=5&max_connections=20&pool_connect_timeout_ms=1000"
            ),
            "postgres://user:pass@localhost:5432/pg?sslmode=disable"
        );
        assert_eq!(
            strip_pool_query_params("postgres://user:pass@localhost:5432/pg?connection_limit=10"),
            "postgres://user:pass@localhost:5432/pg"
        );
    }
}
