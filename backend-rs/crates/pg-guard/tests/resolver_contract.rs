//! Contract tests for the guard's fallback roll resolver (`resolve_route_for_rail_with`).
//!
//! Uses a throwaway scratch schema in a reachable PostgreSQL (no migrations needed) and skips
//! cleanly when no database is reachable. The checks cover the checkout visible-rails resolver:
//! effective health/canary, credential policy and verified credential selection, commission
//! profile hierarchy with effective windows, amount limits, daily caps, maintenance windows,
//! scope filters and effective-cost/priority/weight ranking.

use std::str::FromStr;

use chrono::{Duration, Utc};
use pg_guard::pipeline::{resolve_route_for_rail_with, RouteResolutionRequest};
use rust_decimal::Decimal;
use serde_json::json;
use sqlx::postgres::PgConnectOptions;
use uuid::Uuid;

const MERCHANT: &str = "00000000-0000-4000-8000-000000000100";
const APPLICATION: &str = "00000000-0000-4000-8000-000000000200";

fn dec(value: &str) -> Decimal {
    value.parse().expect("decimal")
}

#[tokio::test]
async fn fallback_resolver_matches_visible_rails_filters_and_ranking() {
    let base = std::env::var("PG_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| "postgresql://postgres@127.0.0.1:55434/postgres".to_owned());
    let admin_options = match PgConnectOptions::from_str(&base) {
        Ok(options) => options,
        Err(_) => return,
    };
    let admin = match sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .connect_with(admin_options)
        .await
    {
        Ok(pool) => pool,
        Err(_) => {
            eprintln!("SKIP: PostgreSQL is unreachable at {base}");
            return;
        }
    };
    let suffix = &Uuid::new_v4().simple().to_string()[..10];
    let schema = format!("guard_route_test_{suffix}");
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA \"{schema}\"")))
        .execute(&admin)
        .await
        .expect("create schema");
    let mut admin_conn = admin.acquire().await.expect("admin conn");
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SET search_path TO \"{schema}\""
    )))
    .execute(&mut *admin_conn)
    .await
    .expect("search path");

    let ddl = [
        "CREATE TYPE \"GatewayEnvironmentType\" AS ENUM ('LIVE', 'SANDBOX')",
        "CREATE TABLE rails (id uuid PRIMARY KEY, code text NOT NULL, collection_mode text)",
        "CREATE TABLE commission_profiles (id uuid PRIMARY KEY, rail_code text NOT NULL, merchant_id uuid, application_id uuid, effective_from timestamp NOT NULL, effective_to timestamp, created_at timestamp DEFAULT now())",
        "CREATE TABLE platform_settings (key text NOT NULL, scope text NOT NULL, version integer NOT NULL, value_json jsonb)",
        "CREATE TABLE gateways (id uuid PRIMARY KEY, active_version_id uuid, status text NOT NULL, health_state text NOT NULL, health_computed_state text, health_override_state text, health_override_expires_at timestamp)",
        "CREATE TABLE rail_routes (id uuid PRIMARY KEY, rail_id uuid NOT NULL, gateway_id uuid NOT NULL, credential_policy text NOT NULL, priority integer NOT NULL, routing_strategy text NOT NULL, weight integer NOT NULL, cost_model jsonb NOT NULL, min_amount numeric(18,4) NOT NULL, max_amount numeric(18,4), daily_cap_amount numeric(18,4), status text NOT NULL, health_state text NOT NULL, health_computed_state text, health_override_state text, health_override_expires_at timestamp, maintenance_windows jsonb, scope jsonb NOT NULL)",
        "CREATE TABLE credential_sets (id uuid PRIMARY KEY, gateway_id uuid NOT NULL, env \"GatewayEnvironmentType\" NOT NULL, owner_type text NOT NULL, owner_merchant_id uuid, settlement_target text NOT NULL, status text NOT NULL, created_at timestamp DEFAULT now())",
        "CREATE TABLE gateway_settings (gateway_timezone text, created_at timestamp DEFAULT now())",
        "CREATE TABLE payment_attempts (id uuid PRIMARY KEY, route_id uuid, status text, total_charged_amount numeric(18,4), terminal_at timestamp, created_at timestamp DEFAULT now())",
        "CREATE TABLE merchants (id uuid PRIMARY KEY, risk_tier text NOT NULL)",
    ];
    for statement in ddl {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&mut *admin_conn)
            .await
            .expect("ddl");
    }
    drop(admin_conn);

    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect_with(
            PgConnectOptions::from_str(&base)
                .expect("options")
                .options([("search_path", schema.as_str())]),
        )
        .await
        .expect("scratch pool");
    let mut conn = pool.acquire().await.expect("conn");

    let now = Utc::now();
    let hour_ago = now - Duration::hours(1);
    let hour_ahead = now + Duration::hours(1);
    let statement_inserts = [
        format!(
            "INSERT INTO merchants VALUES ('{MERCHANT}', 'STANDARD')"
        ),
        "INSERT INTO gateway_settings (gateway_timezone) VALUES ('Africa/Tripoli')".to_owned(),
        "INSERT INTO platform_settings (key, scope, version, value_json) VALUES ('route_health.policy','PLATFORM',1,'{\"enabled\":true,\"canaryPercent\":100}'::jsonb)".to_owned(),
        "INSERT INTO rails VALUES ('00000000-0000-4000-8000-000000000301','card','CARD')".to_owned(),
        "INSERT INTO rails VALUES ('00000000-0000-4000-8000-000000000302','wallet','WALLET')".to_owned(),
        "INSERT INTO rails VALUES ('00000000-0000-4000-8000-000000000303','degraded','CARD')".to_owned(),
        "INSERT INTO rails VALUES ('00000000-0000-4000-8000-000000000304','expired','CARD')".to_owned(),
        format!(
            "INSERT INTO commission_profiles (id, rail_code, merchant_id, application_id, effective_from, effective_to) VALUES ('00000000-0000-4000-8000-000000000311','card','{MERCHANT}','{APPLICATION}','{}',NULL)",
            hour_ago.naive_utc()
        ),
        format!(
            "INSERT INTO commission_profiles (id, rail_code, merchant_id, application_id, effective_from, effective_to) VALUES ('00000000-0000-4000-8000-000000000312','card','{MERCHANT}','{APPLICATION}','{}','{}')",
            (now - Duration::hours(3)).naive_utc(),
            (now - Duration::hours(2)).naive_utc()
        ),
        format!(
            "INSERT INTO commission_profiles (id, rail_code, merchant_id, application_id, effective_from, effective_to) VALUES ('00000000-0000-4000-8000-000000000313','wallet','{MERCHANT}',NULL,'{}',NULL)",
            hour_ago.naive_utc()
        ),
        format!(
            "INSERT INTO commission_profiles (id, rail_code, merchant_id, application_id, effective_from, effective_to) VALUES ('00000000-0000-4000-8000-000000000314','degraded','{MERCHANT}',NULL,'{}',NULL)",
            hour_ago.naive_utc()
        ),
        format!(
            "INSERT INTO commission_profiles (id, rail_code, merchant_id, application_id, effective_from, effective_to) VALUES ('00000000-0000-4000-8000-000000000315','expired','{MERCHANT}',NULL,'{}','{}')",
            (now - Duration::hours(3)).naive_utc(),
            (now - Duration::hours(2)).naive_utc()
        ),
    ];
    for statement in statement_inserts {
        sqlx::query(sqlx::AssertSqlSafe(statement.as_str()))
            .execute(&mut *conn)
            .await
            .expect("insert base");
    }

    // Gateways/versions and credentials.
    for (gw_idx, status, health) in [
        (401, "LIVE", "HEALTHY"),
        (402, "LIVE", "HEALTHY"),
        (403, "LIVE", "HEALTHY"),
        (404, "LIVE", "HEALTHY"),
        (405, "LIVE", "HEALTHY"),
        (406, "LIVE", "DEGRADED"),
        (407, "LIVE", "HEALTHY"),
        (408, "LIVE", "HEALTHY"),
    ] {
        let gateway_id = format!("00000000-0000-4000-8000-000000000{gw_idx}");
        let version_id = format!("00000000-0000-4000-8000-000000000{}", gw_idx + 100);
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO gateways (id, active_version_id, status, health_state) VALUES ('{gateway_id}','{version_id}','{status}','{health}')"
        )))
        .execute(&mut *conn)
        .await
        .expect("gateway");
        let credential_id = format!("00000000-0000-4000-8000-000000000{}", gw_idx + 200);
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO credential_sets (id, gateway_id, env, owner_type, settlement_target, status) VALUES ('{credential_id}','{gateway_id}','LIVE','PLATFORM','PLATFORM_CLEARING','VERIFIED')"
        )))
        .execute(&mut *conn)
        .await
        .expect("credential");
    }
    // Merchant-owned credential on gateway 405 in addition to its platform credential.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO credential_sets (id, gateway_id, env, owner_type, owner_merchant_id, settlement_target, status) VALUES ('00000000-0000-4000-8000-000000000905','00000000-0000-4000-8000-000000000405','LIVE','MERCHANT','{MERCHANT}','MERCHANT_WALLET','VERIFIED')"
    )))
    .execute(&mut *conn)
    .await
    .expect("merchant credential");

    // Route helper: (route_id, rail_id, gateway_idx, policy, priority, strategy, cost, min, max, cap, health, maintenance, scope)
    let routes = [
        // Excluded: OPEN_BREAKER even though it has the best cost.
        (
            "00000000-0000-4000-8000-000000000501",
            "00000000-0000-4000-8000-000000000301",
            401,
            "PLATFORM",
            1000,
            "EFFECTIVE_COST",
            json!({"flat": 0}),
            "0",
            None,
            None,
            "OPEN_BREAKER",
            None,
            json!({}),
        ),
        // Excluded: DEGRADED without a canary key (the routing policy is 100%, but no key).
        (
            "00000000-0000-4000-8000-000000000502",
            "00000000-0000-4000-8000-000000000301",
            401,
            "PLATFORM",
            999,
            "EFFECTIVE_COST",
            json!({"flat": 0}),
            "0",
            None,
            None,
            "DEGRADED",
            None,
            json!({}),
        ),
        // Excluded: amount below minimum.
        (
            "00000000-0000-4000-8000-000000000503",
            "00000000-0000-4000-8000-000000000301",
            401,
            "PLATFORM",
            998,
            "EFFECTIVE_COST",
            json!({"flat": 0}),
            "200",
            None,
            None,
            "HEALTHY",
            None,
            json!({}),
        ),
        // Excluded: active maintenance window.
        (
            "00000000-0000-4000-8000-000000000504",
            "00000000-0000-4000-8000-000000000301",
            401,
            "PLATFORM",
            997,
            "EFFECTIVE_COST",
            json!({"flat": 0}),
            "0",
            None,
            None,
            "HEALTHY",
            Some(json!([{"start": hour_ago.to_rfc3339(), "end": hour_ahead.to_rfc3339()}])),
            json!({}),
        ),
        // Excluded: scope merchant mismatch.
        (
            "00000000-0000-4000-8000-000000000505",
            "00000000-0000-4000-8000-000000000301",
            401,
            "PLATFORM",
            996,
            "EFFECTIVE_COST",
            json!({"flat": 0}),
            "0",
            None,
            None,
            "HEALTHY",
            None,
            json!({"merchant_ids": ["00000000-0000-4000-8000-000000000999"]}),
        ),
        // Excluded: daily cap exceeded by existing succeeded attempt.
        (
            "00000000-0000-4000-8000-000000000506",
            "00000000-0000-4000-8000-000000000301",
            401,
            "PLATFORM",
            995,
            "EFFECTIVE_COST",
            json!({"flat": 0}),
            "0",
            None,
            Some("50"),
            "HEALTHY",
            None,
            json!({}),
        ),
        // Excluded: MERCHANT_REQUIRED but gateway 407 only has a PLATFORM credential.
        (
            "00000000-0000-4000-8000-000000000507",
            "00000000-0000-4000-8000-000000000301",
            407,
            "MERCHANT_REQUIRED",
            994,
            "EFFECTIVE_COST",
            json!({"flat": 0}),
            "0",
            None,
            None,
            "HEALTHY",
            None,
            json!({}),
        ),
        // Eligible but more expensive.
        (
            "00000000-0000-4000-8000-000000000511",
            "00000000-0000-4000-8000-000000000301",
            401,
            "PLATFORM",
            10,
            "EFFECTIVE_COST",
            json!({"flat": 5}),
            "0",
            None,
            None,
            "HEALTHY",
            None,
            json!({}),
        ),
        // Cheapest eligible route -> should win.
        (
            "00000000-0000-4000-8000-000000000512",
            "00000000-0000-4000-8000-000000000301",
            403,
            "PLATFORM",
            10,
            "EFFECTIVE_COST",
            json!({"flat": 1}),
            "0",
            None,
            None,
            "HEALTHY",
            None,
            json!({}),
        ),
        // Wallet route: MERCHANT_REQUIRED with both platform and merchant credentials; the
        // merchant-owned credential must be selected.
        (
            "00000000-0000-4000-8000-000000000521",
            "00000000-0000-4000-8000-000000000302",
            405,
            "MERCHANT_REQUIRED",
            1,
            "STRICT_PRIORITY",
            json!({"flat": 0}),
            "0",
            None,
            None,
            "HEALTHY",
            None,
            json!({}),
        ),
        // Degraded rail route (canary).
        (
            "00000000-0000-4000-8000-000000000531",
            "00000000-0000-4000-8000-000000000303",
            406,
            "PLATFORM",
            1,
            "EFFECTIVE_COST",
            json!({"flat": 0}),
            "0",
            None,
            None,
            "HEALTHY",
            None,
            json!({}),
        ),
        // Expired-commission rail route.
        (
            "00000000-0000-4000-8000-000000000541",
            "00000000-0000-4000-8000-000000000304",
            401,
            "PLATFORM",
            1,
            "EFFECTIVE_COST",
            json!({"flat": 0}),
            "0",
            None,
            None,
            "HEALTHY",
            None,
            json!({}),
        ),
    ];
    for (
        route_id,
        rail_id,
        gw_idx,
        policy,
        priority,
        strategy,
        cost,
        min,
        max,
        cap,
        health,
        maintenance,
        scope,
    ) in routes
    {
        let gateway_id = format!("00000000-0000-4000-8000-000000000{gw_idx}");
        let max_sql = max.map_or("NULL".to_owned(), |value: &str| format!("'{value}'"));
        let cap_sql = cap.map_or("NULL".to_owned(), |value: &str| format!("'{value}'"));
        let maintenance_sql = maintenance
            .as_ref()
            .map_or("NULL".to_owned(), |value| format!("'{value}'::jsonb"));
        let statement = format!(
            "INSERT INTO rail_routes (id, rail_id, gateway_id, credential_policy, priority, routing_strategy, weight, cost_model, min_amount, max_amount, daily_cap_amount, status, health_state, maintenance_windows, scope) VALUES ('{route_id}','{rail_id}','{gateway_id}','{policy}',{priority},'{strategy}',100,'{cost}'::jsonb,'{min}',{max_sql},{cap_sql},'ACTIVE','{health}',{maintenance_sql},'{scope}'::jsonb)"
        );
        sqlx::query(sqlx::AssertSqlSafe(statement.as_str()))
            .execute(&mut *conn)
            .await
            .expect("route");
    }
    // Existing succeeded attempt on route 506 exceeding the 50 daily cap with amount 100.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO payment_attempts (id, route_id, status, total_charged_amount, terminal_at) VALUES ('00000000-0000-4000-8000-000000000601','00000000-0000-4000-8000-000000000506','SUCCEEDED',80, '{}')",
        now.naive_utc()
    )))
    .execute(&mut *conn)
    .await
    .expect("attempt");

    let merchant = Uuid::parse_str(MERCHANT).expect("merchant");
    let application = Uuid::parse_str(APPLICATION).expect("application");

    // Main rail: cheapest eligible route wins; excluded cases (health/maintenance/scope/cap/
    // min-amount/credential policy) are not selected even with lower cost/higher priority.
    let resolved = resolve_route_for_rail_with(
        &mut conn,
        &RouteResolutionRequest {
            rail_code: "card",
            env: "LIVE",
            merchant_id: merchant,
            application_id: application,
            requested_mode: "CARD",
            amount: Some(dec("100")),
            risk_tier: Some("STANDARD"),
            canary_key: "",
            now,
        },
    )
    .await
    .expect("route resolved");
    assert_eq!(
        resolved.route_id.to_string(),
        "00000000-0000-4000-8000-000000000512"
    );
    assert_eq!(
        resolved.gateway_id.to_string(),
        "00000000-0000-4000-8000-000000000403"
    );
    assert_eq!(
        resolved.credential_set_id.to_string(),
        "00000000-0000-4000-8000-000000000603"
    );
    assert_eq!(
        resolved.gateway_version_id.to_string(),
        "00000000-0000-4000-8000-000000000503"
    );
    assert_eq!(
        resolved.commission_profile_id.to_string(),
        "00000000-0000-4000-8000-000000000311"
    );
    assert_eq!(resolved.settlement_target, "PLATFORM_CLEARING");
    assert_eq!(resolved.mode.as_deref(), Some("CARD"));

    // Merchant-required credential policy selects the merchant-owned verified credential.
    let wallet = resolve_route_for_rail_with(
        &mut conn,
        &RouteResolutionRequest {
            rail_code: "wallet",
            env: "LIVE",
            merchant_id: merchant,
            application_id: application,
            requested_mode: "WALLET",
            amount: Some(dec("100")),
            risk_tier: Some("STANDARD"),
            canary_key: "",
            now,
        },
    )
    .await
    .expect("wallet route");
    assert_eq!(
        wallet.credential_set_id.to_string(),
        "00000000-0000-4000-8000-000000000905"
    );
    assert_eq!(wallet.settlement_target, "MERCHANT_WALLET");

    // Degraded route requires a canary key (routing policy canaryPercent=100).
    let degraded_with_canary = resolve_route_for_rail_with(
        &mut conn,
        &RouteResolutionRequest {
            rail_code: "degraded",
            env: "LIVE",
            merchant_id: merchant,
            application_id: application,
            requested_mode: "CARD",
            amount: Some(dec("100")),
            risk_tier: Some("STANDARD"),
            canary_key: "link-1",
            now,
        },
    )
    .await
    .expect("canary route");
    assert_eq!(
        degraded_with_canary.route_id.to_string(),
        "00000000-0000-4000-8000-000000000531"
    );
    let degraded_without_canary = resolve_route_for_rail_with(
        &mut conn,
        &RouteResolutionRequest {
            rail_code: "degraded",
            env: "LIVE",
            merchant_id: merchant,
            application_id: application,
            requested_mode: "CARD",
            amount: Some(dec("100")),
            risk_tier: Some("STANDARD"),
            canary_key: "",
            now,
        },
    )
    .await;
    assert!(degraded_without_canary.is_err());

    // An expired commission profile yields no eligible route.
    let expired = resolve_route_for_rail_with(
        &mut conn,
        &RouteResolutionRequest {
            rail_code: "expired",
            env: "LIVE",
            merchant_id: merchant,
            application_id: application,
            requested_mode: "CARD",
            amount: Some(dec("100")),
            risk_tier: Some("STANDARD"),
            canary_key: "",
            now,
        },
    )
    .await;
    assert!(expired.is_err());

    drop(conn);
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP SCHEMA \"{schema}\" CASCADE"
    )))
    .execute(&admin)
    .await
    .expect("drop schema");
    admin.close().await;
}
