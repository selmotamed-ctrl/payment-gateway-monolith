//! DB-backed WP-03 tests for `core-rs admin seed-uat`.
//!
//! These three strict tests run against the migrated scratch `uat_test` database provided by
//! `design/16-uat-redesign/build/gates/test-env.sh`. When PostgreSQL is unreachable:
//! - `REQUIRE_DB_TESTS=1` panics with the exact required message;
//! - only when `REQUIRE_DB_TESTS` is unset does a test print `SKIP:` and return.

use std::panic::AssertUnwindSafe;
use std::time::Duration;

use core_rs::cli::admin::{
    run_seed_uat_with_passwords, SeedUatOutcome, UAT_CASE_B_CASE_ID, UAT_DATA_LAB_AUTHORITIES,
    UAT_DATA_LAB_EMAIL, UAT_OPERATOR_EMAIL, UAT_VERIFIER_AUTHORITIES, UAT_VERIFIER_EMAIL,
};
use core_rs::config::CoreConfig;
use futures_util::FutureExt;
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, PgPool, Row};
use tokio::sync::Mutex;
use uuid::Uuid;

const DEFAULT_TEST_DATABASE_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";
const MASTER_KEY: &str = "seed-uat-db-test-master-key-0123456789";
const CASE_B_OWNER_EMAIL: &str = "uat.caseb.owner@uat.local";
const CASE_B_JOIN_MERCHANT_ID: &str = "10be6c18-d37b-747e-8889-0000000000e3";
const CASE_B_CANONICAL_MERCHANT_ID: &str = "10be6c18-d37b-747e-8889-0000000000e2";
const PASSWORDS: [&str; 4] = [
    "Dl-Test-Password-123",
    "Op-Test-Password-123",
    "Vr-Test-Password-123",
    "Cb-Test-Password-123",
];

static SERIAL: Mutex<()> = Mutex::const_new(());

fn database_url() -> String {
    std::env::var("PG_TEST_DATABASE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("DATABASE_URL")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| DEFAULT_TEST_DATABASE_URL.to_owned())
}

/// Strict test pool: require `REQUIRE_DB_TESTS=1` on unreachable DBs; skip only when unset.
async fn test_pool() -> Option<PgPool> {
    let url = database_url();
    let budget = Duration::from_secs(3);
    let connect = PgPoolOptions::new().max_connections(4).connect(&url);
    let pool = match tokio::time::timeout(budget, connect).await {
        Ok(Ok(pool)) => pool,
        Ok(Err(error)) => return unreachable(&url, &error.to_string()),
        Err(_) => return unreachable(&url, "connect timed out after 3 s"),
    };
    match tokio::time::timeout(
        budget,
        sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&pool),
    )
    .await
    {
        Ok(Ok(_)) => Some(pool),
        Ok(Err(error)) => {
            pool.close().await;
            unreachable(&url, &error.to_string())
        }
        Err(_) => {
            pool.close().await;
            unreachable(&url, "SELECT 1 timed out after 3 s")
        }
    }
}

fn unreachable(url: &str, error: &str) -> Option<PgPool> {
    if std::env::var("REQUIRE_DB_TESTS").is_err() {
        eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
        None
    } else {
        panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}: {error}")
    }
}

fn test_config() -> CoreConfig {
    CoreConfig::for_tests(&database_url(), MASTER_KEY)
}

fn sorted_json_array(raw: &str, field: &str) -> Vec<String> {
    let value: Value = serde_json::from_str(raw).unwrap_or_else(|error| {
        panic!("{field} is not valid JSON ({error}): {raw}");
    });
    let items = value
        .as_array()
        .unwrap_or_else(|| panic!("{field} must be a JSON array: {raw}"));
    let mut keys: Vec<String> = items
        .iter()
        .map(|item| {
            item.as_str()
                .unwrap_or_else(|| panic!("{field} contains a non-string authority"))
                .to_owned()
        })
        .collect();
    keys.sort();
    keys
}

#[derive(Debug)]
struct UserSnapshot {
    id: Uuid,
    role: String,
    merchant_id: Option<Uuid>,
    status: String,
    mfa_required: bool,
    is_maker: bool,
    is_checker: bool,
    authorities: Vec<String>,
    direct: Vec<String>,
    denied: Vec<String>,
    password_hash: Option<String>,
    mfa_secret_null: bool,
}

async fn fetch_user(pool: &PgPool, email: &str) -> Result<Option<UserSnapshot>, String> {
    let row = sqlx::query(
        "SELECT id, role::text AS role, merchant_id, status::text AS status, mfa_required,
                is_maker, is_checker, authorities_map::text AS authorities_map,
                direct_authorities::text AS direct_authorities,
                denied_authorities::text AS denied_authorities, password_hash,
                (mfa_secret_ciphertext IS NULL) AS mfa_secret_null
           FROM users WHERE email = $1",
    )
    .bind(email)
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("fetch user {email}: {error}"))?;
    let Some(row) = row else { return Ok(None) };
    let authorities_raw: String = row
        .try_get("authorities_map")
        .map_err(|error| format!("authorities_map: {error}"))?;
    let direct_raw: String = row
        .try_get("direct_authorities")
        .map_err(|error| format!("direct_authorities: {error}"))?;
    let denied_raw: String = row
        .try_get("denied_authorities")
        .map_err(|error| format!("denied_authorities: {error}"))?;
    Ok(Some(UserSnapshot {
        id: row.try_get("id").map_err(|error| error.to_string())?,
        role: row.try_get("role").map_err(|error| error.to_string())?,
        merchant_id: row
            .try_get("merchant_id")
            .map_err(|error| error.to_string())?,
        status: row.try_get("status").map_err(|error| error.to_string())?,
        mfa_required: row
            .try_get("mfa_required")
            .map_err(|error| error.to_string())?,
        is_maker: row.try_get("is_maker").map_err(|error| error.to_string())?,
        is_checker: row
            .try_get("is_checker")
            .map_err(|error| error.to_string())?,
        authorities: sorted_json_array(&authorities_raw, "authorities_map"),
        direct: sorted_json_array(&direct_raw, "direct_authorities"),
        denied: sorted_json_array(&denied_raw, "denied_authorities"),
        password_hash: row
            .try_get("password_hash")
            .map_err(|error| error.to_string())?,
        mfa_secret_null: row
            .try_get("mfa_secret_null")
            .map_err(|error| error.to_string())?,
    }))
}

fn assert_bcrypt_cost_12(password: &str, hash: Option<&str>) {
    let hash = hash.expect("password hash must be set");
    assert!(
        hash.starts_with("$2") && hash.split('$').nth(2) == Some("12"),
        "expected bcrypt cost 12 hash, got {hash}"
    );
    assert_ne!(hash, password);
    assert!(
        bcrypt::verify(password, hash).expect("bcrypt verify"),
        "password hash must verify the fixture password"
    );
}

fn sorted_owned(items: &[&str]) -> Vec<String> {
    let mut values: Vec<String> = items.iter().map(|item| (*item).to_owned()).collect();
    values.sort();
    values
}

#[allow(clippy::too_many_arguments)]
async fn assert_staff_user(
    pool: &PgPool,
    email: &str,
    expected_authorities: &[&str],
    expected_direct: &[&str],
    expected_denied: &[&str],
    is_maker: bool,
    is_checker: bool,
    password: &str,
) -> Uuid {
    let user = fetch_user(pool, email)
        .await
        .expect("query user")
        .unwrap_or_else(|| panic!("{email} was not created"));
    assert_eq!(user.role, "OPERATOR", "{email}");
    assert_eq!(user.merchant_id, None, "{email}");
    assert_eq!(user.status, "ACTIVE", "{email}");
    assert!(!user.mfa_required, "{email}");
    assert!(user.mfa_secret_null, "{email}");
    assert_eq!(user.is_maker, is_maker, "{email}");
    assert_eq!(user.is_checker, is_checker, "{email}");
    assert_eq!(
        user.authorities,
        sorted_owned(expected_authorities),
        "{email} effective authorities_map"
    );
    assert_eq!(
        user.direct,
        sorted_owned(expected_direct),
        "{email} direct_authorities"
    );
    assert_eq!(
        user.denied,
        sorted_owned(expected_denied),
        "{email} denied_authorities"
    );
    assert_bcrypt_cost_12(password, user.password_hash.as_deref());

    let total_roles: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_access_roles WHERE user_id = $1")
            .bind(user.id)
            .fetch_one(pool)
            .await
            .expect("count user_access_roles");
    assert_eq!(total_roles, 1, "{email} must have one access-role row");
    let operator_roles: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_access_roles uar
           JOIN access_roles ar ON ar.id = uar.role_id
          WHERE uar.user_id = $1 AND ar.is_system AND ar.slug = 'operator'",
    )
    .bind(user.id)
    .fetch_one(pool)
    .await
    .expect("count operator role rows");
    assert_eq!(
        operator_roles, 1,
        "{email} must carry the system operator role"
    );
    user.id
}

async fn assert_case_b_owner(pool: &PgPool, expected_merchant_id: Uuid, password: &str) -> Uuid {
    let user = fetch_user(pool, CASE_B_OWNER_EMAIL)
        .await
        .expect("query owner")
        .expect("Case B owner must exist");
    assert_eq!(user.role, "MERCHANT_ADMIN");
    assert_eq!(user.merchant_id, Some(expected_merchant_id));
    assert_eq!(user.status, "ACTIVE");
    assert!(!user.mfa_required);
    assert!(user.mfa_secret_null);
    assert!(!user.is_maker);
    assert!(!user.is_checker);
    assert_eq!(
        user.authorities,
        sorted_owned(&[
            "*",
            "link:write",
            "merchant:read",
            "merchant:write",
            "payment:read"
        ])
    );
    assert!(user.direct.is_empty(), "merchant direct_authorities");
    assert!(user.denied.is_empty(), "merchant denied_authorities");
    assert_bcrypt_cost_12(password, user.password_hash.as_deref());
    let access_roles: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_access_roles WHERE user_id = $1")
            .bind(user.id)
            .fetch_one(pool)
            .await
            .expect("count merchant user_access_roles");
    assert_eq!(
        access_roles, 0,
        "merchant fixture account must not get a user_access_roles row"
    );
    user.id
}

async fn delete_user_by_email(pool: &PgPool, email: &str) -> Result<(), String> {
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(email)
        .fetch_all(pool)
        .await
        .map_err(|error| format!("select {email}: {error}"))?;
    for id in ids {
        sqlx::query("DELETE FROM user_access_roles WHERE user_id = $1")
            .bind(id)
            .execute(pool)
            .await
            .map_err(|error| format!("delete user_access_roles for {email}: {error}"))?;
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await
            .map_err(|error| format!("delete user {email}: {error}"))?;
    }
    Ok(())
}

async fn cleanup_seed_users(pool: &PgPool) -> Result<(), String> {
    let mut first_error = None;
    for email in [
        UAT_OPERATOR_EMAIL,
        UAT_DATA_LAB_EMAIL,
        UAT_VERIFIER_EMAIL,
        CASE_B_OWNER_EMAIL,
    ] {
        if let Err(error) = delete_user_by_email(pool, email).await {
            if first_error.is_none() {
                first_error = Some(error);
            }
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

async fn delete_by_id(pool: &PgPool, table: &str, id: Uuid) -> Result<(), String> {
    sqlx::query(AssertSqlSafe(format!(
        "DELETE FROM \"{table}\" WHERE id = $1"
    )))
    .bind(id)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|error| format!("delete {table} {id}: {error}"))
}

struct CaseFixture {
    fixture_user_id: Uuid,
    fixture_email: String,
    gl_account_id: Uuid,
    wallet_id: Uuid,
    application_id: Uuid,
    gateway_id: Uuid,
    gateway_code: String,
    gateway_version_id: Uuid,
    content_hash: String,
    rail_id: Uuid,
    rail_code: String,
    route_id: Uuid,
    credential_set_id: Uuid,
    commission_profile_id: Uuid,
    link_id: Uuid,
    link_key: String,
    group_id: Uuid,
    fingerprint: String,
    attempt_id: Uuid,
    reference: String,
}

fn fresh_case_fixture() -> CaseFixture {
    let random = || Uuid::new_v4();
    let hex64 = || format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    CaseFixture {
        fixture_user_id: random(),
        fixture_email: format!("seed-uat-fixture-{}@uat.test", random().simple()),
        gl_account_id: random(),
        wallet_id: random(),
        application_id: random(),
        gateway_id: random(),
        gateway_code: format!("caseb-gw-{}", random().simple()),
        gateway_version_id: random(),
        content_hash: hex64(),
        rail_id: random(),
        rail_code: format!("caseb-rail-{}", random().simple()),
        route_id: random(),
        credential_set_id: random(),
        commission_profile_id: random(),
        link_id: random(),
        link_key: format!("caseb-link-{}", random().simple()),
        group_id: random(),
        fingerprint: hex64(),
        attempt_id: random(),
        reference: format!("PA-CASEB-{}", random().simple()),
    }
}

async fn insert_case_fixture(pool: &PgPool, f: &CaseFixture) -> Result<(), String> {
    let mut tx = pool.begin().await.map_err(|error| error.to_string())?;
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, status)
           VALUES ($1, now(), $2, 'GATEWAY_ADMIN'::\"UserRole\", '{}'::jsonb, 'ACTIVE'::\"UserStatus\")",
    )
    .bind(f.fixture_user_id)
    .bind(&f.fixture_email)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture user: {error}"))?;
    sqlx::query(
        "INSERT INTO merchants (id, updated_at, legal_name, trade_name, status, onboarding_channel, country, risk_tier)
           VALUES ('10be6c18-d37b-747e-8889-0000000000e3', now(), 'Case B Join Legal', 'Case B Join', 'ACTIVE'::\"MerchantStatus\", 'SELF_SERVICE', 'LY', 'STANDARD'::\"RiskTier\")",
    )
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture merchant: {error}"))?;
    sqlx::query(
        "INSERT INTO gl_accounts (id, updated_at, account_type, owner_id, currency, shard_count)
           VALUES ($1, now(), 'MERCHANT_WALLET'::\"GlAccountType\", '10be6c18-d37b-747e-8889-0000000000e3', 'LYD', 1)",
    )
    .bind(f.gl_account_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture gl_account: {error}"))?;
    sqlx::query(
        "INSERT INTO wallets (id, updated_at, merchant_id, gl_account_id, currency, status)
           VALUES ($1, now(), '10be6c18-d37b-747e-8889-0000000000e3', $2, 'LYD', 'ACTIVE'::\"WalletStatus\")",
    )
    .bind(f.wallet_id)
    .bind(f.gl_account_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture wallet: {error}"))?;
    sqlx::query(
        "INSERT INTO applications (id, updated_at, merchant_id, name, assigned_wallet_id, status)
           VALUES ($1, now(), '10be6c18-d37b-747e-8889-0000000000e3', 'Case B Join App', $2, 'ACTIVE'::\"ApplicationStatus\")",
    )
    .bind(f.application_id)
    .bind(f.wallet_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture application: {error}"))?;
    sqlx::query(
        "INSERT INTO gateways (id, updated_at, code, name, operator, aliases, kind, status, verification_state, risk_class)
           VALUES ($1, now(), $2, 'Case B Join Gateway', 'Test', '{}'::jsonb, 'DIRECT'::\"GatewayKind\", 'DRAFT'::\"GatewayStatus\", 'UNVERIFIED'::\"GatewayVerificationState\", 'NORMAL'::\"GatewayRiskClass\")",
    )
    .bind(f.gateway_id)
    .bind(&f.gateway_code)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture gateway: {error}"))?;
    sqlx::query(
        "INSERT INTO gateway_versions (id, updated_at, gateway_id, version_number, snapshot_ciphertext, content_hash, state, created_by)
           VALUES ($1, now(), $2, 1, 'snapshot', $3, 'DRAFT'::\"GatewayVersionState\", $4)",
    )
    .bind(f.gateway_version_id)
    .bind(f.gateway_id)
    .bind(&f.content_hash)
    .bind(f.fixture_user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture gateway_version: {error}"))?;
    sqlx::query(
        "INSERT INTO rails (id, updated_at, code, name_ar, name_en, collection_mode, currency, capabilities)
           VALUES ($1, now(), $2, 'اختبار', 'Case B Join Rail', 'OTP_PULL'::\"CollectionMode\", 'LYD', '{}'::jsonb)",
    )
    .bind(f.rail_id)
    .bind(&f.rail_code)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture rail: {error}"))?;
    sqlx::query(
        "INSERT INTO rail_routes (id, updated_at, rail_id, gateway_id, credential_policy, priority, routing_strategy, weight, cost_model, mismatch_policy, min_amount, status, health_state, health_computed_state, scope)
           VALUES ($1, now(), $2, $3, 'PLATFORM'::\"CredentialPolicy\", 0, 'EFFECTIVE_COST'::\"RoutingStrategy\", 100, '{}'::jsonb, '{}'::jsonb, 0, 'ACTIVE'::\"RouteStatus\", 'HEALTHY'::\"HealthState\", 'HEALTHY'::\"HealthState\", '{}'::jsonb)",
    )
    .bind(f.route_id)
    .bind(f.rail_id)
    .bind(f.gateway_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture rail_route: {error}"))?;
    sqlx::query(
        "INSERT INTO credential_sets (id, updated_at, gateway_id, env, owner_type, settlement_target, entries_ciphertext, status)
           VALUES ($1, now(), $2, 'LIVE'::\"GatewayEnvironmentType\", 'PLATFORM'::\"CredentialOwnerType\", 'PLATFORM_CLEARING'::\"SettlementTarget\", '{}'::jsonb, 'VERIFIED'::\"CredentialStatus\")",
    )
    .bind(f.credential_set_id)
    .bind(f.gateway_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture credential_set: {error}"))?;
    sqlx::query(
        "INSERT INTO commission_profiles (id, updated_at, rail_code, calc_type, flat_fee, percentage_rate, min_fee, fee_bearer_default, rounding_mode, effective_from)
           VALUES ($1, now(), $2, 'FLAT'::\"CommissionCalcType\", 0, 0, 0, 'MERCHANT_ABSORBS'::\"FeeBearer\", 'HALF_UP', now())",
    )
    .bind(f.commission_profile_id)
    .bind(&f.rail_code)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture commission_profile: {error}"))?;
    sqlx::query(
        "INSERT INTO payment_links (id, updated_at, key, application_id, wallet_id, amount, currency, fee_bearer, env, state)
           VALUES ($1, now(), $2, $3, $4, 125.0000, 'LYD', 'MERCHANT_ABSORBS'::\"FeeBearer\", 'LIVE'::\"GatewayEnvironmentType\", 'PENDING'::\"PaymentLinkState\")",
    )
    .bind(f.link_id)
    .bind(&f.link_key)
    .bind(f.application_id)
    .bind(f.wallet_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture payment_link: {error}"))?;
    sqlx::query(
        "INSERT INTO attempt_groups (id, updated_at, link_id, customer_fingerprint)
           VALUES ($1, now(), $2, $3)",
    )
    .bind(f.group_id)
    .bind(f.link_id)
    .bind(&f.fingerprint)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture attempt_group: {error}"))?;
    sqlx::query(
        "INSERT INTO payment_attempts (id, updated_at, reference, link_id, attempt_group_id, application_id, merchant_id, rail_id, route_id, credential_set_id, gateway_version_id, commission_profile_id, env, mode, status, requested_amount, total_charged_amount, fee_bearer, settlement_target, currency, customer_fields_masked, context_ciphertext, expires_at, grace_expires_at)
           VALUES ($1, now(), $2, $3, $4, $5, '10be6c18-d37b-747e-8889-0000000000e3', $6, $7, $8, $9, $10, 'LIVE'::\"GatewayEnvironmentType\", 'OTP_PULL', 'AWAITING_CUSTOMER'::\"AttemptStatus\", 125.0000, 125.0000, 'MERCHANT_ABSORBS'::\"FeeBearer\", 'PLATFORM_CLEARING'::\"SettlementTarget\", 'LYD', '{}'::jsonb, '', now() + interval '30 minutes', now() + interval '2 hours')",
    )
    .bind(f.attempt_id)
    .bind(&f.reference)
    .bind(f.link_id)
    .bind(f.group_id)
    .bind(f.application_id)
    .bind(f.rail_id)
    .bind(f.route_id)
    .bind(f.credential_set_id)
    .bind(f.gateway_version_id)
    .bind(f.commission_profile_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture payment_attempt: {error}"))?;
    sqlx::query(
        "INSERT INTO aml_cases (id, updated_at, subject_type, subject_id, trigger_reason, severity, severity_inputs_json, status, confidential)
           VALUES ('10be6c18-d37b-747e-8889-000000021565', now(), 'PAYMENT_ATTEMPT'::\"AmlSubjectType\", $1::text, 'AML_RULE:AML-SINGLE-LARGE-SYNTHV1', 'HIGH'::\"AmlSeverity\", '{}'::jsonb, 'IN_REVIEW'::\"AmlCaseStatus\", true)",
    )
    .bind(f.attempt_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| format!("fixture aml_case: {error}"))?;
    tx.commit().await.map_err(|error| error.to_string())
}

async fn cleanup_case_fixture(pool: &PgPool, f: &CaseFixture) -> Result<(), String> {
    let mut errors: Vec<String> = Vec::new();
    macro_rules! del {
        ($table:expr, $id:expr) => {
            if let Err(error) = delete_by_id(pool, $table, $id).await {
                errors.push(error);
            }
        };
    }
    let case_id = Uuid::parse_str(UAT_CASE_B_CASE_ID).expect("case id");
    let merchant_id = Uuid::parse_str(CASE_B_JOIN_MERCHANT_ID).expect("merchant id");
    // Exact reverse dependency order from WP-03.
    del!("aml_cases", case_id);
    del!("payment_attempts", f.attempt_id);
    del!("attempt_groups", f.group_id);
    del!("payment_links", f.link_id);
    del!("commission_profiles", f.commission_profile_id);
    del!("credential_sets", f.credential_set_id);
    del!("rail_routes", f.route_id);
    del!("rails", f.rail_id);
    del!("gateway_versions", f.gateway_version_id);
    del!("gateways", f.gateway_id);
    del!("applications", f.application_id);
    del!("wallets", f.wallet_id);
    for table in [
        "gl_shard_checkpoints",
        "gl_shard_repairs",
        "gl_account_shards",
    ] {
        if let Err(error) = sqlx::query(AssertSqlSafe(format!(
            "DELETE FROM \"{table}\" WHERE gl_account_id = $1"
        )))
        .bind(f.gl_account_id)
        .execute(pool)
        .await
        {
            errors.push(format!("delete {table} for {}: {error}", f.gl_account_id));
        }
    }
    del!("gl_accounts", f.gl_account_id);
    del!("merchants", merchant_id);
    del!("users", f.fixture_user_id);
    if let Err(error) = cleanup_seed_users(pool).await {
        errors.push(error);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

#[tokio::test]
async fn seed_uat_on_empty_db_creates_three_staff_accounts_and_reports_case_b_not_found() {
    let _serial = SERIAL.lock().await;
    let Some(pool) = test_pool().await else {
        return;
    };
    let config = test_config();
    let result = AssertUnwindSafe(async {
        let outcome: SeedUatOutcome = run_seed_uat_with_passwords(&pool, &config, &PASSWORDS)
            .await
            .expect("seed-uat on empty DB");
        assert!(
            outcome.case_b_merchant_not_found,
            "case_b_merchant_not_found must be true when the canonical merchant is absent"
        );
        assert_eq!(
            outcome.processed_emails,
            vec![UAT_OPERATOR_EMAIL, UAT_DATA_LAB_EMAIL, UAT_VERIFIER_EMAIL]
        );
        assert_eq!(outcome.processed_emails.len(), 3);
        assert!(
            fetch_user(&pool, CASE_B_OWNER_EMAIL)
                .await
                .expect("query owner")
                .is_none(),
            "uat.caseb.owner@uat.local must not exist on an empty DB"
        );

        assert_staff_user(
            &pool,
            UAT_OPERATOR_EMAIL,
            &[
                "attempt:inquire",
                "attempt:read",
                "case:read",
                "case:write",
                "kyb:read",
                "kyb:write",
                "merchant:read",
                "report_engine:run",
            ],
            &[],
            &[],
            true,
            false,
            PASSWORDS[1],
        )
        .await;
        assert_staff_user(
            &pool,
            UAT_DATA_LAB_EMAIL,
            &[
                "attempt:read",
                "case:read",
                "merchant:read",
                "report_engine:run",
                "sandbox:global_reset",
                "sandbox:read",
                "sandbox:secrets",
                "sandbox:write",
            ],
            &[
                "sandbox:global_reset",
                "sandbox:read",
                "sandbox:secrets",
                "sandbox:write",
            ],
            &["attempt:inquire", "case:write", "kyb:read", "kyb:write"],
            true,
            false,
            PASSWORDS[0],
        )
        .await;
        assert_staff_user(
            &pool,
            UAT_VERIFIER_EMAIL,
            &[
                "aml:read",
                "approval:read",
                "attempt:read",
                "case:read",
                "cashout:read",
                "compliance:read",
                "finance:read",
                "gateway:read",
                "kyb:read",
                "merchant:read",
                "sandbox:read",
                "security:read",
                "settings:read",
                "system:storage:read",
            ],
            &[
                "aml:read",
                "approval:read",
                "cashout:read",
                "compliance:read",
                "finance:read",
                "gateway:read",
                "sandbox:read",
                "security:read",
                "settings:read",
                "system:storage:read",
            ],
            &[
                "attempt:inquire",
                "case:write",
                "kyb:write",
                "report_engine:run",
            ],
            false,
            false,
            PASSWORDS[2],
        )
        .await;
        assert_eq!(UAT_DATA_LAB_AUTHORITIES.len(), 8);
        assert_eq!(UAT_VERIFIER_AUTHORITIES.len(), 14);
    })
    .catch_unwind()
    .await;
    let cleanup = cleanup_seed_users(&pool).await;
    pool.close().await;
    if let Err(payload) = result {
        let _ = cleanup;
        std::panic::resume_unwind(payload);
    }
    cleanup.expect("cleanup seed users");
}

#[tokio::test]
async fn seed_uat_binds_case_b_owner_to_canonical_merchant_when_no_case_row() {
    let _serial = SERIAL.lock().await;
    let Some(pool) = test_pool().await else {
        return;
    };
    let config = test_config();
    let merchant_id = Uuid::parse_str(CASE_B_CANONICAL_MERCHANT_ID).expect("canonical uuid");
    let result = AssertUnwindSafe(async {
        sqlx::query(
            "INSERT INTO merchants (id, updated_at, legal_name, trade_name, status, onboarding_channel, country, risk_tier)
             VALUES ('10be6c18-d37b-747e-8889-0000000000e2', now(), 'Case B Legal', 'زينب الغرياني للمواد الغذائية - مصراتة', 'ACTIVE'::\"MerchantStatus\", 'SELF_SERVICE', 'LY', 'STANDARD'::\"RiskTier\")",
        )
        .execute(&pool)
        .await
        .expect("insert canonical merchant fixture");
        let outcome = run_seed_uat_with_passwords(&pool, &config, &PASSWORDS)
            .await
            .expect("seed-uat with canonical merchant");
        assert!(
            !outcome.case_b_merchant_not_found,
            "case_b_merchant_not_found must be false when canonical merchant exists"
        );
        assert_eq!(outcome.processed_emails.len(), 4);
        let owner_id = assert_case_b_owner(&pool, merchant_id, PASSWORDS[3]).await;

        // Idempotent re-run: same single owner row and same role/authority shape.
        let outcome2 = run_seed_uat_with_passwords(&pool, &config, &PASSWORDS)
            .await
            .expect("seed-uat idempotent re-run");
        assert!(!outcome2.case_b_merchant_not_found);
        let owner_id2 = assert_case_b_owner(&pool, merchant_id, PASSWORDS[3]).await;
        assert_eq!(owner_id, owner_id2, "idempotent seed-uat must reuse the user id");
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE email = $1")
            .bind(CASE_B_OWNER_EMAIL)
            .fetch_one(&pool)
            .await
            .expect("count owner rows");
        assert_eq!(count, 1, "idempotent seed-uat must not duplicate the owner row");
    })
    .catch_unwind()
    .await;
    let cleanup = async {
        let mut errors = Vec::new();
        if let Err(error) = cleanup_seed_users(&pool).await {
            errors.push(error);
        }
        if let Err(error) = delete_by_id(&pool, "merchants", merchant_id).await {
            errors.push(error);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
    .await;
    pool.close().await;
    if let Err(payload) = result {
        let _ = cleanup;
        std::panic::resume_unwind(payload);
    }
    cleanup.expect("cleanup canonical fixture");
}

#[tokio::test]
async fn seed_uat_resolves_case_b_owner_from_the_aml_case_attempt_join() {
    let _serial = SERIAL.lock().await;
    let Some(pool) = test_pool().await else {
        return;
    };
    let config = test_config();
    let fixture = fresh_case_fixture();
    let join_merchant_id = Uuid::parse_str(CASE_B_JOIN_MERCHANT_ID).expect("join uuid");
    let result = AssertUnwindSafe(async {
        insert_case_fixture(&pool, &fixture)
            .await
            .expect("insert complete Case B-join fixture graph");
        let outcome = run_seed_uat_with_passwords(&pool, &config, &PASSWORDS)
            .await
            .expect("seed-uat with AML case/attempt join");
        assert!(
            !outcome.case_b_merchant_not_found,
            "case_b_merchant_not_found must be false when the case joins a merchant"
        );
        assert_eq!(outcome.processed_emails.len(), 4);
        let owner_id = assert_case_b_owner(&pool, join_merchant_id, PASSWORDS[3]).await;
        let owner = fetch_user(&pool, CASE_B_OWNER_EMAIL)
            .await
            .expect("query owner")
            .expect("owner exists");
        assert_eq!(owner.id, owner_id);
        assert_eq!(
            owner.merchant_id,
            Some(join_merchant_id),
            "owner must bind to M2 from the join, not the canonical merchant id"
        );
        assert_ne!(owner.merchant_id, Some(merchant_id_from_const()));
        let canonical_exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM merchants WHERE id = $1)")
                .bind(merchant_id_from_const())
                .fetch_one(&pool)
                .await
                .expect("check canonical merchant");
        assert!(
            !canonical_exists,
            "test must not invent a canonical merchant row"
        );
    })
    .catch_unwind()
    .await;
    let cleanup = cleanup_case_fixture(&pool, &fixture).await;
    pool.close().await;
    if let Err(payload) = result {
        let _ = cleanup;
        std::panic::resume_unwind(payload);
    }
    cleanup.expect("cleanup Case B join fixture");
}

fn merchant_id_from_const() -> Uuid {
    Uuid::parse_str(CASE_B_CANONICAL_MERCHANT_ID).expect("canonical uuid")
}
