//! `core-rs ledger …` — ledger maintenance operations (P6-T06).
//!
//! The TypeScript operator script `core-back/scripts/repair-journal-default-partition.ts` moves the
//! journal lines that landed in `journal_lines_default` (a month with no partition) into their own
//! monthly partition. This module is the Rust equivalent (`core-rs ledger
//! repair-default-partition`), keeping the same contract:
//!
//! * a dry run reports the stranded rows per month and touches nothing;
//! * `--apply` moves them in ONE transaction, so a failure leaves the default partition unchanged;
//! * the transaction declares the ledger maintenance flag the append-only guard accepts, and the
//!   connection must be a superuser or a member of `pgw_ledger_maintenance` — the application role
//!   is neither, so it is refused by the trigger (the command prints that hint);
//! * ids, `created_at`, shard and sequence are preserved: the rows are deleted from the default
//!   partition and re-inserted into the parent, where they route into the new partition. Every shard
//!   balance and checkpoint therefore stays valid;
//! * the default partition is locked ACCESS EXCLUSIVE for the duration with a short lock timeout, so
//!   a concurrent posting fails fast instead of queueing;
//! * a successful repair writes one `JOURNAL_DEFAULT_PARTITION_REPAIRED` audit row.
//!
//! A month is identified by `YYYY_MM`; anything else is refused before any DDL.
//!
//! The repair moves lines, it does not post them: their entries were already projected into
//! `rm_ledger_daily_balances` when posted, so the projection is deliberately not re-applied.
//!
//! `core-rs ledger rebuild-daily-balances [--from YYYY-MM-DD] [--to YYYY-MM-DD]` recomputes the
//! `rm_ledger_daily_balances` read model from `journal_lines` (backfill / repair) in one transaction
//! via [`pg_ledger::rebuild_daily_balances`] and writes one `LEDGER_DAILY_BALANCES_REBUILT` audit row.

#![forbid(unsafe_code)]

use std::time::Instant;

use clap::{Args, Subcommand};
use serde::Serialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, PgPool, Row};

/// The default partition of `journal_lines`.
pub const DEFAULT_PARTITION: &str = "journal_lines_default";

/// The guard the partition function installs on every new monthly partition.
const PARTITION_GUARD_SQL: &str =
    "SELECT 1 AS ok FROM (SELECT pgw_guard_journal_line_partition($1::regclass)) AS guarded";

/// `core-rs ledger …`.
#[derive(Debug, Subcommand)]
pub enum LedgerCommand {
    /// Move the journal lines stranded in `journal_lines_default` into their monthly partitions.
    #[command(name = "repair-default-partition")]
    RepairDefaultPartition(RepairDefaultPartitionArgs),
    /// Recompute the `rm_ledger_daily_balances` read model from `journal_lines`.
    #[command(name = "rebuild-daily-balances")]
    RebuildDailyBalances(RebuildDailyBalancesArgs),
    /// Run a consistent, read-only financial integrity audit (dry-run by default).
    #[command(name = "audit")]
    Audit(LedgerAuditArgs),
}

/// `ledger audit`.
#[derive(Debug, Args)]
pub struct LedgerAuditArgs {
    /// Audit mode: `full`, `incremental`, or `scoped`.
    #[arg(long, default_value = "full")]
    pub mode: String,
    /// Optional ISO-4217 currency filter.
    #[arg(long)]
    pub currency: Option<String>,
    /// Optional merchant UUID filter.
    #[arg(long = "merchant-id")]
    pub merchant_id: Option<uuid::Uuid>,
    /// Optional wallet UUID filter.
    #[arg(long = "wallet-id")]
    pub wallet_id: Option<uuid::Uuid>,
    /// Optional GL account UUID filter.
    #[arg(long = "gl-account-id")]
    pub gl_account_id: Option<uuid::Uuid>,
    /// Optional payment attempt UUID filter.
    #[arg(long = "attempt-id")]
    pub attempt_id: Option<uuid::Uuid>,
    /// Optional payment reference filter.
    #[arg(long)]
    pub reference: Option<String>,
    /// Maximum attempts/orphans inspected per check.
    #[arg(long)]
    pub limit: Option<i64>,
    /// Persist the audit run and findings to `financial_integrity_audit_runs` / `_findings`.
    #[arg(long)]
    pub persist: bool,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// `ledger rebuild-daily-balances`.
#[derive(Debug, Args)]
pub struct RebuildDailyBalancesArgs {
    /// First balance date to rebuild (inclusive, `YYYY-MM-DD`); omitted = from the beginning.
    #[arg(long)]
    pub from: Option<chrono::NaiveDate>,
    /// Last balance date to rebuild (inclusive, `YYYY-MM-DD`); omitted = up to today.
    #[arg(long)]
    pub to: Option<chrono::NaiveDate>,
    /// `lock_timeout` for the projection lock, in milliseconds (100..60000).
    #[arg(long = "lock-timeout-ms", default_value_t = 5000)]
    pub lock_timeout_ms: u64,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// `ledger repair-default-partition`.
#[derive(Debug, Args)]
pub struct RepairDefaultPartitionArgs {
    /// Move the rows. Without it the command only reports what is stranded (dry run).
    #[arg(long)]
    pub apply: bool,
    /// `lock_timeout` for the default partition, in milliseconds (100..60000).
    #[arg(long = "lock-timeout-ms", default_value_t = 5000)]
    pub lock_timeout_ms: u64,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// One month of the repair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairMonth {
    /// `YYYY_MM`.
    pub month: String,
    /// Rows found in the default partition for the month.
    pub found: i64,
    /// Rows now in the month's partition (0 in a dry run).
    pub moved: i64,
}

/// The repair report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairReport {
    /// True when nothing was moved.
    pub dry_run: bool,
    /// One entry per stranded month.
    pub months: Vec<RepairMonth>,
    /// Rows found (or moved) in total.
    pub total_rows: i64,
    /// True when the repair audit row was written (apply only, with at least one moved row).
    pub audited: bool,
}

impl RepairReport {
    /// Human-readable summary.
    #[must_use]
    pub fn human(&self) -> String {
        if self.total_rows == 0 {
            return "journal_lines_default is empty: nothing to repair.\n".to_owned();
        }
        let mut out = String::new();
        for entry in &self.months {
            if self.dry_run {
                out.push_str(&format!("{}: {} row(s)\n", entry.month, entry.found));
            } else {
                out.push_str(&format!(
                    "{}: {} row(s) -> moved {}\n",
                    entry.month, entry.found, entry.moved
                ));
            }
        }
        if self.dry_run {
            out.push_str(&format!(
                "\nDry run: {} row(s) would move. Re-run with --apply to repair.\n",
                self.total_rows
            ));
        } else {
            out.push_str(&format!(
                "\nRepaired: {} row(s) moved. Resolve the operator case ledger.partition.default_rows.\n",
                self.total_rows
            ));
        }
        out
    }
}

/// Run one ledger command. `Ok(false)` means the command refused to proceed (exit 1).
pub async fn run(pool: &PgPool, command: LedgerCommand) -> Result<bool, String> {
    match command {
        LedgerCommand::RepairDefaultPartition(args) => {
            repair_default_partition(pool, &args).await.map(|report| {
                if args.json {
                    match serde_json::to_string_pretty(&report) {
                        Ok(text) => println!("{text}"),
                        Err(error) => {
                            eprintln!("serialise report: {error}");
                            return false;
                        }
                    }
                } else {
                    print!("{}", report.human());
                }
                true
            })
        }
        LedgerCommand::RebuildDailyBalances(args) => {
            rebuild_daily_balances(pool, &args).await.map(|report| {
                if args.json {
                    match serde_json::to_string_pretty(&report) {
                        Ok(text) => println!("{text}"),
                        Err(error) => {
                            eprintln!("serialise report: {error}");
                            return false;
                        }
                    }
                } else {
                    println!(
                        "rm_ledger_daily_balances rebuilt ({}..{}): {} row(s) removed, {} row(s) written.",
                        report.from.map_or_else(|| "start".to_owned(), |d| d.to_string()),
                        report.to.map_or_else(|| "end".to_owned(), |d| d.to_string()),
                        report.deleted,
                        report.inserted
                    );
                }
                true
            })
        }
        LedgerCommand::Audit(args) => {
            let mode = match args.mode.trim().to_ascii_lowercase().as_str() {
                "incremental" => pg_ledger::integrity::AuditMode::Incremental,
                "scoped" => pg_ledger::integrity::AuditMode::Scoped,
                "full" => pg_ledger::integrity::AuditMode::Full,
                other => return Err(format!("invalid audit mode '{other}' (expected full|incremental|scoped)")),
            };
            let filter = pg_ledger::integrity::AuditFilter {
                execution_plane: "LIVE".to_owned(),
                mode: Some(mode),
                currency: args.currency.clone(),
                merchant_id: args.merchant_id,
                wallet_id: args.wallet_id,
                gl_account_id: args.gl_account_id,
                attempt_id: args.attempt_id,
                reference: args.reference.clone(),
                limit: args.limit,
                ..pg_ledger::integrity::AuditFilter::default()
            };
            let report = pg_ledger::integrity::run_read_only_audit(pool, &filter)
                .await
                .map_err(|e| format!("financial integrity audit: {e}"))?;
            if args.persist {
                pg_ledger::integrity::persist_audit_run(pool, &report, None)
                    .await
                    .map_err(|e| format!("persist audit run: {e}"))?;
            }
            if args.json {
                match serde_json::to_string_pretty(&report) {
                    Ok(text) => println!("{text}"),
                    Err(e) => {
                        eprintln!("serialise report: {e}");
                        return Ok(false);
                    }
                }
            } else {
                println!(
                    "Financial Integrity Audit [{}] mode={} complete={} cutoff={}",
                    report.execution_plane,
                    report.mode.as_str(),
                    report.complete,
                    report.cutoff_at.to_rfc3339()
                );
                println!(
                    "  payments_checked={} journals_checked={} shards_checked={} findings={} earnings_projection_consistent={}",
                    report.payments_checked,
                    report.journals_checked,
                    report.shards_checked,
                    report.findings.len(),
                    report.earnings_projection_consistent
                );
                for (code, count) in &report.counts_by_code {
                    println!("  code {code}: {count}");
                }
                for (cur, s) in &report.by_currency {
                    println!(
                        "  currency {cur}: findings={} wrong_wallet={} missing_credit={} dup_credit={} shard_mismatch={} economic_exposure={} projection_drift_abs={}",
                        s.findings,
                        s.wrong_wallet_count,
                        s.missing_credit_count,
                        s.duplicate_credit_count,
                        s.shard_mismatch_count,
                        s.unresolved_exposure,
                        s.projection_drift_abs
                    );
                }
            }
            Ok(true)
        }
    }
}

/// Recompute `rm_ledger_daily_balances` in one transaction and audit it.
pub async fn rebuild_daily_balances(
    pool: &PgPool,
    args: &RebuildDailyBalancesArgs,
) -> Result<pg_ledger::DailyBalanceRebuild, String> {
    if let (Some(from), Some(to)) = (args.from, args.to) {
        if from > to {
            return Err("--from must not be after --to".to_owned());
        }
    }
    let lock_timeout_ms = args.lock_timeout_ms.clamp(100, 60_000);
    let mut tx = pool.begin().await.map_err(|error| error.to_string())?;
    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(format!("{lock_timeout_ms}ms"))
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("set lock_timeout: {error}"))?;
    let report = pg_ledger::rebuild_daily_balances(&mut tx, args.from, args.to)
        .await
        .map_err(|error| format!("rebuild rm_ledger_daily_balances: {error}"))?;
    let audit = pg_workers::cases::SystemAudit::new(
        "LEDGER_DAILY_BALANCES_REBUILT",
        "LEDGER",
        "rm_ledger_daily_balances",
        json!({}),
        json!({
            "from": report.from.map(|d| d.to_string()),
            "to": report.to.map(|d| d.to_string()),
            "deleted": report.deleted,
            "inserted": report.inserted,
        }),
    );
    pg_workers::cases::write_system_audit(&mut tx, &audit)
        .await
        .map_err(|error| format!("audit row: {error}"))?;
    tx.commit().await.map_err(|error| error.to_string())?;
    Ok(report)
}

/// The repair, shared by the CLI and tests.
pub async fn repair_default_partition(
    pool: &PgPool,
    args: &RepairDefaultPartitionArgs,
) -> Result<RepairReport, String> {
    let lock_timeout_ms = args.lock_timeout_ms.clamp(100, 60_000);
    if !args.apply {
        return dry_run(pool).await;
    }
    let mut report = apply(pool, lock_timeout_ms).await?;
    if report.total_rows > 0 {
        let audit = pg_workers::cases::SystemAudit::new(
            "JOURNAL_DEFAULT_PARTITION_REPAIRED",
            "LEDGER",
            DEFAULT_PARTITION,
            json!({}),
            json!({
                "months": &report.months,
                "totalRows": report.total_rows,
            }),
        );
        pg_workers::cases::write_system_audit_pool(pool, &audit)
            .await
            .map_err(|error| format!("audit row: {error}"))?;
        report.audited = true;
    }
    Ok(report)
}

async fn dry_run(pool: &PgPool) -> Result<RepairReport, String> {
    let inspection = pg_workers::remaining_workers::inspect_journal_partitions(pool, 1, 1_000_000)
        .await
        .map_err(|error| error.to_string())?;
    let months: Vec<RepairMonth> = inspection
        .default_months
        .iter()
        .map(|entry| RepairMonth {
            month: entry.month.clone(),
            found: entry.rows,
            moved: 0,
        })
        .collect();
    let total_rows = months.iter().map(|entry| entry.found).sum();
    Ok(RepairReport {
        dry_run: true,
        months,
        total_rows,
        audited: false,
    })
}

async fn apply(pool: &PgPool, lock_timeout_ms: u64) -> Result<RepairReport, String> {
    let started = Instant::now();
    let mut tx = pool.begin().await.map_err(|error| error.to_string())?;

    // The append-only guard accepts the DELETE only for a superuser/member session that declares
    // the maintenance flag, in this transaction only.
    sqlx::query("SELECT set_config('pgw.ledger_maintenance', 'on', true)")
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("ledger maintenance flag: {error}"))?;
    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(format!("{lock_timeout_ms}ms"))
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("lock_timeout: {error}"))?;

    let default_exists: bool =
        sqlx::query_scalar("SELECT to_regclass('journal_lines_default') IS NOT NULL")
            .fetch_one(&mut *tx)
            .await
            .map_err(|error| format!("inspect {DEFAULT_PARTITION}: {error}"))?;
    if !default_exists {
        tx.rollback().await.map_err(|error| error.to_string())?;
        return Ok(RepairReport {
            dry_run: false,
            months: Vec::new(),
            total_rows: 0,
            audited: false,
        });
    }

    sqlx::query("LOCK TABLE journal_lines_default IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("lock {DEFAULT_PARTITION}: {error}"))?;

    // Explicit, parent-ordered column list: a partition's physical column order can differ from the
    // parent's, and a positional `SELECT *` into `INSERT` would put values into the wrong columns.
    let columns: Option<String> = sqlx::query_scalar(
        "SELECT string_agg(quote_ident(attname), ', ' ORDER BY attnum)
           FROM pg_attribute
          WHERE attrelid = 'journal_lines'::regclass AND attnum > 0 AND NOT attisdropped",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| format!("read journal_lines columns: {error}"))?;
    let columns = columns.ok_or_else(|| "cannot read the journal_lines columns".to_owned())?;

    let found = sqlx::query(
        "SELECT to_char(date_trunc('month', created_at), 'YYYY_MM') AS month,
                to_char(date_trunc('month', created_at), 'YYYY-MM-DD') AS first_day,
                to_char(date_trunc('month', created_at) + interval '1 month', 'YYYY-MM-DD') AS next_day,
                count(*)::bigint AS n
           FROM journal_lines_default
          GROUP BY 1, 2, 3
          ORDER BY 1",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| format!("inspect {DEFAULT_PARTITION}: {error}"))?;

    let mut months = Vec::with_capacity(found.len());
    for row in &found {
        let month: String = row.try_get("month").map_err(|error| error.to_string())?;
        let first_day: String = row
            .try_get("first_day")
            .map_err(|error| error.to_string())?;
        let next_day: String = row.try_get("next_day").map_err(|error| error.to_string())?;
        let count: i64 = row.try_get("n").map_err(|error| error.to_string())?;
        if !is_month(&month) {
            return Err(format!("unexpected partition month {month:?}"));
        }

        sqlx::query(AssertSqlSafe(format!(
            "CREATE TEMP TABLE pgw_moved_lines ON COMMIT DROP AS
               SELECT {columns} FROM journal_lines_default
                WHERE created_at >= $1::timestamp AND created_at < $2::timestamp"
        )))
        .bind(&first_day)
        .bind(&next_day)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("month {month}: copy rows: {error}"))?;
        let copied: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM pgw_moved_lines")
            .fetch_one(&mut *tx)
            .await
            .map_err(|error| format!("month {month}: count copied rows: {error}"))?;
        if copied != count {
            return Err(format!(
                "month {month}: copied {copied} rows, expected {count}"
            ));
        }
        let deleted = sqlx::query(
            "DELETE FROM journal_lines_default
              WHERE created_at >= $1::timestamp AND created_at < $2::timestamp",
        )
        .bind(&first_day)
        .bind(&next_day)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            format!(
                "month {month}: delete from the default partition: {error} (the ledger maintenance flag needs a superuser or a pgw_ledger_maintenance member)"
            )
        })?
        .rows_affected();
        if i64::try_from(deleted).unwrap_or(-1) != count {
            return Err(format!(
                "month {month}: deleted {deleted} rows, expected {count}"
            ));
        }
        sqlx::query(AssertSqlSafe(format!(
            "CREATE TABLE IF NOT EXISTS \"journal_lines_{month}\" PARTITION OF \"journal_lines\"
               FOR VALUES FROM ('{first_day}') TO ('{next_day}')"
        )))
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("month {month}: create the partition: {error}"))?;
        sqlx::query(PARTITION_GUARD_SQL)
            .bind(format!("\"journal_lines_{month}\""))
            .execute(&mut *tx)
            .await
            .map_err(|error| format!("month {month}: guard the partition: {error}"))?;
        let inserted = sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO journal_lines ({columns}) SELECT {columns} FROM pgw_moved_lines"
        )))
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("month {month}: re-insert the rows: {error}"))?
        .rows_affected();
        if i64::try_from(inserted).unwrap_or(-1) != count {
            return Err(format!(
                "month {month}: inserted {inserted} rows, expected {count}"
            ));
        }
        let landed: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT count(*)::bigint FROM \"journal_lines_{month}\""
        )))
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| format!("month {month}: verify the partition: {error}"))?;
        if landed < count {
            return Err(format!(
                "month {month}: only {landed} of {count} rows reached the partition"
            ));
        }
        sqlx::query("DROP TABLE pgw_moved_lines")
            .execute(&mut *tx)
            .await
            .map_err(|error| format!("month {month}: drop the temporary table: {error}"))?;
        months.push(RepairMonth {
            month,
            found: count,
            moved: count,
        });
    }

    let left: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM journal_lines_default")
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| format!("count the default partition: {error}"))?;
    if left != 0 {
        return Err(format!("{left} rows are still in the default partition"));
    }

    tx.commit().await.map_err(|error| error.to_string())?;
    let total_rows = months.iter().map(|entry| entry.moved).sum();
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::info!(
        rows = total_rows,
        months = months.len(),
        duration_ms,
        "journal default partition repaired"
    );
    Ok(RepairReport {
        dry_run: false,
        months,
        total_rows,
        audited: false,
    })
}

fn is_month(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'_'
        && ((bytes[5] == b'0' && (b'1'..=b'9').contains(&bytes[6]))
            || (bytes[5] == b'1' && (b'0'..=b'2').contains(&bytes[6])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Debug, Parser)]
    struct TestCli {
        #[command(subcommand)]
        command: LedgerCommand,
    }

    #[test]
    fn the_command_parses_with_and_without_apply() {
        let cli =
            TestCli::try_parse_from(["core-rs", "repair-default-partition"]).expect("dry run");
        let LedgerCommand::RepairDefaultPartition(args) = cli.command else {
            panic!("expected repair-default-partition");
        };
        assert!(!args.apply);
        assert_eq!(args.lock_timeout_ms, 5_000);
        assert!(!args.json);

        let cli = TestCli::try_parse_from([
            "core-rs",
            "repair-default-partition",
            "--apply",
            "--lock-timeout-ms",
            "250",
            "--json",
        ])
        .expect("apply");
        let LedgerCommand::RepairDefaultPartition(args) = cli.command else {
            panic!("expected repair-default-partition");
        };
        assert!(args.apply);
        assert_eq!(args.lock_timeout_ms, 250);
        assert!(args.json);
    }

    #[test]
    fn the_rebuild_command_parses_dates() {
        let cli = TestCli::try_parse_from([
            "core-rs",
            "rebuild-daily-balances",
            "--from",
            "2026-01-01",
            "--json",
        ])
        .expect("rebuild");
        let LedgerCommand::RebuildDailyBalances(args) = cli.command else {
            panic!("expected rebuild-daily-balances");
        };
        assert_eq!(args.from, chrono::NaiveDate::from_ymd_opt(2026, 1, 1));
        assert!(args.to.is_none());
        assert!(args.json);
        assert!(
            TestCli::try_parse_from(["core-rs", "rebuild-daily-balances", "--from", "x"]).is_err()
        );
    }

    #[test]
    fn the_report_renders_both_modes() {
        let report = RepairReport {
            dry_run: true,
            months: vec![RepairMonth {
                month: "2026_12".to_owned(),
                found: 3,
                moved: 0,
            }],
            total_rows: 3,
            audited: false,
        };
        let text = report.human();
        assert!(text.contains("2026_12: 3 row(s)"));
        assert!(text.contains("Dry run: 3 row(s) would move"));

        let applied = RepairReport {
            dry_run: false,
            months: vec![RepairMonth {
                month: "2026_12".to_owned(),
                found: 3,
                moved: 3,
            }],
            total_rows: 3,
            audited: true,
        };
        let text = applied.human();
        assert!(text.contains("2026_12: 3 row(s) -> moved 3"));
        assert!(text.contains("Repaired: 3 row(s) moved"));
    }

    #[test]
    fn an_empty_default_partition_says_so() {
        let report = RepairReport {
            dry_run: false,
            months: Vec::new(),
            total_rows: 0,
            audited: false,
        };
        assert!(report.human().contains("nothing to repair"));
    }

    #[test]
    fn only_real_months_are_accepted() {
        assert!(is_month("2026_01"));
        assert!(is_month("2026_12"));
        assert!(!is_month("2026_13"));
        assert!(!is_month("2026_00"));
        assert!(!is_month("2026_1"));
        assert!(!is_month("20261_01"));
        assert!(!is_month(""));
    }

    #[test]
    fn the_json_payload_is_camel_case() {
        let report = RepairReport {
            dry_run: true,
            months: vec![RepairMonth {
                month: "2026_12".to_owned(),
                found: 1,
                moved: 0,
            }],
            total_rows: 1,
            audited: false,
        };
        let value = serde_json::to_value(&report).expect("json");
        assert_eq!(value["dryRun"], true);
        assert_eq!(value["totalRows"], 1);
        assert_eq!(value["months"][0]["month"], "2026_12");
    }
}
