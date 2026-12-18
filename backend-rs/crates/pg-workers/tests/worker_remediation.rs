//! A14 worker/inbound/reconciliation remediation regression tests (PostgreSQL-backed).
//!
//! Run with `PG_TEST_DATABASE_URL=postgresql://postgres@127.0.0.1:55434/worker_fix_test
//! REQUIRE_DB_TESTS=1 cargo test -p pg-workers --test worker_remediation`.
//! Tests skip cleanly when no database is reachable, like the other `pg-workers` DB suites.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{Duration as ChronoDuration, NaiveDateTime, Utc};
use pg_domain_ledger::AccountType;
use pg_ledger::{
    post_entry, AccountSelector, JournalTemplate, LedgerLineTemplate, PostContext, PostOptions,
};
use pg_workers::db::{now_tz, now_utc, APPEND_ONLY_CLEANUP_SQL};
use pg_workers::expiry::{ExpirySweeperConfig, ExpirySweeperWorker};
use pg_workers::expiry::{InquiryOutcome, InquiryPort};
use pg_workers::inbox::{
    InboundError, InboundEventHandler, InboundEventRow, InboundEventV2Row, InboundInboxWorker,
    InboundOutcome, InboxConfig, V2DrainPolicy,
};
use pg_workers::lifecycle_workers::{
    BackgroundJobConfig, BackgroundJobHandler, BackgroundJobHandlers, BackgroundJobRow,
    BackgroundJobWorker, ObjectReader, PostingContext, ReconciliationHandlerConfig,
    ReconciliationJobHandler, ScenarioPoster,
};
use pg_workers::poll::{PollConfig, PollWorker};
use pg_workers::runtime::WorkerError;
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tokio::sync::Notify;
use uuid::Uuid;

const DEFAULT_TEST_DATABASE_URL: &str = "postgresql://postgres@127.0.0.1:55434/worker_fix_test";

async fn test_pool() -> Option<PgPool> {
    let url = std::env::var("PG_TEST_DATABASE_URL")
        .unwrap_or_else(|_| DEFAULT_TEST_DATABASE_URL.to_owned());
    let attempt = async {
        PgPool::connect(&url)
            .await
            .map_err(|error| error.to_string())
    };
    match tokio::time::timeout(Duration::from_secs(3), attempt).await {
        Ok(Ok(pool)) => Some(pool),
        _ => {
            eprintln!("skip: PostgreSQL not reachable at {url}");
            if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}");
            }
            None
        }
    }
}

async fn cleanup(pool: &PgPool, statements: &[(&str, Vec<Uuid>)]) {
    let Ok(mut tx) = pool.begin().await else {
        return;
    };
    let _ = sqlx::query(APPEND_ONLY_CLEANUP_SQL).execute(&mut *tx).await;
    for (sql, ids) in statements {
        if ids.is_empty() {
            continue;
        }
        if let Err(error) = sqlx::query(sqlx::AssertSqlSafe(*sql))
            .bind(ids)
            .execute(&mut *tx)
            .await
        {
            eprintln!("cleanup failed for {sql}: {error}");
        }
    }
    let _ = tx.commit().await;
}

async fn cleanup_text(pool: &PgPool, statements: &[(&str, String)]) {
    let Ok(mut tx) = pool.begin().await else {
        return;
    };
    let _ = sqlx::query(APPEND_ONLY_CLEANUP_SQL).execute(&mut *tx).await;
    for (sql, value) in statements {
        if let Err(error) = sqlx::query(sqlx::AssertSqlSafe(*sql))
            .bind(value)
            .execute(&mut *tx)
            .await
        {
            eprintln!("cleanup failed for {sql}: {error}");
        }
    }
    let _ = tx.commit().await;
}

fn random_currency() -> String {
    // UUID v7's leading bytes are a timestamp; use the trailing random bytes and the Q/X/Z prefix
    // so the code cannot collide with the seeded currencies or another scene in the same test.
    let seed = Uuid::now_v7();
    let bytes = seed.as_bytes();
    format!(
        "{}{}{}",
        ['Q', 'X', 'Z'][(bytes[15] as usize) % 3],
        (b'A' + (bytes[14] % 26)) as char,
        (b'A' + (bytes[13] % 26)) as char
    )
}

struct Scene {
    gateway: Uuid,
    version: Uuid,
    credential_set: Uuid,
    rail: Uuid,
    route: Uuid,
    commission: Uuid,
    merchant: Uuid,
    wallet: Uuid,
    wallet_gl: Uuid,
    application: Uuid,
    user: Uuid,
    currency: String,
}

async fn seed_scene(pool: &PgPool) -> Scene {
    let suffix = Uuid::now_v7().to_string();
    let currency = random_currency();
    let now = now_utc();
    sqlx::query("INSERT INTO currencies (code, minor_unit, active) VALUES ($1, 4, true) ON CONFLICT (code) DO NOTHING")
        .bind(&currency)
        .execute(pool)
        .await
        .expect("currency");
    let user = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, created_at, updated_at, email, role, authorities_map, is_maker, is_checker, mfa_required, status)
         VALUES ($1, now(), now(), $2, 'COMPLIANCE'::\"UserRole\", '{}'::jsonb, true, true, false, 'ACTIVE')",
    )
    .bind(user)
    .bind(format!("fixture-{suffix}@example.test"))
    .execute(pool)
    .await
    .expect("user");
    let merchant = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO merchants (id, created_at, updated_at, legal_name, trade_name, onboarding_channel, country)
         VALUES ($1, now(), now(), $2, $2, 'SELF_SERVICE', 'LY')",
    )
    .bind(merchant)
    .bind(format!("Worker Test Merchant {suffix}"))
    .execute(pool)
    .await
    .expect("merchant");
    let wallet_gl = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, owner_id, currency, shard_count)
         VALUES ($1, now(), now(), 'MERCHANT_WALLET', $2, $3, 1)",
    )
    .bind(wallet_gl)
    .bind(merchant.to_string())
    .bind(&currency)
    .execute(pool)
    .await
    .expect("wallet gl");
    let wallet = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO wallets (id, created_at, updated_at, merchant_id, gl_account_id, currency, status)
         VALUES ($1, now(), now(), $2, $3, $4, 'ACTIVE')",
    )
    .bind(wallet)
    .bind(merchant)
    .bind(wallet_gl)
    .bind(&currency)
    .execute(pool)
    .await
    .expect("wallet");
    let application = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO applications (id, created_at, updated_at, merchant_id, name, assigned_wallet_id, status)
         VALUES ($1, now(), now(), $2, $3, $4, 'ACTIVE')",
    )
    .bind(application)
    .bind(merchant)
    .bind(format!("Worker App {suffix}"))
    .bind(wallet)
    .execute(pool)
    .await
    .expect("application");
    let gateway = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gateways (id, created_at, updated_at, code, name, operator, aliases, kind, status)
         VALUES ($1, now(), now(), $2, $2, 'TEST', '[]'::jsonb, 'DIRECT'::\"GatewayKind\", 'LIVE'::\"GatewayStatus\")",
    )
    .bind(gateway)
    .bind(format!("WG-{suffix}"))
    .execute(pool)
    .await
    .expect("gateway");
    let version = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gateway_versions (id, created_at, updated_at, gateway_id, version_number,
                                       snapshot_ciphertext, content_hash, state, created_by)
         VALUES ($1, now(), now(), $2, 1, '', $3, 'LIVE'::\"GatewayVersionState\", $4)",
    )
    .bind(version)
    .bind(gateway)
    .bind(format!("{:0>64}", suffix.replace('-', "")))
    .bind(user)
    .execute(pool)
    .await
    .expect("gateway version");
    let credential_set = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO credential_sets (id, created_at, updated_at, gateway_id, env, owner_type,
                                      settlement_target, entries_ciphertext, status)
         VALUES ($1, now(), now(), $2, 'LIVE'::\"GatewayEnvironmentType\", 'PLATFORM'::\"CredentialOwnerType\",
                 'PLATFORM_CLEARING'::\"SettlementTarget\", '[]'::jsonb, 'VERIFIED'::\"CredentialStatus\")",
    )
    .bind(credential_set)
    .bind(gateway)
    .execute(pool)
    .await
    .expect("credential set");
    let rail = Uuid::now_v7();
    let rail_code = format!("rail-{suffix}");
    sqlx::query(
        "INSERT INTO rails (id, created_at, updated_at, code, name_ar, name_en, collection_mode, currency, capabilities)
         VALUES ($1, now(), now(), $2, 'اختبار', 'Worker rail', 'OTP_PULL'::\"CollectionMode\", $3, '{}'::jsonb)",
    )
    .bind(rail)
    .bind(&rail_code)
    .bind(&currency)
    .execute(pool)
    .await
    .expect("rail");
    let route = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO rail_routes (id, created_at, updated_at, rail_id, gateway_id, credential_policy,
                                  cost_model, mismatch_policy, scope)
         VALUES ($1, now(), now(), $2, $3, 'PLATFORM'::\"CredentialPolicy\", '{}'::jsonb, '{}'::jsonb, '{}'::jsonb)",
    )
    .bind(route)
    .bind(rail)
    .bind(gateway)
    .execute(pool)
    .await
    .expect("route");
    let commission = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO commission_profiles (id, created_at, updated_at, rail_code, calc_type,
                                          fee_bearer_default, rounding_mode, effective_from)
         VALUES ($1, now(), now(), $2, 'PERCENTAGE'::\"CommissionCalcType\",
                 'MERCHANT_ABSORBS'::\"FeeBearer\", 'HALF_UP', $3)",
    )
    .bind(commission)
    .bind(&rail_code)
    .bind(now - ChronoDuration::days(1))
    .execute(pool)
    .await
    .expect("commission profile");
    Scene {
        gateway,
        version,
        credential_set,
        rail,
        route,
        commission,
        merchant,
        wallet,
        wallet_gl,
        application,
        user,
        currency,
    }
}

struct AttemptFixture {
    attempt: Uuid,
    link: Uuid,
}

#[allow(clippy::too_many_arguments)]
async fn add_attempt(
    pool: &PgPool,
    scene: &Scene,
    reference: &str,
    provider_reference: Option<&str>,
    status: &str,
    fee: Decimal,
    requested: Decimal,
    settled: Decimal,
    expires_at: NaiveDateTime,
    grace_expires_at: NaiveDateTime,
    next_check_at: Option<NaiveDateTime>,
) -> AttemptFixture {
    let now = now_utc();
    let link = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO payment_links (id, created_at, updated_at, key, application_id, wallet_id,
                                    amount, currency, fee_bearer, state, use_count, confirmed_count,
                                    active_locked_count, env, expires_at)
         VALUES ($1, now(), now(), $2, $3, $4, $5, $6, 'MERCHANT_ABSORBS'::\"FeeBearer\",
                 'PENDING'::\"PaymentLinkState\", 1, 0, 1, 'LIVE'::\"GatewayEnvironmentType\", $7)",
    )
    .bind(link)
    .bind(format!("wkr-{}", Uuid::now_v7().simple()))
    .bind(scene.application)
    .bind(scene.wallet)
    .bind(requested)
    .bind(&scene.currency)
    .bind(now + ChronoDuration::hours(1))
    .execute(pool)
    .await
    .expect("link");
    let group = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO attempt_groups (id, created_at, updated_at, link_id, customer_fingerprint)
         VALUES ($1, now(), now(), $2, $3)",
    )
    .bind(group)
    .bind(link)
    .bind(format!("{:0>64}", Uuid::now_v7().simple()))
    .execute(pool)
    .await
    .expect("attempt group");
    let attempt = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO payment_attempts (
            id, created_at, updated_at, reference, link_id, attempt_group_id, application_id,
            merchant_id, rail_id, route_id, credential_set_id, gateway_version_id,
            commission_profile_id, env, mode, status, requested_amount, surcharge_amount,
            total_charged_amount, settled_amount, gateway_fee_amount, platform_commission_amount,
            net_merchant_amount, fee_bearer, settlement_target, currency, customer_fields_masked,
            context_ciphertext, expires_at, grace_expires_at, next_check_at, provider_reference,
            wallet_id, wallet_gl_account_id)
         VALUES ($1, $2, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12,
                 'LIVE'::\"GatewayEnvironmentType\", 'DIRECT', $13::\"AttemptStatus\", $14, 0,
                 $14, $15, $16, 3.0000, $14 - 3.0000, 'MERCHANT_ABSORBS'::\"FeeBearer\",
                 'PLATFORM_CLEARING'::\"SettlementTarget\", $17, '{}'::jsonb, '', $18, $19, $20,
                 $21, $22, $23)",
    )
    .bind(attempt)
    .bind(now)
    .bind(reference)
    .bind(link)
    .bind(group)
    .bind(scene.application)
    .bind(scene.merchant)
    .bind(scene.rail)
    .bind(scene.route)
    .bind(scene.credential_set)
    .bind(scene.version)
    .bind(scene.commission)
    .bind(status)
    .bind(requested)
    .bind(settled)
    .bind(fee)
    .bind(&scene.currency)
    .bind(expires_at)
    .bind(grace_expires_at)
    .bind(next_check_at)
    .bind(provider_reference)
    .bind(scene.wallet)
    .bind(scene.wallet_gl)
    .execute(pool)
    .await
    .expect("attempt");
    AttemptFixture { attempt, link }
}

async fn cleanup_scene(
    pool: &PgPool,
    scene: &Scene,
    attempts: &[AttemptFixture],
    extra: &[Vec<Uuid>],
) {
    let attempt_ids: Vec<Uuid> = attempts.iter().map(|attempt| attempt.attempt).collect();
    let link_ids: Vec<Uuid> = attempts.iter().map(|attempt| attempt.link).collect();
    let statements: Vec<(&str, Vec<Uuid>)> = [
        (
            "DELETE FROM outbox_events WHERE aggregate_id = ANY($1::uuid[]::text[])",
            attempt_ids.clone(),
        ),
        (
            "DELETE FROM audit_log WHERE entity_id = ANY($1::uuid[]::text[])",
            attempt_ids.clone(),
        ),
        (
            "DELETE FROM reconciliation_items WHERE attempt_id = ANY($1)",
            attempt_ids.clone(),
        ),
    ]
    .into_iter()
    .filter(|(_, ids)| !ids.is_empty())
    .collect();
    cleanup(pool, &statements).await;
    let _ = extra;
    cleanup(
        pool,
        &[
            (
                "DELETE FROM payment_attempts WHERE id = ANY($1)",
                attempt_ids.clone(),
            ),
            (
                "DELETE FROM attempt_groups WHERE link_id = ANY($1)",
                link_ids.clone(),
            ),
            (
                "DELETE FROM payment_links WHERE id = ANY($1)",
                link_ids.clone(),
            ),
            (
                "DELETE FROM applications WHERE id = ANY($1)",
                vec![scene.application],
            ),
            ("DELETE FROM wallets WHERE id = ANY($1)", vec![scene.wallet]),
            (
                "DELETE FROM gl_account_shards WHERE gl_account_id = ANY($1)",
                vec![scene.wallet_gl],
            ),
            (
                "DELETE FROM rm_ledger_daily_balances WHERE gl_account_id = ANY($1)",
                vec![scene.wallet_gl],
            ),
            (
                "DELETE FROM gl_accounts WHERE id = ANY($1)",
                vec![scene.wallet_gl],
            ),
            (
                "DELETE FROM commission_profiles WHERE id = ANY($1)",
                vec![scene.commission],
            ),
            (
                "DELETE FROM rail_routes WHERE id = ANY($1)",
                vec![scene.route],
            ),
            ("DELETE FROM rails WHERE id = ANY($1)", vec![scene.rail]),
            (
                "DELETE FROM credential_sets WHERE id = ANY($1)",
                vec![scene.credential_set],
            ),
            (
                "DELETE FROM gateway_versions WHERE id = ANY($1)",
                vec![scene.version],
            ),
            (
                "DELETE FROM gateways WHERE id = ANY($1)",
                vec![scene.gateway],
            ),
            (
                "DELETE FROM merchants WHERE id = ANY($1)",
                vec![scene.merchant],
            ),
            ("DELETE FROM users WHERE id = ANY($1)", vec![scene.user]),
        ],
    )
    .await;
    cleanup_text(
        pool,
        &[(
            "DELETE FROM currencies WHERE code = $1",
            scene.currency.clone(),
        )],
    )
    .await;
}

// ---------------------------------------------------------------------------------------------
// F1/F8 reconciliation handler tests
// ---------------------------------------------------------------------------------------------

struct RecordingPoster {
    calls: std::sync::Mutex<Vec<(String, String, Value, PostingContext)>>,
}

impl RecordingPoster {
    fn new() -> Self {
        Self {
            calls: std::sync::Mutex::new(Vec::new()),
        }
    }
    fn calls(&self) -> Vec<(String, String, Value, PostingContext)> {
        self.calls.lock().expect("lock").clone()
    }
}

#[async_trait]
impl ScenarioPoster for RecordingPoster {
    async fn post_scenario(
        &self,
        _conn: &mut sqlx::PgConnection,
        scenario: &str,
        reference_id: &str,
        values: &Value,
        context: &PostingContext,
    ) -> Result<Option<Uuid>, WorkerError> {
        self.calls.lock().expect("lock").push((
            scenario.to_owned(),
            reference_id.to_owned(),
            values.clone(),
            context.clone(),
        ));
        Ok(Some(Uuid::now_v7()))
    }
}

struct BytesReader(Vec<u8>);

#[async_trait]
impl ObjectReader for BytesReader {
    async fn read_internal(
        &self,
        _object_id: Uuid,
        _consumer: &str,
    ) -> Result<Vec<u8>, WorkerError> {
        Ok(self.0.clone())
    }
}

async fn seed_statement_source(
    pool: &PgPool,
    scene: &Scene,
    batch_net: bool,
    credential_set: Option<Uuid>,
) -> Uuid {
    let source = Uuid::now_v7();
    let parser = json!({
        "format": "CSV",
        "headerRow": true,
        "supportsBatchNet": batch_net,
        "currency": scene.currency,
        "columnsMap": {
            "ourReference": "ref",
            "providerReference": "prov",
            "batchReference": "batch",
            "amount": "amount",
            "fee": "fee",
            "currency": "ccy",
            "occurredAt": "when",
            "type": "type"
        }
    });
    sqlx::query(
        "INSERT INTO statement_sources (id, created_at, updated_at, gateway_id, type, parser_config,
                                        currency, env, credential_set_id)
         VALUES ($1, now(), now(), $2, 'UPLOAD'::\"StatementSourceType\", $3::jsonb, $4, 'LIVE', $5)",
    )
    .bind(source)
    .bind(scene.gateway)
    .bind(parser)
    .bind(&scene.currency)
    .bind(credential_set)
    .execute(pool)
    .await
    .expect("statement source");
    source
}

async fn seed_storage_object(pool: &PgPool) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO storage_objects (id, bucket, namespace, storage_key, status, sha256_hex,
                                      byte_size, chunk_size_bytes, chunk_count, detected_mime_type,
                                      wrapped_dek, dek_nonce, stream_nonce_prefix,
                                      uploaded_by_actor_type, uploaded_by_actor_id,
                                      required_authority, staging_expires_at, activated_at)
         VALUES ($1, 'HOT', 'RECON_STATEMENTS', $2, 'ACTIVE', $3, 1, 4096, 1, 'text/csv',
                 $4, $5, $6, 'ADMIN', 'worker-test', 'recon:write', now(), now())",
    )
    .bind(id)
    .bind(format!("worker-test/{id}.csv"))
    .bind(format!("{:0>64}", id.simple()))
    .bind(vec![0u8; 4])
    .bind(vec![0u8; 12])
    .bind(vec![0u8; 16])
    .execute(pool)
    .await
    .expect("storage object");
    id
}

async fn seed_run(pool: &PgPool, source: Uuid, object: Uuid, file_hash: &str) -> Uuid {
    let run = Uuid::now_v7();
    let now = now_utc();
    sqlx::query(
        "INSERT INTO reconciliation_runs (id, created_at, updated_at, statement_source_id,
                                          window_start, window_end, file_hash, stats_json,
                                          storage_object_id, auto_post)
         VALUES ($1, now(), now(), $2, $3, $4, $5, '{}'::jsonb, $6, true)",
    )
    .bind(run)
    .bind(source)
    .bind(now - ChronoDuration::days(1))
    .bind(now + ChronoDuration::days(1))
    .bind(file_hash)
    .bind(object)
    .execute(pool)
    .await
    .expect("reconciliation run");
    run
}

fn reconciliation_job(run: Uuid) -> BackgroundJobRow {
    BackgroundJobRow {
        id: Uuid::now_v7(),
        job_type: "RECONCILIATION_RUN".to_owned(),
        reference_type: "RECONCILIATION_RUN".to_owned(),
        reference_id: run.to_string(),
        payload_json: json!({}),
        attempts: 0,
        max_attempts: 5,
    }
}

#[tokio::test]
async fn reconciliation_batch_statement_posts_sweep_and_is_idempotent() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    let source = seed_statement_source(&pool, &scene, true, None).await;
    let object = seed_storage_object(&pool).await;
    let file_hash = format!("{:0>64}", Uuid::now_v7().simple());
    let run = seed_run(&pool, source, object, &file_hash).await;
    let market_ref = format!("PAY-{}", Uuid::now_v7().simple());
    let csv = format!(
        "ref,prov,batch,amount,fee,ccy,when,type\n{market_ref},PROV-X,BATCH-1,10.0000,0.5000,{},2026-12-01T10:00:00,SETTLEMENT\n",
        scene.currency
    );
    let poster = Arc::new(RecordingPoster::new());
    let mut config = ReconciliationHandlerConfig::new(pool.clone());
    config.object_reader = Some(Arc::new(BytesReader(csv.into_bytes())));
    config.fee_variance_poster = poster.clone();
    config.follow_up = false; // keep the item uncased so the replay re-attempts the sweep
    let handler = ReconciliationJobHandler::new(config);
    let job = reconciliation_job(run);
    handler.handle(&job).await.expect("ingest");

    let calls = poster.calls();
    assert_eq!(calls.len(), 1, "one settlement sweep posted");
    assert_eq!(calls[0].0, "SETTLEMENT_SWEEP");
    assert_eq!(
        calls[0].1,
        format!(
            "settlement:BATCH-1:{}:LIVE:-:{}",
            scene.gateway, scene.currency
        )
    );
    assert_eq!(calls[0].2["amount"], "10.0000");
    assert_eq!(calls[0].2["gatewayFeeAmount"], "0.5000");
    assert_eq!(calls[0].2["settledAmount"], "9.5000");
    assert_eq!(calls[0].3.gateway_id, scene.gateway.to_string());
    assert_eq!(calls[0].3.env.as_deref(), Some("LIVE"));
    assert_eq!(calls[0].3.currency, scene.currency);

    let row = sqlx::query("SELECT stats_json, ingested_at FROM reconciliation_runs WHERE id = $1")
        .bind(run)
        .fetch_one(&pool)
        .await
        .expect("run row");
    assert!(row.get::<Option<NaiveDateTime>, _>("ingested_at").is_some());
    let stats: Value = row.get("stats_json");
    assert_eq!(stats["totalRows"], 1);
    assert_eq!(stats["missingAtGateway"], 1);
    assert_eq!(stats["feeVariances"], 0);
    let item_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM reconciliation_items WHERE run_id = $1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .expect("item count");
    assert_eq!(item_count, 1);

    // A retried job re-runs the (idempotent) sweep with the same reference and does not duplicate items.
    handler.handle(&job).await.expect("retry");
    let calls = poster.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, calls[1].1);
    let item_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM reconciliation_items WHERE run_id = $1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .expect("item count after retry");
    assert_eq!(item_count, 1);

    let case_keys: Vec<String> = sqlx::query_scalar(
        "SELECT subject_key FROM operator_cases WHERE subject_key LIKE 'recon.%' AND state <> 'RESOLVED'",
    )
    .fetch_all(&pool)
    .await
    .expect("cases");
    cleanup_text(
        &pool,
        &[
            (
                "DELETE FROM reconciliation_items WHERE run_id::text = $1",
                run.to_string(),
            ),
            (
                "DELETE FROM reconciliation_runs WHERE id::text = $1",
                run.to_string(),
            ),
            (
                "DELETE FROM statement_sources WHERE id::text = $1",
                source.to_string(),
            ),
            (
                "DELETE FROM audit_log WHERE entity_id = $1",
                run.to_string(),
            ),
        ],
    )
    .await;
    for key in case_keys {
        cleanup_text(
            &pool,
            &[
                (
                    "DELETE FROM operator_case_events WHERE case_id IN (SELECT id FROM operator_cases WHERE subject_key = $1::text)",
                    key.clone(),
                ),
                ("DELETE FROM operator_cases WHERE subject_key = $1::text", key),
            ],
        )
        .await;
    }
    cleanup_scene(&pool, &scene, &[], &[]).await;
}

#[tokio::test]
async fn reconciliation_fee_variance_posts_with_full_context_and_scopes_matching() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    // The attempt must accrue the gateway fee at confirmation so the fee variance true-up and
    // settlement sweep are eligible under the shared sweepability rule.
    sqlx::query("UPDATE rail_routes SET cost_model = '{\"accrue_fee_at_confirm\": true}'::jsonb WHERE id = $1")
        .bind(scene.route)
        .execute(&pool)
        .await
        .expect("route fee accrual");
    let now = now_utc();
    let reference = format!("PAY-{}", Uuid::now_v7().simple());
    let provider_ref = format!("PROV-{}", Uuid::now_v7().simple());
    let attempt = add_attempt(
        &pool,
        &scene,
        &reference,
        Some(&provider_ref),
        "SUCCEEDED",
        Decimal::new(20_000, 4), // 2.0000 accrued fee
        Decimal::new(1_000_000, 4),
        Decimal::new(1_000_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    let source = seed_statement_source(&pool, &scene, false, None).await;
    let object = seed_storage_object(&pool).await;
    let file_hash = format!("{:0>64}", Uuid::now_v7().simple());
    let run = seed_run(&pool, source, object, &file_hash).await;
    let csv = format!(
        "ref,prov,batch,amount,fee,ccy,when,type\n{reference},{provider_ref},,100.0000,2.5000,{},2026-12-01T10:00:00,SETTLEMENT\n",
        scene.currency
    );
    let poster = Arc::new(RecordingPoster::new());
    let mut config = ReconciliationHandlerConfig::new(pool.clone());
    config.object_reader = Some(Arc::new(BytesReader(csv.into_bytes())));
    config.fee_variance_poster = poster.clone();
    let handler = ReconciliationJobHandler::new(config);
    let job = reconciliation_job(run);
    handler.handle(&job).await.expect("ingest");

    let calls = poster.calls();
    assert_eq!(calls.len(), 1, "one fee variance true-up");
    assert_eq!(calls[0].0, "FEE_VARIANCE_TRUE_UP");
    assert_eq!(
        calls[0].1,
        format!("fee-variance:{}:target:2.5000:seq:1", attempt.attempt)
    );
    assert_eq!(calls[0].2["varianceAmount"], "0.5000");
    assert_eq!(calls[0].3.gateway_id, scene.gateway.to_string());
    assert_eq!(calls[0].3.env.as_deref(), Some("LIVE"));
    assert_eq!(
        calls[0].3.credential_set_id.as_deref(),
        Some(scene.credential_set.to_string().as_str())
    );
    assert_eq!(calls[0].3.currency, scene.currency);

    let stats: Value =
        sqlx::query_scalar("SELECT stats_json FROM reconciliation_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .expect("stats");
    assert_eq!(stats["matched"], 1);
    assert_eq!(stats["feeVariances"], 1);
    assert_eq!(stats["ambiguous"], 0);
    let item = sqlx::query(
        "SELECT attempt_id, result::text AS result FROM reconciliation_items WHERE run_id = $1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .expect("item");
    assert_eq!(
        item.get::<Option<Uuid>, _>("attempt_id"),
        Some(attempt.attempt)
    );
    assert_eq!(item.get::<String, _>("result"), "MATCHED");

    // Cross-gateway collision: a statement on another gateway with the same provider reference
    // must not attach to this gateway's attempt.
    let scene2 = seed_scene(&pool).await;
    let reference2 = format!("PAY-{}", Uuid::now_v7().simple());
    let provider_ref2 = format!("SHARED-{}", Uuid::now_v7().simple());
    let attempt2 = add_attempt(
        &pool,
        &scene2,
        &reference2,
        Some(&provider_ref2),
        "SUCCEEDED",
        Decimal::new(10_000, 4),
        Decimal::new(100_000, 4),
        Decimal::new(100_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    let source2 = seed_statement_source(&pool, &scene, false, None).await;
    let object2 = seed_storage_object(&pool).await;
    let run2 = seed_run(
        &pool,
        source2,
        object2,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let csv2 = format!(
        "ref,prov,batch,amount,fee,ccy,when,type\n,{provider_ref2},,10.0000,0.0000,{},2026-12-01T10:00:00,SETTLEMENT\n",
        scene.currency
    );
    let poster2 = Arc::new(RecordingPoster::new());
    let mut config2 = ReconciliationHandlerConfig::new(pool.clone());
    config2.object_reader = Some(Arc::new(BytesReader(csv2.into_bytes())));
    config2.fee_variance_poster = poster2.clone();
    let job2 = reconciliation_job(run2);
    ReconciliationJobHandler::new(config2)
        .handle(&job2)
        .await
        .expect("cross-gateway ingest");
    let stats2: Value =
        sqlx::query_scalar("SELECT stats_json FROM reconciliation_runs WHERE id = $1")
            .bind(run2)
            .fetch_one(&pool)
            .await
            .expect("stats2");
    assert_eq!(stats2["matched"], 0);
    assert_eq!(stats2["missingAtGateway"], 1);
    let item2 = sqlx::query(
        "SELECT attempt_id, result::text AS result FROM reconciliation_items WHERE run_id = $1",
    )
    .bind(run2)
    .fetch_one(&pool)
    .await
    .expect("item2");
    assert_eq!(item2.get::<Option<Uuid>, _>("attempt_id"), None);
    assert_eq!(item2.get::<String, _>("result"), "MISSING_AT_GATEWAY");

    // Remove exception cases opened by the follow-up for both runs.
    for target_run in [run, run2] {
        let case_ids: Vec<String> = sqlx::query_scalar(
            "SELECT id::text FROM operator_cases
              WHERE subject_key LIKE 'recon.ambiguous:' || $1::text || ':%'
                 OR subject_key = 'recon.overflow:' || $1::text
                 OR reconciliation_item_id IN (SELECT id FROM reconciliation_items WHERE run_id = $1)",
        )
        .bind(target_run)
        .fetch_all(&pool)
        .await
        .expect("case ids");
        for case_id in case_ids {
            cleanup_text(
                &pool,
                &[
                    (
                        "DELETE FROM operator_case_events WHERE case_id IN (SELECT id FROM operator_cases WHERE id::text = $1)",
                        case_id.clone(),
                    ),
                    ("DELETE FROM operator_cases WHERE id::text = $1", case_id),
                ],
            )
            .await;
        }
    }
    cleanup_text(
        &pool,
        &[
            (
                "DELETE FROM reconciliation_items WHERE run_id::text = $1",
                run.to_string(),
            ),
            (
                "DELETE FROM reconciliation_items WHERE run_id::text = $1",
                run2.to_string(),
            ),
            (
                "DELETE FROM reconciliation_runs WHERE id::text = $1",
                run.to_string(),
            ),
            (
                "DELETE FROM reconciliation_runs WHERE id::text = $1",
                run2.to_string(),
            ),
            (
                "DELETE FROM statement_sources WHERE id::text = $1",
                source.to_string(),
            ),
            (
                "DELETE FROM statement_sources WHERE id::text = $1",
                source2.to_string(),
            ),
            (
                "DELETE FROM audit_log WHERE entity_id = $1",
                run.to_string(),
            ),
            (
                "DELETE FROM audit_log WHERE entity_id = $1",
                run2.to_string(),
            ),
        ],
    )
    .await;
    cleanup_scene(&pool, &scene, &[attempt], &[]).await;
    cleanup_scene(&pool, &scene2, &[attempt2], &[]).await;
}

#[tokio::test]
async fn reconciliation_ambiguous_reference_opens_case_and_never_guesses() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    let now = now_utc();
    let shared_provider_ref = format!("AMB-{}", Uuid::now_v7().simple());
    let first_ref = format!("REF-{}", Uuid::now_v7().simple());
    let second_ref = format!("REF-{}", Uuid::now_v7().simple());
    let first = add_attempt(
        &pool,
        &scene,
        &first_ref,
        Some(&shared_provider_ref),
        "SUCCEEDED",
        Decimal::ZERO,
        Decimal::new(100_000, 4),
        Decimal::new(100_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    let second = add_attempt(
        &pool,
        &scene,
        &second_ref,
        Some(&shared_provider_ref),
        "SUCCEEDED",
        Decimal::ZERO,
        Decimal::new(100_000, 4),
        Decimal::new(100_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    let source = seed_statement_source(&pool, &scene, false, None).await;
    let object = seed_storage_object(&pool).await;
    let run = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let csv = format!(
        "ref,prov,batch,amount,fee,ccy,when,type\n,{shared_provider_ref},,100.0000,0.0000,{},2026-12-01T10:00:00,SETTLEMENT\n",
        scene.currency
    );
    let poster = Arc::new(RecordingPoster::new());
    let mut config = ReconciliationHandlerConfig::new(pool.clone());
    config.object_reader = Some(Arc::new(BytesReader(csv.into_bytes())));
    config.fee_variance_poster = poster.clone();
    let job = reconciliation_job(run);
    ReconciliationJobHandler::new(config)
        .handle(&job)
        .await
        .expect("ambiguous ingest");
    assert!(poster.calls().is_empty(), "ambiguous row is not posted");
    let stats: Value =
        sqlx::query_scalar("SELECT stats_json FROM reconciliation_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .expect("stats");
    assert_eq!(stats["ambiguous"], 1);
    assert_eq!(stats["missingAtGateway"], 0);
    assert_eq!(stats["matched"], 0);
    let item = sqlx::query(
        "SELECT attempt_id, result::text AS result, operator_case_id FROM reconciliation_items WHERE run_id = $1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .expect("item");
    assert_eq!(item.get::<Option<Uuid>, _>("attempt_id"), None);
    assert_eq!(item.get::<String, _>("result"), "MISSING_AT_GATEWAY");
    let case_id = item
        .get::<Option<String>, _>("operator_case_id")
        .expect("case id");
    let case = sqlx::query("SELECT kind::text AS kind, subject_key, resolution_notes FROM operator_cases WHERE id::text = $1")
        .bind(&case_id)
        .fetch_one(&pool)
        .await
        .expect("case");
    assert_eq!(case.get::<String, _>("kind"), "CONFLICT");
    assert!(case
        .get::<String, _>("subject_key")
        .starts_with("recon.ambiguous:"));
    assert!(case
        .get::<String, _>("resolution_notes")
        .contains("matches at least 2 local attempts"));

    cleanup_text(
        &pool,
        &[
            ("DELETE FROM reconciliation_items WHERE run_id::text = $1", run.to_string()),
            ("DELETE FROM reconciliation_runs WHERE id::text = $1", run.to_string()),
            ("DELETE FROM statement_sources WHERE id::text = $1", source.to_string()),
            ("DELETE FROM audit_log WHERE entity_id = $1", run.to_string()),
            ("DELETE FROM audit_log WHERE entity_id = $1", case_id.clone()),
            (
                "DELETE FROM operator_case_events WHERE case_id IN (SELECT id FROM operator_cases WHERE id::text = $1::text)",
                case_id.clone(),
            ),
            ("DELETE FROM operator_cases WHERE id::text = $1::text", case_id),
        ],
    )
    .await;
    cleanup_scene(&pool, &scene, &[first, second], &[]).await;
}

// ---------------------------------------------------------------------------------------------
// F5 background job lease fencing
// ---------------------------------------------------------------------------------------------

struct BlockingHandler {
    entered: Arc<Notify>,
    release: Arc<Notify>,
    result_error: bool,
}

#[async_trait]
impl BackgroundJobHandler for BlockingHandler {
    async fn handle(&self, _job: &BackgroundJobRow) -> Result<(), WorkerError> {
        self.entered.notify_one();
        self.release.notified().await;
        if self.result_error {
            Err(WorkerError::Failed("stale handler failure".to_owned()))
        } else {
            Ok(())
        }
    }
}

struct NoopHandler;
#[async_trait]
impl BackgroundJobHandler for NoopHandler {
    async fn handle(&self, _job: &BackgroundJobRow) -> Result<(), WorkerError> {
        Ok(())
    }
}

#[tokio::test]
async fn background_job_fencing_and_recovery_attempts() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let job_id = Uuid::now_v7();
    let now = now_utc();
    let job_type = "RECONCILIATION_RUN".to_owned();
    sqlx::query(
        "INSERT INTO background_jobs (id, created_at, updated_at, job_type, reference_type,
                                      reference_id, payload_json, state, attempts, max_attempts,
                                      available_at)
         VALUES ($1, $2, $2, $3::\"BackgroundJobType\", 'TEST', 'fence', '{}'::jsonb, 'QUEUED', 0, 5, $2)",
    )
    .bind(job_id)
    .bind(now)
    .bind(&job_type)
    .execute(&pool)
    .await
    .expect("job insert");

    let entered1 = Arc::new(Notify::new());
    let release1 = Arc::new(Notify::new());
    let worker1 = Arc::new(BackgroundJobWorker::new(
        BackgroundJobConfig {
            pool: pool.clone(),
            lease_seconds: 10,
            ..BackgroundJobConfig::new(pool.clone())
        },
        BackgroundJobHandlers::new().with_handler(
            &job_type,
            Arc::new(BlockingHandler {
                entered: entered1.clone(),
                release: release1.clone(),
                result_error: false,
            }),
        ),
    ));
    let entered2 = Arc::new(Notify::new());
    let release2 = Arc::new(Notify::new());
    let worker2 = Arc::new(BackgroundJobWorker::new(
        BackgroundJobConfig {
            pool: pool.clone(),
            lease_seconds: 10,
            ..BackgroundJobConfig::new(pool.clone())
        },
        BackgroundJobHandlers::new().with_handler(
            &job_type,
            Arc::new(BlockingHandler {
                entered: entered2.clone(),
                release: release2.clone(),
                result_error: false,
            }),
        ),
    ));

    let w1 = worker1.clone();
    let first = tokio::spawn(async move {
        w1.run_once(now).await.expect("worker1 run");
    });
    entered1.notified().await;
    let row = sqlx::query(
        "SELECT state::text AS state, attempts, locked_at FROM background_jobs WHERE id = $1",
    )
    .bind(job_id)
    .fetch_one(&pool)
    .await
    .expect("claimed");
    assert_eq!(row.get::<String, _>("state"), "RUNNING");
    assert_eq!(row.get::<i32, _>("attempts"), 0);
    let lease1: NaiveDateTime = row.get("locked_at");

    // Lease expired: worker2 recovers (attempts+1) and claims at a new epoch.
    let now2 = now + ChronoDuration::seconds(30);
    let w2 = worker2.clone();
    let second = tokio::spawn(async move {
        w2.run_once(now2).await.expect("worker2 run");
    });
    entered2.notified().await;
    let row = sqlx::query(
        "SELECT state::text AS state, attempts, locked_at FROM background_jobs WHERE id = $1",
    )
    .bind(job_id)
    .fetch_one(&pool)
    .await
    .expect("reclaimed");
    assert_eq!(row.get::<String, _>("state"), "RUNNING");
    assert_eq!(
        row.get::<i32, _>("attempts"),
        1,
        "recovery increments attempts"
    );
    let lease2: NaiveDateTime = row.get("locked_at");
    assert!(lease2 > lease1);

    // Stale worker1 finishes Ok; its fence (old locked_at/attempts) must not record SUCCEEDED.
    release1.notify_one();
    first.await.expect("join1");
    let row = sqlx::query("SELECT state::text AS state, attempts, locked_at, completed_at FROM background_jobs WHERE id = $1")
        .bind(job_id)
        .fetch_one(&pool)
        .await
        .expect("after stale");
    assert_eq!(row.get::<String, _>("state"), "RUNNING");
    assert!(row
        .get::<Option<NaiveDateTime>, _>("completed_at")
        .is_none());
    assert_eq!(row.get::<NaiveDateTime, _>("locked_at"), lease2);

    // Current owner finishes; success is recorded once.
    release2.notify_one();
    second.await.expect("join2");
    let row =
        sqlx::query("SELECT state::text AS state, attempts FROM background_jobs WHERE id = $1")
            .bind(job_id)
            .fetch_one(&pool)
            .await
            .expect("final");
    assert_eq!(row.get::<String, _>("state"), "SUCCEEDED");
    assert_eq!(row.get::<i32, _>("attempts"), 1);

    // Stale failure also cannot overwrite a reclaimed row.
    let job_id2 = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO background_jobs (id, created_at, updated_at, job_type, reference_type,
                                      reference_id, payload_json, state, attempts, max_attempts,
                                      available_at)
         VALUES ($1, $2, $2, $3::\"BackgroundJobType\", 'TEST', 'fence2', '{}'::jsonb, 'QUEUED', 0, 5, $2)",
    )
    .bind(job_id2)
    .bind(now)
    .bind(&job_type)
    .execute(&pool)
    .await
    .expect("job2");
    let entered_fail = Arc::new(Notify::new());
    let release_fail = Arc::new(Notify::new());
    let fail_worker = Arc::new(BackgroundJobWorker::new(
        BackgroundJobConfig {
            pool: pool.clone(),
            lease_seconds: 10,
            ..BackgroundJobConfig::new(pool.clone())
        },
        BackgroundJobHandlers::new().with_handler(
            &job_type,
            Arc::new(BlockingHandler {
                entered: entered_fail.clone(),
                release: release_fail.clone(),
                result_error: true,
            }),
        ),
    ));
    // Disable worker2's handler only for this job: register same job_type with Noop in a new worker.
    let noop_worker = Arc::new(BackgroundJobWorker::new(
        BackgroundJobConfig {
            pool: pool.clone(),
            lease_seconds: 10,
            ..BackgroundJobConfig::new(pool.clone())
        },
        BackgroundJobHandlers::new().with_handler(&job_type, Arc::new(NoopHandler)),
    ));
    let fw = fail_worker.clone();
    let fail_task = tokio::spawn(async move { fw.run_once(now).await.expect("fail worker") });
    entered_fail.notified().await;
    // Claim recovered job with noop worker while fail handler is still blocked.
    let nw = noop_worker.clone();
    let noop_task = tokio::spawn(async move {
        nw.run_once(now + ChronoDuration::seconds(30))
            .await
            .expect("noop")
    });
    noop_task.await.expect("noop join");
    // noop worker recovered+completed job_id2 (and may have touched job1? job1 is SUCCEEDED).
    // Now the stale failure handler returns Err; it must not re-queue a SUCCEEDED row.
    release_fail.notify_one();
    fail_task.await.expect("fail join");
    let row2 =
        sqlx::query("SELECT state::text AS state, attempts FROM background_jobs WHERE id = $1")
            .bind(job_id2)
            .fetch_one(&pool)
            .await
            .expect("final2");
    assert_eq!(row2.get::<String, _>("state"), "SUCCEEDED");
    assert_eq!(row2.get::<i32, _>("attempts"), 1);

    cleanup(
        &pool,
        &[(
            "DELETE FROM background_jobs WHERE id = ANY($1)",
            vec![job_id, job_id2],
        )],
    )
    .await;
}

// ---------------------------------------------------------------------------------------------
// F8 chargeback follow-up race
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn chargeback_follow_up_concurrently_queues_one_job() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    let now = now_utc();
    let reference = format!("CB-{}", Uuid::now_v7().simple());
    let provider_ref = format!("CB-PROV-{}", Uuid::now_v7().simple());
    let attempt = add_attempt(
        &pool,
        &scene,
        &reference,
        Some(&provider_ref),
        "SUCCEEDED",
        Decimal::new(10_000, 4),
        Decimal::new(100_000, 4),
        Decimal::new(100_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    let source = seed_statement_source(&pool, &scene, false, None).await;
    let object = seed_storage_object(&pool).await;
    let run = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    // Already ingested run with a CHARGEBACK MATCHED item; auto_post=false avoids sweeps.
    let item_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO reconciliation_items (id, created_at, updated_at, run_id, attempt_id,
                                           our_reference, provider_reference, statement_amount,
                                           statement_fee, result, row_type, currency, gateway_id)
         VALUES ($1, now(), now(), $2, $3, $4, $5, 10.0000, 0.0000, 'MATCHED'::\"ReconciliationResult\",
                 'CHARGEBACK', $6, $7)",
    )
    .bind(item_id)
    .bind(run)
    .bind(attempt.attempt)
    .bind(&reference)
    .bind(&provider_ref)
    .bind(&scene.currency)
    .bind(scene.gateway)
    .execute(&pool)
    .await
    .expect("item");
    sqlx::query(
        "UPDATE reconciliation_runs SET ingested_at = now(), auto_post = false WHERE id = $1",
    )
    .bind(run)
    .execute(&pool)
    .await
    .expect("mark ingested");
    let mut config = ReconciliationHandlerConfig::new(pool.clone());
    config.follow_up = true;
    let handler = Arc::new(ReconciliationJobHandler::new(config));
    let job = Arc::new(reconciliation_job(run));
    let h1 = handler.clone();
    let j1 = job.clone();
    let h2 = handler.clone();
    let j2 = job.clone();
    let (r1, r2) = tokio::join!(
        tokio::spawn(async move { h1.handle(&j1).await }),
        tokio::spawn(async move { h2.handle(&j2).await }),
    );
    r1.expect("join1").expect("followup1");
    r2.expect("join2").expect("followup2");
    let reference_id = format!("{}:{}", scene.gateway, provider_ref);
    let jobs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM background_jobs WHERE reference_id = $1 AND job_type::text = 'ADJUSTMENT_EXECUTION'",
    )
    .bind(&reference_id)
    .fetch_one(&pool)
    .await
    .expect("job count");
    assert_eq!(
        jobs, 1,
        "concurrent follow-up must enqueue one dispute intake job"
    );

    let _ = item_id;
    cleanup_text(
        &pool,
        &[
            (
                "DELETE FROM background_jobs WHERE reference_id = $1",
                reference_id,
            ),
            (
                "DELETE FROM reconciliation_items WHERE run_id::text = $1",
                run.to_string(),
            ),
            (
                "DELETE FROM reconciliation_runs WHERE id::text = $1",
                run.to_string(),
            ),
            (
                "DELETE FROM statement_sources WHERE id::text = $1",
                source.to_string(),
            ),
            (
                "DELETE FROM audit_log WHERE entity_id = $1",
                run.to_string(),
            ),
        ],
    )
    .await;
    cleanup_scene(&pool, &scene, &[attempt], &[]).await;
}

// ---------------------------------------------------------------------------------------------
// F12 expiry/poll atomicity
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn expiry_terminal_write_event_audit_and_slot_release_commit_together() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    let now = now_utc();
    let reference = format!("EXP-{}", Uuid::now_v7().simple());
    let attempt = add_attempt(
        &pool,
        &scene,
        &reference,
        None,
        "CREATED",
        Decimal::ZERO,
        Decimal::new(100_000, 4),
        Decimal::new(100_000, 4),
        now - ChronoDuration::hours(1),
        now - ChronoDuration::hours(1),
        None,
    )
    .await;
    let worker = ExpirySweeperWorker::new(
        pool.clone(),
        ExpirySweeperConfig {
            interval_ms: 10,
            batch_size: 50,
        },
        None,
    );
    // Another suite/test may have expirable rows in a shared DB; our fixture must be processed.
    worker.tick_once().await.expect("expiry tick");
    let row = sqlx::query(
        "SELECT status::text AS status, terminal_at FROM payment_attempts WHERE id = $1",
    )
    .bind(attempt.attempt)
    .fetch_one(&pool)
    .await
    .expect("attempt after expiry");
    assert_eq!(row.get::<String, _>("status"), "EXPIRED");
    assert!(row.get::<Option<NaiveDateTime>, _>("terminal_at").is_some());
    let link_locked: i32 =
        sqlx::query_scalar("SELECT active_locked_count FROM payment_links WHERE id = $1")
            .bind(attempt.link)
            .fetch_one(&pool)
            .await
            .expect("link");
    assert_eq!(link_locked, 0, "slot release is atomic with the expiry");
    let outbox: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE topic = 'attempt.transitioned' AND aggregate_id = $1",
    )
    .bind(attempt.attempt.to_string())
    .fetch_one(&pool)
    .await
    .expect("outbox");
    assert_eq!(outbox, 1);
    let audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'ATTEMPT_EXPIRED' AND entity_id = $1",
    )
    .bind(attempt.attempt.to_string())
    .fetch_one(&pool)
    .await
    .expect("audit");
    assert_eq!(audit, 1);

    // If the audit insert fails, the whole terminal transition rolls back (no status/outbox/slot
    // change). A temporary trigger targets only the second fixture's entity_id.
    let attempt2_ref = format!("EXP2-{}", Uuid::now_v7().simple());
    let attempt2 = add_attempt(
        &pool,
        &scene,
        &attempt2_ref,
        None,
        "CREATED",
        Decimal::ZERO,
        Decimal::new(100_000, 4),
        Decimal::new(100_000, 4),
        now - ChronoDuration::hours(1),
        now - ChronoDuration::hours(1),
        None,
    )
    .await;
    let trigger_name = format!("test_fail_expiry_{}", Uuid::now_v7().simple());
    let fn_name = format!("test_fail_expiry_audit_{}", Uuid::now_v7().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE FUNCTION {fn_name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.entity_id = '{}' THEN RAISE EXCEPTION 'injected audit failure'; END IF; RETURN NEW; END $$",
        attempt2.attempt
    )))
    .execute(&pool)
    .await
    .expect("create failure trigger fn");
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE TRIGGER {trigger_name} BEFORE INSERT ON audit_log FOR EACH ROW EXECUTE FUNCTION {fn_name}()"
    )))
    .execute(&pool)
    .await
    .expect("create failure trigger");
    let _ = worker.tick_once().await;
    let row2 = sqlx::query(
        "SELECT status::text AS status, terminal_at FROM payment_attempts WHERE id = $1",
    )
    .bind(attempt2.attempt)
    .fetch_one(&pool)
    .await
    .expect("attempt2");
    assert_eq!(
        row2.get::<String, _>("status"),
        "CREATED",
        "failed audit rolls back status"
    );
    assert!(row2
        .get::<Option<NaiveDateTime>, _>("terminal_at")
        .is_none());
    let outbox2: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE topic = 'attempt.transitioned' AND aggregate_id = $1",
    )
    .bind(attempt2.attempt.to_string())
    .fetch_one(&pool)
    .await
    .expect("outbox2");
    assert_eq!(outbox2, 0, "outbox rolled back with the terminal write");
    let link2: i32 =
        sqlx::query_scalar("SELECT active_locked_count FROM payment_links WHERE id = $1")
            .bind(attempt2.link)
            .fetch_one(&pool)
            .await
            .expect("link2");
    assert_eq!(link2, 1, "slot release rolled back with the terminal write");

    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP TRIGGER {trigger_name} ON audit_log"
    )))
    .execute(&pool)
    .await
    .expect("drop trigger");
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP FUNCTION {fn_name}()")))
        .execute(&pool)
        .await
        .expect("drop fn");
    cleanup(
        &pool,
        &[(
            "DELETE FROM audit_log WHERE action = 'ATTEMPT_EXPIRED' AND entity_id = ANY($1::uuid[]::text[])",
            vec![attempt.attempt, attempt2.attempt],
        )],
    )
    .await;
    cleanup_scene(&pool, &scene, &[attempt, attempt2], &[]).await;
}

struct FixedInquiry;

#[async_trait]
impl InquiryPort for FixedInquiry {
    async fn inquire(
        &self,
        _attempt: &pg_workers::expiry::AttemptRow,
    ) -> Result<InquiryOutcome, WorkerError> {
        Ok(InquiryOutcome {
            status: "SUCCEEDED".to_owned(),
            substatus: None,
            canonical_error: None,
            settled_amount: Some(Decimal::new(100_000, 4)),
            provider_fee: None,
            definitive: true,
        })
    }
}

#[tokio::test]
async fn poll_terminal_write_and_outbox_commit_atomically() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    let now = now_utc();
    let reference = format!("POLL-{}", Uuid::now_v7().simple());
    let attempt = add_attempt(
        &pool,
        &scene,
        &reference,
        None,
        "CREATED",
        Decimal::ZERO,
        Decimal::new(100_000, 4),
        Decimal::new(100_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        Some(now - ChronoDuration::minutes(1)),
    )
    .await;
    let worker = PollWorker::new(
        pool.clone(),
        PollConfig::default(),
        Some(Arc::new(FixedInquiry)),
    );
    worker.tick_once().await.expect("poll tick");
    let row = sqlx::query(
        "SELECT status::text AS status, settled_amount FROM payment_attempts WHERE id = $1",
    )
    .bind(attempt.attempt)
    .fetch_one(&pool)
    .await
    .expect("attempt after poll");
    assert_eq!(row.get::<String, _>("status"), "SUCCEEDED");
    assert_eq!(
        row.get::<Option<Decimal>, _>("settled_amount"),
        Some(Decimal::new(100_000, 4))
    );
    let outbox: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE topic = 'attempt.transitioned' AND aggregate_id = $1",
    )
    .bind(attempt.attempt.to_string())
    .fetch_one(&pool)
    .await
    .expect("outbox");
    assert_eq!(outbox, 1);
    cleanup(
        &pool,
        &[(
            "DELETE FROM outbox_events WHERE aggregate_id = ANY($1::uuid[]::text[])",
            vec![attempt.attempt],
        )],
    )
    .await;
    cleanup_scene(&pool, &scene, &[attempt], &[]).await;
}

// ---------------------------------------------------------------------------------------------
// F3/F4 inbound v2 dedupe and evidence
// ---------------------------------------------------------------------------------------------

struct FlakyV2Handler {
    calls: Arc<AtomicUsize>,
    fail_first: bool,
    signature_verified: Option<bool>,
}

#[async_trait]
impl InboundEventHandler for FlakyV2Handler {
    async fn handle(&self, _event: &InboundEventRow) -> Result<InboundOutcome, InboundError> {
        Ok(InboundOutcome::processed())
    }

    async fn handle_v2(&self, _event: &InboundEventV2Row) -> Result<InboundOutcome, InboundError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_first && call == 0 {
            return Err(InboundError::retryable("transient upstream failure"));
        }
        let mut outcome = InboundOutcome::processed_verified(Some("SUCCEEDED".to_owned()));
        if self.signature_verified.is_some() {
            outcome.signature_verified = self.signature_verified;
        }
        Ok(outcome)
    }
}

#[tokio::test]
async fn inbound_v2_dedupe_releases_retry_and_marks_later_duplicate() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let suffix = Uuid::now_v7().simple().to_string();
    let gateway_code = format!("wg-{suffix}");
    let dedupe_key = format!("dk-{suffix}");
    let worker_id = format!("worker-{suffix}");
    let channel_id = Uuid::now_v7();
    let attempt_id = Uuid::now_v7();

    let first = sqlx::query(
        "INSERT INTO inbound_events_v2 (gateway_code, dedupe_key, headers_json, raw_body,
                                        signature_verified, status, claimed_at, claimed_by)
         VALUES ($1, $2, $3::jsonb, $4, false, 'PROCESSING', now(), $5)
         RETURNING id, created_at",
    )
    .bind(&gateway_code)
    .bind(&dedupe_key)
    .bind(json!({"_pg_channel_id": channel_id.to_string(), "_pg_environment": "LIVE", "_pg_attempt_id": attempt_id.to_string()}))
    .bind(b"{\"event\":\"paid\"}")
    .bind(&worker_id)
    .fetch_one(&pool)
    .await
    .expect("insert first v2");
    let first_id: i64 = first.get("id");
    let first_created: chrono::DateTime<Utc> = first.get("created_at");
    let first_row = InboundEventV2Row {
        id: first_id,
        gateway_code: gateway_code.clone(),
        dedupe_key: dedupe_key.clone(),
        headers_json: json!({"_pg_channel_id": channel_id.to_string(), "_pg_environment": "LIVE", "_pg_attempt_id": attempt_id.to_string()}),
        raw_body: b"{\"event\":\"paid\"}".to_vec(),
        signature_verified: false,
        status: "PROCESSING".to_owned(),
        processed_at: None,
        last_error: None,
        created_at: first_created,
        claimed_at: Some(Utc::now()),
        claimed_by: Some(worker_id.clone()),
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let worker = InboundInboxWorker::new(
        pool.clone(),
        InboxConfig {
            worker_id: worker_id.clone(),
            claim_lease_seconds: 120,
            max_attempts: 5,
            ..InboxConfig::default()
        },
        Arc::new(FlakyV2Handler {
            calls: calls.clone(),
            fail_first: true,
            signature_verified: None,
        }),
    );
    worker
        .process_v2_event(&first_row)
        .await
        .expect("first attempt");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let row = sqlx::query("SELECT status, last_error, signature_verified FROM inbound_events_v2 WHERE id = $1 AND created_at = $2")
        .bind(first_id)
        .bind(first_created)
        .fetch_one(&pool)
        .await
        .expect("after retry");
    assert_eq!(row.get::<String, _>("status"), "QUEUED");
    assert!(row.get::<String, _>("last_error").starts_with("RETRY(1)"));
    let dedupe_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM inbound_event_dedupe WHERE gateway_code = $1 AND dedupe_key = $2",
    )
    .bind(&gateway_code)
    .bind(&dedupe_key)
    .fetch_one(&pool)
    .await
    .expect("dedupe count");
    assert_eq!(
        dedupe_count, 0,
        "retryable failure releases the dedupe claim"
    );

    // Simulate the next claim of the same row: PROCESSING again.
    sqlx::query("UPDATE inbound_events_v2 SET status = 'PROCESSING', claimed_by = $3, claimed_at = now() WHERE id = $1 AND created_at = $2")
        .bind(first_id)
        .bind(first_created)
        .bind(&worker_id)
        .execute(&pool)
        .await
        .expect("reclaim");
    worker
        .process_v2_event(&first_row)
        .await
        .expect("second attempt");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let row = sqlx::query("SELECT status, signature_verified, headers_json, processed_at FROM inbound_events_v2 WHERE id = $1 AND created_at = $2")
        .bind(first_id)
        .bind(first_created)
        .fetch_one(&pool)
        .await
        .expect("after success");
    assert_eq!(row.get::<String, _>("status"), "PROCESSED");
    assert!(row.get::<bool, _>("signature_verified"));
    assert!(row
        .get::<Option<chrono::DateTime<Utc>>, _>("processed_at")
        .is_some());
    let headers: Value = row.get("headers_json");
    assert_eq!(headers["_pg_evidence"]["result"], "SUCCEEDED");
    assert_eq!(headers["_pg_evidence"]["signatureVerified"], true);
    assert_eq!(headers["_pg_evidence"]["attemptId"], attempt_id.to_string());
    assert_eq!(headers["_pg_evidence"]["channelId"], channel_id.to_string());
    let dedupe = sqlx::query("SELECT claimed_by, event_id FROM inbound_event_dedupe WHERE gateway_code = $1 AND dedupe_key = $2")
        .bind(&gateway_code)
        .bind(&dedupe_key)
        .fetch_one(&pool)
        .await
        .expect("dedupe row");
    assert_eq!(dedupe.get::<Option<String>, _>("claimed_by"), None);
    assert_eq!(dedupe.get::<i64, _>("event_id"), first_id);

    // A duplicate delivery (new v2 row, same gateway+dedupe key) is acknowledged DUPLICATE and
    // never calls the handler again.
    let second = sqlx::query(
        "INSERT INTO inbound_events_v2 (gateway_code, dedupe_key, headers_json, raw_body,
                                        signature_verified, status, created_at, claimed_at, claimed_by)
         VALUES ($1, $2, '{}'::jsonb, $3, false, 'PROCESSING', $4, now(), $5)
         RETURNING id, created_at",
    )
    .bind(&gateway_code)
    .bind(&dedupe_key)
    .bind(b"{\"event\":\"paid\"}")
    .bind(first_created + ChronoDuration::seconds(1))
    .bind(&worker_id)
    .fetch_one(&pool)
    .await
    .expect("insert duplicate v2");
    let second_id: i64 = second.get("id");
    let second_created: chrono::DateTime<Utc> = second.get("created_at");
    let second_row = InboundEventV2Row {
        id: second_id,
        gateway_code: gateway_code.clone(),
        dedupe_key: dedupe_key.clone(),
        headers_json: json!({}),
        raw_body: b"{\"event\":\"paid\"}".to_vec(),
        signature_verified: false,
        status: "PROCESSING".to_owned(),
        processed_at: None,
        last_error: None,
        created_at: second_created,
        claimed_at: Some(Utc::now()),
        claimed_by: Some(worker_id.clone()),
    };
    worker
        .process_v2_event(&second_row)
        .await
        .expect("duplicate");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "duplicate never invokes handler"
    );
    let row = sqlx::query(
        "SELECT status, headers_json FROM inbound_events_v2 WHERE id = $1 AND created_at = $2",
    )
    .bind(second_id)
    .bind(second_created)
    .fetch_one(&pool)
    .await
    .expect("duplicate row");
    assert_eq!(row.get::<String, _>("status"), "PROCESSED");
    let headers: Value = row.get("headers_json");
    assert_eq!(headers["_pg_evidence"]["result"], "DUPLICATE");

    cleanup_text(
        &pool,
        &[
            (
                "DELETE FROM inbound_events_v2 WHERE gateway_code = $1",
                gateway_code.clone(),
            ),
            (
                "DELETE FROM inbound_event_dedupe WHERE gateway_code = $1",
                gateway_code,
            ),
        ],
    )
    .await;
}

#[tokio::test]
async fn inbound_v2_drain_flag_is_checked_per_tick() {
    struct Toggle(std::sync::atomic::AtomicBool);
    #[async_trait]
    impl V2DrainPolicy for Toggle {
        async fn v2_enabled(&self, _pool: &PgPool) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }
    let pool = PgPool::connect_lazy("postgresql://postgres@127.0.0.1:1/unreachable").expect("lazy");
    let toggle = Arc::new(Toggle(std::sync::atomic::AtomicBool::new(false)));
    let worker = InboundInboxWorker::new(
        pool,
        InboxConfig::default().with_v2_drain_policy(toggle.clone()),
        Arc::new(FlakyV2Handler {
            calls: Arc::new(AtomicUsize::new(0)),
            fail_first: false,
            signature_verified: Some(true),
        }),
    );
    assert!(!worker.v2_drain_enabled().await);
    toggle.0.store(true, Ordering::SeqCst);
    assert!(worker.v2_drain_enabled().await);
    toggle.0.store(false, Ordering::SeqCst);
    assert!(!worker.v2_drain_enabled().await);
}

// ---------------------------------------------------------------------------------------------
// F13 effective windows
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn kyb_settings_reader_honours_effective_from_and_effective_to() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let key = "kyb.refresh_policy".to_owned();
    let id_old = Uuid::now_v7();
    let id_future = Uuid::now_v7();
    let id_now = Uuid::now_v7();
    let now = now_utc();
    for (id, version, value, from, to) in [
        (
            id_old,
            1001,
            json!({"highMonths": 99}),
            now - ChronoDuration::days(2),
            Some(now_tz() - ChronoDuration::hours(1)),
        ),
        (
            id_future,
            1002,
            json!({"highMonths": 88}),
            now + ChronoDuration::hours(1),
            None,
        ),
        (
            id_now,
            1003,
            json!({"highMonths": 7}),
            now - ChronoDuration::hours(1),
            None,
        ),
    ] {
        sqlx::query(
            "INSERT INTO platform_settings (id, created_at, updated_at, key, scope, value_json,
                                            version, effective_from, effective_to, source)
             VALUES ($1, now(), now(), $2, 'PLATFORM', $3::jsonb, $4, $5, $6, 'ADMIN')",
        )
        .bind(id)
        .bind(&key)
        .bind(value)
        .bind(version)
        .bind(from)
        .bind(to)
        .execute(&pool)
        .await
        .expect("insert setting");
    }
    let mut conn = pool.acquire().await.expect("conn");
    let policy = pg_workers::compliance_workers::read_kyb_refresh_policy(&mut conn)
        .await
        .expect("read policy");
    assert_eq!(
        policy.high_months, 7,
        "expired and future versions are ignored"
    );

    cleanup(
        &pool,
        &[(
            "DELETE FROM platform_settings WHERE id = ANY($1)",
            vec![id_old, id_future, id_now],
        )],
    )
    .await;
}

// ---------------------------------------------------------------------------------------------
// H4 reconciliation settlement-sweep / fee-variance remediation tests (real PostgreSQL ledger)
// ---------------------------------------------------------------------------------------------

struct TestLedgerAccounts {
    treasury: Uuid,
    clearing: Uuid,
    accrual: Uuid,
    expense: Uuid,
}

async fn insert_test_gl_account(
    pool: &PgPool,
    scene: &Scene,
    account_type: &str,
    gateway_id: Option<Uuid>,
    credential_set_id: Option<Uuid>,
    env: Option<&str>,
) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, gateway_id,
                                  credential_set_id, env, currency, shard_count)
         VALUES ($1, now(), now(), $2::\"GlAccountType\", $3, $4, $5, $6, 1)",
    )
    .bind(id)
    .bind(account_type)
    .bind(gateway_id)
    .bind(credential_set_id)
    .bind(env)
    .bind(&scene.currency)
    .execute(pool)
    .await
    .expect("test gl account");
    id
}

async fn seed_test_ledger_accounts(pool: &PgPool, scene: &Scene) -> TestLedgerAccounts {
    let treasury = insert_test_gl_account(pool, scene, "TREASURY", None, None, None).await;
    let clearing = insert_test_gl_account(
        pool,
        scene,
        "GATEWAY_CLEARING",
        Some(scene.gateway),
        Some(scene.credential_set),
        Some("LIVE"),
    )
    .await;
    let accrual =
        insert_test_gl_account(pool, scene, "GATEWAY_FEE_ACCRUAL", None, None, None).await;
    let expense =
        insert_test_gl_account(pool, scene, "GATEWAY_FEE_EXPENSE", None, None, None).await;
    TestLedgerAccounts {
        treasury,
        clearing,
        accrual,
        expense,
    }
}

struct TestLedgerPoster {
    calls: AtomicUsize,
    entries: std::sync::Mutex<Vec<Uuid>>,
}

impl TestLedgerPoster {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            entries: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn entries(&self) -> Vec<Uuid> {
        self.entries.lock().expect("lock").clone()
    }
}

fn ledger_value_decimal(values: &Value, key: &str) -> Result<Option<Decimal>, WorkerError> {
    match values.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => raw.trim().parse::<Decimal>().map(Some).map_err(|_| {
            WorkerError::Failed(format!("test ledger poster: {key} is not a decimal"))
        }),
        Some(Value::Number(number)) => {
            number
                .to_string()
                .parse::<Decimal>()
                .map(Some)
                .map_err(|_| {
                    WorkerError::Failed(format!("test ledger poster: {key} is not a decimal"))
                })
        }
        Some(_) => Err(WorkerError::Failed(format!(
            "test ledger poster: {key} must be a decimal string"
        ))),
    }
}

#[async_trait]
impl ScenarioPoster for TestLedgerPoster {
    async fn post_scenario(
        &self,
        conn: &mut sqlx::PgConnection,
        scenario: &str,
        reference_id: &str,
        values: &Value,
        context: &PostingContext,
    ) -> Result<Option<Uuid>, WorkerError> {
        let currency = context.currency.trim().to_ascii_uppercase();
        let template = match scenario {
            "SETTLEMENT_SWEEP" => {
                let amount = ledger_value_decimal(values, "amount")?.ok_or_else(|| {
                    WorkerError::Failed("test ledger poster: sweep requires amount".to_owned())
                })?;
                let fee =
                    ledger_value_decimal(values, "gatewayFeeAmount")?.unwrap_or(Decimal::ZERO);
                let settled = ledger_value_decimal(values, "settledAmount")?.ok_or_else(|| {
                    WorkerError::Failed(
                        "test ledger poster: sweep requires settledAmount".to_owned(),
                    )
                })?;
                let mut lines = Vec::new();
                lines.push(LedgerLineTemplate::debit(
                    settled,
                    AccountSelector::new(AccountType::Treasury),
                ));
                if !fee.is_zero() {
                    lines.push(LedgerLineTemplate::debit(
                        fee,
                        AccountSelector::new(AccountType::GatewayFeeAccrual),
                    ));
                }
                lines.push(LedgerLineTemplate::credit(
                    amount,
                    AccountSelector::new(AccountType::GatewayClearing),
                ));
                JournalTemplate::new(
                    "SETTLEMENT_SWEEP",
                    reference_id,
                    "Gateway settlement sweep",
                    currency.as_str(),
                )
                .with_lines(lines)
            }
            "FEE_VARIANCE_TRUE_UP" => {
                let variance =
                    ledger_value_decimal(values, "varianceAmount")?.ok_or_else(|| {
                        WorkerError::Failed(
                            "test ledger poster: fee variance requires varianceAmount".to_owned(),
                        )
                    })?;
                let signed = variance.round_dp_with_strategy(
                    4,
                    rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                );
                if signed.is_zero() {
                    return Ok(None);
                }
                let abs = signed.abs();
                let mut lines = Vec::new();
                if signed.is_sign_negative() {
                    lines.push(LedgerLineTemplate::debit(
                        abs,
                        AccountSelector::new(AccountType::GatewayFeeAccrual),
                    ));
                    lines.push(LedgerLineTemplate::credit(
                        abs,
                        AccountSelector::new(AccountType::GatewayFeeExpense),
                    ));
                } else {
                    lines.push(LedgerLineTemplate::debit(
                        abs,
                        AccountSelector::new(AccountType::GatewayFeeExpense),
                    ));
                    lines.push(LedgerLineTemplate::credit(
                        abs,
                        AccountSelector::new(AccountType::GatewayFeeAccrual),
                    ));
                }
                JournalTemplate::new(
                    "FEE_VARIANCE",
                    reference_id,
                    "Gateway settlement fee variance true-up",
                    currency.as_str(),
                )
                .with_lines(lines)
            }
            other => {
                return Err(WorkerError::Failed(format!(
                    "test ledger poster: unsupported scenario {other}"
                )))
            }
        };
        let gateway_id = Uuid::parse_str(context.gateway_id.trim()).map_err(|_| {
            WorkerError::Failed("test ledger poster: gateway id is not a UUID".to_owned())
        })?;
        let mut post_context = PostContext::new()
            .with_currency(currency.as_str())
            .with_gateway(gateway_id);
        if let Some(env) = context
            .env
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            post_context = post_context.with_env(env);
        }
        if let Some(credential) = context
            .credential_set_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let credential_id = Uuid::parse_str(credential).map_err(|_| {
                WorkerError::Failed(
                    "test ledger poster: credential set id is not a UUID".to_owned(),
                )
            })?;
            post_context = post_context.with_credential_set(credential_id);
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        let options = PostOptions::new(post_context).with_outbox();
        let posted = post_entry(conn, &template, &options)
            .await
            .map_err(|error| WorkerError::Failed(format!("{}: {error}", error.code())))?;
        self.entries.lock().expect("lock").push(posted.entry.id);
        Ok(Some(posted.entry.id))
    }
}

async fn cleanup_recon_cursor_state(pool: &PgPool, attempt_ids: &[Uuid], run_ids: &[Uuid]) {
    let Ok(mut tx) = pool.begin().await else {
        return;
    };
    for attempt_id in attempt_ids {
        let value = attempt_id.to_string();
        let _ = sqlx::query(
            "DELETE FROM worker_cursors
              WHERE name LIKE 'recon:%'
                AND (name LIKE '%' || $1::text || '%' OR cursor_value LIKE '%' || $1::text || '%')",
        )
        .bind(&value)
        .execute(&mut *tx)
        .await;
    }
    for run_id in run_ids {
        let value = run_id.to_string();
        let _ = sqlx::query(
            "DELETE FROM worker_cursors
              WHERE name LIKE 'recon:%' AND cursor_value LIKE '%' || $1::text || '%'",
        )
        .bind(&value)
        .execute(&mut *tx)
        .await;
    }
    let _ = tx.commit().await;
}

async fn cleanup_remediation_ledger(
    pool: &PgPool,
    accounts: &TestLedgerAccounts,
    entries: &[Uuid],
    attempt_ids: &[Uuid],
    run_ids: &[Uuid],
) {
    let unique: BTreeSet<Uuid> = entries.iter().copied().collect();
    let account_ids = vec![
        accounts.treasury,
        accounts.clearing,
        accounts.accrual,
        accounts.expense,
    ];
    let Ok(mut tx) = pool.begin().await else {
        return;
    };
    let _ = sqlx::query(APPEND_ONLY_CLEANUP_SQL).execute(&mut *tx).await;
    for entry in &unique {
        let _ = sqlx::query("DELETE FROM audit_log WHERE entity_id = $1")
            .bind(entry.to_string())
            .execute(&mut *tx)
            .await;
        let _ = sqlx::query("DELETE FROM outbox_events WHERE aggregate_id = $1")
            .bind(entry.to_string())
            .execute(&mut *tx)
            .await;
        let _ = sqlx::query("DELETE FROM journal_lines WHERE entry_id = $1")
            .bind(entry)
            .execute(&mut *tx)
            .await;
        let _ = sqlx::query("DELETE FROM journal_entries WHERE id = $1")
            .bind(entry)
            .execute(&mut *tx)
            .await;
    }
    let _ =
        sqlx::query("DELETE FROM rm_ledger_daily_balances WHERE gl_account_id = ANY($1::uuid[])")
            .bind(account_ids.clone())
            .execute(&mut *tx)
            .await;
    let _ = sqlx::query("DELETE FROM gl_account_shards WHERE gl_account_id = ANY($1::uuid[])")
        .bind(account_ids.clone())
        .execute(&mut *tx)
        .await;
    let _ = sqlx::query("DELETE FROM gl_accounts WHERE id = ANY($1::uuid[])")
        .bind(account_ids.clone())
        .execute(&mut *tx)
        .await;
    let _ = tx.commit().await;
    cleanup_recon_cursor_state(pool, attempt_ids, run_ids).await;
}

async fn ledger_entry_ids(pool: &PgPool, ref_type: &str, prefix: &str) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT id FROM journal_entries
          WHERE ref_type::text = $1::text AND left(ref_id, length($2::text)) = $2::text
          ORDER BY created_at ASC, id ASC",
    )
    .bind(ref_type)
    .bind(prefix)
    .fetch_all(pool)
    .await
    .expect("ledger entry ids")
}

async fn ledger_entry_lines(pool: &PgPool, entry_id: Uuid) -> Vec<(String, String, Decimal)> {
    sqlx::query(
        "SELECT ga.account_type::text AS account_type, jl.direction::text AS direction, jl.amount
           FROM journal_lines jl
           JOIN gl_accounts ga ON ga.id = jl.gl_account_id
          WHERE jl.entry_id = $1
          ORDER BY ga.account_type::text, jl.direction::text",
    )
    .bind(entry_id)
    .fetch_all(pool)
    .await
    .expect("entry lines")
    .into_iter()
    .map(|row| {
        (
            row.get::<String, _>("account_type"),
            row.get::<String, _>("direction"),
            row.get::<Decimal, _>("amount"),
        )
    })
    .collect()
}

async fn assert_entry_balanced(pool: &PgPool, entry_id: Uuid) {
    let net: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(CASE WHEN direction = 'DEBIT' THEN amount ELSE -amount END), 0)
           FROM journal_lines WHERE entry_id = $1",
    )
    .bind(entry_id)
    .fetch_one(pool)
    .await
    .expect("entry net");
    assert_eq!(
        net,
        Decimal::ZERO,
        "journal entry {entry_id} balances exactly"
    );
}

async fn cleanup_runs_and_sources(pool: &PgPool, runs: &[Uuid], sources: &[Uuid]) {
    for run in runs {
        cleanup_text(
            pool,
            &[
                (
                    "DELETE FROM reconciliation_items WHERE run_id::text = $1",
                    run.to_string(),
                ),
                (
                    "DELETE FROM reconciliation_runs WHERE id::text = $1",
                    run.to_string(),
                ),
                (
                    "DELETE FROM audit_log WHERE entity_id = $1",
                    run.to_string(),
                ),
            ],
        )
        .await;
    }
    for source in sources {
        cleanup_text(
            pool,
            &[(
                "DELETE FROM statement_sources WHERE id::text = $1",
                source.to_string(),
            )],
        )
        .await;
    }
}

async fn make_handler(
    pool: &PgPool,
    poster: Arc<TestLedgerPoster>,
    csv: &str,
) -> ReconciliationJobHandler {
    let mut config = ReconciliationHandlerConfig::new(pool.clone());
    config.object_reader = Some(Arc::new(BytesReader(csv.as_bytes().to_vec())));
    config.fee_variance_poster = poster;
    config.follow_up = false;
    ReconciliationJobHandler::new(config)
}

#[tokio::test]
async fn reconciliation_overlapping_runs_do_not_double_post_settlement_or_fee_variance() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    sqlx::query("UPDATE rail_routes SET cost_model = '{\"accrue_fee_at_confirm\": true}'::jsonb WHERE id = $1")
        .bind(scene.route)
        .execute(&pool)
        .await
        .expect("route accrual");
    let accounts = seed_test_ledger_accounts(&pool, &scene).await;
    let now = now_utc();
    let reference = format!("PAY-{}", Uuid::now_v7().simple());
    let provider_ref = format!("PROV-{}", Uuid::now_v7().simple());
    let attempt = add_attempt(
        &pool,
        &scene,
        &reference,
        Some(&provider_ref),
        "SUCCEEDED",
        Decimal::new(20_000, 4), // 2.0000 accrued base fee
        Decimal::new(1_000_000, 4),
        Decimal::new(1_000_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    let source = seed_statement_source(&pool, &scene, true, None).await;
    let object = seed_storage_object(&pool).await;
    let run1 = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let run2 = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let csv = format!(
        "ref,prov,batch,amount,fee,ccy,when,type\n{reference},{provider_ref},,100.0000,2.5000,{},2026-12-01T10:00:00,SETTLEMENT\n",
        scene.currency
    );
    let poster = Arc::new(TestLedgerPoster::new());
    let handler = make_handler(&pool, poster.clone(), &csv).await;

    handler
        .handle(&reconciliation_job(run1))
        .await
        .expect("run 1");
    handler
        .handle(&reconciliation_job(run2))
        .await
        .expect("run 2");

    assert_eq!(poster.calls(), 2, "only the first run posts both entries");
    let settlement_prefix = format!("settlement:attempt:{}:", attempt.attempt);
    let settlement_ids = ledger_entry_ids(&pool, "SETTLEMENT_SWEEP", &settlement_prefix).await;
    assert_eq!(settlement_ids.len(), 1, "one settlement sweep entry");
    assert_entry_balanced(&pool, settlement_ids[0]).await;
    assert_eq!(
        ledger_entry_lines(&pool, settlement_ids[0]).await,
        vec![
            (
                "GATEWAY_CLEARING".to_owned(),
                "CREDIT".to_owned(),
                Decimal::new(1_000_000, 4),
            ),
            (
                "GATEWAY_FEE_ACCRUAL".to_owned(),
                "DEBIT".to_owned(),
                Decimal::new(25_000, 4),
            ),
            (
                "TREASURY".to_owned(),
                "DEBIT".to_owned(),
                Decimal::new(975_000, 4),
            ),
        ]
    );
    let fee_prefix = format!("fee-variance:{}:", attempt.attempt);
    let fee_ids = ledger_entry_ids(&pool, "FEE_VARIANCE", &fee_prefix).await;
    assert_eq!(fee_ids.len(), 1, "one fee variance entry");
    assert_entry_balanced(&pool, fee_ids[0]).await;
    assert_eq!(
        ledger_entry_lines(&pool, fee_ids[0]).await,
        vec![
            (
                "GATEWAY_FEE_ACCRUAL".to_owned(),
                "CREDIT".to_owned(),
                Decimal::new(5_000, 4),
            ),
            (
                "GATEWAY_FEE_EXPENSE".to_owned(),
                "DEBIT".to_owned(),
                Decimal::new(5_000, 4),
            ),
        ]
    );
    let all_entries = vec![settlement_ids[0], fee_ids[0]];
    let nets: Vec<(String, Decimal)> = sqlx::query(
        "SELECT ga.account_type::text AS account_type,
                SUM(CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END) AS net
           FROM journal_lines jl
           JOIN gl_accounts ga ON ga.id = jl.gl_account_id
          WHERE jl.entry_id = ANY($1::uuid[])
          GROUP BY ga.account_type::text
          ORDER BY ga.account_type::text",
    )
    .bind(all_entries.clone())
    .fetch_all(&pool)
    .await
    .expect("account nets")
    .into_iter()
    .map(|row| {
        (
            row.get::<String, _>("account_type"),
            row.get::<Decimal, _>("net"),
        )
    })
    .collect();
    assert_eq!(
        nets,
        vec![
            ("GATEWAY_CLEARING".to_owned(), Decimal::new(-1_000_000, 4)),
            ("GATEWAY_FEE_ACCRUAL".to_owned(), Decimal::new(20_000, 4)),
            ("GATEWAY_FEE_EXPENSE".to_owned(), Decimal::new(5_000, 4)),
            ("TREASURY".to_owned(), Decimal::new(975_000, 4)),
        ]
    );
    let run2_stats: Value =
        sqlx::query_scalar("SELECT stats_json FROM reconciliation_runs WHERE id = $1")
            .bind(run2)
            .fetch_one(&pool)
            .await
            .expect("run2 stats");
    assert_eq!(run2_stats["matched"], 1);
    assert_eq!(run2_stats["feeVariances"], 0);

    cleanup_remediation_ledger(
        &pool,
        &accounts,
        &poster.entries(),
        &[attempt.attempt],
        &[run1, run2],
    )
    .await;
    cleanup_runs_and_sources(&pool, &[run1, run2], &[source]).await;
    cleanup_scene(&pool, &scene, &[attempt], &[]).await;
}

#[tokio::test]
async fn reconciliation_revised_fee_posts_only_incremental_delta_then_noop() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    sqlx::query("UPDATE rail_routes SET cost_model = '{\"accrue_fee_at_confirm\": true}'::jsonb WHERE id = $1")
        .bind(scene.route)
        .execute(&pool)
        .await
        .expect("route accrual");
    let accounts = seed_test_ledger_accounts(&pool, &scene).await;
    let now = now_utc();
    let reference = format!("PAY-{}", Uuid::now_v7().simple());
    let provider_ref = format!("PROV-{}", Uuid::now_v7().simple());
    let attempt = add_attempt(
        &pool,
        &scene,
        &reference,
        Some(&provider_ref),
        "SUCCEEDED",
        Decimal::new(20_000, 4),
        Decimal::new(1_000_000, 4),
        Decimal::new(1_000_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    let source = seed_statement_source(&pool, &scene, true, None).await;
    let object = seed_storage_object(&pool).await;
    let run1 = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let run2 = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let run3 = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let poster = Arc::new(TestLedgerPoster::new());
    let fees = [("2.5000", run1), ("2.8000", run2), ("2.8000", run3)];
    let mut expected_calls = 0usize;
    for (fee, run) in fees {
        let csv = format!(
            "ref,prov,batch,amount,fee,ccy,when,type\n{reference},{provider_ref},,100.0000,{fee},{},2026-12-01T10:00:00,SETTLEMENT\n",
            scene.currency
        );
        let handler = make_handler(&pool, poster.clone(), &csv).await;
        handler
            .handle(&reconciliation_job(run))
            .await
            .expect("run ingest");
        let calls_now = poster.calls();
        if fee == "2.5000" {
            expected_calls += 2;
            assert_eq!(
                calls_now, expected_calls,
                "first run posts settlement sweep and 0.5000 fee true-up"
            );
        } else if fee == "2.8000" && run == run2 {
            expected_calls += 1;
            assert_eq!(
                calls_now, expected_calls,
                "revised fee posts only the 0.3000 incremental true-up"
            );
        } else {
            assert_eq!(
                calls_now, expected_calls,
                "repeated revised statement is a clean no-op"
            );
        }
    }
    let settlement_prefix = format!("settlement:attempt:{}:", attempt.attempt);
    let settlement_ids = ledger_entry_ids(&pool, "SETTLEMENT_SWEEP", &settlement_prefix).await;
    assert_eq!(settlement_ids.len(), 1, "no duplicate settlement sweep");
    assert_eq!(
        ledger_entry_lines(&pool, settlement_ids[0]).await,
        vec![
            (
                "GATEWAY_CLEARING".to_owned(),
                "CREDIT".to_owned(),
                Decimal::new(1_000_000, 4),
            ),
            (
                "GATEWAY_FEE_ACCRUAL".to_owned(),
                "DEBIT".to_owned(),
                Decimal::new(25_000, 4),
            ),
            (
                "TREASURY".to_owned(),
                "DEBIT".to_owned(),
                Decimal::new(975_000, 4),
            ),
        ]
    );
    let fee_prefix = format!("fee-variance:{}:", attempt.attempt);
    let fee_rows = sqlx::query(
        "SELECT id, ref_id FROM journal_entries
          WHERE ref_type::text = 'FEE_VARIANCE' AND left(ref_id, length($1::text)) = $1::text
          ORDER BY created_at ASC, id ASC",
    )
    .bind(&fee_prefix)
    .fetch_all(&pool)
    .await
    .expect("fee variance entries");
    assert_eq!(fee_rows.len(), 2, "only two incremental fee true-ups");
    let mut fee_refs: Vec<String> = fee_rows
        .iter()
        .map(|row| row.get::<String, _>("ref_id"))
        .collect();
    fee_refs.sort();
    let mut expected_refs = vec![
        format!("fee-variance:{}:target:2.5000:seq:1", attempt.attempt),
        format!("fee-variance:{}:target:2.8000:seq:2", attempt.attempt),
    ];
    expected_refs.sort();
    assert_eq!(fee_refs, expected_refs);
    let mut fee_entry_ids = Vec::new();
    for row in &fee_rows {
        let id: Uuid = row.get("id");
        assert_entry_balanced(&pool, id).await;
        fee_entry_ids.push(id);
    }
    let cumulative_accrual: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(CASE
                    WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'CREDIT' THEN jl.amount
                    WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'DEBIT' THEN -jl.amount
                    ELSE 0 END), 0)
           FROM journal_lines jl
           JOIN gl_accounts ga ON ga.id = jl.gl_account_id
          WHERE jl.entry_id = ANY($1::uuid[])",
    )
    .bind(fee_entry_ids.clone())
    .fetch_one(&pool)
    .await
    .expect("cumulative fee variance");
    assert_eq!(
        cumulative_accrual,
        Decimal::new(8_000, 4),
        "0.5000 + 0.3000 = 0.8000 cumulative true-up"
    );
    let run3_stats: Value =
        sqlx::query_scalar("SELECT stats_json FROM reconciliation_runs WHERE id = $1")
            .bind(run3)
            .fetch_one(&pool)
            .await
            .expect("run3 stats");
    assert_eq!(run3_stats["feeVariances"], 0);

    cleanup_remediation_ledger(
        &pool,
        &accounts,
        &poster.entries(),
        &[attempt.attempt],
        &[run1, run2, run3],
    )
    .await;
    cleanup_runs_and_sources(&pool, &[run1, run2, run3], &[source]).await;
    cleanup_scene(&pool, &scene, &[attempt], &[]).await;
}

#[tokio::test]
async fn reconciliation_non_sweepable_attempts_produce_no_fee_true_up() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    // Leave the route cost model non-accruing for the platform-clearing attempt; the direct
    // attempt is explicitly MERCHANT_DIRECT. Neither may receive a fee variance or sweep.
    let accounts = seed_test_ledger_accounts(&pool, &scene).await;
    let now = now_utc();
    let direct_reference = format!("PAY-{}", Uuid::now_v7().simple());
    let direct_provider = format!("PROV-{}", Uuid::now_v7().simple());
    let direct = add_attempt(
        &pool,
        &scene,
        &direct_reference,
        Some(&direct_provider),
        "SUCCEEDED",
        Decimal::new(20_000, 4),
        Decimal::new(1_000_000, 4),
        Decimal::new(1_000_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    sqlx::query("UPDATE payment_attempts SET settlement_target = 'MERCHANT_DIRECT'::\"SettlementTarget\" WHERE id = $1")
        .bind(direct.attempt)
        .execute(&pool)
        .await
        .expect("merchant direct target");
    let non_accruing_reference = format!("PAY-{}", Uuid::now_v7().simple());
    let non_accruing_provider = format!("PROV-{}", Uuid::now_v7().simple());
    let non_accruing = add_attempt(
        &pool,
        &scene,
        &non_accruing_reference,
        Some(&non_accruing_provider),
        "SUCCEEDED",
        Decimal::new(20_000, 4),
        Decimal::new(1_000_000, 4),
        Decimal::new(1_000_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    let source = seed_statement_source(&pool, &scene, true, None).await;
    let object = seed_storage_object(&pool).await;
    let run = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let csv = format!(
        "ref,prov,batch,amount,fee,ccy,when,type\n\
         {direct_reference},{direct_provider},,100.0000,2.5000,{},2026-12-01T10:00:00,SETTLEMENT\n\
         {non_accruing_reference},{non_accruing_provider},,100.0000,2.5000,{},2026-12-01T10:01:00,SETTLEMENT\n",
        scene.currency, scene.currency
    );
    let poster = Arc::new(TestLedgerPoster::new());
    let handler = make_handler(&pool, poster.clone(), &csv).await;
    handler
        .handle(&reconciliation_job(run))
        .await
        .expect("ingest");

    assert_eq!(poster.calls(), 0, "no sweep or fee variance poster call");
    assert!(poster.entries().is_empty());
    let stats: Value =
        sqlx::query_scalar("SELECT stats_json FROM reconciliation_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .expect("stats");
    assert_eq!(stats["matched"], 2);
    assert_eq!(stats["feeVariances"], 0);
    let ledger_entries: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM journal_entries
          WHERE ref_type::text IN ('SETTLEMENT_SWEEP', 'FEE_VARIANCE')
            AND (ref_id LIKE '%' || $1::text || '%' OR ref_id LIKE '%' || $2::text || '%')",
    )
    .bind(direct.attempt.to_string())
    .bind(non_accruing.attempt.to_string())
    .fetch_one(&pool)
    .await
    .expect("ledger entry count");
    assert_eq!(ledger_entries, 0);

    cleanup_remediation_ledger(
        &pool,
        &accounts,
        &poster.entries(),
        &[direct.attempt, non_accruing.attempt],
        &[run],
    )
    .await;
    cleanup_runs_and_sources(&pool, &[run], &[source]).await;
    cleanup_scene(&pool, &scene, &[direct, non_accruing], &[]).await;
}

#[tokio::test]
async fn reconciliation_concurrent_overlapping_runs_are_safe_and_exact() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_scene(&pool).await;
    sqlx::query("UPDATE rail_routes SET cost_model = '{\"accrue_fee_at_confirm\": true}'::jsonb WHERE id = $1")
        .bind(scene.route)
        .execute(&pool)
        .await
        .expect("route accrual");
    let accounts = seed_test_ledger_accounts(&pool, &scene).await;
    let now = now_utc();
    let reference = format!("PAY-{}", Uuid::now_v7().simple());
    let provider_ref = format!("PROV-{}", Uuid::now_v7().simple());
    let attempt = add_attempt(
        &pool,
        &scene,
        &reference,
        Some(&provider_ref),
        "SUCCEEDED",
        Decimal::new(20_000, 4),
        Decimal::new(1_000_000, 4),
        Decimal::new(1_000_000, 4),
        now + ChronoDuration::hours(1),
        now + ChronoDuration::hours(1),
        None,
    )
    .await;
    let source = seed_statement_source(&pool, &scene, true, None).await;
    let object = seed_storage_object(&pool).await;
    let run1 = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let run2 = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let csv = format!(
        "ref,prov,batch,amount,fee,ccy,when,type\n{reference},{provider_ref},,100.0000,2.5000,{},2026-12-01T10:00:00,SETTLEMENT\n",
        scene.currency
    );
    let poster = Arc::new(TestLedgerPoster::new());
    let handler = Arc::new(make_handler(&pool, poster.clone(), &csv).await);
    let job1 = reconciliation_job(run1);
    let job2 = reconciliation_job(run2);
    let h1 = handler.clone();
    let h2 = handler.clone();
    let (r1, r2) = tokio::join!(
        tokio::spawn(async move { h1.handle(&job1).await }),
        tokio::spawn(async move { h2.handle(&job2).await }),
    );
    r1.expect("join run1").expect("run1");
    r2.expect("join run2").expect("run2");

    assert_eq!(
        poster.calls(),
        2,
        "concurrent overlapping runs post one settlement sweep and one fee variance"
    );
    let settlement_prefix = format!("settlement:attempt:{}:", attempt.attempt);
    let settlement_ids = ledger_entry_ids(&pool, "SETTLEMENT_SWEEP", &settlement_prefix).await;
    assert_eq!(settlement_ids.len(), 1);
    assert_entry_balanced(&pool, settlement_ids[0]).await;
    assert_eq!(
        ledger_entry_lines(&pool, settlement_ids[0]).await,
        vec![
            (
                "GATEWAY_CLEARING".to_owned(),
                "CREDIT".to_owned(),
                Decimal::new(1_000_000, 4),
            ),
            (
                "GATEWAY_FEE_ACCRUAL".to_owned(),
                "DEBIT".to_owned(),
                Decimal::new(25_000, 4),
            ),
            (
                "TREASURY".to_owned(),
                "DEBIT".to_owned(),
                Decimal::new(975_000, 4),
            ),
        ]
    );
    let fee_prefix = format!("fee-variance:{}:", attempt.attempt);
    let fee_ids = ledger_entry_ids(&pool, "FEE_VARIANCE", &fee_prefix).await;
    assert_eq!(fee_ids.len(), 1);
    assert_entry_balanced(&pool, fee_ids[0]).await;
    let concurrent_fee_variances: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM((stats_json ->> 'feeVariances')::bigint), 0)::bigint
           FROM reconciliation_runs WHERE id = ANY($1::uuid[])",
    )
    .bind(vec![run1, run2])
    .fetch_one(&pool)
    .await
    .expect("concurrent stats");
    assert_eq!(concurrent_fee_variances, 1);
    let all_entries = vec![settlement_ids[0], fee_ids[0]];
    let nets: Vec<(String, Decimal)> = sqlx::query(
        "SELECT ga.account_type::text AS account_type,
                SUM(CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END) AS net
           FROM journal_lines jl
           JOIN gl_accounts ga ON ga.id = jl.gl_account_id
          WHERE jl.entry_id = ANY($1::uuid[])
          GROUP BY ga.account_type::text
          ORDER BY ga.account_type::text",
    )
    .bind(all_entries.clone())
    .fetch_all(&pool)
    .await
    .expect("account nets after concurrency")
    .into_iter()
    .map(|row| {
        (
            row.get::<String, _>("account_type"),
            row.get::<Decimal, _>("net"),
        )
    })
    .collect();
    assert_eq!(
        nets,
        vec![
            ("GATEWAY_CLEARING".to_owned(), Decimal::new(-1_000_000, 4)),
            ("GATEWAY_FEE_ACCRUAL".to_owned(), Decimal::new(20_000, 4)),
            ("GATEWAY_FEE_EXPENSE".to_owned(), Decimal::new(5_000, 4)),
            ("TREASURY".to_owned(), Decimal::new(975_000, 4)),
        ]
    );

    // A later revised statement still posts only its incremental fee delta after the concurrent
    // pair, proving the durable state is coherent and serialised.
    let run3 = seed_run(
        &pool,
        source,
        object,
        &format!("{:0>64}", Uuid::now_v7().simple()),
    )
    .await;
    let csv_revised = format!(
        "ref,prov,batch,amount,fee,ccy,when,type\n{reference},{provider_ref},,100.0000,2.8000,{},2026-12-01T10:00:00,SETTLEMENT\n",
        scene.currency
    );
    let revised_handler = make_handler(&pool, poster.clone(), &csv_revised).await;
    revised_handler
        .handle(&reconciliation_job(run3))
        .await
        .expect("revised run");
    assert_eq!(
        poster.calls(),
        3,
        "the revised run posts only the 0.3000 fee delta"
    );
    let fee_ids = ledger_entry_ids(&pool, "FEE_VARIANCE", &fee_prefix).await;
    assert_eq!(fee_ids.len(), 2);
    let settlement_ids = ledger_entry_ids(&pool, "SETTLEMENT_SWEEP", &settlement_prefix).await;
    assert_eq!(settlement_ids.len(), 1, "settlement sweep stays single");
    for id in &fee_ids {
        assert_entry_balanced(&pool, *id).await;
    }
    let cumulative_accrual: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(CASE
                    WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'CREDIT' THEN jl.amount
                    WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'DEBIT' THEN -jl.amount
                    ELSE 0 END), 0)
           FROM journal_lines jl
           JOIN gl_accounts ga ON ga.id = jl.gl_account_id
          WHERE jl.entry_id = ANY($1::uuid[])",
    )
    .bind(fee_ids.clone())
    .fetch_one(&pool)
    .await
    .expect("cumulative fee variance after revised run");
    assert_eq!(cumulative_accrual, Decimal::new(8_000, 4));

    cleanup_remediation_ledger(
        &pool,
        &accounts,
        &poster.entries(),
        &[attempt.attempt],
        &[run1, run2, run3],
    )
    .await;
    cleanup_runs_and_sources(&pool, &[run1, run2, run3], &[source]).await;
    cleanup_scene(&pool, &scene, &[attempt], &[]).await;
}
