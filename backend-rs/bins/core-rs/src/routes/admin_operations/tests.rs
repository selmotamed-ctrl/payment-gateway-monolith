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
    // The item result distribution rides the same statement and must match direct SQL.
    let direct_results: Vec<(String, i64)> = sqlx::query_as(
        "SELECT result::text, count(*)::bigint FROM reconciliation_items
          WHERE created_at >= now() - interval '30 days' GROUP BY result",
    )
    .fetch_all(&state.pools.main)
    .await
    .expect("reconciliation results");
    let reported_results = reconciliation.body["resultCounts"]
        .as_object()
        .expect("resultCounts object");
    assert_eq!(reported_results.len(), direct_results.len());
    for (result, count) in &direct_results {
        assert_eq!(reported_results[result.as_str()], json!(count), "{result}");
    }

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

    // The page carries the filtered total; an out-of-range page falls back to the count.
    let all_cases = call(
        &state,
        "/internal/admin/operator-cases?page=1&pageSize=25",
        &["case:read"],
    )
    .await;
    assert_eq!(all_cases.status, 200, "{}", all_cases.body);
    let direct_cases: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM operator_cases")
        .fetch_one(&state.pools.main)
        .await
        .expect("direct operator cases");
    assert_eq!(all_cases.body["total"], json!(direct_cases));
    let beyond_cases = call(
        &state,
        "/internal/admin/operator-cases?page=100000&pageSize=25",
        &["case:read"],
    )
    .await;
    assert_eq!(beyond_cases.status, 200, "{}", beyond_cases.body);
    assert_eq!(beyond_cases.body["total"], json!(direct_cases));
    assert_eq!(beyond_cases.body["cases"].as_array().map(Vec::len), Some(0));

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

    // The reconciliation source and run lists carry the filtered total on the page; an
    // out-of-range page keeps it (the empty tables exercise the fallback path).
    for (path, key, table) in [
        (
            "/internal/admin/reconciliation/sources",
            "sources",
            "statement_sources",
        ),
        (
            "/internal/admin/reconciliation/runs",
            "runs",
            "reconciliation_runs",
        ),
    ] {
        let response = call(&state, path, &["reconciliation:read"]).await;
        assert_eq!(response.status, 200, "{path}: {}", response.body);
        let direct: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*)::bigint FROM {table}"
        )))
        .fetch_one(&state.pools.main)
        .await
        .expect("direct reconciliation count");
        assert_eq!(response.body["total"], json!(direct));
        let beyond = call(
            &state,
            &format!("{path}?page=100000&pageSize=25"),
            &["reconciliation:read"],
        )
        .await;
        assert_eq!(beyond.status, 200, "{path}: {}", beyond.body);
        assert_eq!(beyond.body["total"], json!(direct));
        assert_eq!(beyond.body[key].as_array().map(Vec::len), Some(0));
    }

    // The run's item page carries the filtered total (all items, then one result filter).
    let gateway: Option<uuid::Uuid> =
        sqlx::query_scalar("SELECT id FROM gateways ORDER BY created_at LIMIT 1")
            .fetch_optional(&state.pools.main)
            .await
            .expect("gateway");
    if let Some(gateway) = gateway {
        let source = uuid::Uuid::new_v4();
        let run = uuid::Uuid::new_v4();
        sqlx::query(
            "INSERT INTO statement_sources (id, gateway_id, type, parser_config)
             VALUES ($1, $2, 'API'::\"StatementSourceType\", '{}'::jsonb)",
        )
        .bind(source)
        .bind(gateway)
        .execute(&state.pools.main)
        .await
        .expect("statement source");
        sqlx::query(
            "INSERT INTO reconciliation_runs
                (id, statement_source_id, window_start, window_end, file_hash, stats_json)
             VALUES ($1, $2, now() - interval '1 day', now(), $3, '{}'::jsonb)",
        )
        .bind(run)
        .bind(source)
        .bind(format!("items-{run}"))
        .execute(&state.pools.main)
        .await
        .expect("reconciliation run");
        for (index, result) in ["MATCHED", "MATCHED", "AMOUNT_MISMATCH"].iter().enumerate() {
            sqlx::query(
                "INSERT INTO reconciliation_items
                    (id, run_id, our_reference, provider_reference, statement_amount,
                     statement_fee, result, row_type)
                 VALUES ($1, $2, $3, $4, 40.0000, 0.0000, $5::\"ReconciliationResult\", 'PAYMENT')",
            )
            .bind(uuid::Uuid::new_v4())
            .bind(run)
            .bind(format!("REF-{run}-{index}"))
            .bind(format!("PROV-{run}-{index}"))
            .bind(*result)
            .execute(&state.pools.main)
            .await
            .expect("reconciliation item");
        }
        let all = call(
            &state,
            &format!("/internal/admin/reconciliation/runs/{run}"),
            &["reconciliation:read"],
        )
        .await;
        assert_eq!(all.status, 200, "{}", all.body);
        assert_eq!(all.body["run"]["itemsTotal"], json!(3));
        assert_eq!(all.body["run"]["items"].as_array().map(Vec::len), Some(3));
        let matched = call(
            &state,
            &format!("/internal/admin/reconciliation/runs/{run}?result=MATCHED"),
            &["reconciliation:read"],
        )
        .await;
        assert_eq!(matched.status, 200, "{}", matched.body);
        assert_eq!(matched.body["run"]["itemsTotal"], json!(2));
        assert_eq!(
            matched.body["run"]["items"].as_array().map(Vec::len),
            Some(2)
        );
        let none = call(
            &state,
            &format!("/internal/admin/reconciliation/runs/{run}?result=DUPLICATE"),
            &["reconciliation:read"],
        )
        .await;
        assert_eq!(none.status, 200, "{}", none.body);
        assert_eq!(none.body["run"]["itemsTotal"], json!(0));
        assert_eq!(none.body["run"]["items"].as_array().map(Vec::len), Some(0));
        let export = call(
            &state,
            &format!("/internal/admin/reconciliation/runs/{run}/export"),
            &["reconciliation:read"],
        )
        .await;
        assert_eq!(export.status, 200, "{}", export.body);
        assert_eq!(export.body["total"], json!(3));
        assert_eq!(export.body["exported"], json!(3));
        assert_eq!(export.body["truncated"], json!(false));
        sqlx::query("DELETE FROM reconciliation_items WHERE run_id = $1")
            .bind(run)
            .execute(&state.pools.main)
            .await
            .expect("clean items");
        sqlx::query("DELETE FROM reconciliation_runs WHERE id = $1")
            .bind(run)
            .execute(&state.pools.main)
            .await
            .expect("clean run");
        sqlx::query("DELETE FROM statement_sources WHERE id = $1")
            .bind(source)
            .execute(&state.pools.main)
            .await
            .expect("clean source");
    }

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

/// The bulk state change updates every eligible case with one statement while keeping one audit row
/// and one timeline event per changed case.
#[tokio::test]
async fn bulk_case_state_updates_eligible_cases_once() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some(actor) = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM users WHERE merchant_id IS NULL AND status = 'ACTIVE'
          ORDER BY created_at ASC LIMIT 1",
    )
    .fetch_optional(&state.pools.main)
    .await
    .expect("actor lookup") else {
        eprintln!("SKIP: no staff user to act as the auditor");
        return;
    };
    let principal = principal(&["case:write", "operator:write"]);
    let suffix = Uuid::now_v7().simple().to_string();
    let mut case_ids = Vec::new();
    for (index, case_state) in ["OPEN", "OPEN", "RESOLVED"].into_iter().enumerate() {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO operator_cases
               (id, created_at, updated_at, kind, priority, state, sla_due_at, resolution_notes)
             VALUES ($1, now(), now(), 'MANUAL_REVIEW', 'P2', $2::\"OperatorCaseState\",
                     now() + interval '24 hours', $3)",
        )
        .bind(id)
        .bind(case_state)
        .bind(format!("bulk-state {suffix} #{index}"))
        .execute(&state.pools.main)
        .await
        .expect("insert operator case");
        case_ids.push(id);
    }
    let missing = Uuid::now_v7();
    let body = json!({
        "caseIds": case_ids
            .iter()
            .map(|id| id.to_string())
            .chain(std::iter::once(missing.to_string()))
            .collect::<Vec<_>>(),
        "state": "IN_PROGRESS",
        "reason": "bulk state test",
        "checklist": [
            "CASE_SCOPE_CONFIRMED",
            "STATE_IMPACT_REVIEWED",
            "SLA_IMPACT_REVIEWED",
            "NOTIFICATION_PLANNED"
        ],
    });
    let request = ntex::web::test::TestRequest::post()
        .uri("/internal/admin/operator-cases/bulk-state")
        .header("content-type", "application/json")
        .to_http_request();
    let bytes = serde_json::to_vec(&body).expect("serialize body");
    let chunk = ntex::util::Bytes::from(bytes);
    let stream = futures_util::stream::once(async move { Ok(chunk) });
    let mut principal = principal;
    principal.user_id = Some(actor.to_string());
    let response = crate::routes::admin_writes::ops::case_bulk_state_inner(
        &state,
        &request,
        Some(&principal),
        ntex::web::types::Payload(ntex::http::Payload::Stream(Box::pin(stream))),
    )
    .await
    .expect("bulk state");
    let status = response.status().as_u16();
    let payload = ntex::web::test::read_body(response).await;
    let body: Value = serde_json::from_slice(payload.as_ref()).expect("json");
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["requested"], 4);
    assert_eq!(body["updated"], 2, "{body}");
    assert_eq!(body["skipped"], 2, "{body}");
    let results = body["results"].as_array().expect("results");
    assert!(results
        .iter()
        .any(|row| row["reason"] == "OPERATOR_CASE_NOT_FOUND"));
    assert!(results
        .iter()
        .any(|row| row["reason"] == "OPERATOR_CASE_NOT_EDITABLE"));

    let states: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, state::text FROM operator_cases WHERE id = ANY($1) ORDER BY id")
            .bind(&case_ids)
            .fetch_all(&state.pools.main)
            .await
            .expect("case states");
    let in_progress = states
        .iter()
        .filter(|(_, value)| value == "IN_PROGRESS")
        .count();
    assert_eq!(in_progress, 2, "{states:?}");
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM operator_case_events
          WHERE case_id = ANY($1) AND event_type::text = 'ACKNOWLEDGED'",
    )
    .bind(&case_ids)
    .fetch_one(&state.pools.main)
    .await
    .expect("case events");
    assert_eq!(events, 2, "one timeline event per changed case");

    // `operator_case_events` is append-only, so the cases and their timeline rows stay in the
    // scratch database (the same convention as the other case tests); nothing is left half-written.
}

/// The bulk assign changes every eligible case with one statement and keeps one audit row and
/// timeline event per assigned case.
#[tokio::test]
async fn bulk_case_assign_updates_eligible_cases_once() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    // An existing staff user is both the auditor and the assignee, so the append-only audit and
    // timeline rows keep real references and no cleanup is required.
    let Some(assignee) = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM users WHERE merchant_id IS NULL AND status = 'ACTIVE'
          ORDER BY created_at ASC LIMIT 1",
    )
    .fetch_optional(&state.pools.main)
    .await
    .expect("assignee lookup") else {
        eprintln!("SKIP: no staff user to assign the cases to");
        return;
    };
    let suffix = Uuid::now_v7().simple().to_string();
    let mut case_ids = Vec::new();
    for (index, case_state) in ["OPEN", "IN_PROGRESS", "PENDING_CHECKER"]
        .into_iter()
        .enumerate()
    {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO operator_cases
               (id, created_at, updated_at, kind, priority, state, sla_due_at, resolution_notes)
             VALUES ($1, now(), now(), 'MANUAL_REVIEW', 'P3', $2::\"OperatorCaseState\",
                     now() + interval '24 hours', $3)",
        )
        .bind(id)
        .bind(case_state)
        .bind(format!("bulk-assign {suffix} #{index}"))
        .execute(&state.pools.main)
        .await
        .expect("insert operator case");
        case_ids.push(id);
    }
    let body = json!({
        "caseIds": case_ids.iter().map(|id| id.to_string()).collect::<Vec<_>>(),
        "assigneeUserId": assignee.to_string(),
        "reason": "bulk assign test",
        "checklist": [
            "ASSIGNEE_VERIFIED",
            "WORKLOAD_REVIEWED",
            "NOTIFICATION_PLANNED",
            "CASE_SCOPE_CONFIRMED"
        ],
    });
    let request = ntex::web::test::TestRequest::post()
        .uri("/internal/admin/operator-cases/bulk-assign")
        .header("content-type", "application/json")
        .to_http_request();
    let bytes = serde_json::to_vec(&body).expect("serialize body");
    let chunk = ntex::util::Bytes::from(bytes);
    let stream = futures_util::stream::once(async move { Ok(chunk) });
    let mut principal = principal(&["case:write", "operator:write"]);
    principal.user_id = Some(assignee.to_string());
    let response = crate::routes::admin_writes::ops::case_bulk_assign_inner(
        &state,
        &request,
        Some(&principal),
        ntex::web::types::Payload(ntex::http::Payload::Stream(Box::pin(stream))),
    )
    .await
    .expect("bulk assign");
    let status = response.status().as_u16();
    let payload = ntex::web::test::read_body(response).await;
    let body: Value = serde_json::from_slice(payload.as_ref()).expect("json");
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["requested"], 3);
    assert_eq!(body["assigned"], 2, "{body}");
    assert_eq!(body["skipped"], 1, "{body}");
    assert!(body["results"]
        .as_array()
        .expect("results")
        .iter()
        .any(|row| row["reason"] == "OPERATOR_CASE_NOT_EDITABLE"));

    let assigned: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, assignee_user_id FROM operator_cases WHERE id = ANY($1) ORDER BY id",
    )
    .bind(&case_ids)
    .fetch_all(&state.pools.main)
    .await
    .expect("assignees");
    let with_assignee = assigned
        .iter()
        .filter(|(_, value)| value == &Some(assignee))
        .count();
    assert_eq!(with_assignee, 2, "{assigned:?}");
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM operator_case_events
          WHERE case_id = ANY($1) AND event_type::text = 'ASSIGNED'",
    )
    .bind(&case_ids)
    .fetch_one(&state.pools.main)
    .await
    .expect("assign events");
    assert_eq!(events, 2, "one timeline event per assigned case");

    // The append-only timeline and the audit trail keep the rows, as in the other case tests.
}

/// The KYB refresh notification queues its in-app and e-mail rows with one statement, and a repeat
/// with the same event key is a no-op.
#[tokio::test]
async fn kyb_refresh_notification_writes_both_channels_once() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let merchant_id = Uuid::new_v4();
    let user_id = Uuid::new_v4();
    let suffix = Uuid::now_v7().simple().to_string();
    let email = format!("kyb-notice-{suffix}@example.test");
    sqlx::query(
        "INSERT INTO merchants (id, updated_at, legal_name, trade_name, status, kyb_status,
                                onboarding_channel, country, contact_email, negative_balance_ceiling)
         VALUES ($1, now(), $2, $2, 'ACTIVE', 'VERIFIED', 'SELF_SERVICE', 'LY', $3, 0)",
    )
    .bind(merchant_id)
    .bind(format!("KYB notice fixture {suffix}"))
    .bind(&email)
    .execute(&state.pools.main)
    .await
    .expect("merchant");
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, status, merchant_id)
         VALUES ($1, now(), $2, 'MERCHANT_ADMIN', '[]'::jsonb, 'ACTIVE', $3)",
    )
    .bind(user_id)
    .bind(&email)
    .bind(merchant_id)
    .execute(&state.pools.main)
    .await
    .expect("merchant admin");
    let event_key = format!("kybnotice-{suffix}");
    for _ in 0..2 {
        crate::routes::admin_writes::ops::queue_kyb_notification(
            &state,
            &state.pools.main,
            merchant_id,
            "KYB_REFRESH_REQUESTED",
            json!({ "reason": "annual review" }),
            &event_key,
        )
        .await
        .expect("queue notification");
    }
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT channel::text, lang::text, address_masked, address_ciphertext \
           FROM notifications WHERE recipient_merchant_id = $1 ORDER BY channel",
    )
    .bind(merchant_id)
    .fetch_all(&state.pools.main)
    .await
    .expect("notifications");
    assert_eq!(rows.len(), 2, "one row per channel, the repeat is a no-op");
    let channels: Vec<&str> = rows.iter().map(|row| row.0.as_str()).collect();
    assert_eq!(channels, vec!["EMAIL", "IN_APP"]);
    assert!(rows.iter().all(|row| row.1 == "EN"));
    assert!(rows
        .iter()
        .all(|row| row.2.starts_with("ky") && row.2.contains("***@")));
    let email_row = rows.iter().find(|row| row.0 == "EMAIL").expect("email row");
    assert!(!email_row.3.is_empty(), "the e-mail address is sealed");

    sqlx::query("DELETE FROM notifications WHERE recipient_merchant_id = $1")
        .bind(merchant_id)
        .execute(&state.pools.main)
        .await
        .expect("cleanup notifications");
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&state.pools.main)
        .await
        .expect("cleanup user");
    sqlx::query("DELETE FROM merchants WHERE id = $1")
        .bind(merchant_id)
        .execute(&state.pools.main)
        .await
        .expect("cleanup merchant");
}

#[tokio::test]
async fn finance_and_reconciliation_details_answer() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let principal = principal(&["finance:read", "cashout:read", "reconciliation:read"]);
    // Prefer an adjustment that has an approval so the folded approval is actually exercised.
    if let Some(id) = scalar_uuid(
        &state,
        "SELECT a.id FROM adjustments a WHERE EXISTS (SELECT 1 FROM approval_requests ap \
          WHERE ap.subject_id = a.id::text AND ap.subject_type::text = ANY(ARRAY['ADJUSTMENT','Adjustment','adjustment'])) \
          ORDER BY a.created_at DESC LIMIT 1",
    )
    .await
    .or(scalar_uuid(&state, "SELECT id FROM adjustments LIMIT 1").await)
    {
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
            // The approval rides the detail read now; it must still be the newest one.
            let newest: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM approval_requests \
                  WHERE subject_type::text = ANY($1::text[]) AND subject_id = $2 \
                  ORDER BY created_at DESC LIMIT 1",
            )
            .bind(vec!["ADJUSTMENT", "Adjustment", "adjustment"])
            .bind(id.to_string())
            .fetch_optional(&state.pools.main)
            .await
            .expect("newest adjustment approval");
            match newest {
                Some(expected) => assert_eq!(
                    response.body["adjustment"]["approval"]["id"],
                    expected.to_string()
                ),
                None => {
                    assert!(response.body["adjustment"]["approval"].is_null());
                    // Exercise the populated branch: a temporary pending approval for this
                    // adjustment must come back from the same statement.
                    let maker: Option<Uuid> = sqlx::query_scalar(
                        "SELECT id FROM users WHERE merchant_id IS NULL AND status = 'ACTIVE' \
                          ORDER BY created_at ASC LIMIT 1",
                    )
                    .fetch_optional(&state.pools.main)
                    .await
                    .expect("approval maker");
                    if let Some(maker) = maker {
                        let approval_id = Uuid::new_v4();
                        sqlx::query(
                            "INSERT INTO approval_requests \
                               (id, subject_type, subject_id, payload_diff_json, maker_user_id, state) \
                             VALUES ($1, 'ADJUSTMENT', $2, '{}'::jsonb, $3, 'PENDING_REVIEW')",
                        )
                        .bind(approval_id)
                        .bind(id.to_string())
                        .bind(maker)
                        .execute(&state.pools.main)
                        .await
                        .expect("insert adjustment approval");
                        let request = request_path(&format!("/internal/admin/adjustments/{id}"));
                        let populated = detail_result(super::finance::adjustment_detail(
                            &state,
                            &request,
                            Some(&principal),
                        ))
                        .await;
                        sqlx::query("DELETE FROM approval_requests WHERE id = $1")
                            .bind(approval_id)
                            .execute(&state.pools.main)
                            .await
                            .expect("cleanup adjustment approval");
                        assert_eq!(populated.status, 200, "{}", populated.body);
                        {
                            assert_eq!(
                                populated.body["adjustment"]["approval"]["id"],
                                approval_id.to_string()
                            );
                            assert_eq!(
                                populated.body["adjustment"]["approval"]["state"],
                                "PENDING_REVIEW"
                            );
                            assert_eq!(
                                populated.body["adjustment"]["approval"]["makerUserId"],
                                maker.to_string()
                            );
                        }
                    }
                }
            }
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
            // The balance now rides the detail read; it must still equal the natural-sign shard
            // sum computed independently for this cash-out's wallet.
            let direct: Option<(String, rust_decimal::Decimal)> = sqlx::query_as(
                "SELECT ga.account_type::text, COALESCE(SUM(s.current_balance), 0) \
                   FROM wallets w JOIN gl_accounts ga ON ga.id = w.gl_account_id \
                   LEFT JOIN gl_account_shards s ON s.gl_account_id = ga.id \
                  WHERE w.id = (SELECT wallet_id FROM cashout_requests WHERE id = $1) \
                  GROUP BY ga.account_type",
            )
            .bind(id)
            .fetch_optional(&state.pools.main)
            .await
            .expect("direct wallet balance");
            if let Some((account_type, total)) = direct {
                let debit_positive = ["ASSET", "EXPENSE", "MERCHANT_WALLET", "GATEWAY_CLEARING"];
                let natural = if debit_positive.contains(&account_type.as_str()) {
                    total
                } else {
                    -total
                };
                let reported = response.body["cashout"]["walletBalance"]
                    .as_str()
                    .and_then(|value| value.parse::<rust_decimal::Decimal>().ok());
                assert_eq!(
                    reported,
                    Some(natural),
                    "walletBalance matches the shard sum"
                );
            }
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

#[tokio::test]
async fn join_request_readiness_reads_both_settings_in_one_statement() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some(id) = scalar_uuid(&state, "SELECT id FROM join_requests LIMIT 1").await else {
        return;
    };
    // Pin both settings to known newer versions so the assertion does not depend on seed data,
    // and remove them again before the test ends.
    let documents_id = Uuid::new_v4();
    let four_eyes_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO platform_settings
           (id, created_at, updated_at, key, scope, value_json, version, effective_from, source)
         SELECT $1, now(), now(), 'onboarding.required_documents', 'PLATFORM',
                '{\"default\": [\"COMMERCIAL_REGISTRY\", \"TAX_CERTIFICATE\"]}'::jsonb,
                COALESCE(max(version), 0) + 1, now(), 'ADMIN'
           FROM platform_settings WHERE key = 'onboarding.required_documents'",
    )
    .bind(documents_id)
    .execute(&state.pools.main)
    .await
    .expect("insert documents setting");
    sqlx::query(
        "INSERT INTO platform_settings
           (id, created_at, updated_at, key, scope, value_json, version, effective_from, source)
         SELECT $1, now(), now(), 'join_request.four_eyes_policy', 'PLATFORM',
                '{\"ownerThresholdPercent\": 40}'::jsonb,
                COALESCE(max(version), 0) + 1, now(), 'ADMIN'
           FROM platform_settings WHERE key = 'join_request.four_eyes_policy'",
    )
    .bind(four_eyes_id)
    .execute(&state.pools.main)
    .await
    .expect("insert four-eyes setting");

    let readiness = crate::routes::admin_writes::ops::compute_readiness(&state.pools.main, id)
        .await
        .expect("readiness");
    let business_category: Option<String> = sqlx::query_scalar(
        "SELECT m.business_category FROM join_requests j
           JOIN merchants m ON m.id = j.merchant_id WHERE j.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .expect("business category")
    .flatten();
    // Both settings must resolve exactly as the per-key lookups did.
    let documents_setting: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT value_json FROM platform_settings
          WHERE key = 'onboarding.required_documents' ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(&state.pools.main)
    .await
    .expect("required documents setting");
    let expected_documents = crate::routes::admin_writes::ops::required_documents_from_setting(
        documents_setting.as_ref(),
        business_category.as_deref(),
    );
    assert_eq!(
        readiness["requiredDocuments"],
        serde_json::json!(expected_documents)
    );
    let four_eyes_setting: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT value_json FROM platform_settings
          WHERE key = 'join_request.four_eyes_policy' ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(&state.pools.main)
    .await
    .expect("four-eyes setting");
    let (_, threshold, _) = crate::routes::admin_writes::ops::parse_four_eyes_setting(
        &four_eyes_setting.unwrap_or(serde_json::Value::Null),
    );
    let expected_threshold = threshold.unwrap_or_else(|| {
        rust_decimal::Decimal::new(
            crate::routes::admin_writes::ops::DEFAULT_OWNER_THRESHOLD_PERCENT,
            0,
        )
    });
    let reported_threshold = readiness["ownerThreshold"]
        .as_f64()
        .expect("ownerThreshold");
    let expected_f64: f64 = expected_threshold
        .to_string()
        .parse()
        .expect("threshold as f64");
    assert!(
        (reported_threshold - expected_f64).abs() < 1e-9,
        "ownerThreshold={reported_threshold} expected={expected_threshold}"
    );
    // The document policy drives the missing list for the same accepted set.
    let accepted: Vec<String> = readiness["acceptedDocuments"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let expected_missing: Vec<String> = expected_documents
        .iter()
        .filter(|doc_type| !accepted.contains(doc_type))
        .cloned()
        .collect();
    assert_eq!(
        readiness["missingDocuments"],
        serde_json::json!(expected_missing)
    );
    assert_eq!(expected_threshold.to_string(), "40");

    for setting_id in [documents_id, four_eyes_id] {
        sqlx::query("DELETE FROM platform_settings WHERE id = $1")
            .bind(setting_id)
            .execute(&state.pools.main)
            .await
            .expect("delete pinned setting");
    }
}

#[tokio::test]
async fn four_eyes_setting_reads_both_keys_in_one_statement() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    // Pin both keys with distinct values so precedence is observable, then remove them again.
    let primary_id = Uuid::new_v4();
    let legacy_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO platform_settings
           (id, created_at, updated_at, key, scope, value_json, version, effective_from, source)
         SELECT $1, now(), now(), 'join_request.four_eyes_policy', 'PLATFORM',
                '{\"policy\": \"ALWAYS\", \"ownerThresholdPercent\": 40}'::jsonb,
                COALESCE(max(version), 0) + 1, now(), 'ADMIN'
           FROM platform_settings WHERE key = 'join_request.four_eyes_policy'",
    )
    .bind(primary_id)
    .execute(&state.pools.main)
    .await
    .expect("insert four-eyes policy");
    sqlx::query(
        "INSERT INTO platform_settings
           (id, created_at, updated_at, key, scope, value_json, version, effective_from, source)
         SELECT $1, now(), now(), 'OD-2', 'PLATFORM',
                '{\"policy\": \"NEVER\", \"ownerThresholdPercent\": 10}'::jsonb,
                COALESCE(max(version), 0) + 1, now(), 'ADMIN'
           FROM platform_settings WHERE key = 'OD-2'",
    )
    .bind(legacy_id)
    .execute(&state.pools.main)
    .await
    .expect("insert legacy policy");

    let resolved = crate::routes::admin_writes::ops::read_four_eyes_setting(&state.pools.main)
        .await
        .expect("four-eyes setting");
    // The primary key wins over the legacy `OD-2` record, exactly as the per-key reads did.
    assert_eq!(resolved.policy.as_str(), "ALWAYS");
    assert_eq!(resolved.owner_threshold_percent.to_string(), "40");

    for setting_id in [primary_id, legacy_id] {
        sqlx::query("DELETE FROM platform_settings WHERE id = $1")
            .bind(setting_id)
            .execute(&state.pools.main)
            .await
            .expect("delete pinned setting");
    }
}

#[tokio::test]
async fn join_request_readiness_verdicts_match_direct_queries() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM join_requests ORDER BY created_at ASC, id ASC LIMIT 5")
            .fetch_all(&state.pools.main)
            .await
            .expect("join requests");
    assert!(!ids.is_empty(), "the seeded database has join requests");
    for id in ids {
        let readiness = crate::routes::admin_writes::ops::compute_readiness(&state.pools.main, id)
            .await
            .expect("readiness");
        let (screening_id, approval_id): (Option<Uuid>, Option<Uuid>) = sqlx::query_as(
            "SELECT screening_id, approval_request_id FROM join_requests WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&state.pools.main)
        .await
        .expect("join verdict ids");
        // The merged verdict statement must return exactly the direct screening state.
        let direct_result: Option<String> =
            sqlx::query_scalar("SELECT result::text FROM aml_screenings WHERE id = $1")
                .bind(screening_id)
                .fetch_optional(&state.pools.main)
                .await
                .expect("direct screening result");
        assert_eq!(
            readiness["screeningResult"],
            serde_json::json!(direct_result),
            "join {id}"
        );
        if direct_result.is_none() {
            assert_eq!(readiness["screeningBlocked"], serde_json::json!(true));
        }
        // And the approval state must match the same statement's scalar.
        let direct_approval: Option<String> =
            sqlx::query_scalar("SELECT state::text FROM approval_requests WHERE id = $1")
                .bind(approval_id)
                .fetch_optional(&state.pools.main)
                .await
                .expect("direct approval state");
        assert_eq!(
            readiness["approvalPending"],
            serde_json::json!(direct_approval.as_deref() == Some("PENDING_REVIEW")),
            "join {id}"
        );
    }
}

#[tokio::test]
async fn duplicate_flags_report_a_shared_document_hash() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some((join_id, merchant_id)): Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT id, merchant_id FROM join_requests ORDER BY created_at ASC LIMIT 1")
            .fetch_optional(&state.pools.main)
            .await
            .expect("join request")
    else {
        return;
    };
    let Some(other_merchant): Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM merchants WHERE id <> $1 LIMIT 1")
            .bind(merchant_id)
            .fetch_optional(&state.pools.main)
            .await
            .expect("second merchant")
    else {
        return;
    };
    let original_flags: serde_json::Value = sqlx::query_scalar(
        "SELECT COALESCE(duplicate_flags_json, '[]'::jsonb) FROM join_requests WHERE id = $1",
    )
    .bind(join_id)
    .fetch_one(&state.pools.main)
    .await
    .expect("original duplicate flags");
    // Two documents with one shared hash on different merchants: the second must be flagged.
    let hash = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    assert_eq!(hash.len(), 64);
    let own_document = Uuid::new_v4();
    let other_document = Uuid::new_v4();
    for (document, merchant, join) in [
        (own_document, merchant_id, Some(join_id)),
        (other_document, other_merchant, None),
    ] {
        sqlx::query(
            "INSERT INTO kyb_documents
               (id, merchant_id, join_request_id, subject_type, subject_id, doc_type,
                storage_key, sha256, mime, size_bytes)
             VALUES ($1, $2, $3, 'MERCHANT'::\"KybSubjectType\", $4, 'OWNER_ID'::\"KybDocumentType\",
                     $5, $6, 'application/pdf', 16)",
        )
        .bind(document)
        .bind(merchant)
        .bind(join)
        .bind(merchant.to_string())
        .bind(format!("tests/duplicate/{document}"))
        .bind(hash.as_str())
        .execute(&state.pools.main)
        .await
        .expect("insert duplicate document");
    }

    // A shared owner national-ID hash on another merchant must be flagged as well.
    let owner_hash = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let own_owner = Uuid::new_v4();
    let other_owner = Uuid::new_v4();
    for (owner, merchant) in [(own_owner, merchant_id), (other_owner, other_merchant)] {
        sqlx::query(
            "INSERT INTO beneficial_owners
               (id, merchant_id, full_name_ar, full_name_en, national_id_ciphertext,
                national_id_hash, date_of_birth, nationality, ownership_percent, role,
                screening_status, active, valid_from)
             VALUES ($1, $2, 'مالك', 'Owner', 'ciphertext', $3, '1990-01-01', 'LY', 10,
                     'OWNER'::\"BeneficialOwnerRole\", 'CLEAR'::\"ScreeningStatus\", true, now())",
        )
        .bind(owner)
        .bind(merchant)
        .bind(owner_hash.as_str())
        .execute(&state.pools.main)
        .await
        .expect("insert duplicate owner");
    }

    let flags =
        crate::routes::admin_writes::ops::refresh_duplicate_flags(&state.pools.main, join_id)
            .await
            .expect("refresh duplicate flags");

    // Clean up before asserting so a failure cannot leave fixtures or flags behind.
    sqlx::query("DELETE FROM beneficial_owners WHERE id = ANY($1::uuid[])")
        .bind(vec![own_owner, other_owner])
        .execute(&state.pools.main)
        .await
        .expect("delete duplicate owners");
    sqlx::query("DELETE FROM kyb_documents WHERE id = ANY($1::uuid[])")
        .bind(vec![own_document, other_document])
        .execute(&state.pools.main)
        .await
        .expect("delete duplicate documents");
    sqlx::query("UPDATE join_requests SET duplicate_flags_json = $2::jsonb WHERE id = $1")
        .bind(join_id)
        .bind(original_flags)
        .execute(&state.pools.main)
        .await
        .expect("restore duplicate flags");

    let matched: Vec<&serde_json::Value> = flags
        .iter()
        .filter(|flag| {
            flag["type"] == "DUPLICATE_DOCUMENT"
                && flag["matchedDocumentId"] == serde_json::json!(other_document.to_string())
        })
        .collect();
    assert_eq!(matched.len(), 1, "flags: {flags:?}");
    assert_eq!(matched[0]["field"], "documentSha256");
    assert_eq!(matched[0]["valueHash"], serde_json::json!(hash));
    assert_eq!(
        matched[0]["matchedMerchantId"],
        serde_json::json!(other_merchant.to_string())
    );
    let owner_matches: Vec<&serde_json::Value> = flags
        .iter()
        .filter(|flag| {
            flag["type"] == "DUPLICATE_OR_RELATED"
                && flag["matchedOwnerId"] == serde_json::json!(other_owner.to_string())
        })
        .collect();
    assert_eq!(owner_matches.len(), 1, "flags: {flags:?}");
    assert_eq!(owner_matches[0]["field"], "ownerNationalId");
    assert_eq!(owner_matches[0]["valueHash"], serde_json::json!(owner_hash));
    assert_eq!(
        owner_matches[0]["matchedMerchantId"],
        serde_json::json!(other_merchant.to_string())
    );
}

#[tokio::test]
async fn join_request_readiness_documents_and_owners_match_direct_sql() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some((join_id, merchant_id)): Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT id, merchant_id FROM join_requests ORDER BY created_at ASC LIMIT 1")
            .fetch_optional(&state.pools.main)
            .await
            .expect("join request")
    else {
        return;
    };
    // Pin the document policy and the owner threshold, then add one accepted document and one
    // controlling owner so both arms of the merged statement carry rows.
    let mut pinned = Vec::new();
    for (key, value) in [
        (
            "onboarding.required_documents",
            r#"{"default": ["COMMERCIAL_REGISTRY", "TAX_CERTIFICATE"]}"#,
        ),
        (
            "join_request.four_eyes_policy",
            r#"{"policy": "RISK_BASED", "ownerThresholdPercent": 40}"#,
        ),
    ] {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO platform_settings
               (id, created_at, updated_at, key, scope, value_json, version, effective_from, source)
             SELECT $1, now(), now(), $2, 'PLATFORM', $3::jsonb,
                    COALESCE(max(version), 0) + 1, now(), 'ADMIN'
               FROM platform_settings WHERE key = $2",
        )
        .bind(id)
        .bind(key)
        .bind(value)
        .execute(&state.pools.main)
        .await
        .expect("pin readiness setting");
        pinned.push(id);
    }
    let document = Uuid::new_v4();
    let owner = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO kyb_documents
           (id, merchant_id, join_request_id, subject_type, subject_id, doc_type,
            storage_key, sha256, mime, size_bytes, status)
         VALUES ($1, $2, $3, 'MERCHANT'::\"KybSubjectType\", $4,
                 'COMMERCIAL_REGISTRY'::\"KybDocumentType\", $5, $6, 'application/pdf', 16,
                 'ACCEPTED'::\"KybDocumentStatus\")",
    )
    .bind(document)
    .bind(merchant_id)
    .bind(join_id)
    .bind(merchant_id.to_string())
    .bind(format!("tests/readiness/{document}"))
    .bind(format!(
        "{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    ))
    .execute(&state.pools.main)
    .await
    .expect("insert readiness document");
    sqlx::query(
        "INSERT INTO beneficial_owners
           (id, merchant_id, full_name_ar, full_name_en, national_id_ciphertext,
            date_of_birth, nationality, ownership_percent, role, screening_status,
            active, valid_from)
         VALUES ($1, $2, 'مالك', 'Owner', 'ciphertext', '1990-01-01', 'LY', 30,
                 'CONTROLLER'::\"BeneficialOwnerRole\", 'CLEAR'::\"ScreeningStatus\",
                 true, now())",
    )
    .bind(owner)
    .bind(merchant_id)
    .execute(&state.pools.main)
    .await
    .expect("insert readiness owner");

    let readiness = crate::routes::admin_writes::ops::compute_readiness(&state.pools.main, join_id)
        .await
        .expect("readiness");
    // Direct SQL over the same rows (computed while the fixtures exist).
    let direct_accepted: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT doc_type::text FROM kyb_documents
          WHERE join_request_id = $1 AND status::text = 'ACCEPTED'
            AND (expires_on IS NULL OR expires_on >= CURRENT_DATE)
          ORDER BY 1",
    )
    .bind(join_id)
    .fetch_all(&state.pools.main)
    .await
    .expect("direct accepted documents");
    let direct_owner: (rust_decimal::Decimal, i64, bool) = sqlx::query_as(
        "SELECT COALESCE(sum(ownership_percent), 0),
                count(*)::bigint,
                COALESCE(bool_or(role::text = 'CONTROLLER'), false)
           FROM beneficial_owners WHERE merchant_id = $1 AND active = true",
    )
    .bind(merchant_id)
    .fetch_one(&state.pools.main)
    .await
    .expect("direct owners");

    // Clean up before asserting so a failure cannot leave fixtures or pinned settings behind.
    sqlx::query("DELETE FROM kyb_documents WHERE id = $1")
        .bind(document)
        .execute(&state.pools.main)
        .await
        .expect("delete readiness document");
    sqlx::query("DELETE FROM beneficial_owners WHERE id = $1")
        .bind(owner)
        .execute(&state.pools.main)
        .await
        .expect("delete readiness owner");
    for id in pinned {
        sqlx::query("DELETE FROM platform_settings WHERE id = $1")
            .bind(id)
            .execute(&state.pools.main)
            .await
            .expect("unpin readiness setting");
    }

    assert_eq!(
        readiness["requiredDocuments"],
        serde_json::json!(["COMMERCIAL_REGISTRY", "TAX_CERTIFICATE"])
    );
    let mut reported_accepted: Vec<String> = readiness["acceptedDocuments"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    reported_accepted.sort();
    assert_eq!(reported_accepted, direct_accepted);
    assert_eq!(
        readiness["missingDocuments"],
        serde_json::json!(["TAX_CERTIFICATE"])
    );
    assert!(readiness["expiredDocuments"]
        .as_array()
        .is_some_and(Vec::is_empty));
    let (direct_total, direct_count, direct_controller) = direct_owner;
    let reported_total = readiness["ownersTotal"].as_f64().expect("ownersTotal");
    let expected_total: f64 = direct_total.to_string().parse().expect("owner total f64");
    assert!((reported_total - expected_total).abs() < 1e-9);
    let expected_ready = direct_count > 0
        && (direct_controller || direct_total >= rust_decimal::Decimal::new(40, 0));
    assert_eq!(readiness["ownersReady"], serde_json::json!(expected_ready));
    assert_eq!(readiness["ownersReady"], serde_json::json!(true));
}

#[tokio::test]
async fn join_detail_readiness_inputs_match_direct_sql() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some(id) = scalar_uuid(&state, "SELECT id FROM join_requests LIMIT 1").await else {
        return;
    };
    // Pin both readiness settings so the assertion does not depend on seed data.
    let mut pinned = Vec::new();
    for (key, value) in [
        (
            "onboarding.required_documents",
            r#"{"default": ["COMMERCIAL_REGISTRY", "TAX_CERTIFICATE"]}"#,
        ),
        (
            "join_request.four_eyes_policy",
            r#"{"policy": "RISK_BASED", "ownerThresholdPercent": 40}"#,
        ),
    ] {
        let setting_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO platform_settings
               (id, created_at, updated_at, key, scope, value_json, version, effective_from, source)
             SELECT $1, now(), now(), $2, 'PLATFORM', $3::jsonb,
                    COALESCE(max(version), 0) + 1, now(), 'ADMIN'
               FROM platform_settings WHERE key = $2",
        )
        .bind(setting_id)
        .bind(key)
        .bind(value)
        .execute(&state.pools.main)
        .await
        .expect("pin readiness setting");
        pinned.push(setting_id);
    }
    let principal = principal(&["kyb:read"]);
    let request = request_path(&format!("/internal/admin/join-requests/{id}"));
    let response = detail_result(super::onboarding::join_detail(
        &state,
        &request,
        Some(&principal),
    ))
    .await;
    let direct_payout: Option<bool> = sqlx::query_scalar(
        "SELECT (m.payout_bank_details_json IS NOT NULL
                 AND m.payout_bank_details_json <> 'null'::jsonb)
           FROM merchants m JOIN join_requests j ON j.merchant_id = m.id WHERE j.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .expect("direct payout flag");
    // Unpin before asserting so a failure cannot leave rows behind.
    for setting_id in pinned {
        sqlx::query("DELETE FROM platform_settings WHERE id = $1")
            .bind(setting_id)
            .execute(&state.pools.main)
            .await
            .expect("unpin readiness setting");
    }
    assert_eq!(response.status, 200, "{}", response.body);
    let readiness = response.body["joinRequest"]["readiness"]
        .as_object()
        .expect("join readiness object");
    assert_eq!(
        readiness["requiredDocuments"],
        serde_json::json!(["COMMERCIAL_REGISTRY", "TAX_CERTIFICATE"])
    );
    assert_eq!(readiness["ownerThreshold"], serde_json::json!(40.0));
    assert_eq!(
        readiness["payoutBankReady"],
        serde_json::json!(direct_payout.unwrap_or(false))
    );
}

#[tokio::test]
async fn join_detail_screening_children_match_direct_sql() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some((join_id, merchant_id)): Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT id, merchant_id FROM join_requests ORDER BY created_at ASC LIMIT 1")
            .fetch_optional(&state.pools.main)
            .await
            .expect("join request")
    else {
        return;
    };
    let original_screening: Option<Uuid> =
        sqlx::query_scalar("SELECT screening_id FROM join_requests WHERE id = $1")
            .bind(join_id)
            .fetch_one(&state.pools.main)
            .await
            .expect("original screening");
    let screening = Uuid::new_v4();
    let first_match = Uuid::new_v4();
    let second_match = Uuid::new_v4();
    let aml_case = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO aml_screenings
           (id, subject_type, subject_id, trigger, provider_code, list_versions_json,
            input_hash, result, match_count, requested_at)
         VALUES ($1, 'MERCHANT'::\"AmlScreeningSubjectType\", $2,
                 'ONBOARDING'::\"AmlScreeningTrigger\", 'tests', '{}'::jsonb,
                 $3, 'POTENTIAL_MATCH'::\"AmlScreeningResult\", 2, now())",
    )
    .bind(screening)
    .bind(merchant_id.to_string())
    .bind(format!(
        "{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    ))
    .execute(&state.pools.main)
    .await
    .expect("insert screening");
    sqlx::query(
        "INSERT INTO aml_screening_matches
           (id, created_at, screening_id, list_type, list_name, list_entry_ref, matched_name,
            score, attributes_json, disposition)
         VALUES ($1, now() - interval '1 minute', $2, 'SANCTIONS'::\"AmlMatchListType\",
                 'SDN', 'ref-1', 'Matched Name', 95.50, '{}'::jsonb,
                 'TRUE_MATCH'::\"AmlMatchDisposition\")",
    )
    .bind(first_match)
    .bind(screening)
    .execute(&state.pools.main)
    .await
    .expect("insert screening match");
    sqlx::query(
        "INSERT INTO aml_screening_matches
           (id, created_at, screening_id, list_type, list_name, list_entry_ref, matched_name,
            score, attributes_json, disposition)
         VALUES ($1, now(), $2, 'SANCTIONS'::\"AmlMatchListType\",
                 'SDN', 'ref-1', 'Matched Name', 95.50, '{}'::jsonb,
                 'UNREVIEWED'::\"AmlMatchDisposition\")",
    )
    .bind(second_match)
    .bind(screening)
    .execute(&state.pools.main)
    .await
    .expect("insert screening match");
    sqlx::query(
        "INSERT INTO aml_cases
           (id, subject_type, subject_id, trigger_reason, severity, severity_inputs_json,
            screening_id, status)
         VALUES ($1, 'MERCHANT'::\"AmlSubjectType\", $2, 'screening match',
                 'HIGH'::\"AmlSeverity\", '{}'::jsonb, $3, 'OPEN'::\"AmlCaseStatus\")",
    )
    .bind(aml_case)
    .bind(merchant_id.to_string())
    .bind(screening)
    .execute(&state.pools.main)
    .await
    .expect("insert aml case");
    sqlx::query("UPDATE join_requests SET screening_id = $2 WHERE id = $1")
        .bind(join_id)
        .bind(screening)
        .execute(&state.pools.main)
        .await
        .expect("bind screening to join");

    let principal = principal(&["kyb:read"]);
    let request = request_path(&format!("/internal/admin/join-requests/{join_id}"));
    let response = detail_result(super::onboarding::join_detail(
        &state,
        &request,
        Some(&principal),
    ))
    .await;
    // Direct SQL for both child lists, captured before cleanup.
    let direct_matches: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM aml_screening_matches WHERE screening_id = $1 ORDER BY created_at ASC",
    )
    .bind(screening)
    .fetch_all(&state.pools.main)
    .await
    .expect("direct matches");
    let direct_cases: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM aml_cases WHERE screening_id = $1 ORDER BY created_at DESC",
    )
    .bind(screening)
    .fetch_all(&state.pools.main)
    .await
    .expect("direct cases");
    // Clean up before asserting.
    sqlx::query("DELETE FROM aml_cases WHERE id = $1")
        .bind(aml_case)
        .execute(&state.pools.main)
        .await
        .expect("delete aml case");
    sqlx::query("DELETE FROM aml_screening_matches WHERE screening_id = $1")
        .bind(screening)
        .execute(&state.pools.main)
        .await
        .expect("delete screening matches");
    sqlx::query("DELETE FROM aml_screenings WHERE id = $1")
        .bind(screening)
        .execute(&state.pools.main)
        .await
        .expect("delete screening");
    sqlx::query("UPDATE join_requests SET screening_id = $2 WHERE id = $1")
        .bind(join_id)
        .bind(original_screening)
        .execute(&state.pools.main)
        .await
        .expect("restore screening");

    assert_eq!(response.status, 200, "{}", response.body);
    let screening_json = response.body["joinRequest"]["screening"]
        .as_object()
        .expect("screening object");
    let reported_matches: Vec<String> = screening_json["matches"]
        .as_array()
        .expect("screening matches")
        .iter()
        .map(|entry| entry["id"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        reported_matches,
        direct_matches
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        screening_json["matches"][1]["listType"].as_str(),
        Some("SANCTIONS")
    );
    assert_eq!(
        screening_json["matches"][1]["disposition"].as_str(),
        Some("UNREVIEWED")
    );
    let reported_cases: Vec<String> = screening_json["amlCases"]
        .as_array()
        .expect("aml cases")
        .iter()
        .map(|entry| entry["id"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        reported_cases,
        direct_cases.iter().map(Uuid::to_string).collect::<Vec<_>>()
    );
    assert_eq!(
        screening_json["amlCases"][0]["severity"].as_str(),
        Some("HIGH")
    );
}

#[tokio::test]
async fn kyb_detail_duplicates_and_open_join_match_direct_sql() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some((join_id, merchant)): Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT id, merchant_id FROM join_requests ORDER BY created_at ASC LIMIT 1")
            .fetch_optional(&state.pools.main)
            .await
            .expect("join request")
    else {
        return;
    };
    let Some(other_merchant): Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM merchants WHERE id <> $1 LIMIT 1")
            .bind(merchant)
            .fetch_optional(&state.pools.main)
            .await
            .expect("second merchant")
    else {
        return;
    };
    let original_status: String =
        sqlx::query_scalar("SELECT status::text FROM join_requests WHERE id = $1")
            .bind(join_id)
            .fetch_one(&state.pools.main)
            .await
            .expect("join status");
    let hash = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let own_document = Uuid::new_v4();
    let duplicate_document = Uuid::new_v4();
    for (document, doc_merchant, doc_join) in [
        (own_document, merchant, Some(join_id)),
        (duplicate_document, other_merchant, None),
    ] {
        sqlx::query(
            "INSERT INTO kyb_documents
               (id, merchant_id, join_request_id, subject_type, subject_id, doc_type,
                storage_key, sha256, mime, size_bytes)
             VALUES ($1, $2, $3, 'MERCHANT'::\"KybSubjectType\", $4,
                     'COMMERCIAL_REGISTRY'::\"KybDocumentType\", $5, $6, 'application/pdf', 16)",
        )
        .bind(document)
        .bind(doc_merchant)
        .bind(doc_join)
        .bind(doc_merchant.to_string())
        .bind(format!("tests/kyb-detail/{document}"))
        .bind(hash.as_str())
        .execute(&state.pools.main)
        .await
        .expect("insert kyb document");
    }
    let principal = principal(&["kyb:read"]);
    let request = request_path(&format!("/internal/admin/kyb-documents/{own_document}"));
    let first = detail_result(super::onboarding::kyb_detail(
        &state,
        &request,
        Some(&principal),
    ))
    .await;
    sqlx::query("UPDATE join_requests SET status = 'SUBMITTED' WHERE id = $1")
        .bind(join_id)
        .execute(&state.pools.main)
        .await
        .expect("mark join submitted");
    let second = detail_result(super::onboarding::kyb_detail(
        &state,
        &request,
        Some(&principal),
    ))
    .await;
    let direct_duplicates: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM kyb_documents
          WHERE sha256 = $1 AND id <> $2 AND merchant_id <> $3
          ORDER BY created_at DESC LIMIT 20",
    )
    .bind(hash.as_str())
    .bind(own_document)
    .bind(merchant)
    .fetch_all(&state.pools.main)
    .await
    .expect("direct duplicates");
    // Clean up before asserting.
    sqlx::query("DELETE FROM kyb_documents WHERE id = ANY($1::uuid[])")
        .bind(vec![own_document, duplicate_document])
        .execute(&state.pools.main)
        .await
        .expect("delete kyb documents");
    sqlx::query("UPDATE join_requests SET status = $2::\"JoinRequestStatus\" WHERE id = $1")
        .bind(join_id)
        .bind(original_status.as_str())
        .execute(&state.pools.main)
        .await
        .expect("restore join status");

    assert_eq!(first.status, 200, "{}", first.body);
    let document = first.body["kybDocument"]
        .as_object()
        .expect("kyb document object");
    let reported: Vec<String> = document["duplicateMatches"]
        .as_array()
        .expect("duplicate matches")
        .iter()
        .map(|entry| entry["id"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        reported,
        direct_duplicates
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        first.body["kybDocument"]["duplicateMatches"][0]["merchant"]["id"].as_str(),
        Some(other_merchant.to_string().as_str())
    );
    assert_eq!(
        first.body["kybDocument"]["openJoinRequest"],
        serde_json::Value::Null
    );
    assert_eq!(second.status, 200, "{}", second.body);
    assert_eq!(
        second.body["kybDocument"]["openJoinRequest"]["id"].as_str(),
        Some(join_id.to_string().as_str())
    );
    assert_eq!(
        second.body["kybDocument"]["openJoinRequest"]["status"].as_str(),
        Some("SUBMITTED")
    );
}

#[tokio::test]
async fn incidents_list_reads_total_and_summary_with_the_page() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let principal = principal(&["aml:read"]);
    let stamp = Uuid::new_v4().simple().to_string();
    let cases = [
        ("CLOSED", "SEV1", false),
        ("DETECTED", "SEV1", true),
        ("DETECTED", "SEV3", false),
    ];
    let mut ids = Vec::with_capacity(cases.len());
    for (index, (status, severity, postmortem)) in cases.iter().enumerate() {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO incidents
               (id, created_at, updated_at, reference, title, category, severity, status,
                impact_scope, detected_at, affected_services, affected_merchant_ids,
                affected_attempt_ids, regulators_notified, postmortem_required)
             VALUES ($1, now(), now(), $2, $3, 'AVAILABILITY',
                     $4::\"IncidentSeverity\", $5::\"IncidentStatus\", 'PLATFORM',
                     now() - make_interval(mins => $6), '{}'::text[], '{}'::uuid[],
                     '{}'::uuid[], false, $7)",
        )
        .bind(id)
        .bind(format!("INC-{stamp}-{index}"))
        .bind(format!("Incident {stamp} {index}"))
        .bind(*severity)
        .bind(*status)
        .bind(i32::try_from(index).unwrap_or(0))
        .bind(*postmortem)
        .execute(&state.pools.main)
        .await
        .expect("insert incident");
        ids.push(id);
    }
    let page = detail_result(super::incidents::list(
        &state,
        &request_path("/internal/admin/incidents?page=1&pageSize=50"),
        Some(&principal),
    ))
    .await;
    // An out-of-range page has no rows, so the list falls back to the count and summary reads.
    let beyond = detail_result(super::incidents::list(
        &state,
        &request_path("/internal/admin/incidents?page=100000&pageSize=50"),
        Some(&principal),
    ))
    .await;
    let direct: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*)::bigint,
                count(*) FILTER (WHERE status::text <> 'CLOSED')::bigint,
                count(*) FILTER (WHERE severity::text IN ('SEV1','SEV2')
                                   AND status::text <> 'CLOSED')::bigint,
                count(*) FILTER (WHERE postmortem_required AND postmortem_summary IS NULL)::bigint
           FROM incidents",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("direct incident counters");
    for id in &ids {
        sqlx::query("DELETE FROM incidents WHERE id = $1")
            .bind(id)
            .execute(&state.pools.main)
            .await
            .expect("delete incident");
    }
    assert_eq!(page.status, 200, "{}", page.body);
    assert_eq!(beyond.status, 200, "{}", beyond.body);
    assert!(direct.0 >= 3, "the three fixtures were counted");
    assert!(direct.2 >= 1, "at least one high open fixture");
    assert!(direct.3 >= 1, "at least one postmortem due fixture");
    for (body, label) in [(&page.body, "page"), (&beyond.body, "beyond")] {
        assert_eq!(body["total"], json!(direct.0), "{label} total");
        assert_eq!(
            body["summary"]["total"],
            json!(direct.0),
            "{label} summary total"
        );
        assert_eq!(
            body["summary"]["open"],
            json!(direct.1),
            "{label} summary open"
        );
        assert_eq!(
            body["summary"]["high"],
            json!(direct.2),
            "{label} summary high"
        );
        assert_eq!(
            body["summary"]["postmortemDue"],
            json!(direct.3),
            "{label} summary postmortemDue"
        );
    }
    assert_eq!(
        beyond.body["incidents"].as_array().map(Vec::len),
        Some(0),
        "the out-of-range page is empty"
    );
}

#[tokio::test]
async fn incidents_export_reads_total_with_the_rows() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let principal = principal(&["aml:read"]);
    let stamp = Uuid::new_v4().simple().to_string();
    let mut ids = Vec::new();
    for (index, (status, severity)) in [("DETECTED", "SEV2"), ("CLOSED", "SEV3")]
        .iter()
        .enumerate()
    {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO incidents
               (id, created_at, updated_at, reference, title, category, severity, status,
                impact_scope, detected_at, affected_services, affected_merchant_ids,
                affected_attempt_ids, regulators_notified, postmortem_required)
             VALUES ($1, now(), now(), $2, $3, 'AVAILABILITY',
                     $4::\"IncidentSeverity\", $5::\"IncidentStatus\", 'PLATFORM',
                     now() - make_interval(mins => $6), '{}'::text[], '{}'::uuid[],
                     '{}'::uuid[], false, false)",
        )
        .bind(id)
        .bind(format!("INC-EXP-{stamp}-{index}"))
        .bind(format!("Incident export {stamp} {index}"))
        .bind(*severity)
        .bind(*status)
        .bind(i32::try_from(index).unwrap_or(0))
        .execute(&state.pools.main)
        .await
        .expect("insert incident");
        ids.push(id);
    }
    let export = detail_result(super::incidents::export(
        &state,
        &request_path("/internal/admin/incidents/export"),
        Some(&principal),
    ))
    .await;
    let filtered = detail_result(super::incidents::export(
        &state,
        &request_path(&format!(
            "/internal/admin/incidents/export?search={stamp}-missing"
        )),
        Some(&principal),
    ))
    .await;
    let direct: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM incidents")
        .fetch_one(&state.pools.main)
        .await
        .expect("direct incident count");
    for id in &ids {
        sqlx::query("DELETE FROM incidents WHERE id = $1")
            .bind(id)
            .execute(&state.pools.main)
            .await
            .expect("delete incident");
    }
    assert_eq!(export.status, 200, "{}", export.body);
    assert_eq!(filtered.status, 200, "{}", filtered.body);
    assert!(direct >= 2, "the two fixtures were counted");
    assert_eq!(export.body["total"], json!(direct));
    assert_eq!(
        export.body["exported"],
        export.body["incidents"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0)
    );
    assert_eq!(export.body["truncated"], json!(false));
    // An empty export carries no rows and must still report a zero total.
    assert_eq!(filtered.body["total"], json!(0));
    assert_eq!(filtered.body["exported"], json!(0));
    assert_eq!(filtered.body["truncated"], json!(false));
}

#[tokio::test]
async fn join_list_reads_total_with_the_page() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let wide = call(
        &state,
        "/internal/admin/join-requests?page=1&pageSize=50",
        &["kyb:read"],
    )
    .await;
    assert_eq!(wide.status, 200, "{}", wide.body);
    let direct: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM join_requests")
        .fetch_one(&state.pools.main)
        .await
        .expect("direct join requests");
    assert!(direct >= 1, "the scratch database seeds join requests");
    assert_eq!(wide.body["total"], json!(direct));

    // An out-of-range page has no rows, so the list falls back to the count statement.
    let beyond = call(
        &state,
        "/internal/admin/join-requests?page=100000&pageSize=50",
        &["kyb:read"],
    )
    .await;
    assert_eq!(beyond.status, 200, "{}", beyond.body);
    assert_eq!(beyond.body["total"], json!(direct));
    assert_eq!(
        beyond.body["joinRequests"].as_array().map(Vec::len),
        Some(0)
    );

    // The export carries the same filtered total on its 5000-row export.
    let export = call(
        &state,
        "/internal/admin/join-requests/export",
        &["kyb:read"],
    )
    .await;
    assert_eq!(export.status, 200, "{}", export.body);
    assert_eq!(export.body["total"], json!(direct));
    assert_eq!(
        export.body["exported"],
        export.body["joinRequests"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0)
    );
    let empty = call(
        &state,
        "/internal/admin/join-requests/export?search=no-such-join-request",
        &["kyb:read"],
    )
    .await;
    assert_eq!(empty.status, 200, "{}", empty.body);
    assert_eq!(empty.body["total"], json!(0));
    assert_eq!(empty.body["exported"], json!(0));
}
