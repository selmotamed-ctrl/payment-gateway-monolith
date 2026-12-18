//! DB-gated idempotency test for the base seeders (P9-T05 / P1-T04).
//!
//! Runs against `PG_TEST_DATABASE_URL` (falling back to `DATABASE_URL`, then the project default
//! `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`). When the database is
//! unreachable the test prints a skip line and returns, so `cargo test` is green on a machine
//! without PostgreSQL.
//!
//! The seed is exercised in a **fresh schema** cloned from the migrated `public` tables
//! (`CREATE TABLE … (LIKE public.x INCLUDING ALL)`), so the shared test database is never touched.
//! The base seed must seed reference/template data only: no gateways, rails, routes, credential
//! sets or Fake Rails bridge rows, and the seven production blueprints are no longer seeded from
//! `seed base` (emulated Sandbox providers live in `seed_sandbox_providers_db.rs`).

use std::time::Duration;

use core_rs::seed::{seed_base, seed_platform_credential_sets, SeedOptions, SeedSummary};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use uuid::Uuid;

const DEFAULT_TEST_DATABASE_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

/// Every table the base seed writes. Order does not matter (FKs are not cloned).
const CLONED_TABLES: &[&str] = &[
    "schema_versions",
    "platform_settings",
    "gl_accounts",
    "gl_account_shards",
    "users",
    "notification_templates",
    "commission_profiles",
    "report_chrome_specs",
    "merchant_report_chrome_specs",
    "gateways",
    "gateway_versions",
    "gateway_environments",
    "gateway_auth",
    "gateway_settings",
    "crypto_profiles",
    "flows",
    "flow_steps",
    "step_parameters",
    "step_outputs",
    "status_rules",
    "rails",
    "rail_fields",
    "rail_routes",
    "poll_policies",
    "widget_definitions",
    "redirect_definitions",
    "confirmation_channels",
    "credential_sets",
    "reporting_rules",
    "system_execution_plane",
    "audit_log",
];

fn database_url() -> String {
    std::env::var("PG_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_TEST_DATABASE_URL.to_owned())
}

async fn connect_or_skip() -> Option<PgPool> {
    let url = database_url();
    let attempt = async {
        PgPool::connect(&url)
            .await
            .map_err(|error| error.to_string())
    };
    match tokio::time::timeout(Duration::from_secs(3), attempt).await {
        Ok(Ok(pool)) => Some(pool),
        Ok(Err(error)) => {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
            None
        }
        Err(_) => {
            eprintln!("SKIP: PostgreSQL did not answer within 3 s at {url}");
            None
        }
    }
}

async fn create_fresh_schema(base: &PgPool) -> Result<(String, PgPool), sqlx::Error> {
    let schema = format!("seed_base_{}", Uuid::new_v4().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA \"{schema}\"")))
        .execute(base)
        .await?;
    for table in CLONED_TABLES {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TABLE \"{schema}\".\"{table}\" (LIKE \"public\".\"{table}\" INCLUDING ALL)"
        )))
        .execute(base)
        .await?;
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO \"{schema}\".\"schema_versions\" SELECT * FROM \"public\".\"schema_versions\""
    )))
    .execute(base)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO \"{schema}\".\"system_execution_plane\" (id, plane, allow_fake_rails, updated_at) \
         VALUES (1, 'SANDBOX', true, now()) ON CONFLICT (id) DO UPDATE SET plane = 'SANDBOX', allow_fake_rails = true"
    )))
    .execute(base)
    .await?;

    let search_path = format!("SET search_path TO \"{schema}\", public");
    let pool = PgPoolOptions::new()
        .max_connections(4)
        .after_connect(move |connection, _metadata| {
            let statement = search_path.clone();
            Box::pin(async move {
                sqlx::query(sqlx::AssertSqlSafe(statement.clone()))
                    .execute(&mut *connection)
                    .await?;
                Ok(())
            })
        })
        .connect(&database_url())
        .await?;
    Ok((schema, pool))
}

async fn count(pool: &PgPool, sql: &'static str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(sql).fetch_one(pool).await
}

async fn snapshot_counts(pool: &PgPool) -> Result<Vec<(&'static str, i64)>, sqlx::Error> {
    let checks: [(&'static str, &'static str); 21] = [
        (
            "platform_settings",
            "SELECT count(*) FROM platform_settings WHERE scope = 'PLATFORM'",
        ),
        (
            "gl_accounts",
            "SELECT count(*) FROM gl_accounts WHERE seed_key IS NOT NULL",
        ),
        (
            "gl_account_shards",
            "SELECT count(*) FROM gl_account_shards",
        ),
        (
            "admin_users",
            "SELECT count(*) FROM users WHERE email LIKE '%@payment-gateway.internal'",
        ),
        (
            "notification_templates",
            "SELECT count(*) FROM notification_templates",
        ),
        (
            "commission_profiles",
            "SELECT count(*) FROM commission_profiles WHERE seed_key = 'platform-default'",
        ),
        (
            "report_chrome_specs",
            "SELECT count(*) FROM report_chrome_specs",
        ),
        ("gateways", "SELECT count(*) FROM gateways"),
        ("gateway_versions", "SELECT count(*) FROM gateway_versions"),
        (
            "gateway_environments",
            "SELECT count(*) FROM gateway_environments",
        ),
        ("rails", "SELECT count(*) FROM rails"),
        ("rail_fields", "SELECT count(*) FROM rail_fields"),
        ("rail_routes", "SELECT count(*) FROM rail_routes"),
        (
            "confirmation_channels",
            "SELECT count(*) FROM confirmation_channels",
        ),
        ("credential_sets", "SELECT count(*) FROM credential_sets"),
        (
            "reporting_rules",
            "SELECT count(*) FROM reporting_rules WHERE source_reference = \
             'CBL-SUSPICIOUS-ACTIVITY-PROVISIONAL-001'",
        ),
        ("audit_log", "SELECT count(*) FROM audit_log"),
        ("flows", "SELECT count(*) FROM flows"),
        ("status_rules", "SELECT count(*) FROM status_rules"),
        ("crypto_profiles", "SELECT count(*) FROM crypto_profiles"),
        (
            "widget_definitions",
            "SELECT count(*) FROM widget_definitions",
        ),
    ];
    let mut out = Vec::with_capacity(checks.len());
    for (name, sql) in checks {
        out.push((name, count(pool, sql).await?));
    }
    Ok(out)
}

fn assert_no_duplicates(name: &str, counts: &[(&'static str, i64)], first: &[(&'static str, i64)]) {
    assert_eq!(
        counts, first,
        "{name}: a second seed changed the row counts, so an upsert key is missing"
    );
}

#[tokio::test]
async fn the_base_seed_is_idempotent_on_a_fresh_schema_and_seeds_no_providers() {
    let Some(base) = connect_or_skip().await else {
        return;
    };
    let (schema, pool) = match create_fresh_schema(&base).await {
        Ok(value) => value,
        Err(error) => {
            eprintln!("SKIP: could not clone the public tables into a fresh schema: {error}");
            return;
        }
    };

    let result: Result<(), String> = async {
        // `blueprints: true` is a deprecated no-op: the base seed never creates provider rows.
        let options = SeedOptions {
            blueprints: true,
            ..SeedOptions::default()
        };
        let first: SeedSummary = seed_base(&pool, &options)
            .await
            .map_err(|error| format!("first base seed failed: {error}"))?;
        assert_eq!(first.platform_settings, 21);
        assert_eq!(first.gl_accounts, 33);
        assert_eq!(first.admin_users, 7);
        assert_eq!(first.chrome_specs, 2);
        assert_eq!(first.notification_templates, 18);
        assert_eq!(first.commission_profiles, 1);
        assert_eq!(
            first.blueprints.gateways, 0,
            "base seed seeds no blueprints"
        );
        assert_eq!(
            first.credential_sets_created, 0,
            "base seed creates no credential sets"
        );
        assert_eq!(first.reporting_rules_created, 1);
        assert_eq!(
            first.rail_help_guides, 0,
            "no rails exist after base seeding, so no help guide rows are updated"
        );

        let first_counts = snapshot_counts(&pool)
            .await
            .map_err(|error| format!("counts after first seed: {error}"))?;
        let expected = [
            ("platform_settings", 22_i64),
            ("gl_accounts", 33),
            ("gl_account_shards", 2688),
            ("admin_users", 7),
            ("notification_templates", 32),
            ("commission_profiles", 1),
            ("report_chrome_specs", 2),
            ("gateways", 0),
            ("gateway_versions", 0),
            ("gateway_environments", 0),
            ("rails", 0),
            ("rail_fields", 0),
            ("rail_routes", 0),
            ("confirmation_channels", 0),
            ("credential_sets", 0),
            ("reporting_rules", 1),
            ("audit_log", 0),
            ("flows", 0),
            ("status_rules", 0),
            ("crypto_profiles", 0),
            ("widget_definitions", 0),
        ];
        for (name, value) in expected {
            let actual = first_counts
                .iter()
                .find(|(table, _)| *table == name)
                .map(|(_, count)| *count)
                .unwrap_or_default();
            assert_eq!(actual, value, "unexpected first-run count for {name}");
        }

        let second = seed_base(&pool, &options)
            .await
            .map_err(|error| format!("second base seed failed: {error}"))?;
        assert_eq!(second.credential_sets_created, 0);
        assert_eq!(second.blueprints, first.blueprints);
        assert_eq!(second.reporting_rules_created, 0);
        let second_counts = snapshot_counts(&pool)
            .await
            .map_err(|error| format!("counts after second seed: {error}"))?;
        assert_no_duplicates("base seed", &second_counts, &first_counts);

        // The legacy platform credential helper does not create or verify anything on its own.
        assert_eq!(
            seed_platform_credential_sets(&pool)
                .await
                .map_err(|error| format!("platform credential helper: {error}"))?,
            0
        );
        let final_counts = snapshot_counts(&pool)
            .await
            .map_err(|error| format!("counts after credential helper: {error}"))?;
        assert_no_duplicates("credential helper", &final_counts, &first_counts);

        // The deprecated inline Fake Rails bridge option is refused rather than mutating rows.
        let refused = seed_base(
            &pool,
            &SeedOptions {
                fake_rails: Some(core_rs::seed::FakeRailsSeedOptions::default()),
                ..SeedOptions::default()
            },
        )
        .await;
        assert!(
            refused.is_err(),
            "seed base must refuse the old Fake Rails bridge"
        );

        // The seeded global chrome stays the default on a re-run.
        let defaults: i64 = count(
            &pool,
            "SELECT count(*) FROM report_chrome_specs WHERE is_default_global = true",
        )
        .await
        .map_err(|error| format!("chrome defaults: {error}"))?;
        assert_eq!(defaults, 2);
        let shard_duplicates: i64 = count(
            &pool,
            "SELECT count(*) FROM (SELECT gl_account_id, shard_id FROM gl_account_shards \
             GROUP BY gl_account_id, shard_id HAVING count(*) > 1) AS duplicates",
        )
        .await
        .map_err(|error| format!("shard duplicates: {error}"))?;
        assert_eq!(shard_duplicates, 0);
        Ok(())
    }
    .await;

    let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP SCHEMA \"{schema}\" CASCADE"
    )))
    .execute(&base)
    .await;
    pool.close().await;
    base.close().await;

    if let Err(message) = result {
        panic!("{message}");
    }
}

/// A quick smoke assertion that the seeded GL accounts carry the provisioning width.
#[tokio::test]
async fn the_seeded_gl_account_widths_are_the_provisioning_widths() {
    let Some(base) = connect_or_skip().await else {
        return;
    };
    let (schema, pool) = match create_fresh_schema(&base).await {
        Ok(value) => value,
        Err(error) => {
            eprintln!("SKIP: could not clone the public tables into a fresh schema: {error}");
            return;
        }
    };
    let result: Result<(), String> = async {
        let options = SeedOptions {
            blueprints: false,
            guides: false,
            reconcile_chrome: false,
            ..SeedOptions::default()
        };
        seed_base(&pool, &options)
            .await
            .map_err(|error| format!("base seed failed: {error}"))?;
        let rows = sqlx::query(
            "SELECT account_type::text AS account_type, currency, shard_count \
             FROM gl_accounts WHERE seed_key IS NOT NULL ORDER BY currency, account_type",
        )
        .fetch_all(&pool)
        .await
        .map_err(|error| format!("gl accounts: {error}"))?;
        assert_eq!(rows.len(), 33);
        for row in rows {
            let account_type: String = row.try_get("account_type").map_err(|e| e.to_string())?;
            let currency: String = row.try_get("currency").map_err(|e| e.to_string())?;
            let width: i16 = row.try_get("shard_count").map_err(|e| e.to_string())?;
            let expected = match account_type.as_str() {
                "MERCHANT_WALLET" => 64,
                "TREASURY"
                | "GATEWAY_CLEARING"
                | "PLATFORM_INCOME"
                | "GATEWAY_FEE_EXPENSE"
                | "GATEWAY_FEE_ACCRUAL"
                | "PROVIDER_FEE_EXPENSE" => 128,
                _ => 16,
            };
            assert_eq!(width, expected, "{account_type} {currency}");
        }
        Ok(())
    }
    .await;
    let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP SCHEMA \"{schema}\" CASCADE"
    )))
    .execute(&base)
    .await;
    pool.close().await;
    base.close().await;
    if let Err(message) = result {
        panic!("{message}");
    }
}
