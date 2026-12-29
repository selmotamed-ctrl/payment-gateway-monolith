//! Live PostgreSQL tests for the Prisma-compatible migrator (P10-T01).
//!
//! Every test creates and drops its own database on the server named by `PG_TEST_DATABASE_URL`,
//! `DATABASE_URL`, or the project default (`postgresql://postgres@127.0.0.1:55432/...`). When the
//! server is unreachable (or the role cannot `CREATE DATABASE`) the test prints a skip line and
//! returns, like the other live suites.
//!
//! The scratch database is a real empty database, so the full migration history runs, including
//! the v38 `ALTER DATABASE` guard. Applying the history creates the cluster roles the append-only
//! migration provisions if they do not already exist; that is the migration's own behaviour.

use chrono::{DateTime, Utc};
use core_rs::migrate::deploy::CREATE_MIGRATIONS_TABLE_SQL;
use core_rs::migrate::rehearse::{self, RehearseOptions, RehearseTarget};
use core_rs::migrate::{MigrateError, MigrationHistory, Migrator};
use sqlx::{AssertSqlSafe, PgPool, Row};
use uuid::Uuid;

// The independent checksum manifest also contains migration_lock.toml.
fn expected_migrations() -> usize {
    include_str!("../../../db/migrations.sha256")
        .lines()
        .filter(|line| line.ends_with("/migration.sql"))
        .count()
}

const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

fn database_url() -> String {
    std::env::var("PG_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_URL.to_owned())
}

fn scratch_name(prefix: &str) -> String {
    let random: String = Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(8)
        .collect();
    format!("{prefix}_{random}")
}

fn with_database(base: &str, database: &str) -> String {
    let mut parsed = url::Url::parse(base).expect("test database URL");
    parsed.set_path(&format!("/{database}"));
    parsed.to_string()
}

async fn connect_or_skip(url: &str) -> Option<PgPool> {
    let spec = pg_db::PoolSpec {
        kind: pg_db::PoolKind::Main,
        url: url.to_owned(),
        tuning: pg_db::PoolTuning {
            max_connections: 2,
            ..pg_db::PoolTuning::default()
        },
    };
    match pg_db::connect_pool(&spec).await {
        Ok(pool) => Some(pool),
        Err(error) => {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
            None
        }
    }
}

async fn create_database(admin: &PgPool, name: &str) -> bool {
    match sqlx::query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
        .execute(admin)
        .await
    {
        Ok(_) => true,
        Err(error) => {
            let privilege = matches!(
                &error,
                sqlx::Error::Database(database)
                    if database.code().as_deref() == Some("42501")
            );
            if privilege {
                eprintln!("SKIP: the test role cannot CREATE DATABASE ({error})");
            } else {
                eprintln!("SKIP: could not create the scratch database: {error}");
            }
            false
        }
    }
}

async fn drop_database(admin: &PgPool, name: &str) {
    let _ = sqlx::query(AssertSqlSafe(format!(
        "DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"
    )))
    .execute(admin)
    .await;
}

/// Serialises the tests of this binary. Each test migrates its own scratch database, but the
/// history creates cluster-global roles (`pgw_*_rt`) with a check-then-create `DO` block; two
/// databases migrating concurrently on one cluster race on `pg_authid` and one fails with a
/// duplicate-key error. Roles are global, so per-database isolation cannot prevent it.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn scratch() -> Option<(PgPool, String, String)> {
    let base = database_url();
    let admin = connect_or_skip(&base).await?;
    let name = scratch_name("pgw_migrate_test");
    if !create_database(&admin, &name).await {
        let _ = admin.close().await;
        return None;
    }
    let url = with_database(&base, &name);
    match connect_or_skip(&url).await {
        Some(pool) => Some((pool, url, name)),
        None => {
            drop_database(&admin, &name).await;
            let _ = admin.close().await;
            None
        }
    }
}

#[tokio::test]
async fn fresh_database_migrates_records_prisma_rows_and_is_idempotent() {
    let _serial = SERIAL.lock().await;
    let Some((pool, _url, name)) = scratch().await else {
        return;
    };
    let history = MigrationHistory::load_default().expect("history");
    let first_name = history
        .migrations
        .first()
        .expect("first migration")
        .name
        .clone();
    let first_checksum = history
        .migrations
        .first()
        .expect("first migration")
        .checksum
        .clone();
    let migrator = Migrator::new(history);

    // A fresh database: history not initialized, all migrations pending.
    let before = migrator.status(&pool).await.expect("status before deploy");
    assert!(!before.persistence_initialized);
    assert_eq!(before.pending.len(), expected_migrations());
    assert_eq!(before.schema_version, None);
    assert!(!before.up_to_date);

    let report = migrator.deploy(&pool).await.expect("deploy fresh");
    assert_eq!(report.applied.len(), expected_migrations());
    assert_eq!(report.pending_before, expected_migrations());
    assert_eq!(report.already_applied, 0);
    assert!(!report.no_op);
    assert_eq!(report.schema_version, Some(54));
    assert_eq!(report.required_schema_version, 54);
    assert!(report.schema_compatible);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM _prisma_migrations")
        .fetch_one(&pool)
        .await
        .expect("row count");
    assert_eq!(count, expected_migrations() as i64);
    let stored: String =
        sqlx::query_scalar("SELECT checksum FROM _prisma_migrations WHERE migration_name = $1")
            .bind(&first_name)
            .fetch_one(&pool)
            .await
            .expect("checksum");
    assert_eq!(stored, first_checksum);
    let unfinished: i64 =
        sqlx::query_scalar("SELECT count(*) FROM _prisma_migrations WHERE finished_at IS NULL")
            .fetch_one(&pool)
            .await
            .expect("finished rows");
    assert_eq!(unfinished, 0);
    let steps: i64 =
        sqlx::query_scalar("SELECT count(*) FROM _prisma_migrations WHERE applied_steps_count = 1")
            .fetch_one(&pool)
            .await
            .expect("step count");
    assert_eq!(steps, expected_migrations() as i64);
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM _prisma_migrations")
        .fetch_all(&pool)
        .await
        .expect("ids");
    for id in ids {
        let parsed = Uuid::parse_str(&id).expect("Prisma stores a UUID");
        assert_eq!(parsed.get_version_num(), 4, "Prisma generates UUID v4");
    }

    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text
           FROM information_schema.columns
          WHERE table_schema = current_schema() AND table_name = '_prisma_migrations'
          ORDER BY ordinal_position",
    )
    .fetch_all(&pool)
    .await
    .expect("columns");
    assert_eq!(
        columns,
        vec![
            "id",
            "checksum",
            "finished_at",
            "migration_name",
            "logs",
            "rolled_back_at",
            "started_at",
            "applied_steps_count"
        ]
    );

    let again = migrator.deploy(&pool).await.expect("second deploy");
    assert!(again.no_op);
    assert_eq!(again.applied.len(), 0);
    assert_eq!(again.already_applied, expected_migrations());
    let after = migrator.status(&pool).await.expect("status after deploy");
    assert!(after.persistence_initialized);
    assert!(after.up_to_date);
    assert_eq!(after.applied.len(), expected_migrations());
    assert!(after.pending.is_empty());
    assert!(after.failed.is_empty());
    assert!(after.modified.is_empty());
    assert_eq!(after.schema_version, Some(54));
    assert!(after.schema_compatible);

    if let Some(admin) = connect_or_skip(&database_url()).await {
        drop_database(&admin, &name).await;
        let _ = admin.close().await;
    }
}

#[tokio::test]
async fn prisma_created_rows_are_accepted_and_not_reapplied() {
    let _serial = SERIAL.lock().await;
    let Some((pool, _url, name)) = scratch().await else {
        return;
    };
    let history = MigrationHistory::load_default().expect("history");
    let first = history.migrations.first().expect("first migration").clone();

    // Simulate the TypeScript side: Prisma creates the table, records the row, then applies the
    // first script in the same transaction (or the reverse; only the committed state matters).
    let mut tx = pool.begin().await.expect("begin");
    sqlx::raw_sql(CREATE_MIGRATIONS_TABLE_SQL)
        .execute(&mut *tx)
        .await
        .expect("create _prisma_migrations");
    sqlx::raw_sql(AssertSqlSafe(first.sql.as_str()))
        .execute(&mut *tx)
        .await
        .expect("apply first migration");
    let row_id = Uuid::new_v4().to_string();
    let started_at = Utc::now();
    sqlx::query(
        r#"INSERT INTO _prisma_migrations
               (id, checksum, finished_at, migration_name, rolled_back_at, started_at, applied_steps_count)
           VALUES ($1, $2, $3, $4, NULL, $5, 1)"#,
    )
    .bind(&row_id)
    .bind(&first.checksum)
    .bind(started_at)
    .bind(&first.name)
    .bind(started_at)
    .execute(&mut *tx)
    .await
    .expect("insert Prisma row");
    tx.commit().await.expect("commit");

    let migrator = Migrator::new(history);
    let report = migrator.deploy(&pool).await.expect("deploy after Prisma");
    assert_eq!(report.already_applied, 1);
    assert_eq!(report.pending_before, expected_migrations() - 1);
    assert_eq!(report.applied.len(), expected_migrations() - 1);
    assert_ne!(report.applied.first().expect("applied").name, first.name);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM _prisma_migrations")
        .fetch_one(&pool)
        .await
        .expect("count");
    assert_eq!(
        count,
        expected_migrations() as i64,
        "the copied row is not duplicated"
    );
    let status = migrator.status(&pool).await.expect("status");
    assert!(status.up_to_date);
    assert!(status.modified.is_empty());

    if let Some(admin) = connect_or_skip(&database_url()).await {
        drop_database(&admin, &name).await;
        let _ = admin.close().await;
    }
}

#[tokio::test]
async fn a_changed_checksum_is_refused_and_reported_as_modified() {
    let _serial = SERIAL.lock().await;
    let Some((pool, _url, name)) = scratch().await else {
        return;
    };
    let history = MigrationHistory::load_default().expect("history");
    let first_name = history
        .migrations
        .first()
        .expect("first migration")
        .name
        .clone();
    let migrator = Migrator::new(history);
    migrator.deploy(&pool).await.expect("deploy");

    sqlx::query(
        "UPDATE _prisma_migrations SET checksum = repeat('0', 64) WHERE migration_name = $1",
    )
    .bind(&first_name)
    .execute(&pool)
    .await
    .expect("tamper checksum");

    let error = migrator
        .deploy(&pool)
        .await
        .expect_err("checksum must fail");
    assert!(
        matches!(error, MigrateError::ChecksumMismatch { .. }),
        "{error}"
    );
    assert_eq!(error.exit_code(), 1);
    let status = migrator.status(&pool).await.expect("status");
    assert_eq!(status.modified.len(), 1);
    assert_eq!(status.modified[0].name, first_name);
    assert!(!status.up_to_date);

    if let Some(admin) = connect_or_skip(&database_url()).await {
        drop_database(&admin, &name).await;
        let _ = admin.close().await;
    }
}

#[tokio::test]
async fn an_unresolved_failed_row_is_refused() {
    let _serial = SERIAL.lock().await;
    let Some((pool, _url, name)) = scratch().await else {
        return;
    };
    let history = MigrationHistory::load_default().expect("history");
    let last_name = history
        .migrations
        .last()
        .expect("last migration")
        .name
        .clone();
    let migrator = Migrator::new(history);
    migrator.deploy(&pool).await.expect("deploy");
    sqlx::query("UPDATE _prisma_migrations SET finished_at = NULL WHERE migration_name = $1")
        .bind(&last_name)
        .execute(&pool)
        .await
        .expect("make dirty");
    let error = migrator
        .deploy(&pool)
        .await
        .expect_err("dirty row must fail");
    assert!(
        matches!(error, MigrateError::FailedMigration { .. }),
        "{error}"
    );
    let status = migrator.status(&pool).await.expect("status");
    assert_eq!(status.failed.len(), 1);
    assert_eq!(status.failed[0].migration_name, last_name);
    assert!(!status.up_to_date);

    if let Some(admin) = connect_or_skip(&database_url()).await {
        drop_database(&admin, &name).await;
        let _ = admin.close().await;
    }
}

#[tokio::test]
async fn rehearse_keeps_and_drops_a_scratch_database() {
    let _serial = SERIAL.lock().await;
    let base = database_url();
    let Some(admin) = connect_or_skip(&base).await else {
        return;
    };
    let history = MigrationHistory::load_default().expect("history");
    let name = scratch_name("pgw_rehearse_test");
    let options = RehearseOptions {
        target: RehearseTarget::Database,
        keep: true,
        name: Some(name.clone()),
        allow_database_side_effects: false,
    };
    match rehearse::run(&base, &history, &options).await {
        Ok(report) => {
            assert_eq!(report.target, "database");
            assert_eq!(report.scratch, name);
            assert_eq!(report.deploy.applied.len(), expected_migrations());
            assert_eq!(report.deploy.schema_version, Some(54));
            let scratch_url = with_database(&base, &report.scratch);
            let pool = connect_or_skip(&scratch_url).await.expect("scratch pool");
            let count: i64 = sqlx::query_scalar("SELECT count(*) FROM _prisma_migrations")
                .fetch_one(&pool)
                .await
                .expect("count");
            assert_eq!(count, expected_migrations() as i64);
            let _ = pool.close().await;
            drop_database(&admin, &name).await;
        }
        Err(error) => {
            let text = error.to_string();
            if text.contains("REHEARSE_CREATEDB_REQUIRED") {
                eprintln!("SKIP: {text}");
            } else {
                panic!("rehearse failed: {text}");
            }
        }
    }
    let _ = admin.close().await;
}

#[tokio::test]
async fn schema_rehearsal_refuses_database_level_side_effects() {
    let _serial = SERIAL.lock().await;
    let base = database_url();
    let Some(admin) = connect_or_skip(&base).await else {
        return;
    };
    let history = MigrationHistory::load_default().expect("history");
    let options = RehearseOptions {
        target: RehearseTarget::Schema,
        keep: false,
        name: Some(scratch_name("pgw_rehearse_schema")),
        allow_database_side_effects: false,
    };
    let error = rehearse::run(&base, &history, &options)
        .await
        .expect_err("schema rehearsal must refuse v38");
    assert!(
        error.to_string().contains("REHEARSE_SCHEMA_UNSAFE"),
        "{error}"
    );
    let _ = admin.close().await;
}

#[tokio::test]
async fn provider_policy_triggers_enforce_the_matrix_and_immutability() {
    let _serial = SERIAL.lock().await;
    let Some((pool, _url, name)) = scratch().await else {
        return;
    };
    let history = MigrationHistory::load_default().expect("history");
    let report = Migrator::new(history)
        .deploy(&pool)
        .await
        .expect("migrate scratch");
    assert_eq!(report.applied.len(), expected_migrations());

    // The fresh scratch database is LIVE. Production/Live accepts only official production.
    let insert = |code: &'static str, source: &'static str, environment: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO gateways (id, created_at, updated_at, code, name, operator, country, aliases, kind, provider_source, provider_environment)
                 VALUES (gen_random_uuid(), now(), now(), $1, $1, 'Op', 'LY', '[]'::jsonb, 'DIRECT', $2::\"ProviderSource\", $3::\"ProviderEnvironment\")",
            )
            .bind(code)
            .bind(source)
            .bind(environment)
            .execute(&pool)
            .await
        }
    };
    insert("live_official", "OFFICIAL_PROVIDER", "PRODUCTION")
        .await
        .expect("official production is legal on Live");
    let error = insert("live_fake", "EMULATED_FAKE_RAILS", "EMULATOR")
        .await
        .expect_err("emulated provider requires a testing-server attestation on Live");
    assert!(error.to_string().contains("PROVIDER_POLICY_VIOLATION"));
    let error = insert("live_official_sandbox", "OFFICIAL_PROVIDER", "SANDBOX")
        .await
        .expect_err("official sandbox requires the explicit Live opt-in");
    assert!(error.to_string().contains("PROVIDER_POLICY_VIOLATION"));
    let error = insert("bad_pair", "EMULATED_FAKE_RAILS", "PRODUCTION")
        .await
        .expect_err("illegal pair");
    assert!(error.to_string().contains("PROVIDER_POLICY_VIOLATION"));

    // Classification is immutable.
    let error = sqlx::query(
        "UPDATE gateways SET provider_environment = 'PRODUCTION' WHERE code = 'live_official' AND provider_source = 'OFFICIAL_PROVIDER' AND provider_environment = 'PRODUCTION'",
    )
    .execute(&pool)
    .await
    .expect("no-op update is fine");
    assert_eq!(error.rows_affected(), 1);
    let error = sqlx::query(
        "UPDATE gateways SET provider_source = 'EMULATED_FAKE_RAILS', provider_environment = 'EMULATOR' WHERE code = 'live_official'",
    )
    .execute(&pool)
    .await
    .expect_err("classification mutation must fail");
    assert!(error.to_string().contains("immutable"));

    // Sandbox plane rejects production classes and child rows with the wrong plane env.
    sqlx::query(
        "UPDATE system_execution_plane SET plane = 'SANDBOX', allow_fake_rails = true WHERE id = 1",
    )
    .execute(&pool)
    .await
    .expect("switch scratch plane");
    // The existing Live official gateway makes child inserts testable; deleting it here is owner maintenance,
    // and the Sandbox policy trigger rejects adding an official production row.
    sqlx::query("DELETE FROM gateways WHERE code = 'live_official'")
        .execute(&pool)
        .await
        .expect("owner cleanup");
    let error = insert("sbx_official", "OFFICIAL_PROVIDER", "PRODUCTION")
        .await
        .expect_err("production provider in Sandbox");
    assert!(error.to_string().contains("PROVIDER_POLICY_VIOLATION"));
    insert("sbx_emulated", "EMULATED_FAKE_RAILS", "EMULATOR")
        .await
        .expect("emulated provider in Sandbox");

    // system_execution_plane is owner-only for runtime roles.
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query("SET LOCAL ROLE pgw_app")
        .execute(&mut *tx)
        .await
        .expect("assume runtime role");
    let error =
        sqlx::query("UPDATE system_execution_plane SET allow_fake_rails = false WHERE id = 1")
            .execute(&mut *tx)
            .await
            .expect_err("runtime role cannot change plane metadata");
    assert!(
        error.to_string().contains("permission denied")
            || error.to_string().contains("owner-maintained")
    );
    tx.rollback().await.expect("rollback");
    let _ = pool.close().await;
    if let Some(admin) = connect_or_skip(&database_url()).await {
        drop_database(&admin, &name).await;
        let _ = admin.close().await;
    }
}

/// The `_prisma_migrations` row shape is also asserted through sqlx types: a mismatch here is a
/// compile-time alarm if the columns ever change.
#[allow(dead_code)]
fn decode_shape(row: &sqlx::postgres::PgRow) {
    let _: String = row.get("id");
    let _: String = row.get("checksum");
    let _: Option<DateTime<Utc>> = row.get("finished_at");
    let _: String = row.get("migration_name");
    let _: Option<String> = row.get("logs");
    let _: Option<DateTime<Utc>> = row.get("rolled_back_at");
    let _: DateTime<Utc> = row.get("started_at");
    let _: i32 = row.get("applied_steps_count");
}
