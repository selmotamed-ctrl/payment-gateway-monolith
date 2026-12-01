//! Ledger invariant and shard-scaling workers.
//!
//! | Worker | TypeScript source |
//! | :--- | :--- |
//! | [`LedgerInvariantWorker`] | `core-back/engine/workers/LedgerInvariantWorker.ts` + `engine/ledger/InvariantVerifier.ts` |
//! | [`LedgerShardScalerWorker`] | `core-back/engine/workers/LedgerShardScalerWorker.ts` + `engine/ledger/ShardScaler.ts` + `engine/ledger/shardScaling.ts` |
//!
//! ## Invariant
//!
//! The design requires the double-entry invariant to be proven continuously, not only on demand from the
//! admin panel. Every tick reads the platform equation from the **shard projection** in O(shards)
//! (`pg_ledger::system_equation`, the port of the `InvariantVerifier` SQL aggregation) and raises ONE
//! keyed P1 `MISMATCH` case (`ledger.invariant`, 4 h SLA) while it drifts. The case is independent of
//! the per-shard alerts, so a shard failure never suppresses the platform-level one.
//!
//! The TS worker only checks the equation. This port also runs a bounded read-only proof of already
//! checkpointed shards (`pg_ledger::verify_shard`, the `CheckpointService.inspectShard` half): GAP or
//! PARITY raises the same keyed case the checkpoint worker uses (`ledger.shard:<id>:<shard>`), and no
//! ledger row is written. Two additive observability choices: a drifting equation also writes one
//! `LEDGER_INVARIANT_DRIFT` audit row (with the case), and shards whose checkpoint already records
//! GAP/PARITY are excluded from the sweep so one permanently failing shard cannot starve the batch.
//! See `DEVIATIONS.md` DEV-080.
//!
//! ## Scaling
//!
//! Every posting bumps the shard's `line_seq` under the row lock, so lines/second of a shard is the rate
//! at which that row is serialised. The worker samples every shard once per tick, turns the difference to
//! the previous sample into a rate, smooths it with an EWMA and asks the pure policy
//! ([`decide_shard_width`], a line-by-line port of `ShardScaler.ts`) whether to widen the account:
//!
//! - at most one step per cooldown (10 min) and at most `max_step`-fold (x4) per step;
//! - never above `LEDGER_SHARD_MAX_WIDTH` and never above the schema maximum (256);
//! - a balance-guarded account (a wallet) whose bottleneck is shard 0 is never widened, because its
//!   debit-pinned lines cannot be spread.
//!
//! Dry run (`LEDGER_SHARD_SCALER_DRY_RUN`, default **off** since decision AUTO-10) audits
//! `GL_ACCOUNT_SHARDS_SCALE_PROPOSED` once per proposed width; otherwise
//! [`apply_shard_width`] widens the account and creates the shard rows in ONE transaction with the
//! `GL_ACCOUNT_SHARDS_SCALED` audit row. Nothing is ever narrow-remapped: every journal line stores its
//! own shard, so the old shard rows keep their balances, sequences and checkpoints.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pg_domain_ledger::shard::{clamp_shard_width, MAX_SHARD_WIDTH};
use pg_domain_ledger::template::AccountType;
use rust_decimal::Decimal;
use serde_json::json;
use sqlx::{PgConnection, PgPool, Row};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::cases::{
    ledger_shard_subject_key, raise_ledger_case, write_system_audit, SystemAudit,
    LEDGER_INVARIANT_SUBJECT,
};
use crate::db::now_utc;
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// `LedgerInvariantWorker.ts:27` default interval.
pub const DEFAULT_INVARIANT_INTERVAL_MS: u64 = 60_000;
/// Read-only shard proofs one invariant tick may run (bounded so a large ledger never stalls a tick).
pub const DEFAULT_SHARD_VERIFY_BATCH: i64 = 32;
/// `LedgerShardScalerWorker.ts:51` default interval.
pub const DEFAULT_SCALER_INTERVAL_MS: u64 = 30_000;
/// `LEDGER_SHARD_UP_LINES_PER_SEC` default (`lib/env/index.ts`).
pub const DEFAULT_UP_LINES_PER_SEC: f64 = 150.0;
/// `LEDGER_SHARD_MAX_WIDTH` default. The schema maximum stays [`MAX_SHARD_WIDTH`].
pub const DEFAULT_MAX_WIDTH: u32 = 64;
/// `LEDGER_SHARD_COOLDOWN_MS` default: 10 minutes between two scalings of one account.
pub const DEFAULT_COOLDOWN_MS: i64 = 10 * 60 * 1000;
/// Consecutive over-threshold samples required (`DEFAULT_SCALER_CONFIG.consecutive`).
pub const DEFAULT_CONSECUTIVE: u32 = 2;
/// Largest growth factor of one step (`DEFAULT_SCALER_CONFIG.maxStep`).
pub const DEFAULT_MAX_STEP: u32 = 4;
/// EWMA weight of the newest sample (`DEFAULT_SCALER_CONFIG.alpha`).
pub const DEFAULT_ALPHA: f64 = 0.5;

// ------------------------------------------------------------------------------------------------
// LedgerInvariantWorker
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerInvariantConfig {
    pub interval_ms: u64,
    /// Run the bounded read-only per-shard checkpoint proof in addition to the platform equation.
    pub verify_shards: bool,
    pub shard_verify_batch: i64,
}

impl Default for LedgerInvariantConfig {
    fn default() -> Self {
        Self {
            interval_ms: DEFAULT_INVARIANT_INTERVAL_MS,
            verify_shards: true,
            shard_verify_batch: DEFAULT_SHARD_VERIFY_BATCH,
        }
    }
}

/// `LedgerInvariantWorker.ts:49-52` note text (`toFixed(4)` and the hard-coded LYD unit).
#[must_use]
pub fn invariant_drift_notes(drift: Decimal) -> String {
    format!("The system wide double-entry invariant drifted by {drift:.4} LYD")
}

/// The keyed P1 case a drifting platform equation raises.
pub const INVARIANT_CASE_SUBJECT: &str = LEDGER_INVARIANT_SUBJECT;

/// Shards a read-only proof sweep inspects next: least recently verified first.
///
/// Shards whose checkpoint already records GAP/PARITY are excluded: the checkpoint worker owns their
/// alerting and a permanently failing shard would otherwise occupy the whole batch forever.
pub const SHARD_PROOF_BATCH_SQL: &str = "SELECT s.gl_account_id AS id, s.shard_id AS shard_id
   FROM gl_account_shards s
   LEFT JOIN gl_shard_checkpoints c
     ON c.gl_account_id = s.gl_account_id AND c.shard_id = s.shard_id
  WHERE COALESCE(c.status, 'OK') = 'OK'
  ORDER BY c.verified_at ASC NULLS FIRST, s.gl_account_id ASC, s.shard_id ASC
  LIMIT $1::bigint";

#[derive(Debug, Clone, Copy)]
struct ShardKey {
    gl_account_id: Uuid,
    shard_id: i16,
}

/// `LedgerInvariantWorker`: the 60 s platform equation plus a bounded read-only shard proof sweep.
pub struct LedgerInvariantWorker {
    pool: PgPool,
    config: LedgerInvariantConfig,
    /// The drift last reported, so an unchanged drift logs once instead of every tick.
    last_drift: parking_lot::Mutex<Option<String>>,
}

impl LedgerInvariantWorker {
    #[must_use]
    pub fn new(pool: PgPool, config: LedgerInvariantConfig) -> Self {
        Self {
            pool,
            config,
            last_drift: parking_lot::Mutex::new(None),
        }
    }

    /// One tick: the equation, then the bounded shard proof. Returns the rows inspected.
    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        let mut processed = self.verify_equation().await?;
        if self.config.verify_shards {
            processed += self.verify_pending_shards().await?;
        }
        Ok(processed)
    }

    async fn verify_equation(&self) -> Result<u64, WorkerError> {
        let equation = {
            let mut conn = self.pool.acquire().await.map_err(invariant_error)?;
            pg_ledger::system_equation(&mut conn, None)
                .await
                .map_err(|error| WorkerError::Failed(format!("ledger invariant: {error}")))?
        };
        if equation.ok {
            let mut last = self.last_drift.lock();
            if last.is_some() {
                info!("ledger invariant: the system equation is balanced again");
            }
            *last = None;
            return Ok(1);
        }
        let drift = equation.drift;
        let notes = invariant_drift_notes(drift);
        {
            let mut last = self.last_drift.lock();
            if last.as_deref() != Some(notes.as_str()) {
                error!(
                    drift = %format!("{drift:.4}"),
                    left = %format!("{:.4}", equation.left),
                    right = %format!("{:.4}", equation.right),
                    "Ledger invariant drift detected"
                );
                *last = Some(notes.clone());
            }
        }
        let mut tx = self.pool.begin().await.map_err(invariant_error)?;
        raise_ledger_case(&mut tx, INVARIANT_CASE_SUBJECT, &notes, now_utc())
            .await
            .map_err(|error| WorkerError::Failed(format!("ledger invariant case: {error}")))?;
        // Additive to the TS worker (which only opens the case): the audit trail keeps the drift
        // evidence even after the case is resolved (see the module docs).
        let audit = SystemAudit::new(
            "LEDGER_INVARIANT_DRIFT",
            "LEDGER",
            "invariant",
            json!({}),
            json!({
                "drift": format!("{drift:.4}"),
                "left": format!("{:.4}", equation.left),
                "right": format!("{:.4}", equation.right),
            }),
        );
        write_system_audit(&mut tx, &audit).await?;
        tx.commit().await.map_err(invariant_error)?;
        Ok(1)
    }

    async fn verify_pending_shards(&self) -> Result<u64, WorkerError> {
        let batch = self.config.shard_verify_batch.max(1);
        let rows = sqlx::query(SHARD_PROOF_BATCH_SQL)
            .bind(batch)
            .fetch_all(&self.pool)
            .await
            .map_err(invariant_error)?;
        let mut processed = 0_u64;
        // Collect the failures first so the proof connection is released before the case transactions.
        let mut failures: Vec<(String, String)> = Vec::new();
        {
            let mut conn = self.pool.acquire().await.map_err(invariant_error)?;
            for row in rows {
                let key = ShardKey {
                    gl_account_id: row.try_get::<Uuid, _>("id").map_err(invariant_error)?,
                    shard_id: row.try_get::<i16, _>("shard_id").map_err(invariant_error)?,
                };
                let verdict = match pg_ledger::verify_shard(
                    &mut conn,
                    key.gl_account_id,
                    i32::from(key.shard_id),
                )
                .await
                {
                    Ok(verdict) => verdict,
                    // The shard row vanished between the select and the proof (a repair or a
                    // deliberate re-shard): nothing to prove, the next pass re-reads the list.
                    Err(pg_ledger::LedgerError::ShardNotFound { .. }) => continue,
                    Err(error) => {
                        return Err(WorkerError::Failed(format!("ledger shard proof: {error}")))
                    }
                };
                processed += 1;
                if !verdict.status.is_failure() {
                    continue;
                }
                let subject_key =
                    ledger_shard_subject_key(&verdict.gl_account_id.to_string(), verdict.shard_id);
                let notes = format!(
                    "Shard {} of GL account {} failed a read-only checkpoint proof ({}): {} of {} lines found, drift {:.4}. \
                     No checkpoint was moved.",
                    verdict.shard_id,
                    verdict.gl_account_id,
                    verdict.status.as_str(),
                    verdict.lines_found,
                    verdict.line_seq - verdict.previous_seq,
                    verdict.drift
                );
                warn!(
                    gl_account_id = %verdict.gl_account_id,
                    shard_id = verdict.shard_id,
                    kind = verdict.status.as_str(),
                    drift = %format!("{:.4}", verdict.drift),
                    "ledger invariant: shard proof failed"
                );
                failures.push((subject_key, notes));
            }
        }
        for (subject_key, notes) in failures {
            let mut tx = self.pool.begin().await.map_err(invariant_error)?;
            raise_ledger_case(&mut tx, &subject_key, &notes, now_utc())
                .await
                .map_err(|error| WorkerError::Failed(format!("ledger shard case: {error}")))?;
            tx.commit().await.map_err(invariant_error)?;
        }
        Ok(processed)
    }
}

#[async_trait]
impl Worker for LedgerInvariantWorker {
    fn name(&self) -> &'static str {
        "LedgerInvariant"
    }

    fn leader_key(&self) -> &'static str {
        "LedgerInvariantWorker"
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
        Ok(WorkerOutcome::Processed(processed))
    }
}

fn invariant_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("ledger invariant: {error}"))
}

// ------------------------------------------------------------------------------------------------
// Shard scaler: the pure policy (`ShardScaler.ts`)
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ScalerPolicy {
    /// Lines per second per shard above which the account is considered hot.
    pub up_lines_per_sec: f64,
    pub max_width: u32,
    /// Minimum time between two scalings of the same account.
    pub cooldown_ms: i64,
    /// Consecutive over-threshold samples required.
    pub consecutive: u32,
    /// Largest growth factor of one step.
    pub max_step: u32,
    /// EWMA weight of the newest sample (0..1).
    pub alpha: f64,
}

impl Default for ScalerPolicy {
    fn default() -> Self {
        Self {
            up_lines_per_sec: DEFAULT_UP_LINES_PER_SEC,
            max_width: DEFAULT_MAX_WIDTH,
            cooldown_ms: DEFAULT_COOLDOWN_MS,
            consecutive: DEFAULT_CONSECUTIVE,
            max_step: DEFAULT_MAX_STEP,
            alpha: DEFAULT_ALPHA,
        }
    }
}

/// `ScalerState`: the smoothed rates and the consecutive over-threshold count.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScalerState {
    pub hot_rate: f64,
    pub total_rate: f64,
    pub over: u32,
}

/// One measured sample (`ScalerInput`).
#[derive(Debug, Clone, PartialEq)]
pub struct ScalerInput {
    /// `BALANCE_GUARDED_ACCOUNT_TYPES.has(accountType)`: the debit-pinning guard.
    pub balance_guarded: bool,
    pub width: u32,
    pub hot_rate: f64,
    pub total_rate: f64,
    pub shard0_rate: f64,
    pub other_shards_mean_rate: f64,
    pub last_scaled_at_ms: Option<i64>,
    pub now_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalerAction {
    Hold,
    ScaleUp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScalerDecision {
    pub action: ScalerAction,
    pub new_width: u32,
    pub reason: String,
    pub state: ScalerState,
}

/// JavaScript number text for the integer-valued thresholds used in the reason string
/// (`${config.upLinesPerSec}`), so the note matches the TS log line.
#[must_use]
pub fn js_number(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let text = format!("{value}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// `decideShardWidth` (`ShardScaler.ts:74-110`), ported decision for decision.
#[must_use]
pub fn decide_shard_width(
    input: &ScalerInput,
    previous: ScalerState,
    policy: &ScalerPolicy,
) -> ScalerDecision {
    let alpha = policy.alpha.clamp(0.0, 1.0);
    let hot_rate = alpha * input.hot_rate + (1.0 - alpha) * previous.hot_rate;
    let total_rate = alpha * input.total_rate + (1.0 - alpha) * previous.total_rate;
    let over = if hot_rate > policy.up_lines_per_sec {
        previous.over.saturating_add(1)
    } else {
        0
    };
    let state = ScalerState {
        hot_rate,
        total_rate,
        over,
    };
    let hold = |reason: &str| ScalerDecision {
        action: ScalerAction::Hold,
        new_width: input.width,
        reason: reason.to_owned(),
        state,
    };

    let max_width = MAX_SHARD_WIDTH.min(policy.max_width.max(1));
    if over < policy.consecutive.max(1) {
        return hold(if over == 0 {
            "below threshold"
        } else {
            "waiting for a sustained overload"
        });
    }
    if input.width >= max_width {
        return hold("already at the maximum width");
    }
    if input
        .last_scaled_at_ms
        .is_some_and(|last| input.now_ms - last < policy.cooldown_ms)
    {
        return hold("cooling down after the last scaling");
    }
    // A guarded account (a wallet) pins its balance-reducing lines to shard 0. When shard 0 is the
    // bottleneck while the other shards are quiet, more shards cannot help: the load is debit-bound.
    if input.balance_guarded
        && input.width > 1
        && input.shard0_rate > policy.up_lines_per_sec
        && input.shard0_rate > 2.0 * input.other_shards_mean_rate
    {
        return hold(
            "shard 0 is pinned by balance-reducing lines; more shards would not relieve it",
        );
    }

    let target = (total_rate / (policy.up_lines_per_sec / 2.0)).ceil();
    let target = if target.is_finite() && target > 0.0 {
        target.min(f64::from(u32::MAX)) as u32
    } else {
        input.width
    };
    // `Math.min(maxWidth, width * max(2, maxStep), Math.max(width + 1, target))`: the target can only
    // lower the step inside the bound (a wide hot account still grows by the step factor).
    let step_cap = input.width.saturating_mul(policy.max_step.max(2));
    let target_floor = input.width.saturating_add(1).max(target);
    let new_width = clamp_shard_width(step_cap.min(target_floor).min(max_width));
    if new_width <= input.width {
        return hold("no wider width would help");
    }
    ScalerDecision {
        action: ScalerAction::ScaleUp,
        new_width,
        reason: format!(
            "hottest shard {:.0} lines/s over {} for {} samples",
            hot_rate,
            js_number(policy.up_lines_per_sec),
            over
        ),
        state: ScalerState { over: 0, ..state },
    }
}

// ------------------------------------------------------------------------------------------------
// Shard scaler: width application (`shardScaling.ts` + `ensureAccountShards`)
// ------------------------------------------------------------------------------------------------

/// `SELECT shard_count … FOR NO KEY UPDATE`: does not conflict with the `KEY SHARE` lock a journal
/// line insert takes through its foreign key, so postings keep flowing.
pub const LOCK_ACCOUNT_WIDTH_SQL: &str =
    "SELECT shard_count FROM gl_accounts WHERE id = $1::uuid FOR NO KEY UPDATE";

pub const SET_ACCOUNT_WIDTH_SQL: &str = "UPDATE gl_accounts
   SET shard_count = $2::smallint, shard_scaled_at = now(), updated_at = now()
 WHERE id = $1::uuid";

/// `ensureAccountShards` (`ledgerShardWriter.ts:80-96`): create the missing shard rows eagerly.
pub const ENSURE_ACCOUNT_SHARDS_SQL: &str =
    "INSERT INTO gl_account_shards (gl_account_id, shard_id)
   SELECT $1::uuid, g.shard_id FROM generate_series($2::int, $3::int) AS g(shard_id)
   ON CONFLICT (gl_account_id, shard_id) DO NOTHING";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyShardWidthInput {
    pub gl_account_id: Uuid,
    pub new_width: u32,
    /// Optimistic guard: only change the width when it still is this value.
    pub expected_old_width: Option<u32>,
    /// Extra audit fields (`accountType`, `reason`, rates, `automatic`).
    pub audit_extra: serde_json::Value,
    pub audit_action: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyShardWidthResult {
    pub changed: bool,
    pub old_width: u32,
    pub new_width: u32,
}

/// `applyShardWidth` (`shardScaling.ts:32-68`): one transaction for the account row, the missing shard
/// rows and the audit row. Widening creates `[old, new)`; narrowing only changes where NEW lines go.
///
/// The audit row is written through [`write_system_audit`], so `conn` must be the caller's transaction
/// when the width change has to be atomic with it.
pub async fn apply_shard_width(
    conn: &mut PgConnection,
    input: &ApplyShardWidthInput,
) -> Result<ApplyShardWidthResult, WorkerError> {
    let new_width = clamp_shard_width(input.new_width);
    let stored: Option<i16> = sqlx::query_scalar(LOCK_ACCOUNT_WIDTH_SQL)
        .bind(input.gl_account_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(scaler_error)?;
    let old_width = u32::try_from(stored.unwrap_or(0).max(0)).unwrap_or(0);
    if stored.is_none() {
        return Err(WorkerError::Failed(format!(
            "GL account '{}' does not exist",
            input.gl_account_id
        )));
    }
    if input
        .expected_old_width
        .is_some_and(|expected| expected != old_width)
        || old_width == new_width
    {
        return Ok(ApplyShardWidthResult {
            changed: false,
            old_width,
            new_width: old_width,
        });
    }
    sqlx::query(SET_ACCOUNT_WIDTH_SQL)
        .bind(input.gl_account_id)
        .bind(i16::try_from(new_width).unwrap_or(i16::MAX))
        .execute(&mut *conn)
        .await
        .map_err(scaler_error)?;
    if new_width > old_width {
        ensure_account_shards(conn, input.gl_account_id, new_width, old_width).await?;
    }
    let audit = SystemAudit::new(
        &input.audit_action,
        "GL_ACCOUNT",
        &input.gl_account_id.to_string(),
        json!({ "shardCount": old_width }),
        audit_after(new_width, &input.audit_extra),
    );
    write_system_audit(conn, &audit).await?;
    Ok(ApplyShardWidthResult {
        changed: true,
        old_width,
        new_width,
    })
}

fn audit_after(new_width: u32, extra: &serde_json::Value) -> serde_json::Value {
    let mut after = match extra {
        serde_json::Value::Object(map) => serde_json::Value::Object(map.clone()),
        _ => serde_json::json!({}),
    };
    if let Some(map) = after.as_object_mut() {
        map.insert("shardCount".to_owned(), serde_json::Value::from(new_width));
    }
    after
}

/// `ensureAccountShards` for an open connection or transaction.
pub async fn ensure_account_shards(
    conn: &mut PgConnection,
    gl_account_id: Uuid,
    width: u32,
    from: u32,
) -> Result<(), WorkerError> {
    let target = clamp_shard_width(width);
    if target <= from {
        return Ok(());
    }
    sqlx::query(ENSURE_ACCOUNT_SHARDS_SQL)
        .bind(gl_account_id)
        .bind(i32::try_from(from).unwrap_or(i32::MAX))
        .bind(i32::try_from(target.saturating_sub(1)).unwrap_or(i32::MAX))
        .execute(&mut *conn)
        .await
        .map_err(scaler_error)?;
    Ok(())
}

fn scaler_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("ledger shard scaler: {error}"))
}

// ------------------------------------------------------------------------------------------------
// LedgerShardScalerWorker
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct LedgerShardScalerConfig {
    pub interval_ms: u64,
    /// `LEDGER_SHARD_SCALER_DRY_RUN` (default off, decision AUTO-10).
    pub dry_run: bool,
    pub policy: ScalerPolicy,
}

impl Default for LedgerShardScalerConfig {
    fn default() -> Self {
        Self {
            interval_ms: DEFAULT_SCALER_INTERVAL_MS,
            dry_run: false,
            policy: ScalerPolicy::default(),
        }
    }
}

/// `LedgerShardScalerWorker.ts:58-63`: every shard with a sequence, one statement, O(shards).
pub const SHARD_RATES_SQL: &str =
    "SELECT s.gl_account_id::text AS id, g.account_type::text AS account_type,
        g.shard_count AS width, g.shard_scaled_at AS scaled_at, s.shard_id, s.line_seq
   FROM gl_account_shards s
   INNER JOIN gl_accounts g ON g.id = s.gl_account_id
  WHERE s.line_seq > 0";

#[derive(Debug, Clone, sqlx::FromRow)]
struct ShardRateRow {
    id: String,
    account_type: String,
    width: i16,
    scaled_at: Option<DateTime<Utc>>,
    shard_id: i16,
    line_seq: i64,
}

#[derive(Debug, Default)]
struct ScalerWorkerState {
    last_tick_ms: Option<i64>,
    last_seq: BTreeMap<String, i64>,
    states: BTreeMap<String, ScalerState>,
    proposed: BTreeMap<String, u32>,
}

/// Detects hot GL accounts and routes them over more shards.
pub struct LedgerShardScalerWorker {
    pool: PgPool,
    config: LedgerShardScalerConfig,
    state: parking_lot::Mutex<ScalerWorkerState>,
}

impl LedgerShardScalerWorker {
    #[must_use]
    pub fn new(pool: PgPool, config: LedgerShardScalerConfig) -> Self {
        Self {
            pool,
            config,
            state: parking_lot::Mutex::new(ScalerWorkerState::default()),
        }
    }

    /// One measurement + decision pass. Returns the number of accounts inspected.
    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        let rows = sqlx::query_as::<_, ShardRateRow>(SHARD_RATES_SQL)
            .fetch_all(&self.pool)
            .await
            .map_err(scaler_error)?;

        let now_ms = Utc::now().timestamp_millis();
        let (baseline_only, seconds) = {
            let mut state = self.state.lock();
            let previous = state.last_tick_ms;
            state.last_tick_ms = Some(now_ms);
            (
                previous.is_none(),
                previous.map_or(0.0, |at| (now_ms - at) as f64 / 1000.0),
            )
        };

        let mut by_account: BTreeMap<String, Vec<ShardRateRow>> = BTreeMap::new();
        for row in rows {
            by_account.entry(row.id.clone()).or_default().push(row);
        }

        let mut inspected = 0_u64;
        for (account_id, shards) in by_account {
            inspected += 1;
            let Some(head) = shards.first() else {
                continue;
            };
            let width = u32::try_from(head.width.max(1)).unwrap_or(1);
            let guarded =
                AccountType::parse(&head.account_type).is_some_and(AccountType::is_balance_guarded);
            let account_type = head.account_type.clone();
            let scaled_at = head.scaled_at;
            let mut rates: BTreeMap<i32, f64> = BTreeMap::new();
            {
                let mut state = self.state.lock();
                for shard in &shards {
                    let key = format!("{account_id}:{}", shard.shard_id);
                    let before = state.last_seq.insert(key, shard.line_seq);
                    let rate = match before {
                        Some(before) if seconds > 0.0 => (shard.line_seq - before) as f64 / seconds,
                        _ => 0.0,
                    };
                    rates.insert(i32::from(shard.shard_id), rate);
                }
            }
            if baseline_only || seconds <= 0.0 {
                continue; // baseline only
            }
            let shard0_rate = rates.get(&0).copied().unwrap_or(0.0);
            let hot_rate = rates.values().copied().fold(0.0_f64, f64::max).max(0.0);
            let total_rate = rates.values().sum::<f64>();
            let others: Vec<f64> = (1..width)
                .map(|index| rates.get(&(index as i32)).copied().unwrap_or(0.0))
                .collect();
            let others_mean = if others.is_empty() {
                0.0
            } else {
                others.iter().sum::<f64>() / others.len() as f64
            };
            let input = ScalerInput {
                balance_guarded: guarded,
                width,
                hot_rate,
                total_rate,
                shard0_rate,
                other_shards_mean_rate: others_mean,
                last_scaled_at_ms: scaled_at.map(|at| at.timestamp_millis()),
                now_ms,
            };
            let previous_state = self
                .state
                .lock()
                .states
                .get(&account_id)
                .copied()
                .unwrap_or_default();
            let decision = decide_shard_width(&input, previous_state, &self.config.policy);
            self.state
                .lock()
                .states
                .insert(account_id.clone(), decision.state);
            if decision.action != ScalerAction::ScaleUp {
                continue;
            }
            self.scale_up(&account_id, &account_type, width, &decision)
                .await?;
        }
        Ok(inspected)
    }

    async fn scale_up(
        &self,
        account_id: &str,
        account_type: &str,
        width: u32,
        decision: &ScalerDecision,
    ) -> Result<(), WorkerError> {
        let state = decision.state;
        let extra = json!({
            "accountType": account_type,
            "reason": decision.reason,
            "hottestShardLinesPerSec": state.hot_rate.round() as i64,
            "accountLinesPerSec": state.total_rate.round() as i64,
            "automatic": true,
        });
        let gl_account_id = match Uuid::parse_str(account_id) {
            Ok(id) => id,
            Err(error) => {
                warn!(account_id, %error, "ledger shard scaler: not a UUID, skipped");
                return Ok(());
            }
        };
        if self.config.dry_run {
            {
                let mut worker = self.state.lock();
                if worker.proposed.get(account_id).copied() == Some(decision.new_width) {
                    return Ok(());
                }
                worker
                    .proposed
                    .insert(account_id.to_owned(), decision.new_width);
            }
            warn!(
                account_id,
                from = width,
                to = decision.new_width,
                reason = %decision.reason,
                "Ledger shard scaler (dry run): account would be widened"
            );
            let audit = SystemAudit::new(
                "GL_ACCOUNT_SHARDS_SCALE_PROPOSED",
                "GL_ACCOUNT",
                account_id,
                json!({ "shardCount": width }),
                with_dry_run(decision.new_width, &extra),
            );
            crate::cases::write_system_audit_pool(&self.pool, &audit).await?;
            return Ok(());
        }
        let mut tx = self.pool.begin().await.map_err(scaler_error)?;
        let outcome = apply_shard_width(
            &mut tx,
            &ApplyShardWidthInput {
                gl_account_id,
                new_width: decision.new_width,
                expected_old_width: Some(width),
                audit_extra: extra,
                audit_action: "GL_ACCOUNT_SHARDS_SCALED".to_owned(),
            },
        )
        .await?;
        tx.commit().await.map_err(scaler_error)?;
        if outcome.changed {
            warn!(
                account_id,
                from = outcome.old_width,
                to = outcome.new_width,
                reason = %decision.reason,
                "Ledger shard scaler: account widened"
            );
        }
        Ok(())
    }
}

fn with_dry_run(new_width: u32, extra: &serde_json::Value) -> serde_json::Value {
    let mut after = audit_after(new_width, extra);
    if let Some(map) = after.as_object_mut() {
        map.insert("dryRun".to_owned(), serde_json::Value::Bool(true));
    }
    after
}

#[async_trait]
impl Worker for LedgerShardScalerWorker {
    fn name(&self) -> &'static str {
        "LedgerShardScaler"
    }

    fn leader_key(&self) -> &'static str {
        "LedgerShardScalerWorker"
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
        let count = self.tick_once().await?;
        if count == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(count))
        }
    }
}

/// Aggregated daily GL balance delta (`E-DB-13` read-model projection `rm_ledger_daily_balances`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyBalanceDelta {
    pub balance_date: chrono::NaiveDate,
    pub gl_account_id: Uuid,
    pub currency: String,
    pub debit_total: Decimal,
    pub credit_total: Decimal,
    pub net_balance: Decimal,
    pub line_count: i64,
}

/// Aggregate raw journal line postings `(balance_date, gl_account_id, currency, is_debit, amount)`
/// into deterministic daily GL balance projection buckets (`E-DB-13`).
#[must_use]
pub fn aggregate_daily_balance_deltas(
    lines: &[(chrono::NaiveDate, Uuid, String, bool, Decimal)],
) -> Vec<DailyBalanceDelta> {
    let mut grouped: BTreeMap<(chrono::NaiveDate, Uuid, String), (Decimal, Decimal, i64)> =
        BTreeMap::new();
    for (date, account_id, currency, is_debit, amount) in lines {
        let entry = grouped
            .entry((*date, *account_id, currency.clone()))
            .or_insert((Decimal::ZERO, Decimal::ZERO, 0));
        if *is_debit {
            entry.0 += *amount;
        } else {
            entry.1 += *amount;
        }
        entry.2 += 1;
    }
    grouped
        .into_iter()
        .map(
            |((balance_date, gl_account_id, currency), (debit_total, credit_total, line_count))| {
                DailyBalanceDelta {
                    balance_date,
                    gl_account_id,
                    currency,
                    debit_total,
                    credit_total,
                    net_balance: debit_total - credit_total,
                    line_count,
                }
            },
        )
        .collect()
}

/// Apply one journal entry's lines into `rm_ledger_daily_balances` (`E-DB-13`, transactional
/// read-model updater triggered from `ledger.entry_posted`).
pub async fn apply_entry_to_daily_balances(
    conn: &mut PgConnection,
    entry_id: Uuid,
) -> Result<usize, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT je.created_at::date AS balance_date,
                jl.gl_account_id,
                jl.currency,
                jl.direction::text AS direction,
                jl.amount
           FROM journal_lines jl
           JOIN journal_entries je ON je.id = jl.entry_id
          WHERE jl.entry_id = $1::uuid",
    )
    .bind(entry_id)
    .fetch_all(&mut *conn)
    .await?;

    let mut raw = Vec::with_capacity(rows.len());
    for row in rows {
        let date: chrono::NaiveDate = row.get("balance_date");
        let gl_account_id: Uuid = row.get("gl_account_id");
        let currency: String = row.get("currency");
        let direction: String = row.get("direction");
        let amount: Decimal = row.get("amount");
        raw.push((date, gl_account_id, currency, direction == "DEBIT", amount));
    }
    let deltas = aggregate_daily_balance_deltas(&raw);
    for d in &deltas {
        sqlx::query(
            "INSERT INTO rm_ledger_daily_balances
                (balance_date, gl_account_id, currency, debit_total, credit_total, net_balance, line_count)
             VALUES ($1, $2::uuid, $3, $4, $5, $6, $7)
             ON CONFLICT (balance_date, gl_account_id, currency) DO UPDATE
               SET debit_total  = rm_ledger_daily_balances.debit_total  + EXCLUDED.debit_total,
                   credit_total = rm_ledger_daily_balances.credit_total + EXCLUDED.credit_total,
                   net_balance  = rm_ledger_daily_balances.net_balance  + EXCLUDED.net_balance,
                   line_count   = rm_ledger_daily_balances.line_count   + EXCLUDED.line_count,
                   updated_at   = now()",
        )
        .bind(d.balance_date)
        .bind(d.gl_account_id)
        .bind(&d.currency)
        .bind(d.debit_total)
        .bind(d.credit_total)
        .bind(d.net_balance)
        .bind(d.line_count)
        .execute(&mut *conn)
        .await?;
    }
    Ok(deltas.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn policy() -> ScalerPolicy {
        ScalerPolicy::default()
    }

    fn sample(hot: f64, total: f64, width: u32) -> ScalerInput {
        ScalerInput {
            balance_guarded: false,
            width,
            hot_rate: hot,
            total_rate: total,
            shard0_rate: hot,
            other_shards_mean_rate: total / f64::from(width.max(1)),
            last_scaled_at_ms: None,
            now_ms: 1_000_000,
        }
    }

    #[test]
    fn an_idle_account_is_held_below_threshold() {
        let decision =
            decide_shard_width(&sample(10.0, 40.0, 16), ScalerState::default(), &policy());
        assert_eq!(decision.action, ScalerAction::Hold);
        assert_eq!(decision.new_width, 16);
        assert_eq!(decision.reason, "below threshold");
    }

    #[test]
    fn one_over_threshold_sample_only_waits_for_a_sustained_overload() {
        // alpha 0.5: a 400 lines/s sample is 200 after the EWMA, over the 150 threshold once.
        let decision =
            decide_shard_width(&sample(400.0, 800.0, 16), ScalerState::default(), &policy());
        assert_eq!(decision.action, ScalerAction::Hold);
        assert_eq!(decision.reason, "waiting for a sustained overload");
        assert_eq!(decision.state.over, 1);
    }

    #[test]
    fn two_over_threshold_samples_scale_up_by_the_step_factor() {
        let previous = ScalerState {
            hot_rate: 200.0,
            total_rate: 800.0,
            over: 1,
        };
        let decision = decide_shard_width(&sample(200.0, 800.0, 16), previous, &policy());
        assert_eq!(decision.action, ScalerAction::ScaleUp);
        // `min(64, 16 * 4, max(17, ceil(800/75) = 11))` = 17: the target only lowers the step.
        assert_eq!(decision.new_width, 17);
        assert_eq!(decision.state.over, 0);
        assert!(decision
            .reason
            .starts_with("hottest shard 200 lines/s over 150 for 2 samples"));
    }

    #[test]
    fn the_width_cap_and_the_cooldown_are_enforced() {
        let previous = ScalerState {
            hot_rate: 400.0,
            total_rate: 4_000.0,
            over: 5,
        };
        let at_cap = sample(400.0, 4_000.0, 64);
        let decision = decide_shard_width(&at_cap, previous, &policy());
        assert_eq!(decision.action, ScalerAction::Hold);
        assert_eq!(decision.reason, "already at the maximum width");

        let mut cooling = sample(400.0, 4_000.0, 32);
        cooling.last_scaled_at_ms = Some(cooling.now_ms - 1_000);
        let decision = decide_shard_width(&cooling, previous, &policy());
        assert_eq!(decision.action, ScalerAction::Hold);
        assert_eq!(decision.reason, "cooling down after the last scaling");

        let mut ready = sample(400.0, 4_000.0, 32);
        ready.last_scaled_at_ms = Some(ready.now_ms - DEFAULT_COOLDOWN_MS - 1);
        let decision = decide_shard_width(&ready, previous, &policy());
        assert_eq!(decision.action, ScalerAction::ScaleUp);
        // min(64, 32 * 4, max(33, ceil(4000/75) = 54)) = 54.
        assert_eq!(decision.new_width, 54);
    }

    #[test]
    fn a_debit_bound_wallet_is_never_widened() {
        let previous = ScalerState {
            hot_rate: 500.0,
            total_rate: 520.0,
            over: 3,
        };
        let mut wallet = sample(500.0, 520.0, 8);
        wallet.balance_guarded = true;
        wallet.shard0_rate = 500.0;
        wallet.other_shards_mean_rate = 3.0;
        let decision = decide_shard_width(&wallet, previous, &policy());
        assert_eq!(decision.action, ScalerAction::Hold);
        assert!(decision.reason.contains("shard 0 is pinned"));
    }

    #[test]
    fn the_target_width_can_lower_the_step() {
        let previous = ScalerState {
            hot_rate: 1_000.0,
            total_rate: 2_000.0,
            over: 1,
        };
        // target = ceil(2000 / 75) = 27, below width * 4 = 64 -> 27 (`Math.max(width + 1, target)`).
        let decision = decide_shard_width(&sample(1_000.0, 2_000.0, 16), previous, &policy());
        assert_eq!(decision.action, ScalerAction::ScaleUp);
        assert_eq!(decision.new_width, 27);
        // A wide hot account still grows by the step factor: min(64, 8 * 4, max(9, 107)) = 32.
        let previous = ScalerState {
            hot_rate: 1_000.0,
            total_rate: 8_000.0,
            over: 1,
        };
        let decision = decide_shard_width(&sample(1_000.0, 8_000.0, 8), previous, &policy());
        assert_eq!(decision.new_width, 32);
    }

    #[test]
    fn the_ewma_smooths_a_single_spike() {
        let previous = ScalerState::default();
        let decision = decide_shard_width(&sample(10_000.0, 10_000.0, 16), previous, &policy());
        // alpha 0.5: 5000 lines/s, over 1, still waiting.
        assert_eq!(decision.action, ScalerAction::Hold);
        assert!((decision.state.hot_rate - 5_000.0).abs() < f64::EPSILON);
    }

    #[test]
    fn widths_stay_inside_the_schema_bounds() {
        let previous = ScalerState {
            hot_rate: 100_000.0,
            total_rate: 1_000_000.0,
            over: 2,
        };
        let mut wide = policy();
        wide.max_width = 10_000;
        let decision = decide_shard_width(&sample(100_000.0, 1_000_000.0, 200), previous, &wide);
        assert_eq!(decision.new_width, MAX_SHARD_WIDTH);

        let mut zero = policy();
        zero.max_width = 0;
        let decision = decide_shard_width(&sample(1_000.0, 4_000.0, 4), previous, &zero);
        assert_eq!(decision.action, ScalerAction::Hold);
        assert_eq!(decision.reason, "already at the maximum width");
    }

    #[test]
    fn js_numbers_print_like_typescript() {
        assert_eq!(js_number(150.0), "150");
        assert_eq!(js_number(0.0), "0");
        assert_eq!(js_number(150.5), "150.5");
    }

    #[test]
    fn the_invariant_note_uses_four_decimals_and_the_ts_unit() {
        let drift = Decimal::from_str("1.5").expect("decimal");
        assert_eq!(
            invariant_drift_notes(drift),
            "The system wide double-entry invariant drifted by 1.5000 LYD"
        );
        let negative = Decimal::from_str("-0.0001").expect("decimal");
        assert_eq!(
            invariant_drift_notes(negative),
            "The system wide double-entry invariant drifted by -0.0001 LYD"
        );
    }

    #[test]
    fn the_audit_after_document_carries_the_new_width_and_extra() {
        let extra = json!({ "accountType": "TREASURY", "automatic": true });
        let after = audit_after(64, &extra);
        assert_eq!(after["shardCount"], json!(64));
        assert_eq!(after["accountType"], json!("TREASURY"));
        assert_eq!(after["automatic"], json!(true));
        let proposed = with_dry_run(128, &extra);
        assert_eq!(proposed["dryRun"], json!(true));
        assert_eq!(proposed["shardCount"], json!(128));
    }

    #[test]
    fn the_audit_after_document_drops_a_non_object_extra() {
        let after = audit_after(8, &json!("nonsense"));
        assert_eq!(after, json!({ "shardCount": 8 }));
    }

    #[test]
    fn aggregates_daily_balance_deltas_precisely() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).expect("date");
        let acct = Uuid::nil();
        let deltas = aggregate_daily_balance_deltas(&[
            (day, acct, "LYD".to_owned(), true, Decimal::new(10000, 2)),
            (day, acct, "LYD".to_owned(), false, Decimal::new(3000, 2)),
        ]);
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].debit_total, Decimal::new(10000, 2));
        assert_eq!(deltas[0].credit_total, Decimal::new(3000, 2));
        assert_eq!(deltas[0].net_balance, Decimal::new(7000, 2));
        assert_eq!(deltas[0].line_count, 2);
    }
}
