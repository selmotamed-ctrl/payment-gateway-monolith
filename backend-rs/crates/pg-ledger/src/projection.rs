//! `rm_ledger_daily_balances` — the daily GL balance read model (`E-DB-13`).
//!
//! Every path that appends `journal_lines` for a new entry must call
//! [`apply_entry_to_daily_balances`] in the SAME transaction as the line insert, so the projection
//! commits or rolls back with the posting. The poster ([`crate::post_entry`]) and the commission
//! netting worker both do. There is deliberately no asynchronous (outbox) projector: an inline
//! update plus an outbox consumer would count every entry twice.
//!
//! Moving existing lines between partitions (`core-rs ledger repair-default-partition`) is not a
//! posting and must NOT re-apply the projection.
//!
//! [`rebuild_daily_balances`] recomputes the projection from `journal_lines` (backfill, or repair
//! after a projection bug) and is exposed as `core-rs ledger rebuild-daily-balances`.
//!
//! Sharding: the projection is keyed by `(balance_date, gl_account_id, currency, shard_id)`, the
//! same routing shard as the journal line. A hot account no longer serialises every posting on one
//! row. The `rm_ledger_daily_balances_summary` view sums the shards back to the original
//! `(date, account, currency)` grain, so report/reconciliation readers keep the old shape; readers
//! that query the base table directly must group by the original grain (or use the summary view).

#![forbid(unsafe_code)]

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;
use smallvec::SmallVec;
use sqlx::PgConnection;
use uuid::Uuid;

const INLINE_DELTAS: usize = 8;

use crate::LedgerError;

/// One `(gl_account_id, shard_id)` daily balance delta folded in Rust.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DailyBalanceDelta {
    pub gl_account_id: Uuid,
    pub shard_id: i16,
    pub debit_total: Decimal,
    pub credit_total: Decimal,
    pub net_balance: Decimal,
    pub line_count: i64,
}

/// Upsert of pre-folded deltas into the projection (zero joins).
const APPLY_DELTAS_SQL: &str = "INSERT INTO rm_ledger_daily_balances
     (balance_date, gl_account_id, currency, shard_id, debit_total, credit_total, net_balance, line_count)
 SELECT $1::date,
        t.gl_account_id,
        $2::char(3),
        t.shard_id,
        t.debit_total,
        t.credit_total,
        t.net_balance,
        t.line_count
   FROM unnest($3::uuid[], $4::smallint[], $5::numeric[], $6::numeric[], $7::numeric[], $8::bigint[])
        AS t(gl_account_id, shard_id, debit_total, credit_total, net_balance, line_count)
  ORDER BY t.gl_account_id, t.shard_id
 ON CONFLICT (balance_date, gl_account_id, currency, shard_id) DO UPDATE
   SET debit_total  = rm_ledger_daily_balances.debit_total  + EXCLUDED.debit_total,
       credit_total = rm_ledger_daily_balances.credit_total + EXCLUDED.credit_total,
       net_balance  = rm_ledger_daily_balances.net_balance  + EXCLUDED.net_balance,
       line_count   = rm_ledger_daily_balances.line_count   + EXCLUDED.line_count,
       updated_at   = now()";

/// Upsert of one entry's lines into the projection, bucketed by the entry's UTC date.
const APPLY_ENTRY_SQL: &str = "INSERT INTO rm_ledger_daily_balances
     (balance_date, gl_account_id, currency, shard_id, debit_total, credit_total, net_balance, line_count)
 SELECT je.created_at::date AS balance_date,
        jl.gl_account_id,
        ga.currency,
        jl.shard_id,
        COALESCE(SUM(CASE WHEN jl.direction::text = 'DEBIT' THEN jl.amount ELSE 0 END), 0),
        COALESCE(SUM(CASE WHEN jl.direction::text = 'CREDIT' THEN jl.amount ELSE 0 END), 0),
        COALESCE(SUM(CASE WHEN jl.direction::text = 'DEBIT' THEN jl.amount ELSE -jl.amount END), 0),
        COUNT(*)::bigint
   FROM journal_lines jl
   JOIN journal_entries je ON je.id = jl.entry_id
   JOIN gl_accounts ga ON ga.id = jl.gl_account_id
  WHERE jl.entry_id = $1::uuid
  GROUP BY je.created_at::date, jl.gl_account_id, ga.currency, jl.shard_id
  ORDER BY jl.gl_account_id, ga.currency, jl.shard_id
 ON CONFLICT (balance_date, gl_account_id, currency, shard_id) DO UPDATE
   SET debit_total  = rm_ledger_daily_balances.debit_total  + EXCLUDED.debit_total,
       credit_total = rm_ledger_daily_balances.credit_total + EXCLUDED.credit_total,
       net_balance  = rm_ledger_daily_balances.net_balance  + EXCLUDED.net_balance,
       line_count   = rm_ledger_daily_balances.line_count   + EXCLUDED.line_count,
       updated_at   = now()";

/// Full recompute of the projection for an inclusive date window (`$1`/`$2` NULL = unbounded).
const REBUILD_INSERT_SQL: &str = "INSERT INTO rm_ledger_daily_balances
     (balance_date, gl_account_id, currency, shard_id, debit_total, credit_total, net_balance, line_count)
 SELECT je.created_at::date,
        jl.gl_account_id,
        ga.currency,
        jl.shard_id,
        COALESCE(SUM(CASE WHEN jl.direction::text = 'DEBIT' THEN jl.amount ELSE 0 END), 0),
        COALESCE(SUM(CASE WHEN jl.direction::text = 'CREDIT' THEN jl.amount ELSE 0 END), 0),
        COALESCE(SUM(CASE WHEN jl.direction::text = 'DEBIT' THEN jl.amount ELSE -jl.amount END), 0),
        COUNT(*)::bigint
   FROM journal_lines jl
   JOIN journal_entries je ON je.id = jl.entry_id
   JOIN gl_accounts ga ON ga.id = jl.gl_account_id
  WHERE ($1::date IS NULL OR je.created_at >= $1::date)
    AND ($2::date IS NULL OR je.created_at < ($2::date + 1))
    AND ($1::date IS NULL OR jl.created_at >= ($1::date - 1))
    AND ($2::date IS NULL OR jl.created_at < ($2::date + 2))
  GROUP BY je.created_at::date, jl.gl_account_id, ga.currency, jl.shard_id";

/// Whether the projection table exists (older schemas, minimal test databases).
async fn projection_exists(conn: &mut PgConnection) -> Result<bool, LedgerError> {
    let reg: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('public.rm_ledger_daily_balances')::text")
            .fetch_optional(&mut *conn)
            .await?
            .flatten();
    Ok(reg.is_some())
}

/// Add one freshly inserted entry's lines to `rm_ledger_daily_balances`.
///
/// Must run in the transaction that inserted the lines, exactly once per entry. Returns the number
/// of projection rows touched (0 when the table does not exist).
pub async fn apply_entry_to_daily_balances(
    conn: &mut PgConnection,
    entry_id: Uuid,
) -> Result<u64, LedgerError> {
    if !projection_exists(conn).await? {
        return Ok(0);
    }
    let done = sqlx::query(APPLY_ENTRY_SQL)
        .bind(entry_id)
        .execute(&mut *conn)
        .await?;
    Ok(done.rows_affected())
}

/// Add one freshly inserted entry's pre-folded deltas to `rm_ledger_daily_balances`.
///
/// Must run in the transaction that inserted the lines, exactly once per entry. Uses a single
/// `unnest` upsert with zero joins after checking table existence via [`projection_exists`] so an
/// absent table never aborts the caller's PostgreSQL transaction (`25P02`). Returns `Ok(0)` if
/// `deltas` is empty or if `rm_ledger_daily_balances` is absent.
pub async fn apply_entry_deltas_to_daily_balances(
    conn: &mut PgConnection,
    balance_date: NaiveDate,
    currency: &str,
    deltas: &[DailyBalanceDelta],
) -> Result<u64, LedgerError> {
    if deltas.is_empty() || !projection_exists(conn).await? {
        return Ok(0);
    }
    apply_entry_deltas_unchecked(conn, balance_date, currency, deltas).await
}

/// Same as [`apply_entry_deltas_to_daily_balances`], caching the `to_regclass` probe on `cache`
/// when provided so steady-state postings do not issue an extra `SELECT to_regclass(...)` round
/// trip on every journal entry.
pub(crate) async fn apply_entry_deltas_with_cache(
    conn: &mut PgConnection,
    balance_date: NaiveDate,
    currency: &str,
    deltas: &[DailyBalanceDelta],
    cache: Option<&crate::accounts::AccountCache>,
) -> Result<u64, LedgerError> {
    if deltas.is_empty() {
        return Ok(0);
    }
    let known_present = cache.is_some_and(crate::accounts::AccountCache::is_projection_present);
    if !known_present {
        if !projection_exists(conn).await? {
            return Ok(0);
        }
        if let Some(cache) = cache {
            cache.mark_projection_present();
        }
    }
    apply_entry_deltas_unchecked(conn, balance_date, currency, deltas).await
}

async fn apply_entry_deltas_unchecked(
    conn: &mut PgConnection,
    balance_date: NaiveDate,
    currency: &str,
    deltas: &[DailyBalanceDelta],
) -> Result<u64, LedgerError> {
    let normalized_currency =
        if currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase()) {
            std::borrow::Cow::Borrowed(currency)
        } else {
            std::borrow::Cow::Owned(currency.trim().to_ascii_uppercase())
        };
    let n = deltas.len();
    let mut account_ids: SmallVec<[Uuid; INLINE_DELTAS]> = SmallVec::with_capacity(n);
    let mut shard_ids: SmallVec<[i16; INLINE_DELTAS]> = SmallVec::with_capacity(n);
    let mut debit_totals: SmallVec<[Decimal; INLINE_DELTAS]> = SmallVec::with_capacity(n);
    let mut credit_totals: SmallVec<[Decimal; INLINE_DELTAS]> = SmallVec::with_capacity(n);
    let mut net_balances: SmallVec<[Decimal; INLINE_DELTAS]> = SmallVec::with_capacity(n);
    let mut line_counts: SmallVec<[i64; INLINE_DELTAS]> = SmallVec::with_capacity(n);
    for d in deltas {
        account_ids.push(d.gl_account_id);
        shard_ids.push(d.shard_id);
        debit_totals.push(d.debit_total);
        credit_totals.push(d.credit_total);
        net_balances.push(d.net_balance);
        line_counts.push(d.line_count);
    }

    let done = sqlx::query(APPLY_DELTAS_SQL)
        .bind(balance_date)
        .bind(normalized_currency.as_ref())
        .bind(account_ids.as_slice())
        .bind(shard_ids.as_slice())
        .bind(debit_totals.as_slice())
        .bind(credit_totals.as_slice())
        .bind(net_balances.as_slice())
        .bind(line_counts.as_slice())
        .execute(&mut *conn)
        .await?;
    Ok(done.rows_affected())
}

/// Result of [`rebuild_daily_balances`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyBalanceRebuild {
    /// Inclusive lower bound, or `None` for the whole history.
    pub from: Option<NaiveDate>,
    /// Inclusive upper bound, or `None` for the whole history.
    pub to: Option<NaiveDate>,
    /// Projection rows removed before the recompute.
    pub deleted: u64,
    /// Projection rows written by the recompute.
    pub inserted: u64,
}

/// Recompute `rm_ledger_daily_balances` from `journal_lines` for `[from, to]` (inclusive; either
/// bound may be open).
///
/// Runs in the caller's transaction. The projection is locked `EXCLUSIVE` first: concurrent
/// postings block on their projection upsert until the rebuild commits and then add their own
/// delta on top, so no line is lost or counted twice. Readers are not blocked.
pub async fn rebuild_daily_balances(
    conn: &mut PgConnection,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<DailyBalanceRebuild, LedgerError> {
    if !projection_exists(conn).await? {
        return Ok(DailyBalanceRebuild {
            from,
            to,
            deleted: 0,
            inserted: 0,
        });
    }
    sqlx::query("LOCK TABLE rm_ledger_daily_balances IN EXCLUSIVE MODE")
        .execute(&mut *conn)
        .await?;
    let deleted = sqlx::query(
        "DELETE FROM rm_ledger_daily_balances
          WHERE ($1::date IS NULL OR balance_date >= $1::date)
            AND ($2::date IS NULL OR balance_date <= $2::date)",
    )
    .bind(from)
    .bind(to)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let inserted = sqlx::query(REBUILD_INSERT_SQL)
        .bind(from)
        .bind(to)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    Ok(DailyBalanceRebuild {
        from,
        to,
        deleted,
        inserted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_projection_statements_bucket_by_entry_date_and_account() {
        for sql in [APPLY_ENTRY_SQL, REBUILD_INSERT_SQL] {
            assert!(sql.contains("je.created_at::date"));
            assert!(sql.contains(
                "GROUP BY je.created_at::date, jl.gl_account_id, ga.currency, jl.shard_id"
            ));
        }
        assert!(APPLY_ENTRY_SQL
            .contains("ON CONFLICT (balance_date, gl_account_id, currency, shard_id)"));
        assert!(APPLY_DELTAS_SQL
            .contains("ON CONFLICT (balance_date, gl_account_id, currency, shard_id)"));
        assert!(APPLY_DELTAS_SQL.contains("FROM unnest("));
        assert!(!APPLY_DELTAS_SQL.contains("JOIN"));
        assert!(!REBUILD_INSERT_SQL.contains("ON CONFLICT"));
    }

    #[test]
    fn the_rebuild_report_is_camel_case() {
        let report = DailyBalanceRebuild {
            from: NaiveDate::from_ymd_opt(2026, 1, 1),
            to: None,
            deleted: 2,
            inserted: 3,
        };
        let value = serde_json::to_value(&report).expect("json");
        assert_eq!(value["from"], "2026-01-01");
        assert!(value["to"].is_null());
        assert_eq!(value["inserted"], 3);
    }
}
