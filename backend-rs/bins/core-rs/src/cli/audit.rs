//! `core-rs audit …` — read-only operational audits (`checkLegacyEvidence.ts`,
//! `auditCurrencyMismatches.ts`) plus the P8-T01 stored-spec hash audit.

#![forbid(unsafe_code)]

use clap::Subcommand;
use sqlx::{PgPool, Row};

/// `core-rs audit …`.
#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    /// Refuse a pre-v36 upgrade when dropped-column evidence still exists (GAP-074).
    #[command(name = "legacy-evidence")]
    LegacyEvidence,
    /// List historical postings whose GL currency disagrees with the business object.
    #[command(name = "currency-mismatch")]
    CurrencyMismatch,
    /// Recompute every stored report/chrome/merchant spec hash and report mismatches.
    #[command(name = "spec-hashes")]
    SpecHashes {
        /// Only rows with this report code.
        #[arg(long)]
        code: Option<String>,
        /// Maximum mismatch rows printed per table (1..=5000).
        #[arg(long, default_value_t = 500)]
        limit: usize,
        /// Also fail on chrome hash mismatches (legacy raw-text hashes are not reproducible).
        #[arg(long)]
        strict_chrome: bool,
    },
    /// One-off scrub of legacy plaintext MFA/invitation secrets in `notifications.payload_json` (S-SEC-11).
    #[command(name = "scrub-legacy-notifications")]
    ScrubLegacyNotifications {
        /// Rows per batch (1..=5000).
        #[arg(long, default_value_t = 500)]
        batch_size: i64,
        /// Maximum batches per invocation (1..=10000).
        #[arg(long, default_value_t = 200)]
        max_batches: usize,
    },
}

/// Run one audit. Exit code 1 when the audit finds a blocking condition.
pub async fn run(pool: &PgPool, command: AuditCommand) -> Result<bool, String> {
    match command {
        AuditCommand::LegacyEvidence => legacy_evidence(pool)
            .await
            .map(|ok| (ok, ()))
            .map(|(ok, ())| ok),
        AuditCommand::CurrencyMismatch => currency_mismatch(pool).await,
        AuditCommand::SpecHashes {
            code,
            limit,
            strict_chrome,
        } => spec_hashes(pool, code.as_deref(), limit, strict_chrome).await,
        AuditCommand::ScrubLegacyNotifications {
            batch_size,
            max_batches,
        } => scrub_legacy_notifications(pool, batch_size, max_batches).await,
    }
}

async fn spec_hashes(
    pool: &PgPool,
    code: Option<&str>,
    limit: usize,
    strict_chrome: bool,
) -> Result<bool, String> {
    let summary = crate::routes::admin_report_engine::audit::audit_spec_hashes(pool, code, limit)
        .await
        .map_err(|error| error.to_string())?;
    let mut failed = false;
    for (label, key, canonical) in [
        ("reports", "reports", true),
        ("merchant-reports", "merchantReports", true),
        ("chrome", "chrome", false),
    ] {
        let table = &summary[key];
        let checked = table["checked"].as_u64().unwrap_or(0);
        let mismatches = table["mismatchCount"].as_u64().unwrap_or(0);
        if canonical {
            println!("{label}: {checked} checked, {mismatches} mismatch(es)");
        } else {
            println!(
                "{label}: {checked} checked, {mismatches} non-canonical hash(es) (legacy raw-text hash; re-save to store the canonical hash)"
            );
        }
        if mismatches == 0 {
            continue;
        }
        if canonical || strict_chrome {
            failed = true;
        }
        for row in table["mismatched"].as_array().into_iter().flatten() {
            println!(
                "  {} v{}: stored {} != computed {}",
                row["code"].as_str().unwrap_or("?"),
                row["version"].as_i64().unwrap_or(0),
                row["storedSha256"].as_str().unwrap_or("<missing>"),
                row["computedSha256"].as_str().unwrap_or("?")
            );
        }
    }
    if failed {
        println!(
            "Review each mismatch and re-save the spec through the Studio (a new version) or restore the row; this audit never rewrites a hash."
        );
        return Ok(false);
    }
    println!("All stored report, chrome and merchant-report hashes match their spec_json.");
    Ok(true)
}

async fn legacy_evidence(pool: &PgPool) -> Result<bool, String> {
    let legacy = [
        ("kyb_documents", "content_ciphertext"),
        ("reconciliation_runs", "file_content"),
    ];
    let mut failed = false;
    for (table, column) in legacy {
        let present: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM information_schema.columns
                             WHERE table_schema = 'public' AND table_name = $1 AND column_name = $2)",
        )
        .bind(table)
        .bind(column)
        .fetch_one(pool)
        .await
        .map_err(|error| error.to_string())?;
        if !present {
            continue;
        }
        let count: i64 = match table {
            "kyb_documents" => sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM kyb_documents WHERE content_ciphertext IS NOT NULL",
            )
            .fetch_one(pool)
            .await
            .map_err(|error| error.to_string())?,
            _ => sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM reconciliation_runs WHERE file_content IS NOT NULL",
            )
            .fetch_one(pool)
            .await
            .map_err(|error| error.to_string())?,
        };
        if count > 0 {
            failed = true;
            eprintln!(
                "{table}.{column} still holds {count} non-null row(s). Export/backfill this evidence into the object vault BEFORE applying migration 20261112000000_v36_enterprise_object_storage_engine."
            );
        }
    }
    if failed {
        return Ok(false);
    }
    println!("No pre-v36 legacy evidence remains in the dropped-column tables.");
    Ok(true)
}

async fn currency_mismatch(pool: &PgPool) -> Result<bool, String> {
    let mismatches = sqlx::query(
        "WITH entry_currencies AS (
           SELECT je.id, je.ref_type, je.ref_id,
                  array_agg(DISTINCT a.currency ORDER BY a.currency) AS currencies
             FROM journal_entries je
             JOIN journal_lines jl ON jl.entry_id = je.id
             JOIN gl_accounts a ON a.id = jl.gl_account_id
            WHERE je.ref_type IN ('SETTLEMENT_SWEEP', 'FEE_VARIANCE', 'ADJUSTMENT')
            GROUP BY je.id, je.ref_type, je.ref_id
         ), expected AS (
           SELECT ec.*,
             CASE
               WHEN ec.ref_type = 'ADJUSTMENT' THEN (
                 SELECT w.currency::text FROM cashout_requests c JOIN wallets w ON w.id = c.wallet_id
                  WHERE c.id::text = ec.ref_id
               )
               WHEN ec.ref_type = 'FEE_VARIANCE' THEN (
                 SELECT pa.currency::text FROM payment_attempts pa
                  WHERE ec.ref_id = 'fee-variance:' || pa.id::text
                     OR ec.ref_id LIKE 'fee-variance:' || pa.id::text || ':%'
                  LIMIT 1
               )
               WHEN ec.ref_type = 'SETTLEMENT_SWEEP' THEN (
                 SELECT ri.currency::text FROM reconciliation_items ri
                  WHERE ec.ref_id = 'settlement:' || ri.id::text LIMIT 1
               )
             END AS expected_currency
           FROM entry_currencies ec
         )
         SELECT * FROM expected
          WHERE expected_currency IS NOT NULL AND NOT (expected_currency = ANY(currencies))
          ORDER BY ref_type, ref_id
          LIMIT 500",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| error.to_string())?;

    println!("Currency mismatches found: {}", mismatches.len());
    for row in &mismatches {
        let ref_type: String = row.try_get("ref_type").map_err(|error| error.to_string())?;
        let ref_id: String = row.try_get("ref_id").map_err(|error| error.to_string())?;
        let expected: String = row
            .try_get("expected_currency")
            .map_err(|error| error.to_string())?;
        let currencies: Vec<String> = row
            .try_get("currencies")
            .map_err(|error| error.to_string())?;
        println!(
            "{ref_type} {ref_id}: expected {expected}, actual {}",
            currencies.join(",")
        );
    }
    if !mismatches.is_empty() {
        println!("Review each entry and correct it only through an approved adjustment; the ledger is append-only.");
    }

    let ambiguous = sqlx::query(
        "SELECT je.ref_type, count(*)::int AS entries
           FROM journal_entries je
          WHERE je.ref_type IN ('SETTLEMENT_SWEEP', 'FEE_VARIANCE', 'ADJUSTMENT')
            AND je.ref_id NOT LIKE 'settlement:%'
            AND je.ref_id NOT LIKE 'fee-variance:%'
            AND je.ref_id NOT LIKE 'cashout:%'
            AND NOT EXISTS (SELECT 1 FROM cashout_requests c WHERE c.id::text = je.ref_id)
          GROUP BY je.ref_type ORDER BY je.ref_type",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| error.to_string())?;
    if !ambiguous.is_empty() {
        println!("Postings whose ref cannot be mapped to a business object (review separately):");
        for row in ambiguous {
            let ref_type: String = row.try_get("ref_type").map_err(|error| error.to_string())?;
            let entries: i32 = row.try_get("entries").map_err(|error| error.to_string())?;
            println!("  {ref_type}: {entries}");
        }
    }
    // The TypeScript audit is a report, not a gate: a historical mismatch is corrected through an
    // approved adjustment, so the command exits 0 and the operator reviews the rows. Only
    // `legacy-evidence` returns false (exit 1) because dropping evidence is irreversible.
    Ok(true)
}

async fn scrub_legacy_notifications(
    pool: &PgPool,
    batch_size: i64,
    max_batches: usize,
) -> Result<bool, String> {
    let batch_size = batch_size.clamp(1, 5_000);
    let max_batches = max_batches.clamp(1, 10_000);
    let mut scrubbed: usize = 0;
    let mut suppressed: usize = 0;

    for _ in 0..max_batches {
        let statuses: Vec<String> = sqlx::query_scalar(
            "WITH target AS (
               SELECT id FROM notifications
               WHERE payload_json ? 'code' OR payload_json ? 'token'
               ORDER BY created_at ASC
               LIMIT $1
               FOR UPDATE SKIP LOCKED
             )
             UPDATE notifications n
             SET payload_json = n.payload_json - 'code' - 'token',
                 status = CASE WHEN n.status = 'QUEUED' THEN 'SUPPRESSED'::\"NotificationStatus\" ELSE n.status END,
                 updated_at = NOW() AT TIME ZONE 'UTC'
             FROM target t
             WHERE n.id = t.id
             RETURNING n.status::text",
        )
        .bind(batch_size)
        .fetch_all(pool)
        .await
        .map_err(|error| error.to_string())?;

        let changed = statuses.len();
        if changed == 0 {
            break;
        }
        scrubbed += changed;
        suppressed += statuses
            .iter()
            .filter(|status| status.as_str() == "SUPPRESSED")
            .count();
        if i64::try_from(changed).unwrap_or(i64::MAX) < batch_size {
            break;
        }
    }

    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM notifications WHERE payload_json ? 'code' OR payload_json ? 'token'",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| error.to_string())?;

    println!(
        "Legacy notification secret scrub: {scrubbed} row(s) cleaned, {suppressed} queued notification(s) suppressed, {remaining} remaining."
    );
    if remaining > 0 {
        eprintln!(
            "Plaintext code/token keys remain (the batch limit was reached). Re-run the command or raise --max-batches."
        );
        return Ok(false);
    }
    Ok(true)
}
