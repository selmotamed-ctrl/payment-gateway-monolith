//! Database-gated tests for the synthetic seeder.
//!
//! They run only when `SYNTHETIC_SEED_DB_TESTS=1` and `DATABASE_URL` (or
//! `SYNTHETIC_SEED_DATABASE_URL`) points at a disposable PostgreSQL 18 database **with the
//! migrations applied**. Without the flag the tests return immediately, so the normal core suite
//! is unchanged.
//!
//! The fixture is a tiny baseline: one EXTERNAL gateway/version/environment, one OTP rail and
//! route, one platform credential set, one statement source and the onboarding-document setting.
//! The seeder creates the platform GL accounts itself. Every generated id shares the run prefix,
//! so the test cleans up its previous run before starting, which makes the idempotency check
//! (second run must be a no-op) meaningful.
//!
//! Covered:
//! * a tiny COMPACT-like fixture with reduced volumes plus reconciliation, disputes, cash-outs,
//!   approvals, AML screenings/cases and operator cases;
//! * a second run with the same key is skipped;
//! * per-shard gaplessness (`line_seq = count`, min 1, max = count, distinct = count);
//! * attempt lifecycle validity (terminal/ledger consistency, no future rows);
//! * every new table matches the dataset, maker != checker, every non-MATCHED statement line has a
//!   case, STR payloads and notification addresses are Vault-sealed, every KYB document and
//!   statement run is bound to an ACTIVE vault object and ACTIVE merchants have a review date;
//! * the in-memory and post-seed audits pass with zero drift.
//!
//! The scratch cluster needs the full migration history (51 migrations, schema 46). The test uses
//! the local filesystem vault under a temporary root and a deterministic test KEK; the server must
//! run as a superuser (or a member of `pgw_ledger_maintenance`) so the append-only cleanup GUC
//! applies.

use chrono::{NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use crate::synthetic_seed::config::{
    scaled_volumes, SafetyConfig, SyntheticProfile, SyntheticSeedOptions, PROFILES,
};
use crate::synthetic_seed::runner::run;

const FIXTURE_USER: Uuid = Uuid::from_u128(0xF000_0000_0000_7000_8000_0000_0000_0001);
const FIXTURE_GATEWAY: Uuid = Uuid::from_u128(0xF000_0000_0000_7000_8000_0000_0000_0002);
const FIXTURE_VERSION: Uuid = Uuid::from_u128(0xF000_0000_0000_7000_8000_0000_0000_0003);
const FIXTURE_ENVIRONMENT: Uuid = Uuid::from_u128(0xF000_0000_0000_7000_8000_0000_0000_0004);
const FIXTURE_RAIL: Uuid = Uuid::from_u128(0xF000_0000_0000_7000_8000_0000_0000_0005);
const FIXTURE_ROUTE: Uuid = Uuid::from_u128(0xF000_0000_0000_7000_8000_0000_0000_0006);
const FIXTURE_CREDENTIAL: Uuid = Uuid::from_u128(0xF000_0000_0000_7000_8000_0000_0000_0007);
const FIXTURE_SOURCE: Uuid = Uuid::from_u128(0xF000_0000_0000_7000_8000_0000_0000_0008);
const FIXTURE_SETTING: Uuid = Uuid::from_u128(0xF000_0000_0000_7000_8000_0000_0000_0009);

fn database_url() -> Option<String> {
    if std::env::var("SYNTHETIC_SEED_DB_TESTS").ok().as_deref() != Some("1") {
        return None;
    }
    std::env::var("SYNTHETIC_SEED_DATABASE_URL")
        .ok()
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .filter(|value| !value.trim().is_empty())
}

fn fixed_now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 28)
        .and_then(|date| date.and_hms_opt(12, 0, 0))
        .expect("valid fixed date")
}

async fn cleanup(pool: &PgPool, prefix: &str) -> Result<(), sqlx::Error> {
    let like = format!("{prefix}%");
    // `journal_entries`, `journal_lines` and `audit_log` are append-only; the scratch database runs
    // as the superuser and the test sets the maintenance GUC for the cleanup transaction only.
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL pgw.ledger_maintenance = 'on'")
        .execute(&mut *tx)
        .await?;
    let statements: &[&str] = &[
        "DELETE FROM kyb_revalidation_requests WHERE merchant_id::text LIKE $1 OR id::text LIKE $1",
        "DELETE FROM detail_change_logs WHERE id::text LIKE $1",
        "DELETE FROM audit_log WHERE id::text LIKE $1",
        "DELETE FROM notifications WHERE id::text LIKE $1",
        "DELETE FROM operator_cases WHERE id::text LIKE $1",
        "DELETE FROM regulatory_reports WHERE id::text LIKE $1",
        "DELETE FROM cashout_requests WHERE id::text LIKE $1",
        "DELETE FROM adjustments WHERE id::text LIKE $1",
        "DELETE FROM disputes WHERE id::text LIKE $1",
        "DELETE FROM aml_cases WHERE id::text LIKE $1",
        "DELETE FROM aml_screening_matches WHERE id::text LIKE $1",
        "DELETE FROM aml_screenings WHERE id::text LIKE $1",
        "DELETE FROM reconciliation_items WHERE id::text LIKE $1",
        "DELETE FROM reconciliation_runs WHERE id::text LIKE $1",
        "DELETE FROM aml_rules WHERE id::text LIKE $1",
        "DELETE FROM velocity_rules WHERE id::text LIKE $1",
        "DELETE FROM journal_lines WHERE id::text LIKE $1",
        "DELETE FROM inbound_events WHERE id::text LIKE $1",
        "DELETE FROM attempt_step_logs WHERE id::text LIKE $1",
        "DELETE FROM payment_attempts WHERE id::text LIKE $1",
        "DELETE FROM journal_entries WHERE id::text LIKE $1",
        "DELETE FROM attempt_groups WHERE id::text LIKE $1",
        "DELETE FROM payment_links WHERE id::text LIKE $1",
        "DELETE FROM statement_sources WHERE id::text LIKE $1",
        "DELETE FROM gateway_health_samples WHERE id::text LIKE $1",
        "DELETE FROM gateway_version_evidence WHERE id::text LIKE $1",
        "DELETE FROM confirmation_channels WHERE id::text LIKE $1",
        "DELETE FROM gateway_settings WHERE id::text LIKE $1",
        "DELETE FROM gateway_auth WHERE id::text LIKE $1",
        "DELETE FROM gateway_environments WHERE id::text LIKE $1",
        "DELETE FROM gateway_versions WHERE id::text LIKE $1",
        "DELETE FROM credential_sets WHERE id::text LIKE $1",
        "DELETE FROM commission_profiles WHERE id::text LIKE $1",
        "DELETE FROM pos_screens WHERE id::text LIKE $1",
        "DELETE FROM pos_terminals WHERE id::text LIKE $1",
        "DELETE FROM access_token_ips WHERE id::text LIKE $1",
        "DELETE FROM access_tokens WHERE id::text LIKE $1",
        "DELETE FROM applications WHERE id::text LIKE $1",
        "DELETE FROM wallets WHERE id::text LIKE $1",
        "DELETE FROM gl_shard_checkpoints WHERE gl_account_id::text LIKE $1",
        "DELETE FROM gl_account_shards WHERE gl_account_id::text LIKE $1",
        "DELETE FROM gl_accounts WHERE id::text LIKE $1",
        "DELETE FROM beneficial_owners WHERE id::text LIKE $1",
        "DELETE FROM kyb_documents WHERE id::text LIKE $1 OR merchant_id::text LIKE $1",
        "DELETE FROM join_requests WHERE id::text LIKE $1",
        "DELETE FROM user_identities WHERE id::text LIKE $1",
        "DELETE FROM approval_requests WHERE id::text LIKE $1",
        "DELETE FROM users WHERE id::text LIKE $1",
        "DELETE FROM merchants WHERE id::text LIKE $1",
    ];
    for statement in statements {
        sqlx::query(*statement)
            .bind(&like)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "DELETE FROM platform_settings WHERE scope = 'SYNTHETIC_SEED' AND key LIKE 'synthetic.seed.completed:%'",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

pub(crate) async fn ensure_fixture(pool: &PgPool) -> Result<(), sqlx::Error> {
    // The synthetic fixture exercises an attested testing-server Live plane: converge the
    // owner-maintained testing policy flag before inserting the emulated baseline gateway.
    sqlx::query(
        "UPDATE system_execution_plane SET allow_fake_rails = true WHERE id = 1 AND plane = 'LIVE'",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        r#"INSERT INTO users
             (id, created_at, updated_at, merchant_id, email, phone, password_hash, role,
              authorities_map, app_scope_ids, is_maker, is_checker, mfa_required,
              mfa_secret_ciphertext, invitation_token_hash, invitation_expires_at, invited_by,
              status, academy_progress_json)
           VALUES ($1, now(), now(), NULL, 'fixture-admin@synthetic.test', NULL, NULL,
                   'GATEWAY_ADMIN'::"UserRole", '["gateway:read"]'::jsonb, NULL, true, false,
                   false, NULL, NULL, NULL, NULL, 'ACTIVE'::"UserStatus", NULL)
           ON CONFLICT (email) DO NOTHING"#,
    )
    .bind(FIXTURE_USER)
    .execute(pool)
    .await?;
    sqlx::query(
        r#"INSERT INTO gateways
             (id, created_at, updated_at, code, name, operator, country, aliases, kind, status,
              verification_state, risk_class, metadata, provider_family, provider_source,
              provider_environment, provenance, contract_version)
           VALUES ($1, now(), now(), 'synthseedfixture', 'Synthetic Seeder Fixture', 'Synthetic',
                   'LY', '[]'::jsonb, 'DIRECT'::"GatewayKind", 'LIVE'::"GatewayStatus",
                   'VERIFIED'::"GatewayVerificationState", 'NORMAL'::"GatewayRiskClass",
                   '{}'::jsonb, 'synthseedfixture', 'EMULATED_FAKE_RAILS'::"ProviderSource",
                   'EMULATOR'::"ProviderEnvironment", 'EMULATOR_FIXTURE', 'v1')
           ON CONFLICT (code) DO NOTHING"#,
    )
    .bind(FIXTURE_GATEWAY)
    .execute(pool)
    .await?;
    sqlx::query(
        r#"INSERT INTO gateway_versions
             (id, created_at, updated_at, gateway_id, version_number, snapshot_ciphertext,
              content_hash, state, created_by, approval_request_id, change_note, rollback_version_id)
           VALUES ($1, now(), now(), $2, 1, '{}', $3, 'LIVE'::"GatewayVersionState", $4, NULL, NULL, NULL)
           ON CONFLICT (gateway_id, version_number) DO NOTHING"#,
    )
    .bind(FIXTURE_VERSION)
    .bind(FIXTURE_GATEWAY)
    .bind("f".repeat(64))
    .bind(FIXTURE_USER)
    .execute(pool)
    .await?;
    sqlx::query(
        "UPDATE gateways SET active_version_id = $2 WHERE id = $1 AND active_version_id IS NULL",
    )
    .bind(FIXTURE_GATEWAY)
    .bind(FIXTURE_VERSION)
    .execute(pool)
    .await?;
    sqlx::query(
        r#"INSERT INTO gateway_environments
             (id, created_at, updated_at, gateway_version_id, env, base_urls, allowed_hosts,
              inbound_ip_allowlist, outbound_egress_ips, enabled)
           VALUES ($1, now(), now(), $2, 'LIVE'::"GatewayEnvironmentType",
                   '{"api":"http://127.0.0.1:8444/rails/synthseedfixture"}'::jsonb,
                   '["127.0.0.1"]'::jsonb, '["127.0.0.1/32"]'::jsonb, '[]'::jsonb, true)
           ON CONFLICT (gateway_version_id, env) DO NOTHING"#,
    )
    .bind(FIXTURE_ENVIRONMENT)
    .bind(FIXTURE_VERSION)
    .execute(pool)
    .await?;
    sqlx::query(
        r#"INSERT INTO rails
             (id, created_at, updated_at, code, name_ar, name_en, collection_mode, sub_modes,
              currency, min_amount, max_amount, display_order, blocked, capabilities, metadata)
           VALUES ($1, now(), now(), 'synthseedfixture', 'Synth Fixture', 'Synth Fixture',
                   'OTP_PULL'::"CollectionMode", NULL, 'LYD', 0, NULL, 0, false, '[]'::jsonb, '{}'::jsonb)
           ON CONFLICT (code) DO NOTHING"#,
    )
    .bind(FIXTURE_RAIL)
    .execute(pool)
    .await?;
    sqlx::query(
        r#"INSERT INTO rail_routes
             (id, created_at, updated_at, rail_id, gateway_id, credential_policy, priority,
              routing_strategy, weight, cost_model, mismatch_policy, min_amount, max_amount,
              status, health_state, scope)
           VALUES ($1, now(), now(), $2, $3, 'PLATFORM'::"CredentialPolicy", 0,
                   'EFFECTIVE_COST'::"RoutingStrategy", 100,
                   '{"flat":"0.5000","percent":"1.0"}'::jsonb, '{}'::jsonb, 0, NULL,
                   'ACTIVE'::"RouteStatus", 'HEALTHY'::"HealthState", '{}'::jsonb)
           ON CONFLICT (id) DO NOTHING"#,
    )
    .bind(FIXTURE_ROUTE)
    .bind(FIXTURE_RAIL)
    .bind(FIXTURE_GATEWAY)
    .execute(pool)
    .await?;
    sqlx::query(
        r#"INSERT INTO credential_sets
             (id, created_at, updated_at, gateway_id, env, owner_type, owner_merchant_id,
              external_merchant_id, settlement_target, entries_ciphertext, mtls_cert_ciphertext,
              status, last_verified_at, expires_at)
           VALUES ($1, now(), now(), $2, 'LIVE'::"GatewayEnvironmentType",
                   'PLATFORM'::"CredentialOwnerType", NULL, 'fixture-platform',
                   'PLATFORM_CLEARING'::"SettlementTarget", '[]'::jsonb, NULL,
                   'VERIFIED'::"CredentialStatus", now(), NULL)
           ON CONFLICT (gateway_id, env, external_merchant_id) DO NOTHING"#,
    )
    .bind(FIXTURE_CREDENTIAL)
    .bind(FIXTURE_GATEWAY)
    .execute(pool)
    .await?;
    sqlx::query(
        r#"INSERT INTO statement_sources
             (id, created_at, updated_at, gateway_id, type, schedule_cron, parser_config,
              settlement_lag_days, dedupe_key_template)
           VALUES ($1, now(), now(), $2, 'API'::"StatementSourceType", '0 6 * * *',
                   '{"format":"CSV"}'::jsonb, 1, '{provider_reference}')
           ON CONFLICT (id) DO NOTHING"#,
    )
    .bind(FIXTURE_SOURCE)
    .bind(FIXTURE_GATEWAY)
    .execute(pool)
    .await?;
    sqlx::query(
        r#"INSERT INTO platform_settings
             (id, created_at, updated_at, key, scope, value_json, version, source, effective_from)
           VALUES ($1, now(), now(), 'onboarding.required_documents', 'PLATFORM',
                   '{"default":["COMMERCIAL_REGISTRY","TAX_CERTIFICATE","BANK_LETTER","PROOF_OF_ADDRESS"]}'::jsonb,
                   1, 'SEED', now())
           ON CONFLICT (key, scope, version) DO NOTHING"#,
    )
    .bind(FIXTURE_SETTING)
    .execute(pool)
    .await?;
    Ok(())
}

fn options(namespace: &str, seed_key: &str) -> SyntheticSeedOptions {
    let mut volumes = scaled_volumes(PROFILES.compact, 16, 80);
    volumes.years_span = 0.25;
    // Exercise generators 06-09 as well: reconciliation, disputes, cash-outs, approvals, AML
    // queues and the operator-case queue.
    volumes.reconciliation_runs = 6;
    volumes.reconciliation_items = 120;
    volumes.disputes = 8;
    volumes.adjustments = 20;
    volumes.cashouts = 8;
    volumes.aml_screenings = 30;
    volumes.aml_cases = 6;
    volumes.operator_cases = 24;
    volumes.approval_requests = 10;
    SyntheticSeedOptions {
        profile: SyntheticProfile::Compact,
        seed_key: seed_key.to_string(),
        namespace: namespace.to_string(),
        years_span: None,
        volumes: Some(volumes),
        now: Some(fixed_now()),
        safety: SafetyConfig {
            testing_server: true,
            fake_rails_enabled: true,
            fake_rails_public_base_url: Some("http://127.0.0.1:8444".to_string()),
            node_env_production: false,
            deployment_environment: pg_provider_policy::DeploymentEnvironment::Test,
            execution_plane: pg_provider_policy::ExecutionPlane::Live,
            fake_rails_allowed_hosts: vec!["127.0.0.1".to_string()],
            fake_rails_seeder_token: Some("test-token".to_string()),
            live_handshake: false,
        },
        skip_fake_rails_sync: true,
        verbose: false,
        plaintext: false,
        reset_marker: false,
        finalize_existing: false,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compact_fixture_is_gapless_idempotent_and_audited() {
    let Some(url) = database_url() else {
        eprintln!(
            "synthetic seeder DB tests skipped (SYNTHETIC_SEED_DB_TESTS/DATABASE_URL not set)"
        );
        return;
    };
    let pool = sqlx::PgPool::connect(&url)
        .await
        .expect("connect to the synthetic-seeder test database");
    // The object-storage enrichment needs a real vault client. The scratch test uses the local
    // filesystem backend under an isolated temporary root and an explicit development keyring.
    let vault_root =
        std::env::temp_dir().join(format!("pg-synthetic-vault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault_root);
    std::env::set_var("OBJECT_STORAGE_ROOT_DIR", &vault_root);
    std::env::set_var(
        "OBJECT_STORAGE_KEK_KEYRING",
        format!("v1:{}", "11".repeat(32)),
    );
    std::env::remove_var("OBJECT_STORAGE_DAEMON_URL");
    if std::env::var("KMS_MASTER_KEY").is_err() {
        // Deterministic test key: the Vault derives every key id from it (HKDF).
        std::env::set_var("KMS_MASTER_KEY", "0123456789abcdef0123456789abcdef");
    }
    ensure_fixture(&pool).await.expect("baseline fixture");

    let namespace = "synthdbtest";
    let seed_key = "db-test-seed";
    let prefix = {
        // The id factory prefix is deterministic; compute it without generating rows.
        let factory = crate::synthetic_seed::ids::IdFactory::new(namespace, seed_key);
        factory.prefix().to_string()
    };
    cleanup(&pool, &prefix)
        .await
        .expect("cleanup the previous run");

    let options = options(namespace, seed_key);
    let first = run(&pool, &options).await.expect("first synthetic run");
    assert!(!first.skipped, "the first run must generate");
    assert!(first.attempts > 0, "the fixture must generate attempts");
    assert!(
        first.journal_lines > 0,
        "the fixture must post ledger lines"
    );
    assert!(first.merchants > 0);
    assert_eq!(first.drift, Decimal::ZERO);
    assert_eq!(first.ledger_drift, "0.0000");
    assert_eq!(first.unbalanced_entries, 0);
    assert_eq!(first.invariant_violations, 0);
    assert_eq!(first.database_violations, 0);
    assert_eq!(first.fake_rails_transactions, 0);

    // Per-shard gaplessness: line_seq == count, min seq 1, max == count, distinct == count.
    let bad_shards: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*)::bigint FROM (
             SELECT gl_account_id, shard_id FROM journal_lines
             WHERE id::text LIKE $1
             GROUP BY gl_account_id, shard_id
             HAVING MIN(shard_seq) <> 1 OR MAX(shard_seq) <> COUNT(*)
                 OR COUNT(DISTINCT shard_seq) <> COUNT(*)
           ) t"#,
    )
    .bind(format!("{prefix}%"))
    .fetch_one(&pool)
    .await
    .expect("shard query");
    assert_eq!(bad_shards, 0, "every shard sequence must be gapless");

    let shard_mismatch: i64 = sqlx::query_scalar(
        r#"SELECT COUNT(*)::bigint FROM gl_account_shards s
           JOIN (
             SELECT gl_account_id, shard_id, COUNT(*)::bigint AS n
             FROM journal_lines WHERE id::text LIKE $1
             GROUP BY gl_account_id, shard_id
           ) l ON l.gl_account_id = s.gl_account_id AND l.shard_id = s.shard_id
           WHERE s.gl_account_id::text LIKE $1 AND s.line_seq <> l.n"#,
    )
    .bind(format!("{prefix}%"))
    .fetch_one(&pool)
    .await
    .expect("shard balance query");
    assert_eq!(
        shard_mismatch, 0,
        "shard line_seq must equal its line count"
    );

    let row: (i64, i64, i64, i64) = sqlx::query_as(
        r#"SELECT
             COUNT(*) FILTER (WHERE status IN ('SUCCEEDED','REFUNDED','PARTIALLY_REFUNDED','DISPUTED')
                              AND ledger_entry_id IS NULL)::bigint,
             COUNT(*) FILTER (WHERE status IN ('CREATED','INITIATING','AWAITING_CUSTOMER','AUTHORIZING','VERIFYING','UNKNOWN')
                              AND terminal_at IS NOT NULL)::bigint,
             COUNT(*) FILTER (WHERE status NOT IN ('CREATED','INITIATING','AWAITING_CUSTOMER','AUTHORIZING','VERIFYING','UNKNOWN',
                                                   'SUCCEEDED','FAILED','EXPIRED','CANCELLED','BLOCKED','REFUNDED','PARTIALLY_REFUNDED','DISPUTED'))::bigint,
             COUNT(*) FILTER (WHERE created_at > $2::timestamp)::bigint
           FROM payment_attempts WHERE id::text LIKE $1"#,
    )
    .bind(format!("{prefix}%"))
    .bind(fixed_now())
    .fetch_one(&pool)
    .await
    .expect("lifecycle query");
    assert_eq!(row.0, 0, "settled attempts need a ledger entry");
    assert_eq!(row.1, 0, "in-flight attempts must not be terminal");
    assert_eq!(row.2, 0, "unknown attempt statuses");
    assert_eq!(row.3, 0, "attempts cannot be dated in the future");

    // Generators 06-09 must really be in the database, not only in the dataset.
    let new_tables: [(&str, &str); 8] = [
        ("approvalRequests", "approval_requests"),
        ("amlScreenings", "aml_screenings"),
        ("reconciliationRuns", "reconciliation_runs"),
        ("disputes", "disputes"),
        ("cashoutRequests", "cashout_requests"),
        ("operatorCases", "operator_cases"),
        ("auditLogs", "audit_log"),
        ("notifications", "notifications"),
    ];
    for (collection, table) in new_tables {
        let expected = first.counts.get(collection).copied().unwrap_or(0);
        assert!(expected > 0, "{collection} must be generated by the slice");
        let sql = format!("SELECT COUNT(*)::bigint FROM \"{table}\" WHERE id::text LIKE $1");
        let actual: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(format!("{prefix}%"))
            .fetch_one(&pool)
            .await
            .expect("new-table count");
        assert_eq!(
            actual.max(0) as u64,
            expected,
            "{table} rows must equal the dataset"
        );
    }
    let maker_checker: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM approval_requests           WHERE id::text LIKE $1 AND checker_user_id IS NOT NULL             AND checker_user_id = maker_user_id",
    )
    .bind(format!("{prefix}%"))
    .fetch_one(&pool)
    .await
    .expect("maker-checker query");
    assert_eq!(maker_checker, 0, "no approval may have maker = checker");
    let unexplained: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM reconciliation_items           WHERE id::text LIKE $1 AND result <> 'MATCHED' AND operator_case_id IS NULL",
    )
    .bind(format!("{prefix}%"))
    .fetch_one(&pool)
    .await
    .expect("reconciliation case query");
    assert_eq!(
        unexplained, 0,
        "every non-MATCHED statement line needs an operator case"
    );
    let unsealed_reports: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM regulatory_reports           WHERE id::text LIKE $1 AND payload_ciphertext NOT LIKE 'reporting-payload:%'",
    )
    .bind(format!("{prefix}%"))
    .fetch_one(&pool)
    .await
    .expect("regulatory report cipher query");
    assert_eq!(unsealed_reports, 0, "STR payloads must be Vault-sealed");
    let unsealed_notices: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM notifications           WHERE id::text LIKE $1 AND address_ciphertext NOT LIKE 'notification-address:%'",
    )
    .bind(format!("{prefix}%"))
    .fetch_one(&pool)
    .await
    .expect("notification cipher query");
    assert_eq!(
        unsealed_notices, 0,
        "notification addresses must be Vault-sealed"
    );
    let missing_documents: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM kyb_documents           WHERE merchant_id::text LIKE $1 AND storage_object_id IS NULL",
    )
    .bind(format!("{prefix}%"))
    .fetch_one(&pool)
    .await
    .expect("KYB storage query");
    assert_eq!(
        missing_documents, 0,
        "every KYB document must be in the vault"
    );
    let missing_statements: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM reconciliation_runs           WHERE id::text LIKE $1 AND storage_object_id IS NULL",
    )
    .bind(format!("{prefix}%"))
    .fetch_one(&pool)
    .await
    .expect("statement storage query");
    assert_eq!(
        missing_statements, 0,
        "every statement run must be in the vault"
    );
    let staging: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM storage_objects           WHERE metadata->>'synthetic' = 'true' AND status = 'STAGING'",
    )
    .fetch_one(&pool)
    .await
    .expect("vault staging query");
    assert_eq!(staging, 0, "no synthetic object may stay in STAGING");
    let scheduled: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM merchants           WHERE id::text LIKE $1 AND status = 'ACTIVE' AND next_kyb_review_at IS NULL",
    )
    .bind(format!("{prefix}%"))
    .fetch_one(&pool)
    .await
    .expect("KYB review query");
    assert_eq!(
        scheduled, 0,
        "every ACTIVE merchant needs its next review date"
    );
    assert!(
        first.reconciliation_statements > 0,
        "the reconciliation statements must be attached"
    );
    assert!(
        first.kyb_enrichment.documents > 0,
        "the KYB documents must be enriched"
    );
    assert!(
        first.kyb_enrichment.merchants_scheduled > 0,
        "the KYB review dates must be scheduled"
    );
    let count = |name: &str| first.counts.get(name).copied().unwrap_or(0);
    eprintln!(
        "synthetic seed: attempts={} lines={} merchants={} runs={} items={} disputes={} \
         cashouts={} adjustments={} approvals={} screenings={} amlCases={} operatorCases={} \
         reports={} notifications={} audit={} changeLogs={} kybDocs={} kybOwners={} \
         revalidations={} reviewDates={} statements={}",
        first.attempts,
        first.journal_lines,
        first.merchants,
        count("reconciliationRuns"),
        count("reconciliationItems"),
        count("disputes"),
        count("cashoutRequests"),
        count("adjustments"),
        count("approvalRequests"),
        count("amlScreenings"),
        count("amlCases"),
        count("operatorCases"),
        count("regulatoryReports"),
        count("notifications"),
        count("auditLogs"),
        count("detailChangeLogs"),
        first.kyb_enrichment.documents,
        first.kyb_enrichment.owner_documents,
        first.kyb_enrichment.revalidations,
        first.kyb_enrichment.merchants_scheduled,
        first.reconciliation_statements,
    );

    // A second run with the same key is a no-op and must not double the ledger.
    let lines_before: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM journal_lines WHERE id::text LIKE $1")
            .bind(format!("{prefix}%"))
            .fetch_one(&pool)
            .await
            .expect("line count");
    let second = run(&pool, &options).await.expect("second synthetic run");
    assert!(
        second.skipped,
        "the completed marker must skip the second run"
    );
    let lines_after: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM journal_lines WHERE id::text LIKE $1")
            .bind(format!("{prefix}%"))
            .fetch_one(&pool)
            .await
            .expect("line count");
    assert_eq!(
        lines_before, lines_after,
        "the second run must not write rows"
    );

    // Clean up so the suite can run again against the same database (an operator inspecting the
    // slice can keep it with SYNTHETIC_SEED_KEEP_DB_TEST_ROWS=1 and run the test again to clean).
    if std::env::var("SYNTHETIC_SEED_KEEP_DB_TEST_ROWS").is_err() {
        cleanup(&pool, &prefix).await.expect("cleanup");
    }
    pool.close().await;
    let _ = std::fs::remove_dir_all(&vault_root);
}
