//! DB-gated integration tests for Track E Evolution endpoints (`E-OPS-01`, `E-SEC-01/03`,
//! `E-DB-01..13`, `E-F01..15`).
//!
//! Calls go through the real `core_rs::app::dispatch` router and PostgreSQL 18 pool.
//! When PostgreSQL is unreachable every test prints a SKIP line and returns (unless
//! `REQUIRE_DB_TESTS=1` is set in the environment, in which case connection errors fail).

use std::sync::Arc;

use chrono::Utc;
use core_rs::config::CoreConfig;
use core_rs::state::AppState;
use ntex::http::Method;
use ntex::web::test;
use ntex::web::types::Payload;
use pg_domain_auth::{sign_session_at, Channel, SessionClaims};
use serde_json::{json, Value};
use uuid::Uuid;

const MASTER_KEY: &str = "core-rs-evolution-test-master-key-0123456";
const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

fn database_url() -> String {
    std::env::var("PG_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_URL.to_owned())
}

async fn state_or_skip() -> Option<Arc<AppState>> {
    let url = database_url();
    match AppState::connect(CoreConfig::for_tests(&url, MASTER_KEY)).await {
        Ok(state) => Some(state),
        Err(error) => {
            if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                panic!("PostgreSQL is required at {url}: {error}");
            }
            eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
            None
        }
    }
}

struct Response {
    status: u16,
    body: String,
}

impl Response {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| {
            panic!(
                "expected JSON body (status {}), got {:?}",
                self.status, self.body
            )
        })
    }
}

async fn call_json(
    state: &Arc<AppState>,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> Response {
    let mut req = test::TestRequest::default()
        .method(Method::from_bytes(method.as_bytes()).expect("method"))
        .uri(path);
    for (name, value) in headers {
        req = req.header(*name, *value);
    }
    let response = if let Some(json_body) = body {
        let (http_request, payload, ()) = req
            .header("content-type", "application/json")
            .payload(serde_json::to_vec(json_body).expect("json"))
            .to_http_parts();
        core_rs::app::dispatch(state.clone(), http_request, Payload(payload)).await
    } else {
        let http_request = req.to_http_request();
        core_rs::app::dispatch(
            state.clone(),
            http_request,
            Payload(ntex::http::Payload::None),
        )
        .await
    };
    let status = response.status().as_u16();
    let bytes = test::read_body(response).await;
    Response {
        status,
        body: String::from_utf8_lossy(&bytes).to_string(),
    }
}

async fn insert_staff_user(state: &AppState) -> Uuid {
    let id = Uuid::new_v4();
    let email = format!("{id}@evolution.test");
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, is_maker, is_checker,
                            mfa_required, status)
         VALUES ($1, now(), $2, 'GATEWAY_ADMIN'::\"UserRole\",
                 '{\"settings:read\":true,\"settings:write\":true,\"system:read\":true,\"system:write\":true,\"ops:read\":true,\"ops:write\":true,\"operations:read\":true,\"operations:write\":true,\"security:read\":true,\"security:write\":true,\"user:write\":true,\"approval:read\":true,\"approval:check\":true,\"approval:write\":true,\"sandbox:sync\":true,\"sandbox:write\":true}'::jsonb,
                 true, true, false, 'ACTIVE'::\"UserStatus\")",
    )
    .bind(id)
    .bind(email)
    .execute(&state.pools.main)
    .await
    .expect("insert staff user");
    id
}

fn admin_token(user_id: Uuid) -> String {
    admin_token_with_role(user_id, "GATEWAY_ADMIN")
}

fn admin_token_with_role(user_id: Uuid, role: &str) -> String {
    let now = Utc::now();
    let mut claims = SessionClaims::new(user_id.to_string(), role)
        .with_authorities([
            "settings:read",
            "settings:write",
            "system:read",
            "system:write",
            "ops:read",
            "ops:write",
            "operations:read",
            "operations:write",
            "security:read",
            "security:write",
            "user:write",
            "approval:read",
            "approval:check",
            "approval:write",
            "sandbox:sync",
            "sandbox:write",
        ])
        .with_channel(Channel::Admin)
        .expect("admin channel");
    claims.jti = Some(Uuid::new_v4().to_string());
    claims.iat = Some(now.timestamp());
    claims.exp = Some(now.timestamp() + 3600);
    sign_session_at(&claims, MASTER_KEY, now).expect("sign admin session")
}

#[tokio::test]
async fn jwks_and_config_v1_scope_resolution_and_rollback_work() {
    let Some(state) = state_or_skip().await else {
        return;
    };

    // E-SEC-01: public JWKS endpoint returns valid keyset wrapper.
    let jwks = call_json(&state, "GET", "/internal/auth/jwks.json", &[], None).await;
    assert_eq!(jwks.status, 200, "jwks: {}", jwks.body);
    assert!(jwks.json()["keys"].is_array());

    let staff_id = insert_staff_user(&state).await;
    let bearer = format!("Bearer {}", admin_token(staff_id));
    let headers = [("authorization", bearer.as_str())];

    let defs = call_json(
        &state,
        "GET",
        "/internal/admin/config/v1/definitions",
        &headers,
        None,
    )
    .await;
    assert_eq!(defs.status, 200, "definitions: {}", defs.body);

    let key = "checkout.support_config";
    assert!(defs.json()["definitions"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|d| d["key"] == key)));

    let merchant_id = Uuid::new_v4().to_string();
    let put_merchant = call_json(
        &state,
        "PUT",
        "/internal/admin/config/v1/values",
        &headers,
        Some(&json!({
            "key": key,
            "scopeType": "MERCHANT",
            "scopeId": merchant_id,
            "value": {
                "support_email": "merchant1@evo.test",
                "support_phone": "+218210000001"
            }
        })),
    )
    .await;
    assert!(
        put_merchant.status == 200 || put_merchant.status == 201,
        "put merchant config: {} {}",
        put_merchant.status,
        put_merchant.body
    );

    let resolve_merchant = call_json(
        &state,
        "GET",
        &format!(
            "/internal/admin/config/v1/values?key={key}&scopeType=MERCHANT&scopeId={merchant_id}"
        ),
        &headers,
        None,
    )
    .await;
    assert_eq!(
        resolve_merchant.status, 200,
        "resolve: {}",
        resolve_merchant.body
    );
    let rjson = resolve_merchant.json();
    assert_eq!(
        rjson["resolved"][key]["value"]["support_email"],
        "merchant1@evo.test"
    );

    let put_merchant_v2 = call_json(
        &state,
        "PUT",
        "/internal/admin/config/v1/values",
        &headers,
        Some(&json!({
            "key": key,
            "scopeType": "MERCHANT",
            "scopeId": merchant_id,
            "value": {
                "support_email": "merchant2@evo.test",
                "support_phone": "+218210000002"
            }
        })),
    )
    .await;
    assert!(put_merchant_v2.status == 200 || put_merchant_v2.status == 201);

    let history = call_json(
        &state,
        "GET",
        &format!("/internal/admin/config/v1/history?key={key}"),
        &headers,
        None,
    )
    .await;
    assert_eq!(history.status, 200, "history: {}", history.body);
    let rows = history.json()["history"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        rows.len() >= 2,
        "expected config history entries, got {rows:?}"
    );

    let rollback = call_json(
        &state,
        "POST",
        "/internal/admin/config/v1/rollback",
        &headers,
        Some(&json!({
            "key": key,
            "scopeType": "MERCHANT",
            "scopeId": merchant_id,
            "targetVersion": 1
        })),
    )
    .await;
    assert_eq!(rollback.status, 200, "rollback: {}", rollback.body);

    let after_rollback = call_json(
        &state,
        "GET",
        &format!(
            "/internal/admin/config/v1/values?key={key}&scopeType=MERCHANT&scopeId={merchant_id}"
        ),
        &headers,
        None,
    )
    .await;
    assert_eq!(
        after_rollback.json()["resolved"][key]["value"]["support_email"],
        "merchant1@evo.test"
    );

    // Cleanup fixture rows.
    let _ = sqlx::query("DELETE FROM platform_settings WHERE scope_id = $1")
        .bind(&merchant_id)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(staff_id)
        .execute(&state.pools.main)
        .await;
}

#[tokio::test]
async fn workers_money_critical_approval_flags_policies_and_sandbox_sync_work() {
    let Some(state) = state_or_skip().await else {
        return;
    };

    let staff_id = insert_staff_user(&state).await;
    let bearer = format!("Bearer {}", admin_token(staff_id));
    let headers = [("authorization", bearer.as_str())];

    let metrics = call_json(
        &state,
        "GET",
        "/internal/admin/operations/metrics",
        &headers,
        None,
    )
    .await;
    assert_eq!(metrics.status, 200, "ops metrics: {}", metrics.body);
    let mjson = metrics.json();
    assert!(mjson["summary"].is_object());
    assert!(mjson["queues"].is_object());

    // Fetch runtime workers list + disable a money-critical worker: must enqueue maker-checker approval.
    let workers_res = call_json(&state, "GET", "/internal/admin/workers/v1", &headers, None).await;
    assert_eq!(
        workers_res.status, 200,
        "workers list: {}",
        workers_res.body
    );
    let worker_name = workers_res.json()["moneyCriticalWorkers"][0]
        .as_str()
        .expect("moneyCriticalWorkers[0]")
        .to_owned();

    let blocked_res = call_json(
        &state,
        "PUT",
        &format!("/internal/admin/workers/v1/{worker_name}"),
        &headers,
        Some(&json!({ "enabled": false })),
    )
    .await;
    assert_eq!(
        blocked_res.status, 409,
        "expected 409 WORKER_APPROVAL_REQUIRED: {}",
        blocked_res.body
    );
    assert_eq!(blocked_res.json()["code"], "WORKER_APPROVAL_REQUIRED");

    let disable_res = call_json(
        &state,
        "PUT",
        &format!("/internal/admin/workers/v1/{worker_name}"),
        &headers,
        Some(&json!({ "enabled": false, "proposeApproval": true })),
    )
    .await;
    assert!(
        disable_res.status == 200 || disable_res.status == 202,
        "expected 200/202 pendingApproval: {} {}",
        disable_res.status,
        disable_res.body
    );
    let djson = disable_res.json();
    assert_eq!(djson["pendingApproval"], true);
    let approval_id: Option<String> = djson["approvalRequestId"].as_str().map(ToOwned::to_owned);
    assert!(approval_id.is_some());

    // Worker must still be enabled until checked & executed.
    let still_enabled: bool =
        sqlx::query_scalar("SELECT enabled FROM worker_controls WHERE name = $1")
            .bind(&worker_name)
            .fetch_one(&state.pools.main)
            .await
            .expect("query worker enabled");
    assert!(still_enabled);

    // Feature flag put + deterministic rollout evaluation.
    let flag_key = format!("evo.flag.{}", Uuid::new_v4().simple());
    let flag_put = call_json(
        &state,
        "PUT",
        &format!("/internal/admin/feature-flags/{flag_key}"),
        &headers,
        Some(&json!({
            "enabled": true,
            "description": "Test flag",
            "rules": {
                "rolloutPct": 100,
                "planes": ["LIVE", "SANDBOX"]
            }
        })),
    )
    .await;
    assert_eq!(flag_put.status, 200, "flag put: {}", flag_put.body);

    let flag_eval = call_json(
        &state,
        "GET",
        &format!("/internal/admin/feature-flags?evaluateKey={flag_key}&merchantId=m-test-1"),
        &headers,
        None,
    )
    .await;
    assert_eq!(flag_eval.status, 200, "flag eval: {}", flag_eval.body);
    assert!(
        flag_eval.json()["flags"]
            .as_array()
            .and_then(|arr| arr.iter().find(|f| f["key"] == flag_key))
            .is_some_and(|f| f["evaluation"]["enabled"] == true),
        "expected evaluated flag enabled: {}",
        flag_eval.body
    );

    // Policies & calendar + retry policy update.
    let retry_name = format!("evo_retry_{}", Uuid::new_v4().simple());
    let retry_put = call_json(
        &state,
        "PUT",
        &format!("/internal/admin/policies/v1/retry/{retry_name}"),
        &headers,
        Some(&json!({
            "delaysMs": [1000, 5000],
            "jitterPct": 10,
            "maxAttempts": 2
        })),
    )
    .await;
    assert_eq!(retry_put.status, 200, "retry put: {}", retry_put.body);

    // Sandbox sync must never include transactional tables in allowed_tables / rowCounts.
    let bad_sync = call_json(
        &state,
        "POST",
        "/internal/admin/sandbox/sync",
        &headers,
        Some(&json!({ "tables": ["payments"], "dryRun": true })),
    )
    .await;
    assert_eq!(
        bad_sync.status, 200,
        "sandbox dry-run plan: {}",
        bad_sync.body
    );
    let bjson = bad_sync.json();
    assert_eq!(bjson["plan"]["allowed_tables"], json!([]));
    assert_eq!(bjson["plan"]["skipped_tables"], json!(["payments"]));
    assert_eq!(bjson["rowCounts"], json!({}));

    let excluded_gateways = call_json(
        &state,
        "POST",
        "/internal/admin/sandbox/sync",
        &headers,
        Some(&json!({ "tables": ["gateways", "feature_flags"], "dryRun": true })),
    )
    .await;
    assert_eq!(
        excluded_gateways.status, 400,
        "gateways are immutable provider classification data and must never be raw-copied: {}",
        excluded_gateways.body
    );
    assert_eq!(
        excluded_gateways.json()["code"],
        json!("SANDBOX_SYNC_SEMANTIC_EXCLUDED")
    );

    let ok_sync = call_json(
        &state,
        "POST",
        "/internal/admin/sandbox/sync",
        &headers,
        Some(&json!({ "tables": ["feature_flags"], "dryRun": true })),
    )
    .await;
    assert_eq!(ok_sync.status, 200, "sandbox dry run: {}", ok_sync.body);
    assert_eq!(ok_sync.json()["dryRun"], true);

    // Cleanup.
    if let Some(aid) = approval_id.and_then(|s| Uuid::parse_str(&s).ok()) {
        let _ = sqlx::query("DELETE FROM approval_requests WHERE id = $1")
            .bind(aid)
            .execute(&state.pools.main)
            .await;
    }
    let _ = sqlx::query("DELETE FROM feature_flags WHERE key = $1")
        .bind(&flag_key)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM retry_policies WHERE name = $1")
        .bind(&retry_name)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(staff_id)
        .execute(&state.pools.main)
        .await;
}

#[tokio::test]
async fn merchant_api_token_v2_and_external_event_feed_work() {
    let Some(state) = state_or_skip().await else {
        return;
    };

    let merchant_id = Uuid::new_v4();
    let gl_account_id = Uuid::new_v4();
    let wallet_id = Uuid::new_v4();
    let app_id = Uuid::new_v4();
    let mu_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO merchants (id, created_at, updated_at, legal_name, trade_name, status, onboarding_channel, country, risk_tier)
         VALUES ($1, now(), now(), 'Evo Legal', 'Evo Trade', 'ACTIVE'::\"MerchantStatus\", 'ADMIN', 'LY', 'STANDARD'::\"RiskTier\")",
    )
    .bind(merchant_id)
    .execute(&state.pools.main)
    .await
    .expect("insert merchant");

    sqlx::query(
        "INSERT INTO gl_accounts (id, updated_at, account_type, owner_id, currency, shard_count)
         VALUES ($1, now(), 'MERCHANT_WALLET'::\"GlAccountType\", $2, 'LYD', 1)",
    )
    .bind(gl_account_id)
    .bind(merchant_id.to_string())
    .execute(&state.pools.main)
    .await
    .expect("insert gl account");

    sqlx::query(
        "INSERT INTO wallets (id, updated_at, merchant_id, gl_account_id, currency, status)
         VALUES ($1, now(), $2, $3, 'LYD', 'ACTIVE'::\"WalletStatus\")",
    )
    .bind(wallet_id)
    .bind(merchant_id)
    .bind(gl_account_id)
    .execute(&state.pools.main)
    .await
    .expect("insert wallet");

    sqlx::query(
        "INSERT INTO applications (id, created_at, updated_at, merchant_id, name, assigned_wallet_id, status)
         VALUES ($1, now(), now(), $2, 'Evo App', $3, 'ACTIVE'::\"ApplicationStatus\")",
    )
    .bind(app_id)
    .bind(merchant_id)
    .bind(wallet_id)
    .execute(&state.pools.main)
    .await
    .expect("insert app");

    sqlx::query(
        "INSERT INTO users (id, updated_at, merchant_id, email, role, authorities_map, is_maker, is_checker, mfa_required, status)
         VALUES ($1, now(), $2, $3, 'MERCHANT_ADMIN'::\"UserRole\", '{\"merchant:read\":true,\"merchant:write\":true}'::jsonb, true, true, false, 'ACTIVE'::\"UserStatus\")",
    )
    .bind(mu_id)
    .bind(merchant_id)
    .bind(format!("{mu_id}@evo-merchant.test"))
    .execute(&state.pools.main)
    .await
    .expect("insert merchant user");

    let now = Utc::now();
    let mut claims = SessionClaims::new(mu_id.to_string(), "MERCHANT_ADMIN")
        .with_merchant(merchant_id.to_string())
        .with_authorities(["merchant:read", "merchant:write"])
        .with_channel(Channel::Merchant)
        .expect("merchant channel");
    claims.jti = Some(Uuid::new_v4().to_string());
    claims.iat = Some(now.timestamp());
    claims.exp = Some(now.timestamp() + 3600);
    let session_jwt = sign_session_at(&claims, MASTER_KEY, now).expect("sign merchant session");
    let session_hdr = format!("Bearer {session_jwt}");

    let created = call_json(
        &state,
        "POST",
        "/internal/merchant/tokens",
        &[("authorization", session_hdr.as_str())],
        Some(&json!({
            "applicationId": app_id,
            "name": "evo-v2-token",
            "tokenVersion": 2,
            "scopes": ["event:read", "webhook:manage"]
        })),
    )
    .await;
    assert_eq!(created.status, 201, "create v2 token: {}", created.body);
    let cjson = created.json();
    assert_eq!(cjson["tokenVersion"], 2);
    let raw_token = cjson["token"].as_str().expect("raw token").to_owned();
    assert!(
        raw_token.starts_with("pg_live_") && raw_token.split('_').count() >= 4,
        "unexpected v2 format: {raw_token}"
    );

    let event_id: i64 = sqlx::query_scalar(
        "INSERT INTO merchant_events (merchant_id, application_id, event_type, schema_version, payload_json)
         VALUES ($1, $2, 'payment.captured', '1.0', '{\"amount\":\"10.0000\",\"currency\":\"LYD\"}'::jsonb)
         RETURNING id",
    )
    .bind(merchant_id)
    .bind(app_id)
    .fetch_one(&state.pools.main)
    .await
    .expect("insert merchant event");

    let ext_hdr = format!("Bearer {raw_token}");
    let events = call_json(
        &state,
        "GET",
        "/internal/merchant/external/events",
        &[("authorization", ext_hdr.as_str())],
        None,
    )
    .await;
    assert_eq!(events.status, 200, "external events: {}", events.body);
    assert!(events.json()["events"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|e| e["eventType"] == "payment.captured")));

    let openapi = call_json(
        &state,
        "GET",
        "/internal/merchant/external/openapi.json",
        &[("authorization", ext_hdr.as_str())],
        None,
    )
    .await;
    assert_eq!(openapi.status, 200, "openapi: {}", openapi.body);
    assert_eq!(openapi.json()["openapi"], "3.1.0");

    // Cleanup fixture rows.
    let _ = sqlx::query("DELETE FROM merchant_events WHERE id = $1")
        .bind(event_id)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM access_tokens WHERE application_id = $1")
        .bind(app_id)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(mu_id)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM applications WHERE id = $1")
        .bind(app_id)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM wallets WHERE id = $1")
        .bind(wallet_id)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM gl_accounts WHERE id = $1")
        .bind(gl_account_id)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
        .bind(merchant_id)
        .execute(&state.pools.main)
        .await;
}

async fn insert_security_admin(state: &AppState) -> Uuid {
    let id = Uuid::new_v4();
    let email = format!("{id}@evolution.test");
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, is_maker, is_checker,
                            mfa_required, status)
         VALUES ($1, now(), $2, 'SECURITY_ADMIN'::\"UserRole\",
                 '{\"user:write\":true,\"security:write\":true,\"approval:check\":true,\"approval:write\":true}'::jsonb,
                 true, true, false, 'ACTIVE'::\"UserStatus\")",
    )
    .bind(id)
    .bind(email)
    .execute(&state.pools.main)
    .await
    .expect("insert security admin");
    id
}

async fn insert_invited_staff_user(state: &AppState) -> (Uuid, String) {
    let id = Uuid::new_v4();
    let email = format!("{id}@evolution.test");
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, is_maker, is_checker,
                            mfa_required, status, password_hash)
         VALUES ($1, now(), $2, 'OPERATOR'::\"UserRole\", '[]'::jsonb, false, false,
                 true, 'INVITED'::\"UserStatus\", '$2b$12$evolution.invited')",
    )
    .bind(id)
    .bind(&email)
    .execute(&state.pools.main)
    .await
    .expect("insert invited staff user");
    (id, email)
}

#[tokio::test]
async fn duplicate_staff_activation_requests_are_rejected_and_superseded() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let maker_id = insert_staff_user(&state).await;
    let maker_email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(maker_id)
        .fetch_one(&state.pools.main)
        .await
        .expect("maker email");
    let (target_id, target_email) = insert_invited_staff_user(&state).await;
    // The served `currentVersion` includes role ids and direct/denied authority lists, even when
    // they are empty (access-role feature), so the test must hash the same shape.
    let no_ids: Vec<String> = Vec::new();
    let target_version = pg_gov_exec::commerce::user_state_version_with_roles(
        "OPERATOR",
        "INVITED",
        &json!([]),
        false,
        false,
        true,
        &no_ids,
        &no_ids,
        &no_ids,
    );
    let maker_token = format!("Bearer {}", admin_token(maker_id));
    let maker_headers = [("authorization", maker_token.as_str())];
    let body = json!({
        "status": "ACTIVE",
        "reason": "activate an accepted staff invitation",
        "baseVersion": target_version
    });

    let first = call_json(
        &state,
        "PATCH",
        &format!("/internal/admin/users/{target_id}"),
        &maker_headers,
        Some(&body),
    )
    .await;
    assert_eq!(
        first.status, 202,
        "first activation: {} {}",
        first.status, first.body
    );
    let approval_id = first.json()["approvalRequestId"]
        .as_str()
        .expect("approval id")
        .to_owned();

    let duplicate = call_json(
        &state,
        "PATCH",
        &format!("/internal/admin/users/{target_id}"),
        &maker_headers,
        Some(&body),
    )
    .await;
    assert_eq!(
        duplicate.status, 409,
        "duplicate: {} {}",
        duplicate.status, duplicate.body
    );
    let duplicate_json = duplicate.json();
    assert_eq!(duplicate_json["code"], "APPROVAL_ALREADY_PENDING");
    assert_eq!(
        duplicate_json["details"]["approvalRequestId"],
        json!(approval_id)
    );

    let list = call_json(
        &state,
        "GET",
        "/internal/admin/approvals?state=PENDING_REVIEW&pageSize=200",
        &maker_headers,
        None,
    )
    .await;
    assert_eq!(
        list.status, 200,
        "approval list: {} {}",
        list.status, list.body
    );
    let listed = list.json()["approvals"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["id"] == json!(approval_id))
                .cloned()
        })
        .expect("the pending activation is in the approval list");
    assert_eq!(listed["subjectContext"]["email"], json!(target_email));
    assert_eq!(listed["subjectContext"]["invitationAccepted"], json!(true));

    let detail = call_json(
        &state,
        "GET",
        &format!("/internal/admin/users/{target_id}"),
        &maker_headers,
        None,
    )
    .await;
    assert_eq!(
        detail.status, 200,
        "detail: {} {}",
        detail.status, detail.body
    );
    let detail_json = detail.json();
    assert_eq!(detail_json["pendingApproval"]["id"], json!(approval_id));
    assert_eq!(
        detail_json["pendingApproval"]["makerEmail"],
        json!(maker_email)
    );
    assert_eq!(detail_json["user"]["email"], json!(target_email));

    // A different security administrator approves the one open request.
    let checker_id = insert_security_admin(&state).await;
    let checker_token = format!(
        "Bearer {}",
        admin_token_with_role(checker_id, "SECURITY_ADMIN")
    );
    let checker_headers = [("authorization", checker_token.as_str())];
    let approved = call_json(
        &state,
        "POST",
        &format!("/internal/admin/approvals/{approval_id}/approve"),
        &checker_headers,
        Some(&json!({ "notes": "activation verified" })),
    )
    .await;
    assert_eq!(
        approved.status, 200,
        "approve: {} {}",
        approved.status, approved.body
    );

    let after = call_json(
        &state,
        "GET",
        &format!("/internal/admin/users/{target_id}"),
        &maker_headers,
        None,
    )
    .await;
    assert_eq!(after.status, 200, "after: {} {}", after.status, after.body);
    assert_eq!(after.json()["user"]["status"], "ACTIVE");
    assert!(after.json()["pendingApproval"].is_null());

    let expired = call_json(
        &state,
        "POST",
        &format!("/internal/admin/approvals/{approval_id}/approve"),
        &checker_headers,
        Some(&json!({ "notes": "second decision" })),
    )
    .await;
    assert_eq!(
        expired.status, 409,
        "re-decision: {} {}",
        expired.status, expired.body
    );

    for id in [target_id, maker_id, checker_id] {
        let _ = sqlx::query("DELETE FROM approval_requests WHERE subject_id = $1 OR maker_user_id = $1 OR checker_user_id = $1")
            .bind(id.to_string())
            .execute(&state.pools.main)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(id)
            .execute(&state.pools.main)
            .await;
    }
}

#[tokio::test]
async fn the_database_allows_only_one_open_approval_per_record() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let maker_id = insert_staff_user(&state).await;
    let subject = format!("single-open-{}", Uuid::new_v4());
    async fn insert_open(
        state: &AppState,
        subject: &str,
        id: Uuid,
        maker_id: Uuid,
        approval_state: &str,
    ) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
        sqlx::query(
            "INSERT INTO approval_requests
               (id, updated_at, subject_type, subject_id, payload_diff_json, maker_user_id,
                state, mode, base_version)
             VALUES ($1, now(), 'WORKER_CONTROL', $2, '{}'::jsonb, $3,
                     $4::\"ApprovalState\", 'STANDARD', NULL)",
        )
        .bind(id)
        .bind(subject)
        .bind(maker_id)
        .bind(approval_state)
        .execute(&state.pools.main)
        .await
    }
    let first = Uuid::new_v4();
    insert_open(&state, &subject, first, maker_id, "PENDING_REVIEW")
        .await
        .expect("first open approval");
    let second = insert_open(&state, &subject, Uuid::new_v4(), maker_id, "DRAFT").await;
    let error = second.expect_err("only one open approval per record");
    let sqlstate = match error {
        sqlx::Error::Database(database) => database.code().map(|code| code.into_owned()),
        other => panic!("expected a database error, got {other:?}"),
    };
    assert_eq!(sqlstate.as_deref(), Some("23505"));

    let _ = sqlx::query("DELETE FROM approval_requests WHERE subject_id = $1")
        .bind(subject)
        .execute(&state.pools.main)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(maker_id)
        .execute(&state.pools.main)
        .await;
}
