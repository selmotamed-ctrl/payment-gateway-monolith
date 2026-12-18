//! A14 worker remediation integration tests for the core binary adapters.
//!
//! Run against a migrated PostgreSQL 18 database:
//! `PG_TEST_DATABASE_URL=postgresql://postgres@127.0.0.1:55434/worker_fix_test \
//!      REQUIRE_DB_TESTS=1 cargo test -p core-rs --test worker_remediation -- --test-threads=1`
//!
//! They exercise the real `LedgerScenarioPoster` (F1) through `pg_gov_exec::templates` +
//! `pg_ledger::post_entry` on the caller's transaction, and the live per-call evaluation of the
//! `async_inbound_v2` feature flag used by the inbox worker policy (F4).

use std::time::Duration;

use core_rs::routes::admin_evolution::feature_flag_enabled;
use core_rs::worker_ports::scenario_poster::LedgerScenarioPoster;
use pg_workers::db::APPEND_ONLY_CLEANUP_SQL;
use pg_workers::lifecycle_workers::{PostingContext, ScenarioPoster};
use rust_decimal::Decimal;
use serde_json::json;
use sqlx::{PgPool, Row};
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

fn random_currency() -> String {
    // UUID v7's leading bytes are a timestamp; use the trailing random bytes so two scenes in one
    // test cannot collide and cleanup never races another fixture's currency.
    let seed = Uuid::now_v7();
    let bytes = seed.as_bytes();
    format!(
        "{}{}{}",
        ['Q', 'X', 'Z'][(bytes[15] as usize) % 3],
        (b'A' + (bytes[14] % 26)) as char,
        (b'A' + (bytes[13] % 26)) as char
    )
}

struct LedgerScene {
    gateway: Uuid,
    credential_set: Uuid,
    currency: String,
    treasury: Uuid,
    clearing: Uuid,
    accrual: Uuid,
    expense: Uuid,
}

impl LedgerScene {
    fn context(&self) -> PostingContext {
        PostingContext {
            gateway_id: self.gateway.to_string(),
            env: Some("LIVE".to_owned()),
            credential_set_id: Some(self.credential_set.to_string()),
            currency: self.currency.clone(),
        }
    }
}

async fn seed_ledger_scene(pool: &PgPool) -> LedgerScene {
    let suffix = Uuid::now_v7().simple().to_string();
    let currency = random_currency();
    sqlx::query("INSERT INTO currencies (code, minor_unit, active) VALUES ($1, 4, true)")
        .bind(&currency)
        .execute(pool)
        .await
        .expect("currency");

    let gateway = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gateways (id, created_at, updated_at, code, name, operator, aliases, kind, status)
         VALUES ($1, now(), now(), $2, $2, 'TEST', '[]'::jsonb, 'DIRECT'::\"GatewayKind\",
                 'LIVE'::\"GatewayStatus\")",
    )
    .bind(gateway)
    .bind(format!("ledger-wg-{suffix}"))
    .execute(pool)
    .await
    .expect("gateway");

    let credential_set = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO credential_sets (id, created_at, updated_at, gateway_id, env, owner_type,
                                      settlement_target, entries_ciphertext, status)
         VALUES ($1, now(), now(), $2, 'LIVE'::\"GatewayEnvironmentType\",
                 'PLATFORM'::\"CredentialOwnerType\", 'PLATFORM_CLEARING'::\"SettlementTarget\",
                 '[]'::jsonb, 'VERIFIED'::\"CredentialStatus\")",
    )
    .bind(credential_set)
    .bind(gateway)
    .execute(pool)
    .await
    .expect("credential set");

    let account = |id: Uuid,
                   account_type: &'static str,
                   gateway_id: Option<Uuid>,
                   credential_set_id: Option<Uuid>,
                   env: Option<&'static str>| {
        let pool = pool.clone();
        let currency = currency.clone();
        async move {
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
            .bind(&currency)
            .execute(&pool)
            .await
            .expect("gl account");
        }
    };

    let treasury = Uuid::now_v7();
    account(treasury, "TREASURY", None, None, None).await;
    let clearing = Uuid::now_v7();
    account(
        clearing,
        "GATEWAY_CLEARING",
        Some(gateway),
        Some(credential_set),
        Some("LIVE"),
    )
    .await;
    let accrual = Uuid::now_v7();
    account(accrual, "GATEWAY_FEE_ACCRUAL", None, None, None).await;
    let expense = Uuid::now_v7();
    account(expense, "GATEWAY_FEE_EXPENSE", None, None, None).await;

    LedgerScene {
        gateway,
        credential_set,
        currency,
        treasury,
        clearing,
        accrual,
        expense,
    }
}

async fn cleanup_ledger_scene(pool: &PgPool, scene: &LedgerScene, entries: &[Uuid]) {
    let mut tx = pool.begin().await.expect("cleanup tx");
    sqlx::query(APPEND_ONLY_CLEANUP_SQL)
        .execute(&mut *tx)
        .await
        .expect("cleanup bypass");
    for entry in entries {
        sqlx::query("DELETE FROM journal_lines WHERE entry_id = $1::uuid")
            .bind(entry)
            .execute(&mut *tx)
            .await
            .expect("cleanup lines");
        sqlx::query("DELETE FROM journal_entries WHERE id = $1::uuid")
            .bind(entry)
            .execute(&mut *tx)
            .await
            .expect("cleanup entries");
        sqlx::query("DELETE FROM outbox_events WHERE aggregate_id = $1")
            .bind(entry.to_string())
            .execute(&mut *tx)
            .await
            .expect("cleanup outbox");
        sqlx::query("DELETE FROM audit_log WHERE entity_id = $1")
            .bind(entry.to_string())
            .execute(&mut *tx)
            .await
            .expect("cleanup audit");
    }
    let accounts = [scene.treasury, scene.clearing, scene.accrual, scene.expense];
    let account_ids = accounts.to_vec();
    sqlx::query("DELETE FROM rm_ledger_daily_balances WHERE gl_account_id = ANY($1::uuid[])")
        .bind(account_ids.clone())
        .execute(&mut *tx)
        .await
        .expect("cleanup daily balances");
    sqlx::query("DELETE FROM gl_account_shards WHERE gl_account_id = ANY($1::uuid[])")
        .bind(account_ids.clone())
        .execute(&mut *tx)
        .await
        .expect("cleanup shards");
    sqlx::query("DELETE FROM gl_accounts WHERE id = ANY($1::uuid[])")
        .bind(account_ids.clone())
        .execute(&mut *tx)
        .await
        .expect("cleanup gl accounts");
    sqlx::query("DELETE FROM credential_sets WHERE id = $1")
        .bind(scene.credential_set)
        .execute(&mut *tx)
        .await
        .expect("cleanup credential set");
    sqlx::query("DELETE FROM gateways WHERE id = $1")
        .bind(scene.gateway)
        .execute(&mut *tx)
        .await
        .expect("cleanup gateway");
    sqlx::query("DELETE FROM currencies WHERE code = $1")
        .bind(&scene.currency)
        .execute(&mut *tx)
        .await
        .expect("cleanup currency");
    tx.commit().await.expect("cleanup commit");
}

#[tokio::test]
async fn real_scenario_poster_posts_sweep_and_fee_variance_idempotently() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_ledger_scene(&pool).await;
    let poster = LedgerScenarioPoster::new();
    let suffix = Uuid::now_v7().simple().to_string();
    let sweep_ref = format!(
        "settlement:batch-{suffix}:{}:LIVE:{}:{}",
        scene.gateway, scene.credential_set, scene.currency
    );
    let sweep_values = json!({
        "amount": "10.5000",
        "gatewayFeeAmount": "0.5000",
        "settledAmount": "10.0000",
    });

    // SettlementSweep: DR Treasury 10.0000 + DR GatewayFeeAccrual 0.5000 / CR GatewayClearing 10.5000.
    let mut tx = pool.begin().await.expect("sweep tx");
    let first = poster
        .post_scenario(
            &mut tx,
            "SETTLEMENT_SWEEP",
            &sweep_ref,
            &sweep_values,
            &scene.context(),
        )
        .await
        .expect("post sweep")
        .expect("journal entry id");
    tx.commit().await.expect("commit sweep");

    let lines = sqlx::query(
        "SELECT gl_account_id, direction::text AS direction, amount
           FROM journal_lines WHERE entry_id = $1 ORDER BY direction::text, gl_account_id",
    )
    .bind(first)
    .fetch_all(&pool)
    .await
    .expect("sweep lines");
    assert_eq!(lines.len(), 3, "settlement sweep has three lines");
    let mut debit_total = Decimal::ZERO;
    let mut credit_total = Decimal::ZERO;
    for line in &lines {
        let account: Uuid = line.get("gl_account_id");
        let direction: String = line.get("direction");
        let amount: Decimal = line.get("amount");
        match direction.as_str() {
            "DEBIT" => {
                debit_total += amount;
                assert!(
                    account == scene.treasury || account == scene.accrual,
                    "unexpected debit account {account}"
                );
            }
            "CREDIT" => {
                credit_total += amount;
                assert_eq!(account, scene.clearing, "clearing account credited");
            }
            other => panic!("unexpected direction {other}"),
        }
    }
    assert_eq!(debit_total, credit_total, "entry is balanced");
    assert_eq!(debit_total, Decimal::new(105_000, 4));
    let treasury_line: Decimal = sqlx::query_scalar(
        "SELECT amount FROM journal_lines WHERE entry_id = $1 AND gl_account_id = $2 AND direction = 'DEBIT'",
    )
    .bind(first)
    .bind(scene.treasury)
    .fetch_one(&pool)
    .await
    .expect("treasury line");
    assert_eq!(treasury_line, Decimal::new(100_000, 4));
    let accrual_line: Decimal = sqlx::query_scalar(
        "SELECT amount FROM journal_lines WHERE entry_id = $1 AND gl_account_id = $2 AND direction = 'DEBIT'",
    )
    .bind(first)
    .bind(scene.accrual)
    .fetch_one(&pool)
    .await
    .expect("accrual line");
    assert_eq!(accrual_line, Decimal::new(5_000, 4));

    // SettlementSweep ID: ref_type SETTLEMENT_SWEEP, unique reference.
    let sweep_entry: (String, String) =
        sqlx::query_as("SELECT ref_type::text, ref_id FROM journal_entries WHERE id = $1")
            .bind(first)
            .fetch_one(&pool)
            .await
            .expect("sweep entry metadata");
    assert_eq!(
        sweep_entry,
        ("SETTLEMENT_SWEEP".to_owned(), sweep_ref.clone())
    );

    // The system audit row is recorded once for the created posting.
    let audit_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'SETTLEMENT_SWEEP_POSTED' AND entity_id = $1::text",
    )
    .bind(first.to_string())
    .fetch_one(&pool)
    .await
    .expect("audit count");
    assert_eq!(audit_rows, 1);
    let outbox_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE topic = 'ledger.entry_posted' AND aggregate_id = $1::text",
    )
    .bind(first.to_string())
    .fetch_one(&pool)
    .await
    .expect("outbox count");
    assert_eq!(outbox_rows, 1, "poster emits the ledger outbox row");

    // Replay of the same reference returns the existing entry and writes no second row/audit.
    let mut tx = pool.begin().await.expect("replay tx");
    let replay = poster
        .post_scenario(
            &mut tx,
            "SETTLEMENT_SWEEP",
            &sweep_ref,
            &sweep_values,
            &scene.context(),
        )
        .await
        .expect("replay sweep")
        .expect("existing entry id");
    tx.commit().await.expect("commit replay");
    assert_eq!(replay, first, "same journal entry returned");
    let entries: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM journal_entries WHERE ref_type = 'SETTLEMENT_SWEEP' AND ref_id = $1",
    )
    .bind(&sweep_ref)
    .fetch_one(&pool)
    .await
    .expect("entry count");
    assert_eq!(entries, 1);
    let audit_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'SETTLEMENT_SWEEP_POSTED' AND entity_id = $1::text",
    )
    .bind(first.to_string())
    .fetch_one(&pool)
    .await
    .expect("audit after replay");
    assert_eq!(audit_after, 1, "replay writes no second audit row");
    let lines_after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM journal_lines WHERE entry_id = $1")
            .bind(first)
            .fetch_one(&pool)
            .await
            .expect("lines after replay");
    assert_eq!(lines_after, 3, "replay writes no duplicate lines");

    // FeeVarianceTrueUp: DR GatewayFeeExpense 0.7500 / CR GatewayFeeAccrual 0.7500.
    let variance_ref = format!("fee-variance:{}:{suffix}", Uuid::now_v7());
    let variance_values = json!({
        "amount": "0.7500",
        "varianceAmount": "0.7500",
    });
    let mut tx = pool.begin().await.expect("variance tx");
    let variance_entry = poster
        .post_scenario(
            &mut tx,
            "FEE_VARIANCE_TRUE_UP",
            &variance_ref,
            &variance_values,
            &scene.context(),
        )
        .await
        .expect("post variance")
        .expect("variance entry id");
    tx.commit().await.expect("commit variance");
    let variance_lines = sqlx::query(
        "SELECT gl_account_id, direction::text AS direction, amount
           FROM journal_lines WHERE entry_id = $1 ORDER BY direction::text",
    )
    .bind(variance_entry)
    .fetch_all(&pool)
    .await
    .expect("variance lines");
    assert_eq!(variance_lines.len(), 2);
    for line in &variance_lines {
        let amount: Decimal = line.get("amount");
        assert_eq!(amount, Decimal::new(7_500, 4));
        let account: Uuid = line.get("gl_account_id");
        let direction: String = line.get("direction");
        if direction == "DEBIT" {
            assert_eq!(account, scene.expense);
        } else {
            assert_eq!(direction, "CREDIT");
            assert_eq!(account, scene.accrual);
        }
    }
    let variance_entry_meta: (String, String) =
        sqlx::query_as("SELECT ref_type::text, ref_id FROM journal_entries WHERE id = $1")
            .bind(variance_entry)
            .fetch_one(&pool)
            .await
            .expect("variance metadata");
    assert_eq!(
        variance_entry_meta,
        ("FEE_VARIANCE".to_owned(), variance_ref.clone())
    );
    let variance_audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'FEE_VARIANCE_TRUE_UP_POSTED' AND entity_id = $1::text",
    )
    .bind(variance_entry.to_string())
    .fetch_one(&pool)
    .await
    .expect("variance audit");
    assert_eq!(variance_audit, 1);

    // A negative signed variance reverses the legs: DR GatewayFeeAccrual / CR GatewayFeeExpense.
    let negative_ref = format!("fee-variance:{}:{suffix}", Uuid::now_v7());
    let negative_values = json!({
        "amount": "0.2500",
        "varianceAmount": "-0.2500",
    });
    let mut tx = pool.begin().await.expect("negative variance tx");
    let negative_entry = poster
        .post_scenario(
            &mut tx,
            "FEE_VARIANCE_TRUE_UP",
            &negative_ref,
            &negative_values,
            &scene.context(),
        )
        .await
        .expect("post negative variance")
        .expect("negative variance entry id");
    tx.commit().await.expect("commit negative variance");
    let negative_lines = sqlx::query(
        "SELECT gl_account_id, direction::text AS direction, amount
           FROM journal_lines WHERE entry_id = $1 ORDER BY direction::text",
    )
    .bind(negative_entry)
    .fetch_all(&pool)
    .await
    .expect("negative variance lines");
    assert_eq!(negative_lines.len(), 2);
    for line in &negative_lines {
        let amount: Decimal = line.get("amount");
        let account: Uuid = line.get("gl_account_id");
        let direction: String = line.get("direction");
        assert_eq!(amount, Decimal::new(2_500, 4));
        if direction == "DEBIT" {
            assert_eq!(account, scene.accrual, "negative variance debits accrual");
        } else {
            assert_eq!(direction, "CREDIT");
            assert_eq!(account, scene.expense, "negative variance credits expense");
        }
    }

    cleanup_ledger_scene(&pool, &scene, &[first, variance_entry, negative_entry]).await;
}

#[tokio::test]
async fn scenario_poster_rejects_unknown_scenarios_and_zero_variance() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let scene = seed_ledger_scene(&pool).await;
    let poster = LedgerScenarioPoster::new();
    let mut tx = pool.begin().await.expect("tx");
    let unknown = poster
        .post_scenario(
            &mut tx,
            "NOT_A_SCENARIO",
            "ref-1",
            &json!({}),
            &scene.context(),
        )
        .await
        .expect_err("unknown scenario refused");
    assert!(unknown.to_string().contains("LEDGER_SCENARIO_UNSUPPORTED"));
    tx.rollback().await.expect("rollback");
    let mut tx = pool.begin().await.expect("tx2");
    let zero = poster
        .post_scenario(
            &mut tx,
            "FEE_VARIANCE_TRUE_UP",
            "ref-zero",
            &json!({"amount": "0.0000", "varianceAmount": "0.0000"}),
            &scene.context(),
        )
        .await
        .expect("zero variance skipped");
    assert!(zero.is_none(), "zero variance writes no journal");
    tx.rollback().await.expect("rollback2");
    cleanup_ledger_scene(&pool, &scene, &[]).await;
}

#[tokio::test]
async fn async_inbound_v2_flag_is_re_evaluated_per_call() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let key = format!("test_dyn_drain_{}", Uuid::now_v7().simple());
    sqlx::query(
        "INSERT INTO feature_flags (key, description, enabled, rules_json, version)
         VALUES ($1, 'worker test dynamic flag', false, '{}'::jsonb, 1)",
    )
    .bind(&key)
    .execute(&pool)
    .await
    .expect("insert flag");
    assert!(!feature_flag_enabled(&pool, &key, "LIVE", None)
        .await
        .expect("disabled flag"));
    sqlx::query("UPDATE feature_flags SET enabled = true WHERE key = $1")
        .bind(&key)
        .execute(&pool)
        .await
        .expect("enable flag");
    assert!(
        feature_flag_enabled(&pool, &key, "LIVE", None)
            .await
            .expect("enabled flag"),
        "a flag change is visible on the next evaluation"
    );
    sqlx::query("UPDATE feature_flags SET enabled = false WHERE key = $1")
        .bind(&key)
        .execute(&pool)
        .await
        .expect("disable flag");
    assert!(!feature_flag_enabled(&pool, &key, "LIVE", None)
        .await
        .expect("disabled again"));
    sqlx::query("DELETE FROM feature_flags WHERE key = $1")
        .bind(&key)
        .execute(&pool)
        .await
        .expect("cleanup flag");
}
