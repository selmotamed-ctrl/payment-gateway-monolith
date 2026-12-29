//! The seeder entry point (`runSyntheticSeeder`).
//!
//! Port of `core-back/prisma/syntheticSeeder/index.ts`. Order is the contract:
//!
//! 1. validate the options and the database schema version;
//! 2. skip when the seed key (or another key in the namespace) already completed;
//! 3. the five-layer safety gate;
//! 4. resolve the runtime system-automation principal, then load references and reject an empty
//!    gateway/rail set;
//! 5. generators 01 → 02 → 03 → 04 → route health → 05 ledger → 06 reconciliation →
//!    07 disputes/cash-outs/adjustments → 08 AML/governance queues → 09 operator cases → 05
//!    checkpoints (every posting is final before the shard balances are computed);
//! 6. the in-memory audit (a violation aborts before any row is written);
//! 7. Vault-encrypt every pending sensitive column;
//! 8. bulk-write in foreign-key order, project the read models, attach the reconciliation
//!    statement CSVs, enrich the KYB documents, sync Fake Rails;
//! 9. the post-seed audit (invariants + database/dataset equality + SQL drift) — it can fail the
//!    run;
//! 10. record the completed-run marker and return the summary.

use std::collections::BTreeMap;

use chrono::Utc;
use pg_types::generated::meta::REQUIRED_SCHEMA_VERSION;
use rust_decimal::Decimal;
use sqlx::{PgPool, Row as SqlRow};

use crate::synthetic_seed::audit::{audit_in_memory, post_seed_audit};
use crate::synthetic_seed::config::{
    volume_summary, SyntheticProfile, SyntheticSeedConfig, SyntheticSeedOptions,
};
use crate::synthetic_seed::context::{truncate_millis, SeederContext};
use crate::synthetic_seed::enrich::{self, KybEnrichmentReport};
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::generators;
use crate::synthetic_seed::ids::IdFactory;
use crate::synthetic_seed::registry::{
    find_completed_seed_run, find_other_completed_seed_run, record_completed_seed_run,
    reset_completed_seed_run,
};
use crate::synthetic_seed::safety;
use crate::synthetic_seed::sync;
use crate::synthetic_seed::writer::{bulk_write, TableWriteReport};

/// What a completed run wrote and proved.
#[derive(Debug, Clone)]
pub struct SyntheticSeedSummary {
    pub profile: SyntheticProfile,
    pub seed_key: String,
    pub namespace: String,
    /// True when a completed marker made this run a no-op.
    pub skipped: bool,
    pub skip_reason: Option<String>,
    pub tables: Vec<TableWriteReport>,
    pub rows_written: u64,
    pub attempts: u64,
    pub journal_entries: u64,
    pub journal_lines: u64,
    pub merchants: u64,
    /// The exact ledger drift as a decimal (`0` on success).
    pub drift: Decimal,
    pub ledger_drift: String,
    pub unbalanced_entries: u64,
    pub invariant_violations: u64,
    pub database_violations: u64,
    pub encrypted_secrets: u64,
    pub read_model_rows: u64,
    /// Statement CSVs staged in the shared vault and bound to their reconciliation run.
    pub reconciliation_statements: u64,
    /// The KYB object-storage enrichment (documents, owners, revalidations, review dates).
    pub kyb_enrichment: KybEnrichmentReport,
    pub fake_rails_transactions: u64,
    pub fake_rails_events: u64,
    pub counts: BTreeMap<String, u64>,
}

impl SyntheticSeedSummary {
    /// A stable, secret-free multi-line report of what the run wrote and proved.
    ///
    /// The CLI prints it verbatim; the deploy step greps the same `drift`/`attempts` numbers. Table
    /// counts are only included when `verbose` (the per-table report can be long).
    #[must_use]
    pub fn report_lines(&self, verbose: bool) -> Vec<String> {
        let mut lines = Vec::new();
        lines.push(format!(
            "profile={} seed={} namespace={} skipped={}",
            self.profile, self.seed_key, self.namespace, self.skipped
        ));
        if let Some(reason) = &self.skip_reason {
            lines.push(format!("skipReason={reason}"));
        }
        lines.push(format!(
            "rowsWritten={} tables={} attempts={} merchants={}",
            self.rows_written,
            self.tables.len(),
            self.attempts,
            self.merchants
        ));
        lines.push(format!(
            "journalEntries={} journalLines={} drift={} unbalancedEntries={}",
            self.journal_entries, self.journal_lines, self.ledger_drift, self.unbalanced_entries
        ));
        lines.push(format!(
            "invariantViolations={} databaseViolations={}",
            self.invariant_violations, self.database_violations
        ));
        lines.push(format!(
            "sensitiveColumns={} readModelRows={} reconciliationStatements={}",
            self.encrypted_secrets, self.read_model_rows, self.reconciliation_statements
        ));
        lines.push(format!(
            "kybDocuments={} kybOwnerDocuments={} kybRevalidations={} kybReviewDates={}",
            self.kyb_enrichment.documents,
            self.kyb_enrichment.owner_documents,
            self.kyb_enrichment.revalidations,
            self.kyb_enrichment.merchants_scheduled
        ));
        lines.push(format!(
            "fakeRailsTransactions={} fakeRailsEvents={}",
            self.fake_rails_transactions, self.fake_rails_events
        ));
        if !self.counts.is_empty() {
            let counts = self
                .counts
                .iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect::<Vec<_>>()
                .join(" ");
            lines.push(format!("counts: {counts}"));
        }
        if verbose {
            for table in &self.tables {
                lines.push(format!("table {} rows={}", table.model, table.rows));
            }
        }
        lines
    }

    fn skipped(
        options: &SyntheticSeedOptions,
        reason: String,
        attempts: Option<u64>,
        journal_lines: Option<u64>,
        ledger_drift: Option<String>,
    ) -> Self {
        Self {
            profile: options.profile,
            seed_key: options.seed_key.clone(),
            namespace: options.namespace.clone(),
            skipped: true,
            skip_reason: Some(reason),
            tables: Vec::new(),
            rows_written: 0,
            attempts: attempts.unwrap_or(0),
            journal_entries: 0,
            journal_lines: journal_lines.unwrap_or(0),
            merchants: 0,
            drift: Decimal::ZERO,
            ledger_drift: ledger_drift.unwrap_or_else(|| "0.0000".to_string()),
            unbalanced_entries: 0,
            invariant_violations: 0,
            database_violations: 0,
            encrypted_secrets: 0,
            read_model_rows: 0,
            reconciliation_statements: 0,
            kyb_enrichment: KybEnrichmentReport::default(),
            fake_rails_transactions: 0,
            fake_rails_events: 0,
            counts: BTreeMap::new(),
        }
    }
}

async fn assert_schema_version(pool: &PgPool) -> Result<(), SyntheticSeedError> {
    let version: Option<i32> =
        sqlx::query_scalar("SELECT version FROM schema_versions WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    let Some(version) = version else {
        return Err(SyntheticSeedError::InvalidOptions(
            "the schema_versions row is missing; run the migrations before the synthetic seeder"
                .to_string(),
        ));
    };
    let required = i32::try_from(REQUIRED_SCHEMA_VERSION).unwrap_or(i32::MAX);
    if version < required {
        return Err(SyntheticSeedError::InvalidOptions(format!(
            "database schema version {version} is older than the seeder requires ({required}); run migrate-deploy"
        )));
    }
    Ok(())
}

async fn schema_version(pool: &PgPool) -> Result<i32, SyntheticSeedError> {
    let version: Option<i32> =
        sqlx::query_scalar("SELECT version FROM schema_versions WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    version.ok_or_else(|| {
        SyntheticSeedError::InvalidOptions(
            "the schema_versions row is missing; run the migrations before the synthetic seeder"
                .to_string(),
        )
    })
}

/// Refuses a plaintext run on a production build, whatever the safety declaration says.
fn assert_plaintext_allowed(options: &SyntheticSeedOptions) -> Result<(), SyntheticSeedError> {
    if options.plaintext && options.safety.node_env_production {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_PLAINTEXT_IN_PRODUCTION: --plaintext stores sensitive columns in clear \
             text and is refused when NODE_ENV=production."
                .to_string(),
        ));
    }
    Ok(())
}

/// The non-destructive result of a `--dry-run`.
///
/// It answers the questions the deploy step and an operator ask before a long seed: which profile
/// and volumes would run, whether the marker would skip it, whether the target passes layers 1-4,
/// and which schema version was found. Nothing is written.
#[derive(Debug, Clone)]
pub struct SyntheticSeedPlan {
    pub profile: SyntheticProfile,
    pub seed_key: String,
    pub namespace: String,
    pub years_span: f64,
    pub volumes: BTreeMap<String, u64>,
    pub schema_version: i32,
    pub required_schema_version: u32,
    pub skipped: bool,
    pub skip_reason: Option<String>,
    /// `--reset-marker` was requested; the plan reports it but does not delete anything.
    pub marker_would_be_reset: bool,
    pub marker_present: bool,
    /// Layer 1-4 evaluation happened (`false` when the marker skips the run, like [`run`]).
    pub safety_evaluated: bool,
    pub safety_ok: bool,
    /// `None` when the Fake Rails handshake was not attempted (skip flag or dry run).
    pub fake_rails_transactions: Option<u64>,
    pub fake_rails_handshake: bool,
    pub skip_fake_rails_sync: bool,
    pub plaintext: bool,
    pub verbose: bool,
}

impl SyntheticSeedPlan {
    /// True when [`run`] would generate rows (not skipped, safety passed).
    #[must_use]
    pub fn would_seed(&self) -> bool {
        !self.skipped && self.safety_ok
    }
}

/// Counts the rows that carry this seed's deterministic id prefix.
async fn existing_synthetic_counts(
    pool: &PgPool,
    prefix: &str,
) -> Result<(u64, u64, u64), SyntheticSeedError> {
    let pattern = format!("{prefix}%");
    let row = sqlx::query(
        r#"SELECT
             (SELECT count(*) FROM payment_links WHERE id::text LIKE $1)::bigint AS links,
             (SELECT count(*) FROM payment_attempts WHERE id::text LIKE $1)::bigint AS attempts,
             (SELECT count(*) FROM journal_entries WHERE id::text LIKE $1)::bigint AS entries"#,
    )
    .bind(&pattern)
    .fetch_one(pool)
    .await?;
    let links: i64 = row.try_get("links")?;
    let attempts: i64 = row.try_get("attempts")?;
    let entries: i64 = row.try_get("entries")?;
    Ok((
        links.max(0) as u64,
        attempts.max(0) as u64,
        entries.max(0) as u64,
    ))
}

/// Verifies an existing, interrupted synthetic history and records its completion marker.
///
/// A previous run can fail after the bulk write (for example while staging reconciliation
/// statements) and leave a complete graph without the marker. Re-running the generator would
/// layer a second history whose deterministic-but-shifted link ids conflict with the existing
/// rows and fail `attempt_groups_link_id_fkey`. This path removes orphan attempt groups created
/// by such a retry (a group with no attempt is never valid), checks the database-level ledger and
/// referential invariants, then records the marker with the database counts.
async fn finalize_existing(
    pool: &PgPool,
    config: &SyntheticSeedConfig,
    options: &SyntheticSeedOptions,
) -> Result<SyntheticSeedSummary, SyntheticSeedError> {
    let prefix = IdFactory::new(&config.namespace, &config.seed_key)
        .prefix()
        .to_owned();
    let pattern = format!("{prefix}%");

    let removed = sqlx::query(
        r#"DELETE FROM attempt_groups g
           WHERE g.id::text LIKE $1
             AND NOT EXISTS (SELECT 1 FROM payment_attempts a WHERE a.attempt_group_id = g.id)"#,
    )
    .bind(&pattern)
    .execute(pool)
    .await?
    .rows_affected();

    let drift: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(CASE direction WHEN 'DEBIT' THEN amount ELSE -amount END), 0)::numeric(18,4) FROM journal_lines",
    )
    .fetch_one(pool)
    .await?;
    let unbalanced: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*)::bigint FROM (
             SELECT entry_id FROM journal_lines GROUP BY entry_id
             HAVING SUM(CASE direction WHEN 'DEBIT' THEN amount ELSE -amount END) <> 0) t"#,
    )
    .fetch_one(pool)
    .await?;
    let succeeded_without_ledger: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM payment_attempts WHERE id::text LIKE $1 AND status = 'SUCCEEDED' AND ledger_entry_id IS NULL",
    )
    .bind(&pattern)
    .fetch_one(pool)
    .await?;
    let broken_groups: i64 = sqlx::query_scalar(
        r#"SELECT count(*)::bigint FROM attempt_groups g
           LEFT JOIN payment_links l ON l.id = g.link_id
           WHERE g.id::text LIKE $1 AND l.id IS NULL"#,
    )
    .bind(&pattern)
    .fetch_one(pool)
    .await?;
    let attempts: i64 =
        sqlx::query_scalar("SELECT count(*)::bigint FROM payment_attempts WHERE id::text LIKE $1")
            .bind(&pattern)
            .fetch_one(pool)
            .await?;
    let journal_lines: i64 = sqlx::query_scalar(
        r#"SELECT count(*)::bigint FROM journal_lines l
           JOIN journal_entries e ON e.id = l.entry_id
           WHERE e.id::text LIKE $1"#,
    )
    .bind(&pattern)
    .fetch_one(pool)
    .await?;

    if drift != Decimal::ZERO
        || unbalanced != 0
        || succeeded_without_ledger != 0
        || broken_groups != 0
    {
        return Err(SyntheticSeedError::Audit(format!(
            "existing synthetic history is not safe to finalize: drift={drift} unbalanced={unbalanced} succeededWithoutLedger={succeeded_without_ledger} attemptGroupsWithoutLink={broken_groups}"
        )));
    }

    let drift_text = if drift == Decimal::ZERO {
        "0.0000".to_string()
    } else {
        drift.to_string()
    };
    record_completed_seed_run(
        pool,
        config,
        attempts.max(0) as u64,
        journal_lines.max(0) as u64,
        &drift_text,
    )
    .await?;

    let mut summary = SyntheticSeedSummary::skipped(
        options,
        format!(
            "verified and finalized the existing synthetic history for namespace '{}' ({} attempts, {} journal lines, {} orphan attempt groups removed)",
            config.namespace,
            attempts.max(0),
            journal_lines.max(0),
            removed
        ),
        Some(attempts.max(0) as u64),
        Some(journal_lines.max(0) as u64),
        Some(drift_text),
    );
    summary
        .counts
        .insert("orphanAttemptGroupsRemoved".to_string(), removed);
    Ok(summary)
}

/// Validates a run without writing anything (`--dry-run`).
///
/// The order mirrors [`run`]: options, schema version, marker, layers 1-4. The live Fake Rails
/// handshake is deliberately not attempted (a dry run must not touch the emulator); the plan says
/// so. A database that would be refused by layer 4 is still refused here.
pub async fn dry_run(
    pool: &PgPool,
    options: &SyntheticSeedOptions,
) -> Result<SyntheticSeedPlan, SyntheticSeedError> {
    let now = options
        .now
        .unwrap_or_else(|| truncate_millis(Utc::now().naive_utc()));
    let config = options.clone().into_config(now)?;
    assert_schema_version(pool).await?;
    let schema_version = schema_version(pool).await?;
    assert_plaintext_allowed(options)?;

    let mut marker_present = false;
    let mut skip_reason = None;
    let completed = find_completed_seed_run(pool, &config.seed_key).await?;
    if let Some(completed) = completed {
        marker_present = true;
        if !options.reset_marker {
            skip_reason = Some(format!(
                "seed key '{}' was already seeded successfully at {}",
                config.seed_key, completed.completed_at
            ));
        }
    }
    if skip_reason.is_none() {
        if let Some(other) =
            find_other_completed_seed_run(pool, &config.seed_key, &config.namespace).await?
        {
            skip_reason = Some(format!(
                "synthetic history already present under seed key '{}' (profile {}, completed {})",
                other.seed_key, other.profile, other.completed_at
            ));
        }
    }

    // Layers 1-4 only. The handshake is the side-effecting layer and belongs to the real run.
    // A marker skip returns before the gate in [`run`], so it is not evaluated here either.
    let safety_evaluated = skip_reason.is_none();
    if safety_evaluated {
        safety::assert_declared_test_server(&options.safety)?;
        safety::assert_database_plane(pool, &options.safety).await?;
        safety::assert_gateway_hosts(pool, &options.safety).await?;
    }

    Ok(SyntheticSeedPlan {
        profile: config.profile,
        seed_key: config.seed_key,
        namespace: config.namespace,
        years_span: config.volumes.years_span,
        volumes: volume_summary(&config.volumes),
        schema_version,
        required_schema_version: REQUIRED_SCHEMA_VERSION,
        skipped: skip_reason.is_some(),
        skip_reason,
        marker_would_be_reset: options.reset_marker,
        marker_present,
        safety_evaluated,
        safety_ok: true,
        fake_rails_transactions: None,
        fake_rails_handshake: false,
        skip_fake_rails_sync: options.skip_fake_rails_sync,
        plaintext: options.plaintext,
        verbose: options.verbose,
    })
}

/// Runs the synthetic seeder.
///
/// `options.safety` must declare a test server; production callers build it with
/// [`SyntheticSeedOptions::from_env`].
pub async fn run(
    pool: &PgPool,
    options: &SyntheticSeedOptions,
) -> Result<SyntheticSeedSummary, SyntheticSeedError> {
    let now = options
        .now
        .unwrap_or_else(|| truncate_millis(Utc::now().naive_utc()));
    let config = options.clone().into_config(now)?;
    assert_schema_version(pool).await?;
    assert_plaintext_allowed(options)?;
    // The declared test-server policy and the database plane/flags are mandatory for every run
    // (including an idempotent marker skip); production cannot pass this gate.
    safety::assert_declared_test_server(&options.safety)?;
    safety::assert_database_plane(pool, &options.safety).await?;

    if options.reset_marker {
        let removed = reset_completed_seed_run(pool, &config.seed_key).await?;
        tracing::warn!(
            seed = %config.seed_key,
            removed,
            "synthetic seeder: completed-run marker reset on request"
        );
    }

    if let Some(completed) = find_completed_seed_run(pool, &config.seed_key).await? {
        return Ok(SyntheticSeedSummary::skipped(
            options,
            format!(
                "seed key '{}' was already seeded successfully at {}",
                config.seed_key, completed.completed_at
            ),
            completed.attempts,
            completed.journal_lines,
            completed.ledger_drift,
        ));
    }
    if let Some(other) =
        find_other_completed_seed_run(pool, &config.seed_key, &config.namespace).await?
    {
        return Ok(SyntheticSeedSummary::skipped(
            options,
            format!(
                "synthetic history already present under seed key '{}' (profile {}, completed {}); \
                 a second history cannot be layered on the first",
                other.seed_key, other.profile, other.completed_at
            ),
            other.attempts,
            other.journal_lines,
            other.ledger_drift,
        ));
    }

    // A previous run may have written the graph and failed before the completion marker (for
    // example while staging reconciliation statements). Never layer a second history on top of
    // it: the deterministic id sequence shifts with the wall clock, so the new links collide on
    // their unique key while their child groups reference the new ids and violate the FK.
    let seed_prefix = IdFactory::new(&config.namespace, &config.seed_key)
        .prefix()
        .to_owned();
    let (existing_links, existing_attempts, existing_entries) =
        existing_synthetic_counts(pool, &seed_prefix).await?;
    if existing_links > 0 || existing_attempts > 0 || existing_entries > 0 {
        if options.finalize_existing {
            safety::assert_declared_test_server(&options.safety)?;
            tracing::warn!(
                links = existing_links,
                attempts = existing_attempts,
                entries = existing_entries,
                "synthetic seeder: existing history has no completion marker; finalizing it"
            );
            return finalize_existing(pool, &config, options).await;
        }
        return Err(SyntheticSeedError::Blocked(format!(
            "synthetic history for namespace '{}' already exists ({} links, {} attempts, {} journal entries) but has no completion marker; rerun with --finalize-existing to verify and mark it, or reset the database",
            config.namespace, existing_links, existing_attempts, existing_entries
        )));
    }

    // Refuse to layer synthetic history on top of ANY non-synthetic operational financial data
    // (manual Sandbox payments, retained journal entries, or non-zero shard projections).
    let (non_seed_entries, non_seed_lines, non_seed_shards): (i64, i64, i64) = sqlx::query_as(
        "SELECT
            (SELECT COUNT(*)::bigint FROM journal_entries WHERE id::text NOT LIKE $1),
            (SELECT COUNT(*)::bigint FROM journal_lines jl
               JOIN journal_entries je ON je.id = jl.entry_id
              WHERE je.id::text NOT LIKE $1),
            (SELECT COUNT(*)::bigint FROM gl_account_shards
              WHERE line_seq > 0 OR current_balance <> 0)",
    )
    .bind(format!("{seed_prefix}%"))
    .fetch_one(pool)
    .await?;
    if non_seed_entries > 0 || non_seed_lines > 0 || non_seed_shards > 0 {
        return Err(SyntheticSeedError::Blocked(format!(
            "SYNTHETIC_SEED_UNSAFE_NON_EMPTY_DB: refusing to seed onto a database that already contains financial history ({non_seed_entries} non-seed journal entries, {non_seed_lines} non-seed journal lines, {non_seed_shards} non-zero shards); use a fresh database or preserve history via Sandbox APIs"
        )));
    }

    // The full gate, or layers 1-4 when the Fake Rails sync is deliberately skipped (a pure
    // database verification run). The declared test server is always mandatory.
    if options.skip_fake_rails_sync {
        safety::assert_declared_test_server(&options.safety)?;
        safety::assert_database_plane(pool, &options.safety).await?;
        safety::assert_gateway_hosts(pool, &options.safety).await?;
    } else {
        let health = safety::assert_safe_to_seed(pool, &options.safety).await?;
        tracing::info!(
            transactions = health.transaction_count.unwrap_or(0),
            plane = health.execution_plane.as_deref().unwrap_or("unknown"),
            "synthetic seeder: Fake Rails handshake OK"
        );
    }

    // Resolve the non-human drafting principal BEFORE the references load (the running core may
    // already have created it with a database-assigned id).
    let system_user_id =
        crate::synthetic_seed::context::ensure_system_automation_user(pool).await?;
    let mut refs = crate::synthetic_seed::context::load_references(pool).await?;
    if !refs
        .admin_users
        .iter()
        .any(|user| user.id == system_user_id)
    {
        refs.admin_users
            .push(crate::synthetic_seed::context::UserRef {
                id: system_user_id.clone(),
                email: pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL.to_string(),
                role: "OPERATOR".to_string(),
            });
    }
    let execution_plane = match options.safety.execution_plane {
        pg_provider_policy::ExecutionPlane::Live => "LIVE",
        pg_provider_policy::ExecutionPlane::Sandbox => "SANDBOX",
    };
    crate::synthetic_seed::context::require_synthetic_baseline(&refs, execution_plane)?;
    let mut ctx = SeederContext::build(config.clone(), refs);
    ctx.execution_plane = execution_plane.to_string();
    tracing::info!(
        profile = config.profile.as_str(),
        seed = %config.seed_key,
        years = config.volumes.years_span,
        "synthetic seeder: building the in-memory graph"
    );

    generators::g01_admin::generate_admin_and_staff(&mut ctx)?;
    generators::g02_merchants::generate_merchant_cohort(&mut ctx)?;
    generators::g03_gateway::generate_gateway_lifecycle(&mut ctx)?;
    generators::g04_links_attempts::generate_links_and_attempts(&mut ctx)?;
    generators::g03_gateway::generate_route_health(&mut ctx)?;
    generators::g05_ledger::generate_ledger(&mut ctx)?;
    generators::g06_recon::generate_reconciliation(&mut ctx)?;
    generators::g07_disputes_cashouts::generate_disputes_cashouts_adjustments(&mut ctx)?;
    generators::g08_aml_governance::generate_aml_and_governance_queues(&mut ctx)?;
    generators::g09_operator_cases::generate_operator_cases(&mut ctx)?;
    // Every posting is final before the shard balances and checkpoints are computed.
    generators::g05_ledger::generate_checkpoints(&mut ctx)?;

    let pre_audit = audit_in_memory(&ctx);
    if !pre_audit.ok {
        return Err(SyntheticSeedError::Invariant(pre_audit.failure_message()));
    }
    tracing::info!(
        drift = %pre_audit.ledger_drift,
        attempts = pre_audit.attempts,
        journal_lines = ctx.dataset.journal_lines.len(),
        "synthetic seeder: in-memory invariants OK"
    );

    let encrypted_secrets = if options.plaintext {
        tracing::warn!(
            "synthetic seeder: --plaintext stores sensitive columns in clear text (development only)"
        );
        sync::apply_pending_secrets_plaintext(&mut ctx)?
    } else {
        sync::encrypt_pending_secrets(&mut ctx)?
    };
    tracing::info!(
        secrets = encrypted_secrets,
        plaintext = options.plaintext,
        "synthetic seeder: filled the sensitive columns"
    );

    let tables = bulk_write(pool, &ctx, options.verbose).await?;
    let rows_written: u64 = tables.iter().map(|table| table.rows).sum();
    tracing::info!(
        rows = rows_written,
        tables = tables.len(),
        "synthetic seeder: database write complete"
    );
    // The seeder appends `journal_lines` directly (it does not run the posting path), so the
    // `rm_ledger_daily_balances` read model is rebuilt ONCE from the journal here. Every real
    // posting updates the projection inline in its own transaction, so this is a backfill, not a
    // second projection: nothing else projects the seeded lines.
    {
        let mut tx = pool.begin().await?;
        let rebuild = pg_ledger::rebuild_daily_balances(&mut tx, None, None)
            .await
            .map_err(|error| SyntheticSeedError::Generation(format!("daily balances: {error}")))?;
        tx.commit().await?;
        tracing::info!(
            deleted = rebuild.deleted,
            inserted = rebuild.inserted,
            "synthetic seeder: daily balance projection rebuilt from the journal"
        );
    }
    let (merchant_days, route_days) = sync::write_read_models(pool, &ctx).await?;
    let read_model_rows = merchant_days + route_days;
    tracing::info!(
        merchant_days,
        route_days,
        "synthetic seeder: read models projected"
    );

    // `attachReconciliationStatements` then `enrichKybDocuments` (the TypeScript order).
    let reconciliation_statements =
        enrich::attach_reconciliation_statements(pool, "synthetic-seeder").await?;
    tracing::info!(
        statements = reconciliation_statements,
        "synthetic seeder: reconciliation statements staged in the shared vault"
    );
    let kyb_enrichment = enrich::enrich_kyb_documents(pool, &ctx).await?;
    tracing::info!(
        documents = kyb_enrichment.documents,
        owners = kyb_enrichment.owner_documents,
        revalidations = kyb_enrichment.revalidations,
        review_dates = kyb_enrichment.merchants_scheduled,
        "synthetic seeder: KYB documents enriched through the shared vault"
    );

    let (fake_rails_transactions, fake_rails_events) = if options.skip_fake_rails_sync {
        (0, 0)
    } else {
        let (transactions, events) = sync::fake_rails_bulk_sync(&ctx, execution_plane).await?;
        tracing::info!(
            transactions,
            events,
            "synthetic seeder: Fake Rails history synced"
        );
        (transactions, events)
    };

    let audit = post_seed_audit(pool, &ctx).await?;
    if !audit.ok {
        return Err(SyntheticSeedError::Audit(audit.failure_message()));
    }
    record_completed_seed_run(
        pool,
        &config,
        audit.attempts,
        audit.counts.get("journalLines").copied().unwrap_or(0),
        &audit.ledger_drift,
    )
    .await?;

    let drift = Decimal::from_str_exact(&audit.ledger_drift).unwrap_or(Decimal::ZERO);
    Ok(SyntheticSeedSummary {
        profile: config.profile,
        seed_key: config.seed_key,
        namespace: config.namespace,
        skipped: false,
        skip_reason: None,
        tables,
        rows_written,
        attempts: audit.attempts,
        journal_entries: ctx.dataset.journal_entries.len() as u64,
        journal_lines: ctx.dataset.journal_lines.len() as u64,
        merchants: ctx.dataset.merchants.len() as u64,
        drift,
        ledger_drift: audit.ledger_drift,
        unbalanced_entries: audit.unbalanced_entries,
        invariant_violations: audit.invariants.total,
        database_violations: audit.database_violations,
        encrypted_secrets,
        read_model_rows,
        reconciliation_statements,
        kyb_enrichment,
        fake_rails_transactions,
        fake_rails_events,
        counts: audit.counts,
    })
}

/// Reads the marker's counts for a skipped summary (CLI convenience).
pub async fn completed_counts(
    pool: &PgPool,
    seed_key: &str,
) -> Result<Option<BTreeMap<String, u64>>, SyntheticSeedError> {
    let row = sqlx::query(
        r#"SELECT value_json FROM platform_settings
           WHERE key = $1 AND scope = 'SYNTHETIC_SEED'
           ORDER BY version DESC LIMIT 1"#,
    )
    .bind(crate::synthetic_seed::registry::seed_run_key(seed_key))
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let value: serde_json::Value = row.try_get("value_json")?;
    let mut counts = BTreeMap::new();
    if let Some(attempts) = value.get("attempts").and_then(serde_json::Value::as_u64) {
        counts.insert("attempts".to_string(), attempts);
    }
    if let Some(lines) = value
        .get("journalLines")
        .and_then(serde_json::Value::as_u64)
    {
        counts.insert("journalLines".to_string(), lines);
    }
    Ok(Some(counts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{ProfileVolumes, PROFILES};

    #[test]
    fn summary_serialises_the_required_fields() {
        let options = SyntheticSeedOptions::new(SyntheticProfile::Compact, "seed");
        let summary = SyntheticSeedSummary::skipped(
            &options,
            "already done".to_string(),
            Some(10),
            Some(20),
            Some("0.0000".to_string()),
        );
        assert!(summary.skipped);
        assert_eq!(summary.attempts, 10);
        assert_eq!(summary.journal_lines, 20);
        assert_eq!(summary.drift, Decimal::ZERO);
        assert_eq!(summary.skip_reason.as_deref(), Some("already done"));
    }

    #[test]
    fn profiles_are_available_to_the_runner() {
        let volumes: ProfileVolumes = PROFILES.compact;
        assert!(volumes.payment_attempts > 0);
    }
}
