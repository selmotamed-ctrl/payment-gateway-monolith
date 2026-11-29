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
use crate::synthetic_seed::config::{SyntheticProfile, SyntheticSeedOptions};
use crate::synthetic_seed::context::{truncate_millis, SeederContext};
use crate::synthetic_seed::enrich::{self, KybEnrichmentReport};
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::generators;
use crate::synthetic_seed::registry::{
    find_completed_seed_run, find_other_completed_seed_run, record_completed_seed_run,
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

    // The full gate, or layers 1-4 when the Fake Rails sync is deliberately skipped (a pure
    // database verification run). The declared test server is always mandatory.
    if options.skip_fake_rails_sync {
        safety::assert_declared_test_server(&options.safety)?;
        safety::assert_gateway_hosts(pool, &options.safety).await?;
    } else {
        let health = safety::assert_safe_to_seed(pool, &options.safety).await?;
        tracing::info!(
            transactions = health.transaction_count.unwrap_or(0),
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
    crate::synthetic_seed::context::require_baseline(&refs)?;
    let mut ctx = SeederContext::build(config.clone(), refs);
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

    let encrypted_secrets = sync::encrypt_pending_secrets(&mut ctx)?;
    tracing::info!(
        secrets = encrypted_secrets,
        "synthetic seeder: encrypted sensitive columns with the Vault"
    );

    let tables = bulk_write(pool, &ctx, options.verbose).await?;
    let rows_written: u64 = tables.iter().map(|table| table.rows).sum();
    tracing::info!(
        rows = rows_written,
        tables = tables.len(),
        "synthetic seeder: database write complete"
    );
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
        let (transactions, events) = sync::fake_rails_bulk_sync(&ctx).await?;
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
