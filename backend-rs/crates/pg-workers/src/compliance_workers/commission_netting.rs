//! Daily merchant-direct commission netting (AUTO-21, decision D8).
//!
//! Port of `engine/workers/CommissionNettingWorker.ts` and
//! `engine/ledger/commissionNetting.ts`.
//!
//! A `MERCHANT_DIRECT` payment settles on the merchant's own gateway account, so the platform books
//! its commission as a receivable (`Dr COMMISSION_RECEIVABLE / Cr PLATFORM_INCOME`). Once per local
//! day, at or after `COMMISSION_NETTING_CRON` in `Africa/Tripoli`, the worker collects it from the
//! merchant's ACTIVE wallet of the same currency through the existing NETTING stage
//! (`Dr MERCHANT_WALLET / Cr COMMISSION_RECEIVABLE`):
//!
//! ```text
//! netted = min(receivable, max(0, wallet balance - open cash-outs))
//! ```
//!
//! never below zero, partial when the wallet does not cover it, and the remainder stays on the
//! receivable. The journal entry is keyed `netting:<merchantId>:<runKey>:<receivableAccountId>`
//! with `ref_type = COMMISSION_NETTING`, so a repeated run of the same day (or a cash-out) never
//! nets twice. The wallet is read under its debit advisory lock, and the posting's shard rows are
//! locked in the global `(account, shard)` order before the balance is read, exactly like a
//! cash-out.
//!
//! Receivable still older than `agingDays` after netting (FIFO against the recognitions inside the
//! window) opens one P1 `commission.receivable.aged:<merchantId>[:<currency>]` finance case per
//! merchant and currency. When the remaining receivable is above the merchant's
//! `commissionReceivableCeiling`, the attempt guard's PAUSE decision stops new merchant-direct
//! attempts, the audit row `COMMISSION_RECEIVABLE_OVER_CEILING` is written and (live only) the
//! merchant is told once per day and currency.
//!
//! Dry run is the default (`COMMISSION_NETTING_DRY_RUN=true`): step 1 only audits
//! `COMMISSION_NETTING_PROPOSED`, no posting and no merchant notice. A summary
//! `COMMISSION_NETTING_RUN` audit row closes each run. The worker is a cluster singleton.
//!
//! The crate does not depend on `pg-ledger`; the posting path is a self-contained raw-SQL adapter
//! (entry, routing, fold, gapless sequences and lines) with the same statements (reported as a
//! deviation).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::{Datelike, FixedOffset, NaiveDateTime, Offset, TimeZone, Timelike, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{json, Value};
use sqlx::{AssertSqlSafe, PgConnection, PgPool, Row};
use tokio::sync::Mutex;
use tracing::{error, info, warn};
use uuid::Uuid;

use pg_domain_ledger::{
    assign_sequences, fold_lines, route_line, validate_template, AccountType, Direction,
    JournalTemplate as DomainTemplate, LedgerLineInput, ValidatedLine,
};

use crate::cases::{
    raise_keyed_case, write_system_audit, CaseKind, KeyedCaseInput, MonitorPriority, SystemAudit,
};
use crate::notices::NoticeAddressCipher;
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

pub use super::common::fixed4;
use super::common::sanitize_error_message;
use super::notify::queue_commission_notice;

/// The TypeScript worker name.
pub const WORKER_NAME: &str = "CommissionNettingWorker";

/// `OPEN_CASHOUT_STATES`.
pub const OPEN_CASHOUT_STATES: [&str; 2] = ["PENDING", "PROCESSING"];
/// Default daily run time (`00:30`, after the Tripoli day close).
pub const DEFAULT_DAILY_CRON: &str = "30 0 * * *";
/// Default time zone.
pub const DEFAULT_TIME_ZONE: &str = "Africa/Tripoli";
/// `Africa/Tripoli` is UTC+2 with no daylight saving.
pub const TRIPOLI_OFFSET_SECONDS: i32 = 2 * 60 * 60;
/// Default aging window.
pub const DEFAULT_AGING_DAYS: i64 = 30;
/// Default candidate limit.
pub const DEFAULT_MAX_CANDIDATES: usize = 10_000;
/// Default tick budget.
pub const DEFAULT_TICK_BUDGET_MS: u64 = 20_000;
/// Default aged-case SLA.
pub const DEFAULT_AGING_CASE_SLA_HOURS: i64 = 72;
/// Default batch per tick.
pub const DEFAULT_BATCH_SIZE: i64 = 100;
/// Default poll interval.
pub const DEFAULT_INTERVAL_MS: u64 = 60_000;

/// `NettingTrigger`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NettingTrigger {
    Daily,
    Cashout,
}

impl NettingTrigger {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "DAILY",
            Self::Cashout => "CASHOUT",
        }
    }
}

/// `nettingRefPrefix`.
#[must_use]
pub fn netting_ref_prefix(merchant_id: Uuid) -> String {
    format!("netting:{merchant_id}:")
}

/// `nettingRefId`.
#[must_use]
pub fn netting_ref_id(merchant_id: Uuid, run_key: &str, receivable_account_id: Uuid) -> String {
    format!(
        "{}{run_key}:{receivable_account_id}",
        netting_ref_prefix(merchant_id)
    )
}

/// `commissionAgedCaseKey`: one open case per merchant and currency.
#[must_use]
pub fn commission_aged_case_key(merchant_id: Uuid, currency: Option<&str>) -> String {
    match currency.map(str::trim).filter(|value| !value.is_empty()) {
        Some(currency) => format!("commission.receivable.aged:{merchant_id}:{currency}"),
        None => format!("commission.receivable.aged:{merchant_id}"),
    }
}

/// `computeNettingAmount`: `min(receivable, max(0, wallet - open cash-outs))`, 4 dp, never negative.
#[must_use]
pub fn compute_netting_amount(
    receivable: Decimal,
    wallet_balance: Decimal,
    open_cashouts: Decimal,
) -> Decimal {
    if receivable <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    let available = (wallet_balance - open_cashouts).max(Decimal::ZERO);
    receivable
        .min(available)
        .round_dp_with_strategy(4, RoundingStrategy::ToZero)
}

/// `parseDailyCron`: strictly `M H * * *`; anything else is a configuration error.
pub fn parse_daily_cron(expression: &str) -> Result<i64, String> {
    let parts: Vec<&str> = expression.split_whitespace().collect();
    let valid = parts.len() == 5
        && parts[2..].iter().all(|part| *part == "*")
        && parts[0].chars().all(|character| character.is_ascii_digit())
        && parts[0].len() <= 2
        && parts[1].chars().all(|character| character.is_ascii_digit())
        && parts[1].len() <= 2
        && !parts[0].is_empty()
        && !parts[1].is_empty();
    if !valid {
        return Err(format!(
            "Invalid daily cron '{expression}': expected 'M H * * *' (minute 0-59, hour 0-23)"
        ));
    }
    let minute = parts[0]
        .parse::<i64>()
        .map_err(|_| format!("Invalid daily cron '{expression}': minute is not a number"))?;
    let hour = parts[1]
        .parse::<i64>()
        .map_err(|_| format!("Invalid daily cron '{expression}': hour is not a number"))?;
    if minute > 59 || hour > 23 {
        return Err(format!(
            "Invalid daily cron '{expression}': expected 'M H * * *' (minute 0-59, hour 0-23)"
        ));
    }
    Ok(hour * 60 + minute)
}

/// `zonedDayClock`: the local calendar date and minutes after local midnight.
pub fn zoned_day_clock(now: NaiveDateTime, time_zone: &str) -> Result<(String, i64), String> {
    let offset = match time_zone {
        DEFAULT_TIME_ZONE => FixedOffset::east_opt(TRIPOLI_OFFSET_SECONDS)
            .ok_or_else(|| "invalid Tripoli offset".to_owned())?,
        "UTC" => Utc.fix(),
        other => {
            return Err(format!(
                "unsupported time zone {other}; only {DEFAULT_TIME_ZONE} and UTC are supported"
            ))
        }
    };
    let local = Utc.from_utc_datetime(&now).with_timezone(&offset);
    Ok((
        format!(
            "{:04}-{:02}-{:02}",
            local.year(),
            local.month(),
            local.day()
        ),
        i64::from(local.hour()) * 60 + i64::from(local.minute()),
    ))
}

/// `CommissionNettingWorkerDeps` (configuration half).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommissionNettingConfig {
    pub interval_ms: u64,
    pub batch_size: i64,
    pub dry_run: bool,
    pub daily_cron: String,
    pub time_zone: String,
    pub aging_days: i64,
    pub max_candidates: usize,
    pub tick_budget_ms: u64,
    pub aging_case_sla_hours: i64,
}

impl Default for CommissionNettingConfig {
    fn default() -> Self {
        Self {
            interval_ms: DEFAULT_INTERVAL_MS,
            batch_size: DEFAULT_BATCH_SIZE,
            dry_run: true,
            daily_cron: DEFAULT_DAILY_CRON.to_owned(),
            time_zone: DEFAULT_TIME_ZONE.to_owned(),
            aging_days: DEFAULT_AGING_DAYS,
            max_candidates: DEFAULT_MAX_CANDIDATES,
            tick_budget_ms: DEFAULT_TICK_BUDGET_MS,
            aging_case_sla_hours: DEFAULT_AGING_CASE_SLA_HOURS,
        }
    }
}

/// `NetReceivableStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetReceivableStatus {
    Netted,
    Proposed,
    AlreadyNetted,
    NothingOwed,
    NoWallet,
    WalletNotActive,
    NoAvailableBalance,
}

impl NetReceivableStatus {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Netted => "NETTED",
            Self::Proposed => "PROPOSED",
            Self::AlreadyNetted => "ALREADY_NETTED",
            Self::NothingOwed => "NOTHING_OWED",
            Self::NoWallet => "NO_WALLET",
            Self::WalletNotActive => "WALLET_NOT_ACTIVE",
            Self::NoAvailableBalance => "NO_AVAILABLE_BALANCE",
        }
    }
}

/// `ReceivableBucket`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivableBucket {
    pub merchant_id: Uuid,
    pub receivable_account_id: Uuid,
    pub currency: String,
    pub receivable: Decimal,
    /// Receivable recognised on or after the aging cutoff; anything above it is older (FIFO).
    pub recent_recognised: Decimal,
}

/// `NetReceivableResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetReceivableResult {
    pub status: NetReceivableStatus,
    pub receivable: Decimal,
    pub amount: Decimal,
    pub remainder: Decimal,
    pub journal_entry_id: Option<Uuid>,
}

/// The last completed daily run (observability).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommissionNettingSummary {
    pub date: String,
    pub merchants: u64,
    pub nettings: u64,
    pub netted: Decimal,
    pub proposed: Decimal,
    pub over_ceiling: u64,
    pub aged_cases_opened: u64,
    pub errors: u64,
    pub dry_run: bool,
}

#[derive(Debug, Clone)]
struct WalletRow {
    wallet_id: Uuid,
    gl_account_id: Uuid,
    status: String,
}

#[derive(Debug, Clone)]
struct MerchantWork {
    merchant_id: Uuid,
    buckets: Vec<ReceivableBucket>,
}

#[derive(Debug, Clone, Default)]
struct RunStats {
    merchants: u64,
    netted: Decimal,
    proposed: Decimal,
    nettings: u64,
    over_ceiling: u64,
    aged: u64,
    errors: u64,
}

#[derive(Debug, Clone)]
struct DailyRun {
    date: String,
    run_key: String,
    merchants: Vec<MerchantWork>,
    next: usize,
    stats: RunStats,
}

#[derive(Default)]
struct WorkerState {
    run: Option<DailyRun>,
    last_completed_date: Option<String>,
    last_summary: Option<CommissionNettingSummary>,
}

#[derive(Debug, Default, Clone)]
struct MerchantStats {
    netted: Decimal,
    proposed: Decimal,
    nettings: u64,
    over_ceiling: u64,
    aged: u64,
    errors: u64,
}

struct PostOutcome {
    created: bool,
    entry_id: Option<Uuid>,
}

/// AUTO-21: daily partial commission netting, dry run by default.
pub struct CommissionNettingWorker {
    pool: PgPool,
    config: CommissionNettingConfig,
    notice_cipher: Option<Arc<dyn NoticeAddressCipher>>,
    run_at_minutes: Result<i64, String>,
    state: Mutex<WorkerState>,
}

impl CommissionNettingWorker {
    pub fn new(
        pool: PgPool,
        config: CommissionNettingConfig,
        notice_cipher: Option<Arc<dyn NoticeAddressCipher>>,
    ) -> Self {
        let run_at_minutes = parse_daily_cron(&config.daily_cron);
        Self {
            pool,
            config,
            notice_cipher,
            run_at_minutes,
            state: Mutex::new(WorkerState::default()),
        }
    }

    /// The local date of the last completed run.
    pub async fn last_run_date(&self) -> Option<String> {
        self.state.lock().await.last_completed_date.clone()
    }

    /// The summary of the last completed run.
    pub async fn last_summary(&self) -> Option<CommissionNettingSummary> {
        self.state.lock().await.last_summary.clone()
    }

    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        let run_at_minutes = self
            .run_at_minutes
            .as_ref()
            .map_err(|error| WorkerError::Failed(error.clone()))?;
        if self.config.batch_size < 1 {
            return Err(WorkerError::Failed(
                "CommissionNettingWorker: batchSize must be positive".to_owned(),
            ));
        }
        let started = Instant::now();
        let now = crate::db::now_utc();
        {
            let mut state = self.state.lock().await;
            if state.run.is_none() {
                let (date, minutes) =
                    zoned_day_clock(now, &self.config.time_zone).map_err(WorkerError::Failed)?;
                if minutes < *run_at_minutes
                    || state.last_completed_date.as_deref() == Some(date.as_str())
                {
                    return Ok(0);
                }
                let run = self.start_run(date, now).await?;
                state.run = Some(run);
            }
        }
        let mut processed = 0_u64;
        loop {
            if processed >= u64::try_from(self.config.batch_size).unwrap_or(u64::MAX)
                || started.elapsed() >= Duration::from_millis(self.config.tick_budget_ms.max(1))
            {
                break;
            }
            let item = {
                let mut state = self.state.lock().await;
                let Some(run) = state.run.as_mut() else {
                    break;
                };
                if run.next >= run.merchants.len() {
                    None
                } else {
                    let item = run.merchants[run.next].clone();
                    run.next += 1;
                    Some((run.date.clone(), run.run_key.clone(), item))
                }
            };
            let Some((date, run_key, item)) = item else {
                break;
            };
            processed += 1;
            match self
                .process_merchant(&date, &run_key, item.merchant_id, &item.buckets, now)
                .await
            {
                Ok(stats) => {
                    let mut state = self.state.lock().await;
                    if let Some(run) = state.run.as_mut() {
                        run.stats.merchants += 1;
                        run.stats.netted += stats.netted;
                        run.stats.proposed += stats.proposed;
                        run.stats.nettings += stats.nettings;
                        run.stats.over_ceiling += stats.over_ceiling;
                        run.stats.aged += stats.aged;
                        run.stats.errors += stats.errors;
                    }
                }
                Err(error) => {
                    error!(
                        merchant = %item.merchant_id,
                        error = %sanitize_error_message(&error.to_string()),
                        "CommissionNettingWorker: merchant failed"
                    );
                    let mut state = self.state.lock().await;
                    if let Some(run) = state.run.as_mut() {
                        run.stats.merchants += 1;
                        run.stats.errors += 1;
                    }
                }
            }
        }
        let finished = {
            let mut state = self.state.lock().await;
            let done = state
                .run
                .as_ref()
                .is_some_and(|run| run.next >= run.merchants.len());
            if done {
                let run = state.run.take();
                if let Some(run) = &run {
                    state.last_completed_date = Some(run.date.clone());
                }
                run
            } else {
                None
            }
        };
        if let Some(run) = finished {
            self.finish_run(&run).await?;
        }
        Ok(processed)
    }

    async fn start_run(&self, date: String, now: NaiveDateTime) -> Result<DailyRun, WorkerError> {
        let aging_cutoff = now
            .checked_sub_signed(chrono::Duration::days(self.config.aging_days.max(1)))
            .unwrap_or(now);
        let buckets = self
            .list_receivables(aging_cutoff, self.config.max_candidates.max(1))
            .await?;
        if buckets.len() >= self.config.max_candidates.max(1) {
            warn!(
                limit = self.config.max_candidates,
                "CommissionNettingWorker: candidate limit reached, the rest is netted on the next run"
            );
        }
        let mut by_merchant: BTreeMap<Uuid, Vec<ReceivableBucket>> = BTreeMap::new();
        for bucket in buckets {
            by_merchant
                .entry(bucket.merchant_id)
                .or_default()
                .push(bucket);
        }
        Ok(DailyRun {
            run_key: format!("daily:{date}"),
            date,
            merchants: by_merchant
                .into_iter()
                .map(|(merchant_id, buckets)| MerchantWork {
                    merchant_id,
                    buckets,
                })
                .collect(),
            next: 0,
            stats: RunStats::default(),
        })
    }

    async fn process_merchant(
        &self,
        date: &str,
        run_key: &str,
        merchant_id: Uuid,
        buckets: &[ReceivableBucket],
        now: NaiveDateTime,
    ) -> Result<MerchantStats, WorkerError> {
        let mut stats = MerchantStats::default();
        let mut proposed_by_currency: BTreeMap<String, Decimal> = BTreeMap::new();
        let mut aged_by_currency: BTreeMap<String, Decimal> = BTreeMap::new();
        for bucket in buckets {
            let result = match self.net_one(merchant_id, bucket, run_key, now).await {
                Ok(result) => result,
                Err(error) => {
                    stats.errors += 1;
                    error!(
                        merchant = %merchant_id,
                        receivable_account = %bucket.receivable_account_id,
                        error = %sanitize_error_message(&error.to_string()),
                        "CommissionNettingWorker: netting failed"
                    );
                    NetReceivableResult {
                        status: NetReceivableStatus::NothingOwed,
                        receivable: bucket.receivable,
                        amount: Decimal::ZERO,
                        remainder: bucket.receivable,
                        journal_entry_id: None,
                    }
                }
            };
            match result.status {
                NetReceivableStatus::Netted => {
                    stats.netted += result.amount;
                    stats.nettings += 1;
                }
                NetReceivableStatus::Proposed => {
                    stats.proposed += result.amount;
                    *proposed_by_currency
                        .entry(bucket.currency.clone())
                        .or_insert(Decimal::ZERO) += result.amount;
                }
                _ => {}
            }
            let remaining = if result.status == NetReceivableStatus::AlreadyNetted {
                bucket.receivable
            } else {
                result.remainder
            };
            let bucket_aged = (remaining - bucket.recent_recognised).max(Decimal::ZERO);
            *aged_by_currency
                .entry(bucket.currency.clone())
                .or_insert(Decimal::ZERO) += bucket_aged;
        }
        for (currency, aged) in &aged_by_currency {
            if *aged <= Decimal::ZERO {
                continue;
            }
            let notes = format!(
                "Merchant {merchant_id} owes {} {currency} of merchant-direct commission older than \
                 {} days that the wallet could not cover. Collect it from the merchant or decide a \
                 write-off.",
                fixed4(*aged),
                self.config.aging_days.max(1)
            );
            let subject_key = commission_aged_case_key(merchant_id, Some(currency.as_str()));
            let raised = self
                .raise_case(
                    &subject_key,
                    &notes,
                    self.config.aging_case_sla_hours.max(1),
                    now,
                )
                .await?;
            if raised {
                stats.aged += 1;
            }
        }
        let Some(ceiling) = self.merchant_ceiling(merchant_id).await? else {
            return Ok(stats);
        };
        let Some(ceiling) = ceiling else {
            return Ok(stats);
        };
        let currencies: BTreeSet<String> = buckets
            .iter()
            .map(|bucket| bucket.currency.clone())
            .collect();
        for currency in currencies {
            let proposed = if self.config.dry_run {
                proposed_by_currency
                    .get(&currency)
                    .copied()
                    .unwrap_or(Decimal::ZERO)
            } else {
                Decimal::ZERO
            };
            let receivable = self
                .merchant_receivable(merchant_id, Some(currency.as_str()))
                .await?
                - proposed;
            if receivable <= ceiling {
                continue;
            }
            stats.over_ceiling += 1;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "COMMISSION_RECEIVABLE_OVER_CEILING",
                    "MERCHANT",
                    &merchant_id.to_string(),
                    json!({}),
                    json!({
                        "receivable": fixed4(receivable),
                        "ceiling": fixed4(ceiling),
                        "currency": currency,
                        "runKey": run_key,
                        "decision": "PAUSE",
                        "dryRun": self.config.dry_run,
                    }),
                ),
            )
            .await?;
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
            if !self.config.dry_run {
                let mut conn =
                    self.pool.acquire().await.map_err(|error| {
                        WorkerError::Failed(format!("commission netting: {error}"))
                    })?;
                queue_commission_notice(
                    &mut conn,
                    &format!("{merchant_id}:{date}:{currency}"),
                    &json!({
                        "receivable": fixed4(receivable),
                        "ceiling": fixed4(ceiling),
                        "currency": currency,
                    }),
                    merchant_id,
                    self.notice_cipher.as_deref(),
                )
                .await?;
            }
        }
        Ok(stats)
    }

    async fn net_one(
        &self,
        merchant_id: Uuid,
        bucket: &ReceivableBucket,
        run_key: &str,
        now: NaiveDateTime,
    ) -> Result<NetReceivableResult, WorkerError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        let result = net_receivable_on(
            &mut tx,
            merchant_id,
            bucket,
            run_key,
            self.config.dry_run,
            now,
        )
        .await?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        Ok(result)
    }

    async fn finish_run(&self, run: &DailyRun) -> Result<(), WorkerError> {
        let summary = CommissionNettingSummary {
            date: run.date.clone(),
            merchants: run.stats.merchants,
            nettings: run.stats.nettings,
            netted: run.stats.netted,
            proposed: run.stats.proposed,
            over_ceiling: run.stats.over_ceiling,
            aged_cases_opened: run.stats.aged,
            errors: run.stats.errors,
            dry_run: self.config.dry_run,
        };
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        write_system_audit(
            &mut tx,
            &SystemAudit::new(
                "COMMISSION_NETTING_RUN",
                "LEDGER",
                &run.run_key,
                json!({}),
                json!({
                    "merchants": run.stats.merchants,
                    "nettings": run.stats.nettings,
                    "netted": fixed4(run.stats.netted),
                    "proposed": fixed4(run.stats.proposed),
                    "overCeiling": run.stats.over_ceiling,
                    "agedCasesOpened": run.stats.aged,
                    "errors": run.stats.errors,
                    "dryRun": self.config.dry_run,
                }),
            ),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        info!(
            run_key = %run.run_key,
            merchants = run.stats.merchants,
            errors = run.stats.errors,
            "CommissionNettingWorker: daily run finished"
        );
        let mut state = self.state.lock().await;
        state.last_summary = Some(summary);
        Ok(())
    }

    async fn raise_case(
        &self,
        subject_key: &str,
        notes: &str,
        sla_hours: i64,
        now: NaiveDateTime,
    ) -> Result<bool, WorkerError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        let result = raise_keyed_case(
            &mut tx,
            &KeyedCaseInput {
                kind: CaseKind::Mismatch,
                priority: MonitorPriority::P1,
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
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        Ok(result.created)
    }

    async fn list_receivables(
        &self,
        aging_cutoff: NaiveDateTime,
        limit: usize,
    ) -> Result<Vec<ReceivableBucket>, WorkerError> {
        let sql = format!(
            "WITH movement AS ({}) \
             SELECT merchant_id, account_id, currency, SUM(delta)::text AS receivable, \
                    COALESCE(SUM(delta) FILTER (WHERE ref_type = 'PAYMENT_ATTEMPT' AND delta > 0 \
                      AND created_at >= $1), 0)::text AS recent \
               FROM movement \
              GROUP BY merchant_id, account_id, currency \
             HAVING SUM(delta) > 0 \
              ORDER BY merchant_id, account_id LIMIT $2",
            movement_sql(None)
        );
        let rows = sqlx::query(AssertSqlSafe(sql.as_str()))
            .bind(aging_cutoff)
            .bind(i64::try_from(limit.max(1)).unwrap_or(i64::MAX))
            .fetch_all(&self.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        let mut buckets = Vec::with_capacity(rows.len());
        for row in &rows {
            buckets.push(ReceivableBucket {
                merchant_id: parse_uuid(row.try_get::<String, _>("merchant_id").map_err(
                    |error| WorkerError::Failed(format!("commission netting: {error}")),
                )?)?,
                receivable_account_id: parse_uuid(
                    row.try_get::<String, _>("account_id").map_err(|error| {
                        WorkerError::Failed(format!("commission netting: {error}"))
                    })?,
                )?,
                currency: row
                    .try_get::<String, _>("currency")
                    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?
                    .trim()
                    .to_owned(),
                receivable: decimal_text(row.try_get::<String, _>("receivable").map_err(
                    |error| WorkerError::Failed(format!("commission netting: {error}")),
                )?),
                recent_recognised: decimal_text(row.try_get::<String, _>("recent").map_err(
                    |error| WorkerError::Failed(format!("commission netting: {error}")),
                )?),
            });
        }
        Ok(buckets)
    }

    async fn merchant_receivable(
        &self,
        merchant_id: Uuid,
        currency: Option<&str>,
    ) -> Result<Decimal, WorkerError> {
        let sql = format!(
            "WITH movement AS ({}) \
             SELECT COALESCE(SUM(delta), 0)::text AS receivable FROM movement \
              WHERE ($2::text IS NULL OR trim(currency) = $2::text)",
            movement_sql(Some("$1"))
        );
        let value: String = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
            .bind(merchant_id.to_string())
            .bind(currency)
            .fetch_one(&self.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        Ok(decimal_text(value))
    }

    async fn merchant_ceiling(
        &self,
        merchant_id: Uuid,
    ) -> Result<Option<Option<Decimal>>, WorkerError> {
        let row = sqlx::query(
            "SELECT commission_receivable_ceiling::text AS ceiling FROM merchants WHERE id = $1",
        )
        .bind(merchant_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        let Some(row) = row else {
            return Ok(None);
        };
        let ceiling: Option<String> = row
            .try_get("ceiling")
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        Ok(Some(ceiling.map(decimal_text)))
    }
}

fn movement_sql(merchant_param: Option<&str>) -> String {
    let by_attempt = merchant_param
        .map(|param| format!("AND pa.merchant_id = {param}::uuid"))
        .unwrap_or_default();
    let by_prefix = merchant_param
        .map(|param| format!("AND starts_with(je.ref_id, 'netting:' || {param}::text || ':')"))
        .unwrap_or_else(|| "AND je.ref_id LIKE 'netting:%'".to_owned());
    format!(
        "SELECT pa.merchant_id::text AS merchant_id, jl.gl_account_id::text AS account_id, \
                a.currency::text AS currency, je.created_at, je.ref_type::text AS ref_type, \
                CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END AS delta \
           FROM journal_lines jl \
           INNER JOIN gl_accounts a ON a.id = jl.gl_account_id \
           INNER JOIN journal_entries je ON je.id = jl.entry_id \
           INNER JOIN payment_attempts pa ON je.ref_id = pa.id::text \
          WHERE a.account_type = 'COMMISSION_RECEIVABLE' \
            AND je.ref_type IN ('PAYMENT_ATTEMPT', 'COMMISSION_NETTING') {by_attempt} \
         UNION ALL \
         SELECT pa.merchant_id::text, jl.gl_account_id::text, a.currency::text, je.created_at, \
                je.ref_type::text, \
                CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END \
           FROM journal_lines jl \
           INNER JOIN gl_accounts a ON a.id = jl.gl_account_id \
           INNER JOIN journal_entries je ON je.id = jl.entry_id AND je.ref_type = 'ADJUSTMENT' \
           INNER JOIN adjustments adj ON je.ref_id = adj.id::text \
           INNER JOIN payment_attempts pa ON pa.id = adj.source_attempt_id \
          WHERE a.account_type = 'COMMISSION_RECEIVABLE' {by_attempt} \
         UNION ALL \
         SELECT split_part(je.ref_id, ':', 2), jl.gl_account_id::text, a.currency::text, \
                je.created_at, je.ref_type::text, \
                CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END \
           FROM journal_entries je \
           INNER JOIN journal_lines jl ON jl.entry_id = je.id \
           INNER JOIN gl_accounts a ON a.id = jl.gl_account_id \
          WHERE je.ref_type = 'COMMISSION_NETTING' \
            AND a.account_type = 'COMMISSION_RECEIVABLE' {by_prefix}"
    )
}

async fn net_receivable_on(
    conn: &mut PgConnection,
    merchant_id: Uuid,
    bucket: &ReceivableBucket,
    run_key: &str,
    dry_run: bool,
    now: NaiveDateTime,
) -> Result<NetReceivableResult, WorkerError> {
    let ref_id = netting_ref_id(merchant_id, run_key, bucket.receivable_account_id);
    let none = |status: NetReceivableStatus, receivable: Decimal| NetReceivableResult {
        status,
        receivable,
        amount: Decimal::ZERO,
        remainder: receivable,
        journal_entry_id: None,
    };
    if entry_exists(conn, &ref_id).await? {
        return Ok(none(NetReceivableStatus::AlreadyNetted, Decimal::ZERO));
    }
    let before = receivables_of(conn, merchant_id, bucket.receivable_account_id).await?;
    let receivable_before = before.first().map(|entry| entry.2).unwrap_or(Decimal::ZERO);
    if receivable_before <= Decimal::ZERO {
        return Ok(none(NetReceivableStatus::NothingOwed, receivable_before));
    }
    let Some(wallet) = find_wallet(conn, merchant_id, &bucket.currency).await? else {
        return Ok(none(NetReceivableStatus::NoWallet, receivable_before));
    };
    if wallet.status != "ACTIVE" {
        return Ok(none(
            NetReceivableStatus::WalletNotActive,
            receivable_before,
        ));
    }
    lock_wallet_advisory(conn, wallet.gl_account_id).await?;
    lock_netting_shards(
        conn,
        &ref_id,
        &bucket.currency,
        wallet.gl_account_id,
        bucket.receivable_account_id,
        receivable_before,
    )
    .await?;
    let wallet_balance = wallet_balance(conn, wallet.gl_account_id).await?;
    let after = receivables_of(conn, merchant_id, bucket.receivable_account_id).await?;
    let receivable = after.first().map(|entry| entry.2).unwrap_or(Decimal::ZERO);
    if receivable <= Decimal::ZERO {
        return Ok(none(NetReceivableStatus::NothingOwed, receivable));
    }
    let open = open_cashouts(conn, wallet.wallet_id).await?;
    let amount = compute_netting_amount(receivable, wallet_balance, open);
    let details = json!({
        "trigger": "DAILY",
        "runKey": run_key,
        "currency": bucket.currency,
        "receivableAccountId": bucket.receivable_account_id,
        "walletId": wallet.wallet_id,
        "receivable": fixed4(receivable),
        "walletBalance": fixed4(wallet_balance),
        "openCashouts": fixed4(open),
    });
    if amount <= Decimal::ZERO {
        return Ok(none(NetReceivableStatus::NoAvailableBalance, receivable));
    }
    let remainder = receivable - amount;
    if dry_run {
        write_system_audit(
            conn,
            &SystemAudit::new(
                "COMMISSION_NETTING_PROPOSED",
                "MERCHANT",
                &merchant_id.to_string(),
                json!({}),
                merge_details(
                    &details,
                    json!({
                        "amount": fixed4(amount),
                        "remainder": fixed4(remainder),
                        "dryRun": true,
                    }),
                ),
            ),
        )
        .await?;
        return Ok(NetReceivableResult {
            status: NetReceivableStatus::Proposed,
            receivable,
            amount,
            remainder,
            journal_entry_id: None,
        });
    }
    let posted = post_netting(
        conn,
        &ref_id,
        &bucket.currency,
        wallet.gl_account_id,
        bucket.receivable_account_id,
        amount,
        now,
    )
    .await?;
    if !posted.created {
        return Ok(none(NetReceivableStatus::AlreadyNetted, Decimal::ZERO));
    }
    write_system_audit(
        conn,
        &SystemAudit::new(
            "COMMISSION_NETTED",
            "MERCHANT",
            &merchant_id.to_string(),
            json!({ "receivable": fixed4(receivable) }),
            merge_details(
                &details,
                json!({
                    "amount": fixed4(amount),
                    "remainder": fixed4(remainder),
                    "journalEntryId": posted.entry_id,
                }),
            ),
        ),
    )
    .await?;
    Ok(NetReceivableResult {
        status: NetReceivableStatus::Netted,
        receivable,
        amount,
        remainder,
        journal_entry_id: posted.entry_id,
    })
}

async fn entry_exists(conn: &mut PgConnection, ref_id: &str) -> Result<bool, WorkerError> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM journal_entries
          WHERE ref_type = 'COMMISSION_NETTING'::\"JournalRefType\" AND ref_id = $1 LIMIT 1",
    )
    .bind(ref_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    Ok(id.is_some())
}

async fn receivables_of(
    conn: &mut PgConnection,
    merchant_id: Uuid,
    receivable_account_id: Uuid,
) -> Result<Vec<(Uuid, String, Decimal)>, WorkerError> {
    let sql = format!(
        "WITH movement AS ({}) \
         SELECT account_id, currency, SUM(delta)::text AS receivable FROM movement \
          WHERE ($2::text IS NULL OR account_id = $2::text) \
          GROUP BY account_id, currency ORDER BY account_id",
        movement_sql(Some("$1"))
    );
    let rows = sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(merchant_id.to_string())
        .bind(Some(receivable_account_id.to_string()))
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    let mut buckets = Vec::with_capacity(rows.len());
    for row in &rows {
        buckets.push((
            parse_uuid(
                row.try_get::<String, _>("account_id")
                    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?,
            )?,
            row.try_get::<String, _>("currency")
                .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?
                .trim()
                .to_owned(),
            decimal_text(
                row.try_get::<String, _>("receivable")
                    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?,
            ),
        ));
    }
    Ok(buckets)
}

async fn find_wallet(
    conn: &mut PgConnection,
    merchant_id: Uuid,
    currency: &str,
) -> Result<Option<WalletRow>, WorkerError> {
    let row = sqlx::query(
        "SELECT id, gl_account_id, status::text AS status FROM wallets
          WHERE merchant_id = $1 AND currency = $2 ORDER BY created_at ASC LIMIT 1",
    )
    .bind(merchant_id)
    .bind(currency)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(WalletRow {
        wallet_id: row
            .try_get("id")
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?,
        gl_account_id: row
            .try_get("gl_account_id")
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?,
        status: row
            .try_get("status")
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?,
    }))
}

async fn lock_wallet_advisory(
    conn: &mut PgConnection,
    gl_account_id: Uuid,
) -> Result<(), WorkerError> {
    sqlx::query("SELECT 1 FROM (SELECT pg_advisory_xact_lock(hashtextextended($1, 0))) AS l")
        .bind(format!("wallet-balance:{gl_account_id}"))
        .fetch_optional(&mut *conn)
        .await
        .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    Ok(())
}

async fn wallet_balance(
    conn: &mut PgConnection,
    gl_account_id: Uuid,
) -> Result<Decimal, WorkerError> {
    let total: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(current_balance), 0) FROM gl_account_shards WHERE gl_account_id = $1",
    )
    .bind(gl_account_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    Ok(if total.is_zero() {
        Decimal::ZERO
    } else {
        -total
    })
}

async fn open_cashouts(conn: &mut PgConnection, wallet_id: Uuid) -> Result<Decimal, WorkerError> {
    let value: String = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0)::text FROM cashout_requests
          WHERE wallet_id = $1 AND state IN ('PENDING', 'PROCESSING')",
    )
    .bind(wallet_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    Ok(decimal_text(value))
}

fn netting_template(
    ref_id: &str,
    currency: &str,
    wallet_gl_account_id: Uuid,
    receivable_account_id: Uuid,
    amount: Decimal,
) -> DomainTemplate {
    DomainTemplate {
        ref_type: "COMMISSION_NETTING".to_owned(),
        ref_id: ref_id.to_owned(),
        currency: currency.to_owned(),
        description: Some("Merchant-direct commission netting".to_owned()),
        lines: vec![
            LedgerLineInput {
                gl_account_id: wallet_gl_account_id,
                direction: Direction::Debit,
                amount,
                optional: false,
            },
            LedgerLineInput {
                gl_account_id: receivable_account_id,
                direction: Direction::Credit,
                amount,
                optional: false,
            },
        ],
    }
}

async fn account_widths(
    conn: &mut PgConnection,
    account_ids: &[Uuid],
) -> Result<BTreeMap<Uuid, u32>, WorkerError> {
    let rows = sqlx::query(
        "SELECT id, shard_count::int AS shard_count FROM gl_accounts WHERE id = ANY($1::uuid[])",
    )
    .bind(account_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    let mut widths = BTreeMap::new();
    for row in &rows {
        let id: Uuid = row
            .try_get("id")
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        let width: i32 = row
            .try_get("shard_count")
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        widths.insert(id, u32::try_from(width).unwrap_or(1));
    }
    Ok(widths)
}

fn route_template_lines(
    template: &DomainTemplate,
    widths: &BTreeMap<Uuid, u32>,
) -> Result<Vec<ValidatedLine>, WorkerError> {
    let mut validated = validate_template(template)
        .map_err(|error| WorkerError::Failed(format!("commission netting template: {error}")))?;
    for (index, line) in validated.lines.iter_mut().enumerate() {
        let account_type = if index == 0 {
            AccountType::MerchantWallet
        } else {
            AccountType::CommissionReceivable
        };
        let width = widths.get(&line.gl_account_id).copied().unwrap_or(1);
        line.shard_id = route_line(account_type, width, &template.ref_id, line.direction);
    }
    Ok(validated.lines)
}

async fn lock_netting_shards(
    conn: &mut PgConnection,
    ref_id: &str,
    currency: &str,
    wallet_gl_account_id: Uuid,
    receivable_account_id: Uuid,
    amount: Decimal,
) -> Result<(), WorkerError> {
    let amount = round_money4(amount);
    if amount <= Decimal::ZERO {
        return Ok(());
    }
    let widths = account_widths(conn, &[wallet_gl_account_id, receivable_account_id]).await?;
    let template = netting_template(
        ref_id,
        currency,
        wallet_gl_account_id,
        receivable_account_id,
        amount,
    );
    let lines = route_template_lines(&template, &widths)?;
    let folds = fold_lines(&lines);
    if folds.is_empty() {
        return Ok(());
    }
    let account_ids: Vec<Uuid> = folds.iter().map(|fold| fold.gl_account_id).collect();
    let shard_ids: Vec<i16> = folds
        .iter()
        .map(|fold| i16::try_from(fold.shard_id).unwrap_or(i16::MAX))
        .collect();
    sqlx::query(
        "SELECT 1 FROM gl_account_shards s \
          WHERE (s.gl_account_id, s.shard_id) IN (\
            SELECT t.gl_account_id, t.shard_id FROM unnest($1::uuid[], $2::smallint[]) \
              AS t(gl_account_id, shard_id)) \
          ORDER BY s.gl_account_id, s.shard_id FOR UPDATE",
    )
    .bind(&account_ids)
    .bind(&shard_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    Ok(())
}

async fn post_netting(
    conn: &mut PgConnection,
    ref_id: &str,
    currency: &str,
    wallet_gl_account_id: Uuid,
    receivable_account_id: Uuid,
    amount: Decimal,
    _now: NaiveDateTime,
) -> Result<PostOutcome, WorkerError> {
    let amount = round_money4(amount);
    if amount <= Decimal::ZERO {
        return Ok(PostOutcome {
            created: false,
            entry_id: None,
        });
    }
    let entry_id = Uuid::now_v7();
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO journal_entries (id, updated_at, ref_type, ref_id, description)
         VALUES ($1, now(), 'COMMISSION_NETTING'::\"JournalRefType\", $2,
                 'Merchant-direct commission netting')
         ON CONFLICT (ref_type, ref_id) DO NOTHING RETURNING id",
    )
    .bind(entry_id)
    .bind(ref_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    let Some(entry_id) = inserted else {
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM journal_entries
              WHERE ref_type = 'COMMISSION_NETTING'::\"JournalRefType\" AND ref_id = $1 LIMIT 1",
        )
        .bind(ref_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        return Ok(PostOutcome {
            created: false,
            entry_id: existing,
        });
    };
    let widths = account_widths(conn, &[wallet_gl_account_id, receivable_account_id]).await?;
    let template = netting_template(
        ref_id,
        currency,
        wallet_gl_account_id,
        receivable_account_id,
        amount,
    );
    let lines = route_template_lines(&template, &widths)?;
    let folds = fold_lines(&lines);
    if folds.is_empty() {
        return Err(WorkerError::Failed(
            "commission netting produced no journal line".to_owned(),
        ));
    }
    let account_ids: Vec<Uuid> = folds.iter().map(|fold| fold.gl_account_id).collect();
    let shard_ids: Vec<i16> = folds
        .iter()
        .map(|fold| i16::try_from(fold.shard_id).unwrap_or(i16::MAX))
        .collect();
    let deltas: Vec<Decimal> = folds.iter().map(|fold| round_money4(fold.delta)).collect();
    let counts: Vec<i64> = folds.iter().map(|fold| fold.line_count).collect();
    let high_water_rows = sqlx::query(
        "INSERT INTO gl_account_shards AS s \
            (gl_account_id, shard_id, current_balance, line_seq, updated_at) \
         SELECT t.gl_account_id, t.shard_id, t.delta, t.n, now() \
           FROM unnest($1::uuid[], $2::smallint[], $3::numeric[], $4::bigint[]) \
                AS t(gl_account_id, shard_id, delta, n) \
          ORDER BY t.gl_account_id, t.shard_id \
          ON CONFLICT (gl_account_id, shard_id) DO UPDATE SET \
            current_balance = s.current_balance + EXCLUDED.current_balance, \
            line_seq = s.line_seq + EXCLUDED.line_seq, \
            updated_at = now() \
          RETURNING s.gl_account_id, s.shard_id, s.line_seq",
    )
    .bind(&account_ids)
    .bind(&shard_ids)
    .bind(&deltas)
    .bind(&counts)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    let mut high_water: BTreeMap<(Uuid, i32), i64> = BTreeMap::new();
    for row in &high_water_rows {
        let account: Uuid = row
            .try_get("gl_account_id")
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        let shard: i16 = row
            .try_get("shard_id")
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        let seq: i64 = row
            .try_get("line_seq")
            .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
        high_water.insert((account, i32::from(shard)), seq);
    }
    let mut ordinal_by_key: BTreeMap<(Uuid, i32), usize> = BTreeMap::new();
    let mut line_ids: Vec<Uuid> = Vec::with_capacity(lines.len());
    let mut line_accounts: Vec<Uuid> = Vec::with_capacity(lines.len());
    let mut line_directions: Vec<String> = Vec::with_capacity(lines.len());
    let mut line_amounts: Vec<Decimal> = Vec::with_capacity(lines.len());
    let mut line_shards: Vec<i16> = Vec::with_capacity(lines.len());
    let mut line_sequences: Vec<i64> = Vec::with_capacity(lines.len());
    let count_by_key: BTreeMap<(Uuid, i32), i64> = folds
        .iter()
        .map(|fold| ((fold.gl_account_id, fold.shard_id as i32), fold.line_count))
        .collect();
    for line in &lines {
        let key = (line.gl_account_id, line.shard_id as i32);
        let Some(top) = high_water.get(&key).copied() else {
            return Err(WorkerError::Failed(
                "commission netting sequence was not reserved".to_owned(),
            ));
        };
        let Some(count) = count_by_key.get(&key).copied() else {
            return Err(WorkerError::Failed(
                "commission netting sequence count is missing".to_owned(),
            ));
        };
        let ordinal = {
            let next = ordinal_by_key.entry(key).or_insert(0);
            *next += 1;
            *next
        };
        line_ids.push(Uuid::now_v7());
        line_accounts.push(line.gl_account_id);
        line_directions.push(line.direction.as_str().to_owned());
        line_amounts.push(round_money4(line.amount));
        line_shards.push(i16::try_from(line.shard_id).unwrap_or(i16::MAX));
        line_sequences.push(assign_sequences(top, count, ordinal));
    }
    sqlx::query(
        "INSERT INTO journal_lines \
            (id, updated_at, entry_id, gl_account_id, direction, amount, shard_id, shard_seq) \
         SELECT t.id, now(), $1::uuid, t.account_id, t.direction::\"JournalDirection\", \
                t.amount, t.shard_id, t.shard_seq \
           FROM unnest($2::uuid[], $3::uuid[], $4::text[], $5::numeric[], $6::smallint[], $7::bigint[]) \
                AS t(id, account_id, direction, amount, shard_id, shard_seq)",
    )
    .bind(entry_id)
    .bind(&line_ids)
    .bind(&line_accounts)
    .bind(&line_directions)
    .bind(&line_amounts)
    .bind(&line_shards)
    .bind(&line_sequences)
    .execute(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("commission netting: {error}")))?;
    // Same-transaction read-model projection (`E-DB-13`), exactly as the poster does.
    pg_ledger::apply_entry_to_daily_balances(conn, entry_id)
        .await
        .map_err(|error| WorkerError::Failed(format!("commission netting projection: {error}")))?;
    Ok(PostOutcome {
        created: true,
        entry_id: Some(entry_id),
    })
}

fn merge_details(base: &Value, extra: Value) -> Value {
    let mut object = base.as_object().cloned().unwrap_or_default();
    if let Some(extra) = extra.as_object() {
        for (key, value) in extra {
            object.insert(key.clone(), value.clone());
        }
    }
    Value::Object(object)
}

fn round_money4(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero)
}

fn decimal_text(value: String) -> Decimal {
    value.trim().parse::<Decimal>().unwrap_or(Decimal::ZERO)
}

fn parse_uuid(value: String) -> Result<Uuid, WorkerError> {
    Uuid::parse_str(&value)
        .map_err(|_| WorkerError::Failed("commission netting: malformed account id".to_owned()))
}

#[async_trait]
impl Worker for CommissionNettingWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use std::str::FromStr;

    async fn test_pool() -> Option<PgPool> {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .ok()?;
        let attempt = async {
            PgPool::connect(&url)
                .await
                .map_err(|error| error.to_string())
        };
        match tokio::time::timeout(Duration::from_secs(2), attempt).await {
            Ok(Ok(pool)) => Some(pool),
            _ => {
                eprintln!("skip: PostgreSQL not reachable");
                None
            }
        }
    }

    #[tokio::test]
    async fn receivables_load_when_a_database_is_available() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let worker = CommissionNettingWorker::new(pool, CommissionNettingConfig::default(), None);
        let buckets = worker
            .list_receivables(crate::db::now_utc(), 10)
            .await
            .expect("receivables");
        for bucket in buckets {
            assert!(bucket.receivable > Decimal::ZERO);
        }
    }

    fn dec(value: &str) -> Decimal {
        Decimal::from_str(value).expect("decimal")
    }

    #[test]
    fn the_netting_amount_is_partial_and_never_negative() {
        assert_eq!(
            compute_netting_amount(dec("10"), dec("4"), dec("0")),
            dec("4")
        );
        assert_eq!(
            compute_netting_amount(dec("10"), dec("4"), dec("3")),
            dec("1")
        );
        assert_eq!(
            compute_netting_amount(dec("10"), dec("2"), dec("3")),
            Decimal::ZERO
        );
        assert_eq!(
            compute_netting_amount(dec("0"), dec("10"), dec("0")),
            Decimal::ZERO
        );
        assert_eq!(
            compute_netting_amount(dec("1.23456"), dec("5"), dec("0")),
            dec("1.2345")
        );
        assert_eq!(
            compute_netting_amount(dec("10"), dec("-5"), dec("0")),
            Decimal::ZERO
        );
    }

    #[test]
    fn reference_ids_match_the_typescript_shape() {
        let merchant = Uuid::from_u128(7);
        let account = Uuid::from_u128(9);
        assert_eq!(
            netting_ref_id(merchant, "daily:2026-11-28", account),
            format!("netting:{merchant}:daily:2026-11-28:{account}")
        );
        assert_eq!(netting_ref_prefix(merchant), format!("netting:{merchant}:"));
        assert_eq!(
            commission_aged_case_key(merchant, Some("LYD")),
            format!("commission.receivable.aged:{merchant}:LYD")
        );
    }

    #[test]
    fn the_daily_cron_is_strict() {
        assert_eq!(parse_daily_cron("30 0 * * *").expect("valid"), 30);
        assert_eq!(parse_daily_cron("5 23 * * *").expect("valid"), 23 * 60 + 5);
        for invalid in [
            "",
            "30 0 * *",
            "60 0 * * *",
            "30 24 * * *",
            "30 0 1 * *",
            "x 0 * * *",
            "30 0 * * MON",
        ] {
            assert!(parse_daily_cron(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn the_zoned_day_clock_uses_tripoli_midnight() {
        let utc = NaiveDate::from_ymd_opt(2026, 11, 27)
            .expect("date")
            .and_hms_opt(22, 30, 0)
            .expect("time");
        let (date, minutes) = zoned_day_clock(utc, DEFAULT_TIME_ZONE).expect("clock");
        assert_eq!(date, "2026-11-28");
        assert_eq!(minutes, 30);
        assert!(zoned_day_clock(utc, "Europe/London").is_err());
    }

    #[test]
    fn the_defaults_match_the_typescript_worker() {
        let config = CommissionNettingConfig::default();
        assert_eq!(config.interval_ms, 60_000);
        assert_eq!(config.batch_size, 100);
        assert!(config.dry_run);
        assert_eq!(config.daily_cron, "30 0 * * *");
        assert_eq!(config.time_zone, "Africa/Tripoli");
        assert_eq!(config.aging_days, 30);
        assert_eq!(config.max_candidates, 10_000);
        assert_eq!(config.tick_budget_ms, 20_000);
        assert_eq!(config.aging_case_sla_hours, 72);
    }

    #[test]
    fn the_movement_sql_has_the_three_branches() {
        let sql = movement_sql(Some("$1"));
        assert!(sql.contains("PAYMENT_ATTEMPT"));
        assert!(sql.contains("ADJUSTMENT"));
        assert!(sql.contains("COMMISSION_NETTING"));
        assert!(sql.contains("starts_with"));
        assert!(sql.contains("merchant_id = $1::uuid"));
    }

    #[test]
    fn a_netting_template_is_balanced() {
        let template = netting_template(
            "netting:m:daily:2026-11-28:a",
            "LYD",
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            dec("1.5000"),
        );
        let widths = BTreeMap::from([(Uuid::from_u128(1), 1_u32), (Uuid::from_u128(2), 16_u32)]);
        let lines = route_template_lines(&template, &widths).expect("routed");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].shard_id, 0);
        assert!(lines[1].shard_id < 16);
        let folds = fold_lines(&lines);
        assert_eq!(folds.len(), 2);
        let sum: Decimal = folds.iter().map(|fold| fold.delta).sum();
        assert_eq!(sum, Decimal::ZERO);
    }
}
