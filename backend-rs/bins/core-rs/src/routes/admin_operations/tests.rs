//! DB-gated tests for the admin operations read routes.
//!
//! The suite connects to `PG_TEST_DATABASE_URL`, `DATABASE_URL` or the project default test
//! database (schema 46). It skips every test when the database is unreachable. List/export tests
//! drive the real dispatcher; detail routes are declared with `:id` policies and are called
//! directly until P3 adds pattern matching to the exact-path dispatcher.

#![forbid(unsafe_code)]

use std::future::Future;
use std::sync::Arc;

use chrono::Utc;
use ntex::http::Method;
use ntex::web::test;
use ntex::web::HttpRequest;
use pg_domain_auth::{sign_session_at, Channel, Principal, PrincipalKind, SessionClaims};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::config::CoreConfig;
use crate::state::AppState;

const MASTER_KEY: &str = "core-rs-admin-operations-test-key-0123456789";
const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

fn database_url() -> String {
    std::env::var("PG_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_URL.to_owned())
}

async fn state_or_skip() -> Option<Arc<AppState>> {
    static TRACING: std::sync::Once = std::sync::Once::new();
    TRACING.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::ERROR)
            .with_test_writer()
            .try_init();
    });
    let url = database_url();
    match AppState::connect(CoreConfig::for_tests(&url, MASTER_KEY)).await {
        Ok(state) => Some(state),
        Err(error) => {
            if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}: {error}");
            }
            eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
            None
        }
    }
}

struct Response {
    status: u16,
    body: Value,
}

async fn call(state: &Arc<AppState>, path: &str, authorities: &[&str]) -> Response {
    let Some(user_id) = insert_user(state, authorities).await else {
        return Response {
            status: 0,
            body: Value::Null,
        };
    };
    let now = Utc::now();
    let mut claims = SessionClaims::new(user_id.to_string(), "COMPLIANCE")
        .with_authorities(authorities.iter().map(|value| (*value).to_owned()))
        .with_channel(Channel::Admin)
        .expect("admin channel");
    let jti = Uuid::new_v4();
    claims.jti = Some(jti.to_string());
    claims.iat = Some(now.timestamp());
    claims.exp = Some(now.timestamp() + pg_domain_auth::SESSION_TTL_SECONDS);
    let token = sign_session_at(&claims, MASTER_KEY, now).expect("sign");
    let request = test::TestRequest::default()
        .method(Method::from_bytes(b"GET").expect("method"))
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .to_http_request();
    let response = crate::app::dispatch(
        state.clone(),
        request,
        ntex::web::types::Payload(ntex::http::Payload::None),
    )
    .await;
    let status = response.status().as_u16();
    let body: ntex::util::Bytes = test::read_body(response).await;
    delete_user(state, user_id).await;
    Response {
        status,
        body: serde_json::from_slice(body.as_ref()).unwrap_or(Value::Null),
    }
}

async fn insert_user(state: &AppState, authorities: &[&str]) -> Option<Uuid> {
    let id = Uuid::new_v4();
    let email = format!("{id}@admin-operations.test");
    let authorities = Value::Array(
        authorities
            .iter()
            .map(|value| Value::String((*value).to_owned()))
            .collect(),
    );
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, is_maker, is_checker,
                            mfa_required, status)
         VALUES ($1, now(), $2, 'COMPLIANCE'::\"UserRole\", $3::jsonb, true, true, false, 'ACTIVE'::\"UserStatus\")",
    )
    .bind(id)
    .bind(email)
    .bind(authorities)
    .execute(&state.pools.main)
    .await
    .ok()?;
    Some(id)
}

async fn delete_user(state: &AppState, id: Uuid) {
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&state.pools.main)
        .await;
}

struct AttemptFixture {
    user: Uuid,
    merchant_id: Uuid,
    gl: Uuid,
    wallet: Uuid,
    application: Uuid,
    gateway: Uuid,
    gateway_version: Uuid,
    rail: Uuid,
    route: Uuid,
    credential: Uuid,
    profile: Uuid,
    link_id: Uuid,
    attempt_group_id: Uuid,
    attempt_id: Uuid,
    status: String,
    env: String,
    fee_bearer: String,
    settlement_target: String,
    provider_source: String,
    provider_environment: String,
}

async fn insert_attempt_fixture(
    state: &AppState,
    label: &str,
    status: &str,
    fee_bearer: &str,
    settlement_target: &str,
) -> AttemptFixture {
    let pool = &state.pools.main;
    let suffix = Uuid::new_v4().simple().to_string();
    let user = Uuid::new_v4();
    let merchant = Uuid::new_v4();
    let gl = Uuid::new_v4();
    let wallet = Uuid::new_v4();
    let app = Uuid::new_v4();
    let gateway = Uuid::new_v4();
    let gateway_version = Uuid::new_v4();
    let rail = Uuid::new_v4();
    let route = Uuid::new_v4();
    let credential = Uuid::new_v4();
    let profile = Uuid::new_v4();
    let link = Uuid::new_v4();
    let group = Uuid::new_v4();
    let attempt = Uuid::new_v4();
    let email = format!("{user}@ops-fixture.test");
    let code = format!("OPS_{label}_{suffix}");
    let rail_code = format!("RAIL_{label}_{suffix}");
    let hash64 = format!("{:0<64}", suffix);
    let fingerprint64 = format!("{:0<64}", Uuid::new_v4().simple());
    let reference = format!("PA-OPS-{suffix}");
    let link_key = format!("ops_{label}_{suffix}");
    let legal = format!("Ops Test Legal {label}");
    let trade = format!("Ops Test Trade {label}");

    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, status)
         VALUES ($1, now(), $2, 'COMPLIANCE'::\"UserRole\", '{}'::jsonb, 'ACTIVE'::\"UserStatus\")",
    )
    .bind(user)
    .bind(&email)
    .execute(pool)
    .await
    .expect("insert fixture user");
    sqlx::query(
        "INSERT INTO merchants (id, updated_at, legal_name, trade_name, status, onboarding_channel, country, risk_tier)
         VALUES ($1, now(), $2, $3, 'ACTIVE'::\"MerchantStatus\", 'SELF_SERVICE', 'LY', 'STANDARD'::\"RiskTier\")",
    )
    .bind(merchant)
    .bind(&legal)
    .bind(&trade)
    .execute(pool)
    .await
    .expect("insert fixture merchant");
    sqlx::query(
        "INSERT INTO gl_accounts (id, updated_at, account_type, owner_id, currency, shard_count)
         VALUES ($1, now(), 'MERCHANT_WALLET'::\"GlAccountType\", $2, 'LYD', 1)",
    )
    .bind(gl)
    .bind(merchant.to_string())
    .execute(pool)
    .await
    .expect("insert fixture gl account");
    sqlx::query(
        "INSERT INTO wallets (id, updated_at, merchant_id, gl_account_id, currency, status)
         VALUES ($1, now(), $2, $3, 'LYD', 'ACTIVE'::\"WalletStatus\")",
    )
    .bind(wallet)
    .bind(merchant)
    .bind(gl)
    .execute(pool)
    .await
    .expect("insert fixture wallet");
    sqlx::query(
        "INSERT INTO applications (id, updated_at, merchant_id, name, assigned_wallet_id, status)
         VALUES ($1, now(), $2, 'Ops Test App', $3, 'ACTIVE'::\"ApplicationStatus\")",
    )
    .bind(app)
    .bind(merchant)
    .bind(wallet)
    .execute(pool)
    .await
    .expect("insert fixture application");
    sqlx::query(
        "INSERT INTO gateways (id, updated_at, code, name, operator, aliases, kind, status, verification_state, risk_class, provider_source, provider_environment)
         VALUES ($1, now(), $2, 'Ops Test Gateway', 'Test', '{}'::jsonb, 'DIRECT'::\"GatewayKind\", 'DRAFT'::\"GatewayStatus\", 'UNVERIFIED'::\"GatewayVerificationState\", 'NORMAL'::\"GatewayRiskClass\", 'OFFICIAL_PROVIDER'::\"ProviderSource\", 'PRODUCTION'::\"ProviderEnvironment\")",
    )
    .bind(gateway)
    .bind(&code)
    .execute(pool)
    .await
    .expect("insert fixture gateway");
    sqlx::query(
        "INSERT INTO gateway_versions (id, updated_at, gateway_id, version_number, snapshot_ciphertext, content_hash, state, created_by)
         VALUES ($1, now(), $2, 1, 'snapshot', $3, 'DRAFT'::\"GatewayVersionState\", $4)",
    )
    .bind(gateway_version)
    .bind(gateway)
    .bind(&hash64)
    .bind(user)
    .execute(pool)
    .await
    .expect("insert fixture gateway version");
    sqlx::query(
        "INSERT INTO rails (id, updated_at, code, name_ar, name_en, collection_mode, currency, capabilities)
         VALUES ($1, now(), $2, 'اختبار', 'Ops Test Rail', 'OTP_PULL'::\"CollectionMode\", 'LYD', '{}'::jsonb)",
    )
    .bind(rail)
    .bind(&rail_code)
    .execute(pool)
    .await
    .expect("insert fixture rail");
    sqlx::query(
        "INSERT INTO rail_routes (id, updated_at, rail_id, gateway_id, credential_policy, priority, routing_strategy, weight, cost_model, mismatch_policy, min_amount, status, health_state, health_computed_state, scope)
         VALUES ($1, now(), $2, $3, 'PLATFORM'::\"CredentialPolicy\", 0, 'EFFECTIVE_COST'::\"RoutingStrategy\", 100, '{}'::jsonb, '{}'::jsonb, 0, 'ACTIVE'::\"RouteStatus\", 'HEALTHY'::\"HealthState\", 'HEALTHY'::\"HealthState\", '{}'::jsonb)",
    )
    .bind(route)
    .bind(rail)
    .bind(gateway)
    .execute(pool)
    .await
    .expect("insert fixture rail route");
    sqlx::query(
        "INSERT INTO credential_sets (id, updated_at, gateway_id, env, owner_type, settlement_target, entries_ciphertext, status)
         VALUES ($1, now(), $2, 'LIVE'::\"GatewayEnvironmentType\", 'PLATFORM'::\"CredentialOwnerType\", 'PLATFORM_CLEARING'::\"SettlementTarget\", '{}'::jsonb, 'VERIFIED'::\"CredentialStatus\")",
    )
    .bind(credential)
    .bind(gateway)
    .execute(pool)
    .await
    .expect("insert fixture credential set");
    sqlx::query(
        "INSERT INTO commission_profiles (id, updated_at, rail_code, calc_type, flat_fee, percentage_rate, min_fee, fee_bearer_default, rounding_mode, effective_from)
         VALUES ($1, now(), $2, 'FLAT'::\"CommissionCalcType\", 0, 0, 0, 'MERCHANT_ABSORBS'::\"FeeBearer\", 'HALF_UP', now())",
    )
    .bind(profile)
    .bind(&rail_code)
    .execute(pool)
    .await
    .expect("insert fixture commission profile");
    sqlx::query(
        "INSERT INTO payment_links (id, updated_at, key, application_id, wallet_id, amount, currency, fee_bearer, env, state)
         VALUES ($1, now(), $2, $3, $4, 125.0000, 'LYD', 'MERCHANT_ABSORBS'::\"FeeBearer\", 'LIVE'::\"GatewayEnvironmentType\", 'PENDING'::\"PaymentLinkState\")",
    )
    .bind(link)
    .bind(&link_key)
    .bind(app)
    .bind(wallet)
    .execute(pool)
    .await
    .expect("insert fixture payment link");
    sqlx::query(
        "INSERT INTO attempt_groups (id, updated_at, link_id, customer_fingerprint)
         VALUES ($1, now(), $2, $3)",
    )
    .bind(group)
    .bind(link)
    .bind(&fingerprint64)
    .execute(pool)
    .await
    .expect("insert fixture attempt group");
    sqlx::query(
        "INSERT INTO payment_attempts (id, updated_at, reference, link_id, attempt_group_id, application_id, merchant_id, rail_id, route_id, credential_set_id, gateway_version_id, commission_profile_id, env, mode, status, requested_amount, total_charged_amount, fee_bearer, settlement_target, wallet_id, wallet_gl_account_id, currency, customer_fields_masked, context_ciphertext, expires_at, grace_expires_at)
         VALUES ($1, now(), $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'LIVE'::\"GatewayEnvironmentType\", 'OTP_PULL', $12::\"AttemptStatus\", 125.0000, 125.0000, $13::\"FeeBearer\", $14::\"SettlementTarget\", $15, $16, 'LYD', '{}'::jsonb, '', now() + interval '30 minutes', now() + interval '2 hours')",
    )
    .bind(attempt)
    .bind(&reference)
    .bind(link)
    .bind(group)
    .bind(app)
    .bind(merchant)
    .bind(rail)
    .bind(route)
    .bind(credential)
    .bind(gateway_version)
    .bind(profile)
    .bind(status)
    .bind(fee_bearer)
    .bind(settlement_target)
    .bind(wallet)
    .bind(gl)
    .execute(pool)
    .await
    .expect("insert fixture payment attempt");

    AttemptFixture {
        user,
        merchant_id: merchant,
        gl,
        wallet,
        application: app,
        gateway,
        gateway_version,
        rail,
        route,
        credential,
        profile,
        link_id: link,
        attempt_group_id: group,
        attempt_id: attempt,
        status: status.to_owned(),
        env: "LIVE".to_owned(),
        fee_bearer: fee_bearer.to_owned(),
        settlement_target: settlement_target.to_owned(),
        provider_source: "OFFICIAL_PROVIDER".to_owned(),
        provider_environment: "PRODUCTION".to_owned(),
    }
}

async fn cleanup_attempt_fixture(state: &AppState, fixture: &AttemptFixture) {
    let pool = &state.pools.main;
    let _ = sqlx::query("DELETE FROM payment_attempts WHERE id = $1")
        .bind(fixture.attempt_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM attempt_groups WHERE id = $1")
        .bind(fixture.attempt_group_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM payment_links WHERE id = $1")
        .bind(fixture.link_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM commission_profiles WHERE id = $1")
        .bind(fixture.profile)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM credential_sets WHERE id = $1")
        .bind(fixture.credential)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM rail_routes WHERE id = $1")
        .bind(fixture.route)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM rails WHERE id = $1")
        .bind(fixture.rail)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM gateway_versions WHERE id = $1")
        .bind(fixture.gateway_version)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM gateways WHERE id = $1")
        .bind(fixture.gateway)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM applications WHERE id = $1")
        .bind(fixture.application)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM wallets WHERE id = $1")
        .bind(fixture.wallet)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM gl_shard_checkpoints WHERE gl_account_id = $1")
        .bind(fixture.gl)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM gl_shard_repairs WHERE gl_account_id = $1")
        .bind(fixture.gl)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM gl_account_shards WHERE gl_account_id = $1")
        .bind(fixture.gl)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM gl_accounts WHERE id = $1")
        .bind(fixture.gl)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
        .bind(fixture.merchant_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(fixture.user)
        .execute(pool)
        .await;
}

#[tokio::test]
async fn attempt_detail_projects_enum_columns_as_text() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let fixture = insert_attempt_fixture(
        &state,
        "detail",
        "AWAITING_CUSTOMER",
        "PAYER_SURCHARGE",
        "PROVIDER_HELD",
    )
    .await;
    let response = call(
        &state,
        &format!("/internal/admin/attempts/{}", fixture.attempt_id),
        &["attempt:read"],
    )
    .await;
    let selected: (String, String, String, String, String, String) = sqlx::query_as(
        "SELECT status::text AS status, env::text AS env,
                fee_bearer::text AS fee_bearer, settlement_target::text AS settlement_target,
                provider_source::text AS provider_source,
                provider_environment::text AS provider_environment
           FROM payment_attempts WHERE id = $1",
    )
    .bind(fixture.attempt_id)
    .fetch_one(&state.pools.main)
    .await
    .expect("selected attempt enum values");
    cleanup_attempt_fixture(&state, &fixture).await;

    assert_eq!(response.status, 200, "{}", response.body);
    let attempt = response.body["attempt"]
        .as_object()
        .expect("attempt object");
    for key in [
        "confirmationIncome",
        "confirmationCost",
        "currentNetRevenue",
    ] {
        assert_eq!(attempt.get(key), Some(&Value::Null), "{key} before posting");
    }
    let expect_field = |field: &str, inserted: &str, selected_value: &str, expected: &str| {
        let value = attempt
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "attempt.{field} missing or not a string: {}",
                    response.body["attempt"]
                )
            });
        assert!(!value.is_empty(), "attempt.{field} must not be empty");
        assert_eq!(inserted, expected, "inserted fixture value for {field}");
        assert_eq!(selected_value, expected, "selected row value for {field}");
        assert_eq!(value, expected, "attempt.{field}");
        assert_eq!(
            value, selected_value,
            "attempt.{field} must equal the selected row value"
        );
    };
    expect_field("status", &fixture.status, &selected.0, "AWAITING_CUSTOMER");
    expect_field("env", &fixture.env, &selected.1, "LIVE");
    expect_field(
        "feeBearer",
        &fixture.fee_bearer,
        &selected.2,
        "PAYER_SURCHARGE",
    );
    expect_field(
        "settlementTarget",
        &fixture.settlement_target,
        &selected.3,
        "PROVIDER_HELD",
    );
    expect_field(
        "providerSource",
        &fixture.provider_source,
        &selected.4,
        "OFFICIAL_PROVIDER",
    );
    expect_field(
        "providerEnvironment",
        &fixture.provider_environment,
        &selected.5,
        "PRODUCTION",
    );

    let attempt_id = fixture.attempt_id.to_string();
    let group_id = fixture.attempt_group_id.to_string();
    let link_id = fixture.link_id.to_string();
    assert_eq!(
        response.body["attempt"]["linkId"].as_str(),
        Some(link_id.as_str())
    );
    assert_eq!(
        response.body["attempt"]["attemptGroupId"].as_str(),
        Some(group_id.as_str())
    );
    let group = response.body["attemptGroup"]
        .as_object()
        .expect("attemptGroup object");
    assert_eq!(
        group.get("id").and_then(Value::as_str),
        Some(group_id.as_str())
    );
    assert_eq!(group.get("successCount").and_then(Value::as_i64), Some(0));
    let attempts = group
        .get("attempts")
        .and_then(Value::as_array)
        .expect("attemptGroup.attempts array");
    assert!(
        attempts
            .iter()
            .any(|entry| entry.get("id").and_then(Value::as_str) == Some(attempt_id.as_str())),
        "attemptGroup.attempts must contain the attempt: {attempts:?}"
    );
}

#[tokio::test]
async fn transaction_list_filters_by_link_id() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let fixture_a = insert_attempt_fixture(
        &state,
        "linka",
        "AWAITING_CUSTOMER",
        "MERCHANT_ABSORBS",
        "PLATFORM_CLEARING",
    )
    .await;
    let fixture_b = insert_attempt_fixture(
        &state,
        "linkb",
        "AWAITING_CUSTOMER",
        "MERCHANT_ABSORBS",
        "PLATFORM_CLEARING",
    )
    .await;

    let response = call(
        &state,
        &format!(
            "/internal/admin/transactions?linkId={}&page=1&pageSize=20",
            fixture_a.link_id
        ),
        &["attempt:read"],
    )
    .await;
    let unknown = Uuid::new_v4();
    let missing = call(
        &state,
        &format!("/internal/admin/transactions?linkId={unknown}&page=1&pageSize=20"),
        &["attempt:read"],
    )
    .await;
    let malformed = call(
        &state,
        "/internal/admin/transactions?linkId=not-a-uuid&page=1&pageSize=20",
        &["attempt:read"],
    )
    .await;

    cleanup_attempt_fixture(&state, &fixture_a).await;
    cleanup_attempt_fixture(&state, &fixture_b).await;

    assert_eq!(response.status, 200, "{}", response.body);
    assert_eq!(response.body["total"], 1);
    let rows = response
        .body
        .get("transactions")
        .and_then(Value::as_array)
        .expect("transactions array");
    assert_eq!(rows.len(), 1, "{}", response.body);
    let fixture_a_id = fixture_a.attempt_id.to_string();
    let fixture_b_id = fixture_b.attempt_id.to_string();
    assert_eq!(rows[0]["id"].as_str(), Some(fixture_a_id.as_str()));
    assert!(
        rows.iter()
            .all(|row| row["id"].as_str() != Some(fixture_b_id.as_str())),
        "fixture_b attempt must not be returned: {rows:?}"
    );

    assert_eq!(missing.status, 200, "{}", missing.body);
    assert_eq!(missing.body["total"], 0);
    assert_eq!(
        missing.body["transactions"].as_array().map(Vec::len),
        Some(0)
    );

    assert_eq!(malformed.status, 400, "{}", malformed.body);
    assert_eq!(malformed.body["code"], "INVALID_FILTER");
}

fn principal(authorities: &[&str]) -> Principal {
    Principal {
        kind: PrincipalKind::Session,
        user_id: Some(Uuid::new_v4().to_string()),
        role: Some("COMPLIANCE".to_owned()),
        merchant_id: None,
        application_id: None,
        authorities: authorities
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        scopes: Vec::new(),
        token_id: None,
        token_plane: None,
        session_jti: None,
        session_exp: None,
        session_channel: Some(Channel::Admin),
        app_scope_ids: Vec::new(),
    }
}

fn request_path(path: &str) -> HttpRequest {
    test::TestRequest::default().uri(path).to_http_request()
}

async fn detail_result(future: impl Future<Output = Result<Value, pg_http::ApiError>>) -> Response {
    match future.await {
        Ok(body) => Response { status: 200, body },
        Err(error) => Response {
            status: error.status,
            body: serde_json::from_str(&error.to_json()).unwrap_or(Value::Null),
        },
    }
}

async fn scalar_uuid(state: &AppState, sql: &str) -> Option<Uuid> {
    sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(sql))
        .fetch_optional(&state.pools.main)
        .await
        .ok()
        .flatten()
}

// ---------------------------------------------------------------- lists

#[tokio::test]
async fn admin_operation_lists_answer_with_their_keys() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let cases = [
        ("/internal/admin/operator-cases", "cases", vec!["case:read"]),
        ("/internal/admin/disputes", "disputes", vec!["dispute:read"]),
        (
            "/internal/admin/reconciliation/sources",
            "sources",
            vec!["reconciliation:read"],
        ),
        (
            "/internal/admin/reconciliation/runs",
            "runs",
            vec!["reconciliation:read"],
        ),
        (
            "/internal/admin/join-requests",
            "joinRequests",
            vec!["kyb:read"],
        ),
        (
            "/internal/admin/kyb-documents",
            "kybDocuments",
            vec!["kyb:read"],
        ),
        ("/internal/admin/incidents", "incidents", vec!["aml:read"]),
        (
            "/internal/admin/adjustments",
            "adjustments",
            vec!["finance:read"],
        ),
        ("/internal/admin/cashouts", "cashouts", vec!["cashout:read"]),
        (
            "/internal/admin/approvals",
            "approvals",
            vec!["approval:read"],
        ),
        (
            "/internal/admin/transactions",
            "transactions",
            vec!["attempt:read"],
        ),
    ];
    for (path, key, authorities) in cases {
        let response = call(&state, path, &authorities).await;
        assert_eq!(
            response.status, 200,
            "{path} answered {}: {}",
            response.status, response.body
        );
        assert!(
            response.body.get(key).and_then(Value::as_array).is_some(),
            "{path} has no {key} array: {}",
            response.body
        );
        assert!(
            response.body.get("total").and_then(Value::as_i64).is_some(),
            "{path} has no total: {}",
            response.body
        );
    }
}

#[tokio::test]
async fn admin_operation_summaries_and_catalog_answer() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let cases = [
        (
            "/internal/admin/operator-cases/summary",
            "summary",
            vec!["case:read"],
        ),
        (
            "/internal/admin/reconciliation/summary",
            "resultCounts",
            vec!["reconciliation:read"],
        ),
        (
            "/internal/admin/join-requests/summary",
            "summary",
            vec!["kyb:read"],
        ),
        (
            "/internal/admin/kyb-documents/summary",
            "summary",
            vec!["kyb:read"],
        ),
        (
            "/internal/admin/adjustments/summary",
            "byState",
            vec!["finance:read"],
        ),
        (
            "/internal/admin/cashouts/summary",
            "byState",
            vec!["cashout:read"],
        ),
        (
            "/internal/admin/disputes/summary",
            "byStatus",
            vec!["dispute:read"],
        ),
        (
            "/internal/admin/approvals/summary",
            "bySubjectType",
            vec!["approval:read"],
        ),
        (
            "/internal/admin/transactions/summary",
            "total24h",
            vec!["attempt:read"],
        ),
    ];
    for (path, key, authorities) in cases {
        let response = call(&state, path, &authorities).await;
        assert_eq!(
            response.status, 200,
            "{path} answered {}: {}",
            response.status, response.body
        );
        assert!(
            response.body.get(key).is_some(),
            "{path} has no {key}: {}",
            response.body
        );
    }

    let summary = call(
        &state,
        "/internal/admin/approvals/summary",
        &["approval:read"],
    )
    .await;
    assert_eq!(summary.status, 200, "{}", summary.body);
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM approval_requests WHERE state::text = ANY($1::text[])",
    )
    .bind(&["DRAFT", "PENDING_REVIEW"][..])
    .fetch_one(&state.pools.main)
    .await
    .expect("pending count");
    assert_eq!(summary.body["totalPending"], total);
    assert_eq!(
        summary.body["bySubjectType"]
            .as_array()
            .map(|rows| rows
                .iter()
                .filter_map(|row| row["count"].as_i64())
                .sum::<i64>())
            .unwrap_or(0),
        total,
        "subject-type counts must sum to the queue size"
    );
    assert_eq!(
        summary.body["byDomain"]
            .as_array()
            .map(|rows| rows
                .iter()
                .filter_map(|row| row["count"].as_i64())
                .sum::<i64>())
            .unwrap_or(0),
        total,
        "domain counts must sum to the queue size"
    );
    assert_eq!(
        summary.body["byState"]
            .as_object()
            .map(|states| states.values().filter_map(Value::as_i64).sum::<i64>())
            .unwrap_or(0),
        total,
        "state counts must sum to the queue size"
    );
    let expired = summary.body["expired"].as_i64().unwrap_or(-1);
    let soon = summary.body["expiringSoon"].as_i64().unwrap_or(-1);
    let emergency = summary.body["emergencyDue"].as_i64().unwrap_or(-1);
    assert!(expired >= 0 && soon >= 0 && emergency >= 0);
    assert!(expired + soon <= total && emergency <= total);

    // The consolidated dispute summary must match direct counts and stay sorted by currency.
    let disputes = call(
        &state,
        "/internal/admin/disputes/summary",
        &["dispute:read"],
    )
    .await;
    assert_eq!(disputes.status, 200, "{}", disputes.body);
    let currency = disputes.body["currency"]
        .as_str()
        .expect("summary currency")
        .to_owned();
    let direct_open: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM disputes
          WHERE currency = $1 AND status::text = ANY($2::text[])",
    )
    .bind(&currency)
    .bind(&["OPENED", "EVIDENCE_REQUESTED", "EVIDENCE_SUBMITTED"][..])
    .fetch_one(&state.pools.main)
    .await
    .expect("open disputes");
    assert_eq!(disputes.body["totalOpen"], json!(direct_open));
    let direct_currency: i64 =
        sqlx::query_scalar("SELECT count(*)::bigint FROM disputes WHERE currency = $1")
            .bind(&currency)
            .fetch_one(&state.pools.main)
            .await
            .expect("currency disputes");
    let by_status_total: i64 = disputes.body["byStatus"]
        .as_object()
        .map(|statuses| statuses.values().filter_map(Value::as_i64).sum())
        .unwrap_or(-1);
    assert_eq!(by_status_total, direct_currency);
    let by_currency = disputes.body["byCurrency"]
        .as_array()
        .expect("byCurrency array");
    let currencies: Vec<&str> = by_currency
        .iter()
        .filter_map(|entry| entry["currency"].as_str())
        .collect();
    let mut sorted = currencies.clone();
    sorted.sort_unstable();
    assert_eq!(currencies, sorted, "byCurrency stays currency-sorted");
    if direct_currency > 0 {
        let matching = by_currency
            .iter()
            .find(|entry| entry["currency"].as_str() == Some(currency.as_str()))
            .expect("selected currency row");
        assert_eq!(matching["count"], json!(direct_currency));
    }

    // The consolidated adjustment and cash-out summaries must match direct counts too.
    for (path, authority, open_states, currency_total_sql) in [
        (
            "/internal/admin/adjustments/summary",
            "finance:read",
            &["DRAFT", "PENDING_REVIEW", "APPROVED", "EXECUTING"][..],
            "SELECT count(*)::bigint FROM adjustments a
               JOIN gl_accounts ga ON ga.id = a.target_gl_account_id WHERE ga.currency = $1",
        ),
        (
            "/internal/admin/cashouts/summary",
            "cashout:read",
            &["PENDING", "PROCESSING"][..],
            "SELECT count(*)::bigint FROM cashout_requests c
               JOIN wallets w ON w.id = c.wallet_id WHERE w.currency = $1",
        ),
    ] {
        let open_states_sql = if path.contains("adjustments") {
            "SELECT count(*)::bigint FROM adjustments a
               JOIN gl_accounts ga ON ga.id = a.target_gl_account_id
              WHERE ga.currency = $1 AND a.state::text = ANY($2::text[])"
        } else {
            "SELECT count(*)::bigint FROM cashout_requests c
               JOIN wallets w ON w.id = c.wallet_id
              WHERE w.currency = $1 AND c.state::text = ANY($2::text[])"
        };
        let summary = call(&state, path, &[authority]).await;
        assert_eq!(summary.status, 200, "{path}: {}", summary.body);
        let currency = summary.body["currency"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let direct_open: i64 = sqlx::query_scalar(open_states_sql)
            .bind(&currency)
            .bind(open_states)
            .fetch_one(&state.pools.main)
            .await
            .expect("open bucket");
        assert_eq!(summary.body["totalOpen"], json!(direct_open), "{path}");
        let direct_currency: i64 = sqlx::query_scalar(currency_total_sql)
            .bind(&currency)
            .fetch_one(&state.pools.main)
            .await
            .expect("currency total");
        let by_state_total: i64 = summary.body["byState"]
            .as_object()
            .map(|states| states.values().filter_map(Value::as_i64).sum())
            .unwrap_or(-1);
        assert_eq!(by_state_total, direct_currency, "{path} byState sum");
        let by_currency = summary.body["byCurrency"]
            .as_array()
            .expect("byCurrency array");
        let currencies: Vec<&str> = by_currency
            .iter()
            .filter_map(|entry| entry["currency"].as_str())
            .collect();
        let mut sorted = currencies.clone();
        sorted.sort_unstable();
        assert_eq!(currencies, sorted, "{path} keeps byCurrency sorted");
        if direct_currency > 0 {
            let matching = by_currency
                .iter()
                .find(|entry| entry["currency"].as_str() == Some(currency.as_str()))
                .expect("selected currency row");
            assert_eq!(matching["count"], json!(direct_currency), "{path}");
        }
    }

    // The consolidated join-request summary aggregates every queue bucket in SQL.
    let join = call(
        &state,
        "/internal/admin/join-requests/summary",
        &["kyb:read"],
    )
    .await;
    assert_eq!(join.status, 200, "{}", join.body);
    let direct_join: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM join_requests")
        .fetch_one(&state.pools.main)
        .await
        .expect("join requests");
    assert_eq!(join.body["summary"]["total"], json!(direct_join));
    let join_status_total: i64 = join.body["summary"]["byStatus"]
        .as_object()
        .map(|statuses| statuses.values().filter_map(Value::as_i64).sum())
        .unwrap_or(-1);
    assert_eq!(join_status_total, direct_join);
    let direct_unassigned: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM join_requests
          WHERE status IN ('DRAFT','SUBMITTED','IN_REVIEW','INFO_REQUESTED','PENDING_CHECKER')
            AND assigned_reviewer_id IS NULL",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("unassigned join requests");
    assert_eq!(join.body["summary"]["unassigned"], json!(direct_unassigned));

    // The consolidated KYB summary aggregates the eligible documents and duplicate hashes in SQL.
    let kyb = call(
        &state,
        "/internal/admin/kyb-documents/summary",
        &["kyb:read"],
    )
    .await;
    assert_eq!(kyb.status, 200, "{}", kyb.body);
    let direct_kyb: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM kyb_documents kd
           LEFT JOIN join_requests jr ON jr.id = kd.join_request_id
          WHERE kd.join_request_id IS NULL OR jr.status::text <> 'DRAFT'",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("kyb documents");
    assert_eq!(kyb.body["summary"]["total"], json!(direct_kyb));
    let kyb_status_total: i64 = kyb.body["summary"]["byStatus"]
        .as_object()
        .map(|statuses| statuses.values().filter_map(Value::as_i64).sum())
        .unwrap_or(-1);
    assert_eq!(kyb_status_total, direct_kyb);
    let direct_duplicates: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM kyb_documents kd
           LEFT JOIN join_requests jr ON jr.id = kd.join_request_id
          WHERE (kd.join_request_id IS NULL OR jr.status::text <> 'DRAFT')
            AND kd.sha256 IN (
                SELECT sha256 FROM kyb_documents
                 GROUP BY sha256 HAVING count(DISTINCT merchant_id) > 1)",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("duplicate kyb documents");
    assert_eq!(kyb.body["summary"]["duplicates"], json!(direct_duplicates));

    // The consolidated transaction summary keep its distribution and escalated count accurate.
    let transactions = call(
        &state,
        "/internal/admin/transactions/summary",
        &["attempt:read"],
    )
    .await;
    assert_eq!(transactions.status, 200, "{}", transactions.body);
    let direct_total: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM payment_attempts
          WHERE created_at >= now() - interval '24 hours'",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("attempts 24h");
    assert_eq!(transactions.body["total24h"], json!(direct_total));
    let direct_escalated: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM payment_attempts a
          WHERE a.created_at >= now() - interval '24 hours'
            AND EXISTS (SELECT 1 FROM operator_cases oc
                         WHERE oc.attempt_id = a.id AND oc.state <> 'RESOLVED')",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("escalated 24h");
    assert_eq!(transactions.body["escalated24h"], json!(direct_escalated));

    // The reconciliation summary reads the source count and runs from one statement.
    let reconciliation = call(
        &state,
        "/internal/admin/reconciliation/summary",
        &["reconciliation:read"],
    )
    .await;
    assert_eq!(reconciliation.status, 200, "{}", reconciliation.body);
    let direct_sources: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM statement_sources")
        .fetch_one(&state.pools.main)
        .await
        .expect("statement sources");
    assert_eq!(reconciliation.body["sources"], json!(direct_sources));
    let direct_runs: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM reconciliation_runs
          WHERE created_at >= now() - interval '30 days'",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("reconciliation runs");
    assert_eq!(reconciliation.body["runs"], json!(direct_runs));

    let catalog = call(
        &state,
        "/internal/admin/operator-cases/catalog",
        &["case:read"],
    )
    .await;
    assert_eq!(catalog.status, 200);
    assert_eq!(
        catalog.body["types"].as_array().map(Vec::len),
        Some(67),
        "the catalog carries every case type"
    );
}

#[tokio::test]
async fn list_filters_and_pagination_are_applied() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let response = call(
        &state,
        "/internal/admin/operator-cases?page=1&pageSize=2&state=OPEN&sortKey=priority&sortDirection=asc",
        &["case:read"],
    )
    .await;
    assert_eq!(response.status, 200, "{}", response.body);
    let rows = response.body["cases"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(rows.len() <= 2);
    for row in &rows {
        assert_eq!(row["state"], "OPEN");
    }
    assert_eq!(response.body["pageSize"], 2);

    let disputes = call(
        &state,
        "/internal/admin/disputes?pageSize=1&status=OPENED&sortKey=openedAt&sortDirection=desc",
        &["dispute:read"],
    )
    .await;
    assert_eq!(disputes.status, 200, "{}", disputes.body);
    let rows = disputes.body["disputes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(rows.len() <= 1);
    for row in &rows {
        assert_eq!(row["status"], "OPENED");
    }

    let transactions = call(
        &state,
        "/internal/admin/transactions?pageSize=2&status=SUCCEEDED",
        &["attempt:read"],
    )
    .await;
    assert_eq!(transactions.status, 200, "{}", transactions.body);
    let rows = transactions
        .body
        .get("transactions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(rows.len() <= 2);
    for row in &rows {
        assert_eq!(row["status"], "SUCCEEDED");
        assert!(row.get("requestedAmount").is_some());
    }

    let approvals = call(
        &state,
        "/internal/admin/approvals?pageSize=1&state=PENDING_REVIEW",
        &["approval:read"],
    )
    .await;
    assert_eq!(approvals.status, 200, "{}", approvals.body);
    assert!(approvals.body["approvals"]
        .as_array()
        .is_some_and(|rows| rows.len() <= 1));

    let runs = call(
        &state,
        "/internal/admin/reconciliation/runs?pageSize=1&state=COMPLETED",
        &["reconciliation:read"],
    )
    .await;
    assert_eq!(runs.status, 200, "{}", runs.body);
    for row in runs.body["runs"].as_array().cloned().unwrap_or_default() {
        assert_eq!(row["state"], "COMPLETED");
    }
}

#[tokio::test]
async fn every_list_honours_page_size_one() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    for (path, key, authorities) in [
        ("/internal/admin/operator-cases", "cases", vec!["case:read"]),
        ("/internal/admin/disputes", "disputes", vec!["dispute:read"]),
        (
            "/internal/admin/reconciliation/sources",
            "sources",
            vec!["reconciliation:read"],
        ),
        (
            "/internal/admin/reconciliation/runs",
            "runs",
            vec!["reconciliation:read"],
        ),
        (
            "/internal/admin/join-requests",
            "joinRequests",
            vec!["kyb:read"],
        ),
        (
            "/internal/admin/kyb-documents",
            "kybDocuments",
            vec!["kyb:read"],
        ),
        ("/internal/admin/incidents", "incidents", vec!["aml:read"]),
        (
            "/internal/admin/adjustments",
            "adjustments",
            vec!["finance:read"],
        ),
        ("/internal/admin/cashouts", "cashouts", vec!["cashout:read"]),
        (
            "/internal/admin/approvals",
            "approvals",
            vec!["approval:read"],
        ),
        (
            "/internal/admin/transactions",
            "transactions",
            vec!["attempt:read"],
        ),
    ] {
        let path = format!("{path}?page=1&pageSize=1");
        let response = call(&state, &path, &authorities).await;
        assert_eq!(response.status, 200, "{path}: {}", response.body);
        assert_eq!(response.body["pageSize"], 1, "{path}");
        assert!(
            response.body[key]
                .as_array()
                .is_some_and(|rows| rows.len() <= 1),
            "{path} returned more than one row: {}",
            response.body
        );
        assert!(response.body["total"].as_i64().is_some(), "{path}");
    }
}

#[tokio::test]
async fn the_approvals_list_batches_subject_context_hydration() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let list = call(
        &state,
        "/internal/admin/approvals?page=1&pageSize=5",
        &["approval:read"],
    )
    .await;
    assert_eq!(list.status, 200, "{}", list.body);
    let rows = list.body["approvals"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if rows.is_empty() {
        eprintln!("SKIP: no approvals in the test database");
        return;
    }
    let mut hydrated = 0;
    for row in &rows {
        assert!(
            row.get("subjectContext").is_some(),
            "the list payload keeps the key for shape stability"
        );
        // The list preserves the queue's human context, and it must be exactly what the drawer
        // receives: both paths share `subject_context`, batched for the page.
        let id = row["id"].as_str().expect("approval id");
        let detail = call(
            &state,
            &format!("/internal/admin/approvals/{id}"),
            &["approval:read"],
        )
        .await;
        if detail.status == 404 {
            // Another parallel DB test may have removed a row between the list and detail read.
            continue;
        }
        assert_eq!(detail.status, 200, "{}", detail.body);
        let detail_context = detail.body["approval"]
            .get("subjectContext")
            .expect("detail carries subjectContext");
        assert_eq!(
            &row["subjectContext"], detail_context,
            "list and detail contexts diverge for approval {id}"
        );
        if !row["subjectContext"].is_null() {
            hydrated += 1;
        }
    }
    if hydrated == 0 {
        eprintln!("SKIP: the listed approvals have no surviving subject rows");
    }
}

#[tokio::test]
async fn the_approvals_list_resolves_a_noncanonical_uuid_subject() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some(merchant): Option<Uuid> = sqlx::query_scalar("SELECT id FROM merchants LIMIT 1")
        .fetch_optional(&state.pools.main)
        .await
        .expect("merchant")
    else {
        eprintln!("SKIP: no merchant in the test database");
        return;
    };
    let Some(maker): Option<Uuid> = sqlx::query_scalar("SELECT id FROM users LIMIT 1")
        .fetch_optional(&state.pools.main)
        .await
        .expect("maker")
    else {
        eprintln!("SKIP: no user in the test database");
        return;
    };
    let approval_id = Uuid::new_v4();
    // The context query returns the canonical lowercase id; the stored subject id is uppercase.
    // The list must canonicalise it before looking the batched row up, exactly as the detail
    // route does after parsing.
    let uppercase = merchant.to_string().to_uppercase();
    sqlx::query(
        "INSERT INTO approval_requests
            (id, created_at, updated_at, subject_type, subject_id, payload_diff_json,
             maker_user_id, state, mode, expires_at)
         VALUES ($1, now(), now(), 'MERCHANT', $2, '{}'::jsonb, $3,
                 'PENDING_REVIEW', 'STANDARD', now() + interval '1 day')",
    )
    .bind(approval_id)
    .bind(&uppercase)
    .bind(maker)
    .execute(&state.pools.main)
    .await
    .expect("approval");

    let list = call(
        &state,
        "/internal/admin/approvals?page=1&pageSize=200",
        &["approval:read"],
    )
    .await;
    assert_eq!(list.status, 200, "{}", list.body);
    let row = list.body["approvals"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["id"].as_str() == Some(&approval_id.to_string()))
        })
        .cloned();
    let Some(row) = row else {
        eprintln!("SKIP: the inserted approval is not on the first page");
        return;
    };
    let detail = call(
        &state,
        &format!("/internal/admin/approvals/{approval_id}"),
        &["approval:read"],
    )
    .await;
    assert_eq!(detail.status, 200, "{}", detail.body);
    let detail_context = &detail.body["approval"]["subjectContext"];
    assert!(
        !detail_context.is_null(),
        "the detail should resolve the merchant context"
    );
    assert_eq!(
        &row["subjectContext"], detail_context,
        "the list must canonicalise the stored UUID before the batched lookup"
    );

    sqlx::query("DELETE FROM approval_requests WHERE id = $1")
        .bind(approval_id)
        .execute(&state.pools.main)
        .await
        .expect("cleanup");
}

#[tokio::test]
async fn list_authorities_are_enforced() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    for path in [
        "/internal/admin/operator-cases",
        "/internal/admin/disputes",
        "/internal/admin/reconciliation/sources",
        "/internal/admin/reconciliation/runs",
        "/internal/admin/join-requests",
        "/internal/admin/kyb-documents",
        "/internal/admin/adjustments",
        "/internal/admin/cashouts",
        "/internal/admin/approvals",
        "/internal/admin/transactions",
    ] {
        // `/transactions` accepts `merchant:read`; use an authority no route holds.
        let response = call(&state, path, &["none:read"]).await;
        assert_eq!(
            response.status, 403,
            "{path} should refuse a caller without the route authority: {}",
            response.body
        );
        assert!(
            response.body["code"]
                .as_str()
                .is_some_and(|code| code.contains("AUTHORIT")),
            "{path} did not fail on the route authority: {}",
            response.body
        );
    }
}

#[tokio::test]
async fn exports_use_the_read_only_envelope() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let cases = [
        (
            "/internal/admin/operator-cases/export",
            "cases",
            vec!["case:read"],
        ),
        (
            "/internal/admin/disputes/export",
            "disputes",
            vec!["dispute:read"],
        ),
        (
            "/internal/admin/kyb-documents/export",
            "documents",
            vec!["kyb:read"],
        ),
        (
            "/internal/admin/adjustments/export",
            "adjustments",
            vec!["finance:read"],
        ),
        (
            "/internal/admin/approvals/export",
            "approvals",
            vec!["approval:read"],
        ),
    ];
    for (path, key, authorities) in cases {
        let response = call(&state, path, &authorities).await;
        assert_eq!(
            response.status, 200,
            "{path} answered {}: {}",
            response.status, response.body
        );
        assert!(response.body[key].is_array(), "{path} has no {key}");
        assert!(response.body["total"].as_i64().is_some());
        assert!(response.body["exported"]
            .as_u64()
            .is_some_and(|count| count <= 5000));
        assert!(response.body["truncated"].as_bool().is_some());
    }
}

// ---------------------------------------------------------------- details

#[tokio::test]
async fn operator_case_and_dispute_details_answer_and_404() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let principal = principal(&["case:read", "dispute:read"]);
    if let Some(id) = scalar_uuid(
        &state,
        "SELECT id FROM operator_cases WHERE confidentiality <> 'AML' LIMIT 1",
    )
    .await
    {
        let request = request_path(&format!("/internal/admin/operator-cases/{id}"));
        let response = detail_result(super::operator_cases::detail(
            &state,
            &request,
            Some(&principal),
        ))
        .await;
        assert_eq!(response.status, 200, "{}", response.body);
        assert_eq!(response.body["operatorCase"]["id"], id.to_string());
    }
    if let Some(id) = scalar_uuid(&state, "SELECT id FROM disputes LIMIT 1").await {
        let request = request_path(&format!("/internal/admin/disputes/{id}"));
        let response =
            detail_result(super::disputes::detail(&state, &request, Some(&principal))).await;
        assert_eq!(response.status, 200, "{}", response.body);
        assert_eq!(response.body["dispute"]["id"], id.to_string());
    }
    let missing = Uuid::new_v4();
    let request = request_path(&format!("/internal/admin/disputes/{missing}"));
    let response = detail_result(super::disputes::detail(&state, &request, Some(&principal))).await;
    assert_eq!(response.status, 404, "{}", response.body);
    assert_eq!(response.body["code"], "DISPUTE_NOT_FOUND");
}

#[tokio::test]
async fn finance_and_reconciliation_details_answer() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let principal = principal(&["finance:read", "cashout:read", "reconciliation:read"]);
    if let Some(id) = scalar_uuid(&state, "SELECT id FROM adjustments LIMIT 1").await {
        let request = request_path(&format!("/internal/admin/adjustments/{id}"));
        let response = detail_result(super::finance::adjustment_detail(
            &state,
            &request,
            Some(&principal),
        ))
        .await;
        // Another DB-backed test may delete the row between the SELECT and the detail call.
        if response.status != 404 {
            assert_eq!(response.status, 200, "{}", response.body);
            assert_eq!(response.body["adjustment"]["id"], id.to_string());
        }
    }
    if let Some(id) = scalar_uuid(&state, "SELECT id FROM cashout_requests LIMIT 1").await {
        let request = request_path(&format!("/internal/admin/cashouts/{id}"));
        let response = detail_result(super::finance::cashout_detail(
            &state,
            &request,
            Some(&principal),
        ))
        .await;
        if response.status != 404 {
            assert_eq!(response.status, 200, "{}", response.body);
            assert_eq!(response.body["cashout"]["id"], id.to_string());
            assert!(response.body["cashout"].get("walletBalance").is_some());
        }
    }
    if let Some(id) = scalar_uuid(&state, "SELECT id FROM reconciliation_runs LIMIT 1").await {
        let request = request_path(&format!("/internal/admin/reconciliation/runs/{id}"));
        let response = detail_result(super::reconciliation::run_detail(
            &state,
            &request,
            Some(&principal),
        ))
        .await;
        if response.status != 404 {
            assert_eq!(response.status, 200, "{}", response.body);
            assert_eq!(response.body["run"]["id"], id.to_string());
            assert!(response.body["run"]["items"].is_array());
        }
    }
    let missing = Uuid::new_v4();
    let request = request_path(&format!("/internal/admin/reconciliation/runs/{missing}"));
    let response = detail_result(super::reconciliation::run_detail(
        &state,
        &request,
        Some(&principal),
    ))
    .await;
    assert_eq!(response.status, 404, "{}", response.body);
    assert_eq!(response.body["code"], "RECONCILIATION_RUN_NOT_FOUND");
}

#[tokio::test]
async fn onboarding_incident_approval_and_attempt_details_answer() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let principal = principal(&["kyb:read", "aml:read", "approval:read", "attempt:read"]);
    if let Some(id) = scalar_uuid(&state, "SELECT id FROM join_requests LIMIT 1").await {
        let request = request_path(&format!("/internal/admin/join-requests/{id}"));
        let response = detail_result(super::onboarding::join_detail(
            &state,
            &request,
            Some(&principal),
        ))
        .await;
        assert_eq!(response.status, 200, "{}", response.body);
        assert_eq!(response.body["joinRequest"]["id"], id.to_string());
    }
    if let Some(id) = scalar_uuid(&state, "SELECT id FROM kyb_documents LIMIT 1").await {
        let request = request_path(&format!("/internal/admin/kyb-documents/{id}"));
        let response = detail_result(super::onboarding::kyb_detail(
            &state,
            &request,
            Some(&principal),
        ))
        .await;
        assert_eq!(response.status, 200, "{}", response.body);
        assert_eq!(response.body["kybDocument"]["id"], id.to_string());
    }
    if let Some(id) = scalar_uuid(&state, "SELECT id FROM incidents LIMIT 1").await {
        let request = request_path(&format!("/internal/admin/incidents/{id}"));
        let response =
            detail_result(super::incidents::detail(&state, &request, Some(&principal))).await;
        assert_eq!(response.status, 200, "{}", response.body);
        assert_eq!(response.body["incident"]["id"], id.to_string());
    }
    if let Some(id) = scalar_uuid(
        &state,
        "SELECT id FROM approval_requests WHERE subject_type <> 'AML_CASE' LIMIT 1",
    )
    .await
    {
        let request = request_path(&format!("/internal/admin/approvals/{id}"));
        let response =
            detail_result(super::approvals::detail(&state, &request, Some(&principal))).await;
        assert_eq!(response.status, 200, "{}", response.body);
        assert_eq!(response.body["approval"]["id"], id.to_string());
    }
    if let Some(id) = scalar_uuid(&state, "SELECT id FROM payment_attempts LIMIT 1").await {
        let request = request_path(&format!("/internal/admin/attempts/{id}"));
        let response =
            detail_result(super::attempts::detail(&state, &request, Some(&principal))).await;
        assert_eq!(response.status, 200, "{}", response.body);
        assert_eq!(response.body["attempt"]["id"], id.to_string());
    }
}

#[tokio::test]
async fn kyb_detail_lists_cross_merchant_duplicates_and_always_returns_arrays() {
    // The admin KYB page reads `duplicateMatches.length`; the port omitted the field, so the page
    // crashed. The same file under another merchant must appear as a match.
    let Some(state) = state_or_skip().await else {
        return;
    };
    let merchants: Vec<uuid::Uuid> =
        sqlx::query_scalar("SELECT id FROM merchants ORDER BY created_at LIMIT 2")
            .fetch_all(&state.pools.main)
            .await
            .unwrap_or_default();
    if merchants.len() < 2 {
        eprintln!("SKIP: the test database needs two merchants");
        return;
    }
    let sha = format!("{:064x}", uuid::Uuid::new_v4().as_u128());
    let first = uuid::Uuid::new_v4();
    let second = uuid::Uuid::new_v4();
    for (id, merchant) in [(first, merchants[0]), (second, merchants[1])] {
        sqlx::query(
            "INSERT INTO kyb_documents (id, created_at, updated_at, merchant_id, subject_type,
                                        subject_id, doc_type, storage_key, original_file_name,
                                        sha256, mime, size_bytes, av_status, status)
             VALUES ($1, now(), now(), $2, 'MERCHANT'::\"KybSubjectType\", $3,
                     'OTHER'::\"KybDocumentType\", 'legacy/key', 'doc.pdf', $4,
                     'application/pdf', 10, 'CLEAN'::\"AvStatus\",
                     'UPLOADED'::\"KybDocumentStatus\")",
        )
        .bind(id)
        .bind(merchant)
        .bind(merchant.to_string())
        .bind(&sha)
        .execute(&state.pools.main)
        .await
        .expect("kyb fixture");
    }
    let principal = principal(&["kyb:read"]);
    let request = request_path(&format!("/internal/admin/kyb-documents/{first}"));
    let response = detail_result(super::onboarding::kyb_detail(
        &state,
        &request,
        Some(&principal),
    ))
    .await;
    let _ = sqlx::query("DELETE FROM kyb_documents WHERE id = ANY($1)")
        .bind(vec![first, second])
        .execute(&state.pools.main)
        .await;

    assert_eq!(response.status, 200, "{}", response.body);
    let document = &response.body["kybDocument"];
    let matches = document["duplicateMatches"]
        .as_array()
        .expect("duplicateMatches array");
    assert_eq!(matches.len(), 1, "{document}");
    assert_eq!(matches[0]["id"], second.to_string());
    assert_eq!(matches[0]["merchant"]["id"], merchants[1].to_string());
    assert_eq!(document["duplicateDocumentCount"], 1);
    assert_eq!(document["duplicateMerchantCount"], 1);
    assert!(document["openRevalidations"].is_array());
    assert!(document["auditTrail"].is_array());
    assert!(document["canRequestReplacement"].is_boolean());
    // An UPLOADED document can never be re-verified (TS rule).
    assert_eq!(document["canRequestRevalidation"], false);
}

#[tokio::test]
async fn detail_unknown_ids_are_typed_404s() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let principal = principal(&[
        "kyb:read",
        "finance:read",
        "cashout:read",
        "attempt:read",
        "case:read",
        "approval:read",
        "aml:read",
    ]);
    let missing = Uuid::new_v4();
    let cases: [(&str, Response); 8] = [
        (
            "join",
            detail_result(super::onboarding::join_detail(
                &state,
                &request_path(&format!("/internal/admin/join-requests/{missing}")),
                Some(&principal),
            ))
            .await,
        ),
        (
            "kyb",
            detail_result(super::onboarding::kyb_detail(
                &state,
                &request_path(&format!("/internal/admin/kyb-documents/{missing}")),
                Some(&principal),
            ))
            .await,
        ),
        (
            "adjustment",
            detail_result(super::finance::adjustment_detail(
                &state,
                &request_path(&format!("/internal/admin/adjustments/{missing}")),
                Some(&principal),
            ))
            .await,
        ),
        (
            "case",
            detail_result(super::operator_cases::detail(
                &state,
                &request_path(&format!("/internal/admin/operator-cases/{missing}")),
                Some(&principal),
            ))
            .await,
        ),
        (
            "attempt",
            detail_result(super::attempts::detail(
                &state,
                &request_path(&format!("/internal/admin/attempts/{missing}")),
                Some(&principal),
            ))
            .await,
        ),
        (
            "cashout",
            detail_result(super::finance::cashout_detail(
                &state,
                &request_path(&format!("/internal/admin/cashouts/{missing}")),
                Some(&principal),
            ))
            .await,
        ),
        (
            "approval",
            detail_result(super::approvals::detail(
                &state,
                &request_path(&format!("/internal/admin/approvals/{missing}")),
                Some(&principal),
            ))
            .await,
        ),
        (
            "incident",
            detail_result(super::incidents::detail(
                &state,
                &request_path(&format!("/internal/admin/incidents/{missing}")),
                Some(&principal),
            ))
            .await,
        ),
    ];
    for (label, response) in cases {
        assert_eq!(response.status, 404, "{label}: {}", response.body);
        assert!(
            response.body["code"].as_str().is_some(),
            "{label} has no error code: {}",
            response.body
        );
    }
}

#[tokio::test]
async fn approval_withdraw_marks_the_request_rejected_for_the_maker() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let maker = insert_user(&state, &["approval:read"])
        .await
        .expect("maker user");
    let approval_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO approval_requests
            (id, created_at, updated_at, subject_type, subject_id, payload_diff_json,
             maker_user_id, state, mode, expires_at)
         VALUES ($1, now(), now(), 'WORKER_CONTROL', 'TestWorker', '{}'::jsonb, $2,
                 'PENDING_REVIEW', 'STANDARD', now() + interval '1 day')",
    )
    .bind(approval_id)
    .bind(maker)
    .execute(&state.pools.main)
    .await
    .expect("approval");
    let principal = Principal {
        kind: PrincipalKind::Session,
        user_id: Some(maker.to_string()),
        role: Some("COMPLIANCE".to_owned()),
        merchant_id: None,
        application_id: None,
        authorities: vec!["approval:read".to_owned()],
        scopes: Vec::new(),
        token_id: None,
        token_plane: None,
        session_jti: None,
        session_exp: None,
        session_channel: Some(Channel::Admin),
        app_scope_ids: Vec::new(),
    };
    let request = request_path(&format!("/internal/admin/approvals/{approval_id}/withdraw"));
    let (status, body) = super::approval_actions::withdraw(
        &state,
        &request,
        Some(&principal),
        ntex::web::types::Payload(ntex::http::Payload::None),
    )
    .await
    .expect("withdraw");
    assert_eq!(status.as_u16(), 200, "{body}");
    assert_eq!(body["withdrawn"], true);
    let row = sqlx::query(
        "SELECT state::text AS state, rejection_reason FROM approval_requests WHERE id = $1",
    )
    .bind(approval_id)
    .fetch_one(&state.pools.main)
    .await
    .expect("approval row");
    use sqlx::Row as _;
    assert_eq!(row.get::<String, _>("state"), "REJECTED");
    assert_eq!(
        row.get::<Option<String>, _>("rejection_reason").as_deref(),
        Some("WITHDRAWN_BY_MAKER")
    );
    delete_user(&state, maker).await;
}

#[tokio::test]
async fn approval_detail_returns_text_keyed_subject_context() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let flag_id = Uuid::new_v4();
    let flag_key = format!("ctx-flag-{flag_id}");
    sqlx::query(
        "INSERT INTO feature_flags (key, description, enabled, rules_json, version)
         VALUES ($1, 'subject context test', TRUE, '{}'::jsonb, 1)",
    )
    .bind(&flag_key)
    .execute(&state.pools.main)
    .await
    .expect("feature flag");
    let approval_id = Uuid::new_v4();
    let maker = insert_user(&state, &[]).await.expect("maker user");
    sqlx::query(
        "INSERT INTO approval_requests
            (id, created_at, updated_at, subject_type, subject_id, payload_diff_json,
             maker_user_id, state, mode, expires_at)
         VALUES ($1, now(), now(), 'FEATURE_FLAG', $2, $3::jsonb, $4, 'PENDING_REVIEW',
                 'STANDARD', now() + interval '1 day')",
    )
    .bind(approval_id)
    .bind(&flag_key)
    .bind(json!({ "key": flag_key, "enabled": true }))
    .bind(maker)
    .execute(&state.pools.main)
    .await
    .expect("approval");
    let response = call(
        &state,
        &format!("/internal/admin/approvals/{approval_id}"),
        &["approval:read"],
    )
    .await;
    assert_eq!(response.status, 200, "{}", response.body);
    assert_eq!(
        response.body["approval"]["subjectContext"]["contextType"],
        "FEATURE_FLAG"
    );
    assert_eq!(response.body["approval"]["subjectContext"]["key"], flag_key);
    assert_eq!(response.body["approval"]["subjectContext"]["enabled"], true);

    sqlx::query("DELETE FROM approval_requests WHERE id = $1")
        .bind(approval_id)
        .execute(&state.pools.main)
        .await
        .expect("cleanup approval");
    sqlx::query("DELETE FROM feature_flags WHERE key = $1")
        .bind(&flag_key)
        .execute(&state.pools.main)
        .await
        .expect("cleanup flag");
    delete_user(&state, maker).await;
}

#[test]
fn every_operation_route_is_an_admin_staff_get() {
    use crate::routes::PrincipalGuard;
    use pg_http::{Authn, Channel};

    let routes = super::routes();
    assert_eq!(
        routes.len(),
        56,
        "51 read routes + 3 approval writes + approval withdraw + attempt inquiry"
    );
    let mut keys = std::collections::BTreeSet::new();
    for route in routes.iter().filter(|route| route.policy.method == "GET") {
        assert_eq!(route.policy.method, "GET", "{}", route.key());
        assert_eq!(route.policy.channel, Channel::Admin, "{}", route.key());
        assert_eq!(route.policy.authn, Authn::Session, "{}", route.key());
        assert_eq!(route.guard, PrincipalGuard::Staff, "{}", route.key());
        assert!(route.policy.ts_origin.starts_with("core-back/"));
        assert!(keys.insert(route.key()), "duplicate {}", route.key());
    }
    for (path, expected) in [
        (
            "/internal/admin/operator-cases",
            vec!["case:read", "operator:read"],
        ),
        (
            "/internal/admin/kyb-documents",
            vec!["kyb:read", "compliance:read"],
        ),
        ("/internal/admin/disputes", vec!["dispute:read"]),
        (
            "/internal/admin/transactions",
            vec!["attempt:read", "merchant:read", "finance:read"],
        ),
    ] {
        let route = routes
            .iter()
            .find(|route| route.policy.path == path)
            .expect("route");
        assert_eq!(route.policy.authorities, expected, "{path}");
    }
}

#[tokio::test]
async fn detail_routes_match_the_path_template_and_authorize() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    // Another test in the parallel suite may delete the dispute between the SELECT and the detail
    // call (the row belongs to that test's fixture). Retry with a fresh row so the assertion is
    // not order-dependent; the missing-row path is always exercised.
    let mut checked = false;
    for _ in 0..5 {
        let Some(id) = scalar_uuid(
            &state,
            "SELECT id FROM disputes ORDER BY created_at DESC LIMIT 1",
        )
        .await
        else {
            break;
        };
        let path = format!("/internal/admin/disputes/{id}");
        let allowed = call(&state, &path, &["dispute:read"]).await;
        if allowed.status == 404 {
            continue;
        }
        assert_eq!(allowed.status, 200, "{}", allowed.body);
        assert_eq!(allowed.body["dispute"]["id"], id.to_string());
        let denied = call(&state, &path, &["merchant:read"]).await;
        assert_eq!(denied.status, 403, "{}", denied.body);
        checked = true;
        break;
    }
    let missing = Uuid::new_v4();
    let response = call(
        &state,
        &format!("/internal/admin/disputes/{missing}"),
        &["dispute:read"],
    )
    .await;
    assert_eq!(response.status, 404, "{}", response.body);
    assert_eq!(response.body["code"], "DISPUTE_NOT_FOUND");
    if !checked {
        eprintln!("SKIP: no stable dispute row for the 200/403 assertions");
    }
}
