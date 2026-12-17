//! DB-gated idempotency test for the base seeders (P9-T05).
//!
//! Runs against `PG_TEST_DATABASE_URL` (falling back to `DATABASE_URL`, then the project default
//! `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`, schema 46). When the
//! database is unreachable the test prints a skip line and returns, so `cargo test` is green on a
//! machine without PostgreSQL.
//!
//! The seed is exercised in a **fresh schema** cloned from the migrated `public` tables
//! (`CREATE TABLE … (LIKE public.x INCLUDING ALL)`), so the shared test database is never touched
//! and the run proves the real "fresh install" path. The seed runs twice (and the Fake Rails bridge
//! twice) and every seeded table must have exactly the same row count afterwards: any missing
//! `ON CONFLICT` key would duplicate a row and fail the assertions.

use std::time::Duration;

use core_rs::seed::{seed_base, seed_fake_rails, FakeRailsSeedOptions, SeedOptions, SeedSummary};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use uuid::Uuid;

const DEFAULT_TEST_DATABASE_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

/// Every table the base/Fake Rails seed writes. Order does not matter (FKs are not cloned).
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
    let schema = format!("seed_gate_{}", Uuid::new_v4().simple());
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
    let checks: [(&'static str, &'static str); 24] = [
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
        ("gateway_auth", "SELECT count(*) FROM gateway_auth"),
        ("gateway_settings", "SELECT count(*) FROM gateway_settings"),
        ("crypto_profiles", "SELECT count(*) FROM crypto_profiles"),
        ("flows", "SELECT count(*) FROM flows"),
        ("flow_steps", "SELECT count(*) FROM flow_steps"),
        ("step_parameters", "SELECT count(*) FROM step_parameters"),
        ("step_outputs", "SELECT count(*) FROM step_outputs"),
        ("status_rules", "SELECT count(*) FROM status_rules"),
        ("rails", "SELECT count(*) FROM rails"),
        ("rail_fields", "SELECT count(*) FROM rail_fields"),
        ("rail_routes", "SELECT count(*) FROM rail_routes"),
        (
            "confirmation_channels",
            "SELECT count(*) FROM confirmation_channels",
        ),
        (
            "platform_credential_sets",
            "SELECT count(*) FROM credential_sets WHERE external_merchant_id = 'PLATFORM'",
        ),
        (
            "reporting_rules",
            "SELECT count(*) FROM reporting_rules WHERE source_reference = \
             'CBL-SUSPICIOUS-ACTIVITY-PROVISIONAL-001'",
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
async fn the_base_seed_is_idempotent_on_a_fresh_schema() {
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
        assert_eq!(first.blueprints.gateways, 13);
        assert_eq!(first.blueprints.rails, 13);
        assert_eq!(first.blueprints.rail_fields, 23);
        assert_eq!(first.blueprints.routes, 13);
        assert_eq!(first.blueprints.versions, 13);
        assert_eq!(first.blueprints.flows, 69);
        assert_eq!(first.blueprints.flow_steps, 89);
        assert_eq!(first.blueprints.status_rules, 41);
        assert_eq!(first.blueprints.channels, 28);
        assert_eq!(first.credential_sets_created, 13);
        assert_eq!(first.reporting_rules_created, 1);
        assert_eq!(
            first.rail_help_guides, 13,
            "14 walkthroughs, but cbl_lypay has no seeded rail"
        );

        let first_counts = snapshot_counts(&pool)
            .await
            .map_err(|error| format!("counts after first seed: {error}"))?;

        // The concrete numbers pin the contract; the second-run equality below proves idempotency.
        let expected = [
            // 21 JSON defaults + checkout.support_config (the environment mode arrives with Fake Rails).
            ("platform_settings", 22_i64),
            ("gl_accounts", 33),         // 11 account types × LYD/USD/EUR
            ("gl_account_shards", 2688), // 6 hot accounts × 128 + wallet × 64 + 4 × 16, per currency
            ("admin_users", 7),
            ("notification_templates", 32), // 18 product rows + 14 non-overlapping auth rows
            ("commission_profiles", 1),
            ("report_chrome_specs", 2),
            ("gateways", 13),
            ("gateway_versions", 13),
            ("gateway_environments", 13),
            ("gateway_auth", 13),
            ("gateway_settings", 13),
            ("crypto_profiles", 12),
            ("flows", 69),
            ("confirmation_channels", 28),
            ("platform_credential_sets", 13),
            ("reporting_rules", 1),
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
        assert_eq!(
            second.credential_sets_created, 0,
            "a re-run must not create credential sets"
        );
        assert_eq!(
            second.blueprints, first.blueprints,
            "a re-run must rebuild the same flow/status/channel counts"
        );
        assert_eq!(
            second.reporting_rules_created, 0,
            "a re-run must not create reporting rules"
        );
        let second_counts = snapshot_counts(&pool)
            .await
            .map_err(|error| format!("counts after second seed: {error}"))?;
        assert_no_duplicates("base seed", &second_counts, &first_counts);

        // The seeded global chrome stays the default on a re-run.
        let defaults: i64 = count(
            &pool,
            "SELECT count(*) FROM report_chrome_specs WHERE is_default_global = true",
        )
        .await
        .map_err(|error| format!("chrome defaults: {error}"))?;
        assert_eq!(defaults, 2);

        // Shard rows are never duplicated by the repair insert.
        let shard_duplicates: i64 = count(
            &pool,
            "SELECT count(*) FROM (SELECT gl_account_id, shard_id FROM gl_account_shards \
             GROUP BY gl_account_id, shard_id HAVING count(*) > 1) AS duplicates",
        )
        .await
        .map_err(|error| format!("shard duplicates: {error}"))?;
        assert_eq!(shard_duplicates, 0);

        // The Fake Rails bridge: twice, in plaintext mode (no KMS on a test machine).
        let fake = FakeRailsSeedOptions {
            public_base_url: "http://127.0.0.1:4104".to_owned(),
            seeder_token: "seed-gate-token".to_owned(),
            plaintext: true,
            ..FakeRailsSeedOptions::default()
        };
        let fake_first = seed_fake_rails(&pool, &fake)
            .await
            .map_err(|error| format!("first Fake Rails seed failed: {error}"))?;
        assert_eq!(fake_first.environments, 13);
        assert_eq!(fake_first.widgets, 2);
        assert!(fake_first.webhook_channels > 0);
        assert_eq!(
            fake_first.credential_sets, 11,
            "the two MUTUAL_TLS gateways keep their empty demo sets"
        );
        let after_fake = snapshot_counts(&pool)
            .await
            .map_err(|error| format!("counts after Fake Rails seed: {error}"))?;

        let fake_second = seed_fake_rails(&pool, &fake)
            .await
            .map_err(|error| format!("second Fake Rails seed failed: {error}"))?;
        assert_eq!(fake_second.environments, fake_first.environments);
        let final_counts = snapshot_counts(&pool)
            .await
            .map_err(|error| format!("counts after second Fake Rails seed: {error}"))?;
        assert_eq!(
            final_counts, after_fake,
            "a second Fake Rails seed duplicated rows"
        );

        let base_url: String = sqlx::query_scalar(
            "SELECT base_urls ->> 'api' FROM gateway_environments e \
             JOIN gateway_versions v ON v.id = e.gateway_version_id \
             JOIN gateways g ON g.id = v.gateway_id WHERE g.code = 'edfali' \
             AND e.env = 'SANDBOX' LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .map_err(|error| format!("fake rails base url: {error}"))?;
        assert_eq!(base_url, "http://127.0.0.1:4104/rails/edfali");

        let mode: String = sqlx::query_scalar(
            "SELECT value_json ->> 'mode' FROM platform_settings \
             WHERE key = 'server.environment_mode'",
        )
        .fetch_one(&pool)
        .await
        .map_err(|error| format!("environment mode: {error}"))?;
        assert_eq!(mode, "TEST_SANDBOX");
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
