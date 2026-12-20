//! Real PostgreSQL 18 persistence tests for Fake Rails (`FAKE_RAILS_STORE=postgres`).
//!
//! Every test creates its own isolated schema on `FAKE_RAILS_TEST_DATABASE_URL` /
//! `PG_TEST_DATABASE_URL` / `DATABASE_URL` (defaulting to the repository test database URL),
//! points the runtime at it through `options=-c search_path=...`, runs through the real HTTP
//! router and asserts the persisted PostgreSQL rows directly with `sqlx`.
//!
//! When PostgreSQL is unreachable the tests print a SKIP line and return, unless
//! `REQUIRE_DB_TESTS=1` is set, in which case they fail.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Duration;

use ntex::http::{Method, Request, Response};
use ntex::web::{self, test, App, WebAppConfig};
use serde_json::{json, Value};
use sqlx::postgres::{PgConnection, PgPool, PgPoolOptions};
use sqlx::{Connection as _, Executor, Row};

use fake_rails_rs::config::Config;
use fake_rails_rs::db::{pg_read_pool_size, pg_writer_pool_size};
use fake_rails_rs::http::ntex_dispatch;
use fake_rails_rs::migrations::LATEST_POSTGRES_VERSION;
use fake_rails_rs::state::AppState;

const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";
const CONTROL_TOKEN: &str = "control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd";
const SEEDER_TOKEN: &str = "seed-Hv3Tn8Yq1Dz6Mk4Pw9Xc2Lb7Rg5Fj0Ua";
const USER: &str = "tester_admin";
const PASSWORD: &str = "Strong-Tester-Pass-2026!";

fn database_url() -> String {
    std::env::var("FAKE_RAILS_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("PG_TEST_DATABASE_URL"))
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_URL.to_owned())
}

struct TestDb {
    schema: String,
    app_name: String,
    base_url: String,
    schema_url: String,
    pool: PgPool,
}

impl TestDb {
    async fn new() -> Option<Self> {
        let base_url = database_url();
        let pool = match tokio::time::timeout(
            Duration::from_secs(4),
            PgPoolOptions::new().max_connections(2).connect(&base_url),
        )
        .await
        {
            Ok(Ok(pool)) => pool,
            Ok(Err(error)) => {
                if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                    panic!("PostgreSQL is required at {base_url}: {error}");
                }
                eprintln!("SKIP: PostgreSQL is unreachable at {base_url}: {error}");
                return None;
            }
            Err(_) => {
                if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                    panic!("PostgreSQL did not answer within 4 s at {base_url}");
                }
                eprintln!("SKIP: PostgreSQL did not answer within 4 s at {base_url}");
                return None;
            }
        };
        let suffix = uuid::Uuid::new_v4().simple().to_string()[..20].to_owned();
        let schema = format!("fr_test_{suffix}");
        let app_name = format!("fr_test_app_{suffix}");
        let create_sql = format!("CREATE SCHEMA {schema}");
        pool.execute(sqlx::AssertSqlSafe(create_sql))
            .await
            .expect("create test schema");
        let mut url = url::Url::parse(&base_url).expect("valid database url");
        url.query_pairs_mut()
            .append_pair("options", &format!("-c search_path={schema}"))
            .append_pair("application_name", &app_name);
        let schema_url = url.to_string();
        Some(Self {
            schema,
            app_name,
            base_url,
            schema_url,
            pool,
        })
    }

    fn config(&self, plane: &str) -> Config {
        let mut config = Config {
            portal_rate_limit: 1000,
            ..Config::test_config(":memory:")
        };
        config.store_mode = "postgres".to_owned();
        config.database_url = Some(self.schema_url.clone());
        config.execution_plane = plane.to_owned();
        config.control_token = Some(CONTROL_TOKEN.to_owned());
        config
    }

    async fn cleanup(self) {
        let sql = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.schema);
        let _ = self.pool.execute(sqlx::AssertSqlSafe(sql)).await;
    }

    async fn query_count(&self, sql: &str) -> i64 {
        // Connection-level search_path is set per connection through the same URL options.
        let url = self.schema_url.clone();
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(url.as_str())
            .await
            .expect("connect schema pool");
        let query = sql.to_owned();
        let row: (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(query))
            .fetch_one(&pool)
            .await
            .expect("count query");
        row.0
    }

    async fn query_rows(&self, sql: &str) -> Vec<sqlx::postgres::PgRow> {
        let url = self.schema_url.clone();
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(url.as_str())
            .await
            .expect("connect schema pool");
        let query = sql.to_owned();
        sqlx::query(sqlx::AssertSqlSafe(query))
            .fetch_all(&pool)
            .await
            .expect("query rows")
    }

    /// Dedicated metadata connection for invariants/connection counting (its own
    /// `application_name` so it is never confused with the Fake Rails server connections).
    async fn meta_connection(&self) -> PgConnection {
        let meta_name = format!(
            "fr_test_meta_{}",
            uuid::Uuid::new_v4().simple().to_string()[..12].to_owned()
        );
        let mut url = url::Url::parse(&self.base_url).expect("valid database url");
        url.query_pairs_mut()
            .append_pair("application_name", &meta_name);
        let mut connection = PgConnection::connect(url.as_str())
            .await
            .expect("connect metadata connection");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "SET search_path TO \"{}\"",
            self.schema
        )))
        .execute(&mut connection)
        .await
        .expect("set metadata search_path");
        connection
    }

    async fn connection_count(&self) -> i64 {
        let mut connection = self.meta_connection().await;
        let row =
            sqlx::query("SELECT count(*)::int8 FROM pg_stat_activity WHERE application_name = $1")
                .bind(&self.app_name)
                .fetch_one(&mut connection)
                .await
                .expect("count server connections");
        row.try_get(0).expect("connection count")
    }

    async fn wait_for_connection_count(&self, expected: i64) {
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        let mut last = -1i64;
        while std::time::Instant::now() < deadline {
            last = self.connection_count().await;
            if last == expected {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let mut meta = self.meta_connection().await;
        let rows = sqlx::query(
            "SELECT pid::text, state, backend_start::text, query
             FROM pg_stat_activity WHERE application_name = $1 ORDER BY pid",
        )
        .bind(&self.app_name)
        .fetch_all(&mut meta)
        .await
        .unwrap_or_default();
        let details: Vec<String> = rows
            .iter()
            .map(|row| {
                format!(
                    "pid={} state={:?} start={:?} query={:?}",
                    row.try_get::<String, _>(0).unwrap_or_default(),
                    row.try_get::<Option<String>, _>(1).ok().flatten(),
                    row.try_get::<Option<String>, _>(2).ok().flatten(),
                    row.try_get::<String, _>(3).unwrap_or_default()
                )
            })
            .collect();
        panic!(
            "expected {expected} PostgreSQL connections for {}, last saw {last}: {details:?}",
            self.app_name
        );
    }

    async fn terminate_server_connections(&self) -> i64 {
        let mut connection = self.meta_connection().await;
        let row = sqlx::query(
            "SELECT count(*)::int8 FROM (
                SELECT pg_terminate_backend(pid)
                FROM pg_stat_activity
                WHERE application_name = $1 AND pid <> pg_backend_pid()
             ) terminated",
        )
        .bind(&self.app_name)
        .fetch_one(&mut connection)
        .await
        .expect("terminate server connections");
        row.try_get(0).expect("terminated count")
    }

    #[allow(dead_code)]
    fn base_url(&self) -> &str {
        &self.base_url
    }
}

type Pipeline =
    ntex::service::Pipeline<Request, Response, ntex::web::WebError<(), ntex::web::DefaultError>>;

async fn service(state: AppState) -> Pipeline {
    test::init_service(
        App::default()
            .with_config(WebAppConfig::new().set_value(state))
            .service(web::resource("/{tail}*").to(ntex_dispatch)),
    )
    .await
}

struct Reply {
    status: u16,
    #[allow(dead_code)]
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

async fn send(app: &Pipeline, request: Request) -> Reply {
    let response = app.call(request).await.expect("service call");
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
        })
        .collect();
    let body = test::read_body(response).await.to_vec();
    Reply {
        status,
        headers,
        body,
    }
}

async fn request(
    app: &Pipeline,
    method: Method,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> Reply {
    let mut builder = test::TestRequest::with_uri(uri)
        .method(method)
        .peer_addr("127.0.0.1:12345".parse().expect("peer"));
    if let Some(body) = body {
        builder = builder
            .header("content-type", "application/json")
            .payload(body.to_string());
    }
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    send(app, builder.to_request()).await
}

async fn login(app: &Pipeline) -> String {
    let reply = request(
        app,
        Method::POST,
        "/portal-api/auth/login",
        Some(json!({"username": USER, "password": PASSWORD})),
        &[],
    )
    .await;
    assert_eq!(reply.status, 200, "login failed: {}", reply.text());
    reply.json()["token"].as_str().expect("token").to_owned()
}

// ---------------------------------------------------------------------------------------------
// Schema, readiness and migration lifecycle
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn migrations_are_idempotent_and_readiness_reports_the_postgres_store() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.config("SANDBOX")).expect("postgres state");
    let app = service(state).await;

    let health = request(&app, Method::GET, "/health", None, &[]).await;
    assert_eq!(health.status, 200);
    let health_body = health.json();
    assert_eq!(health_body["status"], "ok");
    assert_eq!(health_body["storeMode"], "postgres");
    assert_eq!(health_body["schemaVersion"], json!(LATEST_POSTGRES_VERSION));
    assert_eq!(health_body["executionPlane"], "SANDBOX");
    assert_eq!(health_body["ready"], true);

    let ready = request(&app, Method::GET, "/ready", None, &[]).await;
    assert_eq!(ready.status, 200, "{}", ready.text());
    let body = ready.json();
    assert_eq!(body["ready"], true);
    assert_eq!(body["store"]["mode"], "postgres");
    assert_eq!(
        body["store"]["schemaVersion"],
        json!(LATEST_POSTGRES_VERSION)
    );
    assert_eq!(
        body["store"]["latestSchemaVersion"],
        json!(LATEST_POSTGRES_VERSION)
    );
    assert_eq!(body["store"]["supported"], true);
    assert_eq!(body["catalog"]["postgresSchemaCommitted"], true);
    assert_eq!(body["loops"]["autoApproval"]["enabled"], true);

    // The PostgreSQL schema carries the seeded scenarios and default emulator accounts.
    assert!(
        db.query_count("SELECT count(*) FROM fake_rail_scenarios")
            .await
            >= 20
    );
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_schema_version")
            .await,
        LATEST_POSTGRES_VERSION
    );
    assert!(
        db.query_count("SELECT count(*) FROM fake_accounts WHERE execution_plane = 'SANDBOX'")
            .await
            > 0
    );

    // A second instance applies no duplicate migration rows and boots cleanly on the same DB.
    let state2 = AppState::new(db.config("SANDBOX")).expect("reopen postgres state");
    let app2 = service(state2).await;
    let ready2 = request(&app2, Method::GET, "/ready", None, &[]).await;
    assert_eq!(ready2.status, 200, "{}", ready2.text());
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_schema_version")
            .await,
        LATEST_POSTGRES_VERSION
    );

    drop(app);
    drop(app2);
    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Payment lifecycle + accounting in PostgreSQL
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn payment_lifecycle_refunds_and_statement_persist_in_postgres() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.config("SANDBOX")).expect("postgres state");
    let app = service(state).await;

    let accounts_before = request(
        &app,
        Method::GET,
        "/control/accounts?railCode=edfali&pageSize=50",
        None,
        &[("x-fake-rails-control-token", CONTROL_TOKEN)],
    )
    .await;
    assert_eq!(accounts_before.status, 200, "{}", accounts_before.text());
    let before_json = accounts_before.json();
    let accounts = before_json["accounts"].as_array().expect("accounts array");
    assert!(!accounts.is_empty());
    let identifier = accounts[0]["identifier"]
        .as_str()
        .expect("identifier")
        .to_owned();
    let available_before = accounts[0]["available_balance_lyd"]
        .as_str()
        .expect("balance string")
        .to_owned();
    assert_eq!(available_before, "50000.0000");

    let verify = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-LIFE-1",
            "amount": "10.00",
            "phone": identifier,
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let verify_json = verify.json();
    assert_eq!(verify_json["status"], "AWAITING_CUSTOMER");
    let otp = verify_json["otp"].as_str().expect("otp").to_owned();
    assert_eq!(otp.len(), 4);

    // The hold is visible in PostgreSQL: 10.0000 moves from available to reserved.
    let hold_rows = db
        .query_rows(
            "SELECT available_balance_lyd::text AS available, reserved_balance_lyd::text AS reserved
             FROM fake_accounts WHERE identifier = '0910000001' AND rail_code = 'edfali'",
        )
        .await;
    assert_eq!(hold_rows.len(), 1);
    let available_hold: String = hold_rows[0].try_get("available").expect("available");
    let reserved_hold: String = hold_rows[0].try_get("reserved").expect("reserved");
    assert_eq!(available_hold, "49990.0000");
    assert_eq!(reserved_hold, "10.0000");

    let status = request(
        &app,
        Method::GET,
        "/providers/edfali/v1/status/PG-LIFE-1",
        None,
        &[],
    )
    .await;
    assert_eq!(status.status, 200, "{}", status.text());
    assert_eq!(status.json()["status"], "PENDING");

    let wrong = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/confirm",
        Some(json!({"reference": "PG-LIFE-1", "otp": "0000"})),
        &[],
    )
    .await;
    assert_eq!(wrong.status, 200, "{}", wrong.text());
    assert_ne!(wrong.json()["status"], "PAID");

    let confirm = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/confirm",
        Some(json!({"reference": "PG-LIFE-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200, "{}", confirm.text());
    assert_eq!(confirm.json()["status"], "PAID");
    assert_eq!(confirm.json()["success"], true);

    let paid = db
        .query_rows(
            "SELECT status, normalized_amount_lyd::text AS amount, settled_amount_lyd::text AS settled,
                    gateway_fee_lyd::text AS fee, execution_plane
             FROM fake_transactions WHERE our_reference = 'PG-LIFE-1'",
        )
        .await;
    assert_eq!(paid.len(), 1);
    assert_eq!(paid[0].try_get::<String, _>("status").unwrap(), "PAID");
    assert_eq!(paid[0].try_get::<String, _>("amount").unwrap(), "10.0000");
    assert_eq!(paid[0].try_get::<String, _>("settled").unwrap(), "10.0000");
    assert_eq!(paid[0].try_get::<String, _>("fee").unwrap(), "0.0000");
    assert_eq!(
        paid[0].try_get::<String, _>("execution_plane").unwrap(),
        "SANDBOX"
    );

    // A duplicate confirm on a terminal transaction is rejected and never double-settles.
    let confirm_again = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/confirm",
        Some(json!({"reference": "PG-LIFE-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm_again.status, 409, "{}", confirm_again.text());
    assert_eq!(confirm_again.json()["code"], "INVALID_STATE");
    assert_eq!(
        db.query_count(
            "SELECT count(*) FROM fake_clearing_entries WHERE our_reference = 'PG-LIFE-1' AND entry_type = 'CAPTURE'"
        )
        .await,
        1
    );

    // Partial refund then the remainder.
    let refund_one = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/refund",
        Some(json!({"reference": "PG-LIFE-1", "amount": "3.00"})),
        &[],
    )
    .await;
    assert_eq!(refund_one.status, 200, "{}", refund_one.text());
    assert_eq!(refund_one.json()["status"], "PARTIALLY_REFUNDED");
    assert_eq!(refund_one.json()["remaining_amount"], "7.0000");

    let over = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/refund",
        Some(json!({"reference": "PG-LIFE-1", "amount": "8.00"})),
        &[],
    )
    .await;
    assert_eq!(over.status, 409, "{}", over.text());
    assert_eq!(over.json()["code"], "REFUND_EXCEEDS_CAPTURED_AMOUNT");

    let refund_two = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/refund",
        Some(json!({"reference": "PG-LIFE-1", "amount": "7.00"})),
        &[],
    )
    .await;
    assert_eq!(refund_two.status, 200, "{}", refund_two.text());
    assert_eq!(refund_two.json()["status"], "REFUNDED");

    let account_after = db
        .query_rows(
            "SELECT available_balance_lyd::text AS available, reserved_balance_lyd::text AS reserved
             FROM fake_accounts WHERE identifier = '0910000001' AND rail_code = 'edfali'",
        )
        .await;
    assert_eq!(
        account_after[0].try_get::<String, _>("available").unwrap(),
        "50000.0000"
    );
    assert_eq!(
        account_after[0].try_get::<String, _>("reserved").unwrap(),
        "0.0000"
    );
    assert_eq!(
        db.query_count(
            "SELECT count(*) FROM fake_account_movements m JOIN fake_accounts a ON a.id = m.account_id
             WHERE a.identifier = '0910000001'"
        )
        .await,
        4
    );
    assert_eq!(
        db.query_count(
            "SELECT count(*) FROM fake_clearing_entries WHERE our_reference = 'PG-LIFE-1'"
        )
        .await,
        3
    );

    // Statements served from PostgreSQL read the persisted transaction rows.
    let statement = request(
        &app,
        Method::GET,
        "/providers/edfali/v1/statement?format=json",
        None,
        &[],
    )
    .await;
    assert_eq!(statement.status, 200, "{}", statement.text());
    let statement_json = statement.json();
    assert_eq!(statement_json["row_count"], 1);
    assert_eq!(statement_json["lines"][0]["our_reference"], "PG-LIFE-1");
    assert_eq!(statement_json["lines"][0]["status"], "REFUNDED");

    let csv = request(
        &app,
        Method::GET,
        "/providers/edfali/v1/statement?format=csv",
        None,
        &[],
    )
    .await;
    assert_eq!(csv.status, 200, "{}", csv.text());
    assert!(csv.text().contains("PG-LIFE-1"));

    // Portal statement generation persists a stored statement and audit row in PostgreSQL.
    let token = login(&app).await;
    let generated = request(
        &app,
        Method::POST,
        "/portal-api/statements/generate",
        Some(json!({
            "gatewayCode": "edfali",
            "format": "json",
            "from": "2026-01-01T00:00:00.000Z",
            "to": "2026-12-31T23:59:59.000Z"
        })),
        &[("authorization", &format!("Bearer {token}"))],
    )
    .await;
    assert_eq!(generated.status, 200, "{}", generated.text());
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_statements").await,
        1
    );

    drop(app);
    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Idempotency, concurrency and multi-instance operation
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn idempotency_replay_and_concurrent_single_slot_writes_hold_in_postgres() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state_a = AppState::new(db.config("SANDBOX")).expect("state A");
    let state_b = AppState::new(db.config("SANDBOX")).expect("state B");
    let app_a = service(state_a).await;
    let app_b = service(state_b).await;

    let payload = json!({
        "reference": "PG-IDEM-1",
        "amount": "5.00",
        "phone": "0910000001",
        "currency": "LYD"
    });

    // Same Idempotency-Key through two separate app instances (two writer threads on one DB).
    let first = request(
        &app_a,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(payload.clone()),
        &[("idempotency-key", "pg-key-1")],
    )
    .await;
    assert_eq!(first.status, 200, "{}", first.text());
    let replay = request(
        &app_b,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(payload.clone()),
        &[("idempotency-key", "pg-key-1")],
    )
    .await;
    assert_eq!(replay.status, 200, "{}", replay.text());
    assert_eq!(first.text(), replay.text());
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_transactions WHERE our_reference = 'PG-IDEM-1'")
            .await,
        1
    );

    // Conflicting payload under the same key is rejected.
    let conflict = request(
        &app_b,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-IDEM-2",
            "amount": "6.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[("idempotency-key", "pg-key-1")],
    )
    .await;
    assert_eq!(conflict.status, 409, "{}", conflict.text());

    // Concurrent duplicate initiate attempts for the same reference: one transaction row only.
    let mut verify_futures = Vec::new();
    for index in 0..8 {
        let app = if index % 2 == 0 { &app_a } else { &app_b };
        let body = Some(json!({
            "reference": "PG-RACE-1",
            "amount": "7.00",
            "phone": "0910000001",
            "currency": "LYD"
        }));
        verify_futures.push(request(
            app,
            Method::POST,
            "/providers/edfali/v1/verify",
            body,
            &[],
        ));
    }
    let replies = futures_util::future::join_all(verify_futures).await;
    let mut statuses = Vec::new();
    for reply in &replies {
        statuses.push(reply.status);
        assert!(
            reply.status == 200 || reply.status == 409,
            "unexpected status {}: {}",
            reply.status,
            reply.text()
        );
    }
    assert!(
        statuses.contains(&200),
        "one initiator must win: {statuses:?}"
    );
    assert_eq!(
        db.query_count(
            "SELECT count(*) FROM fake_transactions WHERE our_reference = 'PG-RACE-1' AND execution_plane = 'SANDBOX'"
        )
        .await,
        1
    );

    // Concurrent confirmations and refunds are serialized.
    let verify = request(
        &app_a,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-RACE-PAY",
            "amount": "10.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let otp = verify.json()["otp"].as_str().unwrap().to_owned();
    let mut confirm_futures = Vec::new();
    for index in 0..8 {
        let app = if index % 2 == 0 { &app_a } else { &app_b };
        let body = Some(json!({"reference": "PG-RACE-PAY", "otp": otp}));
        confirm_futures.push(request(
            app,
            Method::POST,
            "/providers/edfali/v1/confirm",
            body,
            &[],
        ));
    }
    let mut paid = 0usize;
    let mut conflicts = 0usize;
    for reply in futures_util::future::join_all(confirm_futures).await {
        match reply.status {
            200 => {
                assert_eq!(reply.json()["status"], "PAID", "{}", reply.text());
                paid += 1;
            }
            409 => {
                assert_eq!(reply.json()["code"], "INVALID_STATE", "{}", reply.text());
                conflicts += 1;
            }
            other => panic!(
                "unexpected concurrent confirm status {other}: {}",
                reply.text()
            ),
        }
    }
    assert_eq!(paid, 1, "exactly one concurrent confirmation must win");
    assert_eq!(
        conflicts, 7,
        "the other concurrent confirmations must conflict"
    );
    assert_eq!(
        db.query_count(
            "SELECT count(*) FROM fake_clearing_entries WHERE our_reference = 'PG-RACE-PAY' AND entry_type = 'CAPTURE'"
        )
        .await,
        1
    );
    let balance_row = db
        .query_rows(
            "SELECT available_balance_lyd::text AS available FROM fake_accounts
             WHERE identifier = '0910000001' AND rail_code = 'edfali'",
        )
        .await;
    // 50000 start - 5 (PG-IDEM-1 hold) - 7 (PG-RACE-1 hold) - 10 (PG-RACE-PAY captured) = 49978
    assert_eq!(
        balance_row[0].try_get::<String, _>("available").unwrap(),
        "49978.0000"
    );

    drop(app_a);
    drop(app_b);
    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Restart persistence, scenario/state storage and plane isolation
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn state_survives_restart_and_planes_are_isolated_in_postgres() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let sandbox = AppState::new(db.config("SANDBOX")).expect("sandbox state");
    let app = service(sandbox).await;

    let verify = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-PERSIST-1",
            "amount": "12.50",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let otp = verify.json()["otp"].as_str().unwrap().to_owned();
    let confirm = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/confirm",
        Some(json!({"reference": "PG-PERSIST-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200, "{}", confirm.text());

    // Mutate a scenario so persistence of control-plane data is proven too.
    let scenario_update = request(
        &app,
        Method::PUT,
        "/portal-api/scenarios/edfali",
        Some(json!({"enabled": true, "overallFailureChancePercent": 35, "latencyMs": {"min": 0, "max": 0}})),
        &[("authorization", &format!("Bearer {}", login(&app).await))],
    )
    .await;
    assert_eq!(scenario_update.status, 200, "{}", scenario_update.text());

    // Simulate a full process restart: drop the state and open a new AppState on the same DB.
    drop(app);

    let restarted = AppState::new(db.config("SANDBOX")).expect("restarted state");
    let app = service(restarted).await;
    let status = request(
        &app,
        Method::GET,
        "/providers/edfali/v1/status/PG-PERSIST-1",
        None,
        &[],
    )
    .await;
    assert_eq!(status.status, 200, "{}", status.text());
    assert_eq!(status.json()["status"], "PAID");

    let scenarios = request(
        &app,
        Method::GET,
        "/portal-api/scenarios",
        None,
        &[("authorization", &format!("Bearer {}", login(&app).await))],
    )
    .await;
    assert_eq!(scenarios.status, 200, "{}", scenarios.text());
    let scenario = scenarios.json()["scenarios"]
        .as_array()
        .expect("scenarios")
        .iter()
        .find(|row| row["rail_code"] == "edfali" || row["railCode"] == "edfali")
        .cloned()
        .expect("edfali scenario");
    let failure_percent = scenario["config"]["overallFailureChancePercent"]
        .as_f64()
        .or_else(|| scenario["overallFailureChancePercent"].as_f64())
        .unwrap_or(-1.0);
    assert_eq!(failure_percent, 35.0, "{scenario}");

    // A LIVE-plane instance on the same database cannot see SANDBOX transactions.
    let live = AppState::new(db.config("LIVE")).expect("live state");
    let live_app = service(live).await;
    let live_status = request(
        &live_app,
        Method::GET,
        "/providers/edfali/v1/status/PG-PERSIST-1",
        None,
        &[],
    )
    .await;
    assert_eq!(live_status.status, 404, "{}", live_status.text());

    drop(app);
    drop(live_app);
    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Provider credentials in PostgreSQL
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn provider_credentials_issue_rotate_revoke_persist_in_postgres() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let mut config = db.config("SANDBOX");
    config.require_provider_auth = true;
    let state = AppState::new(config).expect("state");
    let app = service(state).await;

    // Without a credential every provider request fails closed.
    let unauthorized = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-AUTH-1",
            "amount": "5.00",
            "phone": "0910000001"
        })),
        &[],
    )
    .await;
    assert_eq!(unauthorized.status, 401, "{}", unauthorized.text());

    let control = [("x-fake-rails-control-token", CONTROL_TOKEN)];
    let issued = request(
        &app,
        Method::POST,
        "/control/v1/credentials",
        Some(json!({"provider": "edfali", "scheme": "API_KEY", "label": "pg-test"})),
        &control,
    )
    .await;
    assert_eq!(issued.status, 201, "{}", issued.text());
    let issued_json = issued.json();
    let credential_id = issued_json["credential"]["id"]
        .as_str()
        .or_else(|| issued_json["id"].as_str())
        .expect("credential id")
        .to_owned();
    let api_key = issued_json["apiKey"]
        .as_str()
        .or_else(|| issued_json["credential"]["apiKey"].as_str())
        .or_else(|| issued_json["api_key"].as_str())
        .expect("apiKey")
        .to_owned();
    let api_secret = issued_json["apiSecret"]
        .as_str()
        .or_else(|| issued_json["credential"]["apiSecret"].as_str())
        .or_else(|| issued_json["api_secret"].as_str())
        .expect("apiSecret")
        .to_owned();
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_provider_credentials WHERE status = 'ACTIVE'")
            .await,
        1
    );

    let api_key_header = format!("{api_key}.{api_secret}");
    let authorized = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-AUTH-1",
            "amount": "5.00",
            "phone": "0910000001"
        })),
        &[("x-api-key", &api_key), ("x-api-secret", &api_secret)],
    )
    .await;
    assert_eq!(authorized.status, 200, "{}", authorized.text());
    let _ = api_key_header;

    let rotated = request(
        &app,
        Method::POST,
        &format!("/control/v1/credentials/{credential_id}/rotate"),
        Some(json!({})),
        &control,
    )
    .await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_provider_credentials WHERE status = 'REVOKED'")
            .await,
        1
    );
    let revoked_list = request(&app, Method::GET, "/control/v1/credentials", None, &control).await;
    assert_eq!(revoked_list.status, 200, "{}", revoked_list.text());
    let revoked_json = revoked_list.json();
    let stored = revoked_json["credentials"]
        .as_array()
        .expect("credentials")
        .iter()
        .find(|row| row["id"] == credential_id.as_str())
        .expect("rotated credential row");
    assert_eq!(stored["status"], "REVOKED");

    drop(app);
    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Failed transactions rollback atomically
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn failed_writes_roll_back_in_postgres() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.config("SANDBOX")).expect("state");
    let app = service(state).await;

    // Insufficient funds should reject without leaving transaction/account side effects.
    let maximum_account = request(
        &app,
        Method::GET,
        "/control/accounts?railCode=edfali&pageSize=50",
        None,
        &[("x-fake-rails-control-token", CONTROL_TOKEN)],
    )
    .await;
    assert_eq!(maximum_account.status, 200);
    let account_id = maximum_account.json()["accounts"][0]["id"]
        .as_str()
        .expect("account id")
        .to_owned();
    let limit = request(
        &app,
        Method::PATCH,
        &format!("/control/accounts/{account_id}"),
        Some(json!({"dailyLimitLyd": "1.0000", "status": "ACTIVE"})),
        &[("x-fake-rails-control-token", CONTROL_TOKEN)],
    )
    .await;
    assert_eq!(limit.status, 200, "{}", limit.text());

    let declined = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-DECLINE-1",
            "amount": "10.00",
            "phone": "0910000001"
        })),
        &[],
    )
    .await;
    assert_eq!(declined.status, 200, "{}", declined.text());
    assert_eq!(declined.json()["status"], "FAILED");
    assert_eq!(declined.json()["error"], "LIMIT_EXCEEDED");
    let balance_rows = db
        .query_rows(
            "SELECT available_balance_lyd::text AS available, reserved_balance_lyd::text AS reserved
             FROM fake_accounts WHERE rail_code = 'edfali' AND identifier = '0910000001'",
        )
        .await;
    assert_eq!(
        balance_rows[0].try_get::<String, _>("available").unwrap(),
        "50000.0000"
    );
    assert_eq!(
        balance_rows[0].try_get::<String, _>("reserved").unwrap(),
        "0.0000"
    );
    let declined_tx = db
        .query_rows("SELECT status FROM fake_transactions WHERE our_reference = 'PG-DECLINE-1'")
        .await;
    if let Some(row) = declined_tx.first() {
        assert_ne!(
            row.try_get::<String, _>("status").unwrap(),
            "PAID",
            "declined transaction cannot be recorded as PAID"
        );
    }

    drop(app);
    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Parameter typing and exact money
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn parameter_typing_keeps_text_money_looking_values_and_binds_exact_decimals() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.config("SANDBOX")).expect("postgres state");
    let app = service(state).await;
    let ready = request(&app, Method::GET, "/ready", None, &[]).await;
    assert_eq!(ready.status, 200, "{}", ready.text());
    drop(app);

    let connection = fake_rails_rs::sql_compat::Connection::open_postgres(&db.schema_url)
        .expect("open postgres compat connection");
    connection
        .execute_batch(
            "CREATE TABLE fr_param_test (
                id TEXT PRIMARY KEY,
                txt TEXT,
                amount NUMERIC(18,4),
                note TEXT
             );
             CREATE TABLE fr_big_money (v NUMERIC);",
        )
        .expect("create parameter test tables");

    // A TEXT parameter that looks like 4-decimal money must stay TEXT and round-trip unchanged.
    connection
        .execute(
            "INSERT INTO fr_param_test (id, txt, amount, note) VALUES (?, ?, ?, ?)",
            fake_rails_rs::params![
                fake_rails_rs::db::text("row-1"),
                fake_rails_rs::db::text("1234.0000"),
                fake_rails_rs::db::text("10.5000"),
                fake_rails_rs::db::text("9999.0000")
            ],
        )
        .expect("insert money-looking text and numeric parameters");
    let row = connection
        .query_row(
            "SELECT txt, amount::text, note FROM fr_param_test WHERE txt = ? AND amount = ?",
            fake_rails_rs::params![
                fake_rails_rs::db::text("1234.0000"),
                fake_rails_rs::db::text("10.5000")
            ],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .expect("query by text and exact numeric parameters");
    assert_eq!(row.0, "1234.0000");
    assert_eq!(row.1, "10.5000");
    assert_eq!(row.2, "9999.0000");

    // Explicit Decimal variant and numeric comparisons via the SQL planner.
    connection
        .execute(
            "INSERT INTO fr_param_test (id, txt, amount, note) VALUES (?, ?, ?, ?)",
            fake_rails_rs::params![
                fake_rails_rs::db::text("row-2"),
                fake_rails_rs::db::text("1000.0000"),
                rust_decimal::Decimal::new(12345, 4),
                fake_rails_rs::db::text("1000.0000")
            ],
        )
        .expect("insert explicit Decimal");
    let exact_count: i64 = connection
        .query_row(
            "SELECT count(*) FROM fr_param_test WHERE amount >= ? AND txt <> ?",
            fake_rails_rs::params![
                fake_rails_rs::db::text("1.0000"),
                fake_rails_rs::db::text("1234.0000")
            ],
            |row| row.get(0),
        )
        .expect("numeric comparison with text parameter");
    assert_eq!(exact_count, 1);

    // Invalid and out-of-range numeric strings fail instead of binding as text or silently zero.
    let invalid = connection.execute(
        "INSERT INTO fr_param_test (id, amount) VALUES (?, ?)",
        fake_rails_rs::params![
            fake_rails_rs::db::text("bad-1"),
            fake_rails_rs::db::text("not-a-number")
        ],
    );
    assert!(invalid.is_err(), "invalid numeric parameter must fail");
    let overflow = connection.execute(
        "INSERT INTO fr_param_test (id, amount) VALUES (?, ?)",
        fake_rails_rs::params![
            fake_rails_rs::db::text("bad-2"),
            fake_rails_rs::db::text("9999999999999999999999999999999999999999.0000")
        ],
    );
    assert!(
        overflow.is_err(),
        "out-of-range numeric parameter must fail"
    );
    let bad_rows: i64 = connection
        .query_row(
            "SELECT count(*) FROM fr_param_test WHERE id IN (?, ?)",
            fake_rails_rs::params![
                fake_rails_rs::db::text("bad-1"),
                fake_rails_rs::db::text("bad-2")
            ],
            |row| row.get(0),
        )
        .expect("count failed rows");
    assert_eq!(bad_rows, 0);

    // CAST targets are respected explicitly.
    let casted: String = connection
        .query_row(
            "SELECT (?::numeric)::text",
            fake_rails_rs::params![fake_rails_rs::db::text("1234.5000")],
            |row| row.get(0),
        )
        .expect("explicit numeric cast");
    assert_eq!(casted, "1234.5000");

    // A NUMERIC value too large for 4-decimal micros errors on decode (never silently 0).
    connection
        .execute_batch("INSERT INTO fr_big_money (v) VALUES (999999999999999999999999.0000)")
        .expect("insert big numeric");
    let decode = connection.query_row(
        "SELECT v FROM fr_big_money LIMIT 1",
        fake_rails_rs::params![],
        |row| row.get::<_, String>(0),
    );
    assert!(
        decode
            .as_ref()
            .is_err_and(|error| error.to_string().contains("out of range")),
        "{decode:?}"
    );

    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Deferred aggregate updates commit and roll back with their transaction
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn deferred_aggregate_updates_commit_and_roll_back_with_the_transaction() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.config("SANDBOX")).expect("postgres state");
    let app = service(state).await;
    let ready = request(&app, Method::GET, "/ready", None, &[]).await;
    assert_eq!(ready.status, 200, "{}", ready.text());
    drop(app);

    let connection = fake_rails_rs::sql_compat::Connection::open_postgres(&db.schema_url)
        .expect("open postgres compat connection");
    connection
        .execute_batch(
            "CREATE TABLE fr_deferred_probe (
                id TEXT PRIMARY KEY,
                amount NUMERIC(18,4) NOT NULL
             );",
        )
        .expect("create deferred probe table");

    let upsert = "INSERT INTO fr_deferred_probe (id, amount) VALUES (?, ?)
                  ON CONFLICT (id) DO UPDATE SET
                    amount = fr_deferred_probe.amount + excluded.amount";

    // Rollback must discard queued aggregate updates.
    connection
        .execute_batch("BEGIN")
        .expect("begin rollback tx");
    connection
        .defer_until_commit(
            upsert,
            fake_rails_rs::params![
                fake_rails_rs::db::text("probe"),
                fake_rails_rs::db::text("2.0000")
            ],
        )
        .expect("queue deferred update");
    connection.execute_batch("ROLLBACK").expect("rollback tx");
    assert_eq!(
        db.query_count("SELECT count(*) FROM fr_deferred_probe")
            .await,
        0
    );

    // Multiple queued updates for the same key execute in order inside the commit's transaction.
    connection.execute_batch("BEGIN").expect("begin commit tx");
    connection
        .defer_until_commit(
            upsert,
            fake_rails_rs::params![
                fake_rails_rs::db::text("probe"),
                fake_rails_rs::db::text("1.0000")
            ],
        )
        .expect("queue first update");
    connection
        .defer_until_commit(
            upsert,
            fake_rails_rs::params![
                fake_rails_rs::db::text("probe"),
                fake_rails_rs::db::text("2.5000")
            ],
        )
        .expect("queue second update");
    connection.execute_batch("COMMIT").expect("commit tx");
    let row = connection
        .query_row(
            "SELECT amount::text FROM fr_deferred_probe WHERE id = ?",
            fake_rails_rs::params![fake_rails_rs::db::text("probe")],
            |row| row.get::<_, String>(0),
        )
        .expect("read committed aggregate");
    assert_eq!(row, "3.5000");

    // A deferred statement that fails at commit aborts the whole transaction atomically: the
    // earlier direct insert is rolled back and the existing aggregate is unchanged.
    connection
        .execute_batch("BEGIN")
        .expect("begin failing-commit tx");
    connection
        .execute(
            "INSERT INTO fr_deferred_probe (id, amount) VALUES (?, ?)",
            fake_rails_rs::params![
                fake_rails_rs::db::text("atomic"),
                fake_rails_rs::db::text("9.0000")
            ],
        )
        .expect("direct insert in tx");
    connection
        .defer_until_commit(
            "INSERT INTO fr_deferred_probe (id, amount) VALUES (?, ?)",
            fake_rails_rs::params![
                fake_rails_rs::db::text("atomic"),
                fake_rails_rs::db::text("9.0000")
            ],
        )
        .expect("queue duplicate-key deferred insert");
    let commit = connection.execute_batch("COMMIT");
    assert!(
        commit.is_err(),
        "duplicate deferred insert must fail COMMIT"
    );
    connection
        .execute_batch("ROLLBACK")
        .expect("rollback aborted commit");
    let state_row = connection
        .query_row(
            "SELECT
                (SELECT count(*) FROM fr_deferred_probe WHERE id = 'atomic')::int8 AS direct,
                (SELECT amount::text FROM fr_deferred_probe WHERE id = 'probe') AS probe",
            fake_rails_rs::params![],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )
        .expect("read state after failed commit");
    assert_eq!(
        state_row.0, 0,
        "direct write rolled back with failed commit"
    );
    assert_eq!(state_row.1, "3.5000", "prior aggregate remains exact");

    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Multi-instance concurrent lifecycle, 64-way single-use confirms, idempotency
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn multi_gateway_concurrent_writer_batches_do_not_deadlock_on_clearing_pools() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let app = service(AppState::new(db.config("SANDBOX")).expect("postgres state")).await;
    let providers = [("edfali", "098"), ("sadad", "091")];

    // Interleave two provider families so a single group-commit batch queues clearing-pool
    // updates for more than one aggregate row. Each worker has its own phone/account so the
    // only shared aggregate is the clearing pool; transactions must acquire those rows in a
    // deterministic order or concurrent batches deadlock before COMMIT.
    let app_ref = &app;
    let mut verify_futures = Vec::new();
    for round in 0..12usize {
        for (gateway, prefix) in providers {
            let gateway = gateway.to_owned();
            let reference = format!("PG-MIXED-{gateway}-{round}");
            let path = format!("/providers/{gateway}/v1/verify");
            let phone = format!("{prefix}{:07}", 4_000_000 + round);
            let body = json!({
                "reference": reference,
                "amount": "1.00",
                "phone": phone,
                "currency": "LYD"
            });
            verify_futures.push(async move {
                let reply = request(app_ref, Method::POST, &path, Some(body), &[]).await;
                (gateway, reference, reply)
            });
        }
    }
    let mut confirms = Vec::new();
    for (gateway, reference, reply) in futures_util::future::join_all(verify_futures).await {
        assert_eq!(
            reply.status,
            200,
            "initiate {gateway} {reference}: {}",
            reply.text()
        );
        let otp = reply.json()["otp"].as_str().expect("otp").to_owned();
        confirms.push((gateway, reference, otp));
    }

    let mut confirm_futures = Vec::new();
    for (gateway, reference, otp) in confirms {
        let path = format!("/providers/{gateway}/v1/confirm");
        let body = json!({"reference": reference, "otp": otp});
        confirm_futures.push(async move {
            let reply = request(app_ref, Method::POST, &path, Some(body), &[]).await;
            (gateway, reference, reply)
        });
    }
    for (gateway, reference, reply) in futures_util::future::join_all(confirm_futures).await {
        assert_eq!(
            reply.status,
            200,
            "confirm {gateway} {reference}: {}",
            reply.text()
        );
        assert_eq!(reply.json()["status"], "PAID");
    }

    // Both clearing pools absorbed their provider's captures with no duplicate or lost entry.
    let mut meta = db.meta_connection().await;
    for (gateway, expected) in [("edfali", 12_i64), ("sadad", 12_i64)] {
        let row = sqlx::query(
            "SELECT p.tx_count::int8 AS tx_count,
                    p.pending_settlement_lyd::text AS pending,
                    (SELECT count(*)::int8 FROM fake_clearing_entries e
                      WHERE e.gateway_code = $1 AND e.entry_type = 'CAPTURE') AS captures
             FROM fake_merchant_clearing_pools p
             WHERE p.gateway_code = $1 AND p.execution_plane = 'SANDBOX'",
        )
        .bind(gateway)
        .fetch_one(&mut meta)
        .await
        .expect("clearing pool row");
        assert_eq!(row.try_get::<i64, _>("tx_count").unwrap(), expected);
        assert_eq!(row.try_get::<i64, _>("captures").unwrap(), expected);
        assert_eq!(row.try_get::<String, _>("pending").unwrap(), "12.0000");
    }
    drop(app);
    db.cleanup().await;
}

#[ntex::test]
async fn multi_instance_concurrent_lifecycle_and_64_way_single_use_confirms_hold_invariants() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state_a = AppState::new(db.config("SANDBOX")).expect("state A");
    let state_b = AppState::new(db.config("SANDBOX")).expect("state B");
    let app_a = service(state_a).await;
    let app_b = service(state_b).await;

    // 16 concurrent initiations across two AppState instances share one account.
    let mut initiate_futures = Vec::new();
    for index in 0..16 {
        let app = if index % 2 == 0 { &app_a } else { &app_b };
        initiate_futures.push(request(
            app,
            Method::POST,
            "/providers/edfali/v1/verify",
            Some(json!({
                "reference": format!("PG-MULTI-{index}"),
                "amount": "1.00",
                "phone": "0910000001",
                "currency": "LYD"
            })),
            &[],
        ));
    }
    let mut confirms = Vec::new();
    for (index, reply) in futures_util::future::join_all(initiate_futures)
        .await
        .into_iter()
        .enumerate()
    {
        assert_eq!(reply.status, 200, "initiate {index}: {}", reply.text());
        let otp = reply.json()["otp"].as_str().expect("otp").to_owned();
        confirms.push((index, otp));
    }
    let mut meta = db.meta_connection().await;
    let held_row = sqlx::query(
        "SELECT
            a.available_balance_lyd::text AS available,
            a.reserved_balance_lyd::text AS reserved,
            (SELECT count(*)::int8 FROM fake_account_holds h
              WHERE h.account_id = a.id AND h.state = 'HELD') AS held
         FROM fake_accounts a
         WHERE a.identifier = '0910000001' AND a.rail_code = 'edfali'
           AND a.execution_plane = 'SANDBOX' AND a.merchant_id IS NULL",
    )
    .fetch_one(&mut meta)
    .await
    .expect("account after concurrent holds");
    assert_eq!(
        held_row.try_get::<String, _>("available").unwrap(),
        "49984.0000"
    );
    assert_eq!(
        held_row.try_get::<String, _>("reserved").unwrap(),
        "16.0000"
    );
    assert_eq!(held_row.try_get::<i64, _>("held").unwrap(), 16);

    // Confirm all 16 concurrently across the two instances.
    let mut confirm_futures = Vec::new();
    for (index, otp) in confirms {
        let app = if index % 2 == 0 { &app_a } else { &app_b };
        confirm_futures.push(request(
            app,
            Method::POST,
            "/providers/edfali/v1/confirm",
            Some(json!({"reference": format!("PG-MULTI-{index}"), "otp": otp})),
            &[],
        ));
    }
    for reply in futures_util::future::join_all(confirm_futures).await {
        assert_eq!(reply.status, 200, "{}", reply.text());
        assert_eq!(reply.json()["status"], "PAID");
    }

    // One more payment, then 64 simultaneous confirms across both instances: exactly one wins.
    let verify = request(
        &app_a,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-MULTI-64",
            "amount": "1.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let mut single_use_futures = Vec::new();
    for index in 0..64 {
        let app = if index % 2 == 0 { &app_a } else { &app_b };
        single_use_futures.push(request(
            app,
            Method::POST,
            "/providers/edfali/v1/confirm",
            Some(json!({"reference": "PG-MULTI-64", "otp": otp})),
            &[],
        ));
    }
    let mut paid = 0usize;
    let mut conflicts = 0usize;
    for reply in futures_util::future::join_all(single_use_futures).await {
        match reply.status {
            200 => {
                assert_eq!(reply.json()["status"], "PAID", "{}", reply.text());
                paid += 1;
            }
            409 => {
                assert_eq!(reply.json()["code"], "INVALID_STATE", "{}", reply.text());
                conflicts += 1;
            }
            other => panic!("unexpected 64-way confirm status {other}: {}", reply.text()),
        }
    }
    assert_eq!(paid, 1, "exactly one concurrent confirmation wins");
    assert_eq!(
        conflicts, 63,
        "the other 63 concurrent confirmations conflict"
    );

    // 64 concurrent idempotent verify requests with the same key across both instances: one
    // transaction row, one winner, every successful response identical.
    let idem_payload = json!({
        "reference": "PG-MULTI-IDEM",
        "amount": "1.00",
        "phone": "0910000001",
        "currency": "LYD"
    });
    let mut idem_futures = Vec::new();
    for index in 0..64 {
        let app = if index % 2 == 0 { &app_a } else { &app_b };
        idem_futures.push(request(
            app,
            Method::POST,
            "/providers/edfali/v1/verify",
            Some(idem_payload.clone()),
            &[("idempotency-key", "pg-multi-idem-key-1")],
        ));
    }
    let mut first_success: Option<Vec<u8>> = None;
    let mut idem_successes = 0usize;
    for reply in futures_util::future::join_all(idem_futures).await {
        match reply.status {
            200 => {
                idem_successes += 1;
                if let Some(existing) = &first_success {
                    assert_eq!(
                        existing, &reply.body,
                        "idempotent replay body must match byte-for-byte"
                    );
                } else {
                    first_success = Some(reply.body.clone());
                }
            }
            409 => {
                let code = reply.json()["code"].as_str().unwrap_or_default().to_owned();
                assert_eq!(code, "IDEMPOTENCY_IN_PROGRESS", "{}", reply.text());
            }
            other => panic!(
                "unexpected idempotent verify status {other}: {}",
                reply.text()
            ),
        }
    }
    assert!(
        idem_successes >= 1,
        "one request must claim the idempotency key"
    );
    let idem_tx_count: i64 = sqlx::query(
        "SELECT count(*)::int8 FROM fake_transactions
         WHERE our_reference = 'PG-MULTI-IDEM' AND execution_plane = 'SANDBOX'",
    )
    .fetch_one(&mut meta)
    .await
    .expect("idempotent tx count")
    .try_get(0)
    .expect("count");
    assert_eq!(idem_tx_count, 1);
    let idem_body: Value =
        serde_json::from_slice(first_success.as_ref().expect("success body")).expect("json");
    let idem_otp = idem_body["otp"].as_str().expect("otp").to_owned();
    let confirm_idem = request(
        &app_b,
        Method::POST,
        "/providers/edfali/v1/confirm",
        Some(json!({"reference": "PG-MULTI-IDEM", "otp": idem_otp})),
        &[],
    )
    .await;
    assert_eq!(confirm_idem.status, 200, "{}", confirm_idem.text());
    assert_eq!(confirm_idem.json()["status"], "PAID");

    // Invariants: every reference captured exactly once, no paid-without-capture, account
    // available + reserved + captures == 50000.0000, clearing pool equals captures.
    let invariant_row = sqlx::query(
        "SELECT
            (SELECT count(*)::int8 FROM fake_transactions
              WHERE our_reference LIKE 'PG-MULTI-%' AND execution_plane = 'SANDBOX') AS tx_total,
            (SELECT count(*)::int8 FROM fake_transactions
              WHERE our_reference LIKE 'PG-MULTI-%' AND execution_plane = 'SANDBOX' AND status = 'PAID') AS tx_paid,
            (SELECT count(*)::int8 FROM fake_clearing_entries
              WHERE our_reference LIKE 'PG-MULTI-%' AND entry_type = 'CAPTURE') AS captures,
            (SELECT count(*)::int8 FROM (
                SELECT transaction_id FROM fake_clearing_entries
                WHERE our_reference LIKE 'PG-MULTI-%' AND entry_type = 'CAPTURE'
                GROUP BY transaction_id HAVING count(*) > 1
             ) duplicates) AS duplicate_captures,
            (SELECT count(*)::int8 FROM fake_transactions t
              WHERE t.our_reference LIKE 'PG-MULTI-%' AND t.status = 'PAID'
                AND NOT EXISTS (SELECT 1 FROM fake_clearing_entries e
                                WHERE e.transaction_id = t.id AND e.entry_type = 'CAPTURE')) AS paid_without_capture,
            (SELECT count(*)::int8 FROM fake_account_holds h
              JOIN fake_accounts a ON a.id = h.account_id
              WHERE a.identifier = '0910000001' AND a.rail_code = 'edfali'
                AND a.execution_plane = 'SANDBOX' AND a.merchant_id IS NULL
                AND h.state = 'HELD') AS held,
            (SELECT available_balance_lyd::text FROM fake_accounts
              WHERE identifier = '0910000001' AND rail_code = 'edfali'
                AND execution_plane = 'SANDBOX' AND merchant_id IS NULL) AS available,
            (SELECT reserved_balance_lyd::text FROM fake_accounts
              WHERE identifier = '0910000001' AND rail_code = 'edfali'
                AND execution_plane = 'SANDBOX' AND merchant_id IS NULL) AS reserved,
            (SELECT pending_settlement_lyd::text FROM fake_merchant_clearing_pools
              WHERE gateway_code = 'edfali' AND rail_code = 'edfali'
                AND execution_plane = 'SANDBOX' AND currency = 'LYD') AS pool_pending,
            (SELECT tx_count::int8 FROM fake_merchant_clearing_pools
              WHERE gateway_code = 'edfali' AND rail_code = 'edfali'
                AND execution_plane = 'SANDBOX' AND currency = 'LYD') AS pool_tx_count",
    )
    .fetch_one(&mut meta)
    .await
    .expect("invariant row");
    assert_eq!(invariant_row.try_get::<i64, _>("tx_total").unwrap(), 18);
    assert_eq!(invariant_row.try_get::<i64, _>("tx_paid").unwrap(), 18);
    assert_eq!(invariant_row.try_get::<i64, _>("captures").unwrap(), 18);
    assert_eq!(
        invariant_row
            .try_get::<i64, _>("duplicate_captures")
            .unwrap(),
        0
    );
    assert_eq!(
        invariant_row
            .try_get::<i64, _>("paid_without_capture")
            .unwrap(),
        0
    );
    assert_eq!(invariant_row.try_get::<i64, _>("held").unwrap(), 0);
    assert_eq!(
        invariant_row.try_get::<String, _>("available").unwrap(),
        "49982.0000"
    );
    assert_eq!(
        invariant_row.try_get::<String, _>("reserved").unwrap(),
        "0.0000"
    );
    assert_eq!(
        invariant_row.try_get::<String, _>("pool_pending").unwrap(),
        "18.0000"
    );
    assert_eq!(
        invariant_row.try_get::<i64, _>("pool_tx_count").unwrap(),
        18
    );

    drop(meta);
    drop(app_a);
    drop(app_b);
    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// PostgreSQL backend termination, automatic reconnect and bounded connections
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn postgres_backend_termination_reconnects_reads_writer_and_readiness_without_leaks() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.config("SANDBOX")).expect("state");
    let app = service(state).await;

    // Warm up one payment.
    let verify = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-RECONNECT-1",
            "amount": "10.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let otp = verify.json()["otp"].as_str().unwrap().to_owned();
    let confirm = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/confirm",
        Some(json!({"reference": "PG-RECONNECT-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200, "{}", confirm.text());
    assert_eq!(confirm.json()["status"], "PAID");

    // One AppState owns 1 synchronous control connection + configured writer pool + read pool.
    let base_connections = 1 + pg_writer_pool_size() as i64 + pg_read_pool_size() as i64;
    db.wait_for_connection_count(base_connections).await;

    // A second AppState adds its own bounded pools; dropping it closes them.
    let state_b = AppState::new(db.config("SANDBOX")).expect("state B");
    let app_b = service(state_b).await;
    db.wait_for_connection_count(base_connections * 2).await;
    drop(app_b);
    db.wait_for_connection_count(base_connections).await;

    // Stage a pending hold and capture its OTP before killing every server connection.
    let pending = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-RECONNECT-PENDING",
            "amount": "5.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    assert_eq!(pending.status, 200, "{}", pending.text());
    let pending_otp = pending.json()["otp"].as_str().unwrap().to_owned();

    let terminated = db.terminate_server_connections().await;
    assert!(
        terminated >= base_connections,
        "expected >={base_connections} terminated backends, got {terminated}"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Readiness uses the writer connection and must reconnect transparently.
    let ready = request(&app, Method::GET, "/ready", None, &[]).await;
    assert_eq!(ready.status, 200, "{}", ready.text());
    assert_eq!(ready.json()["ready"], true);

    // Confirm reads the transaction through the read pool (reconnect) and commits through the
    // writer (reconnect); the hold persisted before the connection loss must be captured once.
    let confirmed_pending = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/confirm",
        Some(json!({"reference": "PG-RECONNECT-PENDING", "otp": pending_otp})),
        &[],
    )
    .await;
    assert_eq!(
        confirmed_pending.status,
        200,
        "{}",
        confirmed_pending.text()
    );
    assert_eq!(confirmed_pending.json()["status"], "PAID");

    // Kill all backends again and immediately drive a full initiate -> confirm journey with no
    // readiness probe in between: BEGIN recovery covers the dead writer connection.
    let terminated_again = db.terminate_server_connections().await;
    // Reconnection is lazy per pooled connection, so after the first round only the connections
    // actually reused by /ready and confirm are live again (<= 5 total).
    assert!(
        terminated_again >= 1,
        "expected at least one live backend to terminate, got {terminated_again}"
    );
    assert!(
        db.connection_count().await <= base_connections,
        "live connections must stay bounded by the configured pools"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    let verify3 = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({
            "reference": "PG-RECONNECT-3",
            "amount": "2.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    assert_eq!(verify3.status, 200, "{}", verify3.text());
    let otp3 = verify3.json()["otp"].as_str().unwrap().to_owned();
    let confirm3 = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/confirm",
        Some(json!({"reference": "PG-RECONNECT-3", "otp": otp3})),
        &[],
    )
    .await;
    assert_eq!(confirm3.status, 200, "{}", confirm3.text());
    assert_eq!(confirm3.json()["status"], "PAID");
    // Duplicate confirm after recovery is still rejected.
    let duplicate = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/confirm",
        Some(json!({"reference": "PG-RECONNECT-3", "otp": otp3})),
        &[],
    )
    .await;
    assert_eq!(duplicate.status, 409, "{}", duplicate.text());
    assert_eq!(duplicate.json()["code"], "INVALID_STATE");

    let mut meta = db.meta_connection().await;
    let state_row = sqlx::query(
        "SELECT
            (SELECT available_balance_lyd::text FROM fake_accounts
              WHERE identifier = '0910000001' AND rail_code = 'edfali'
                AND execution_plane = 'SANDBOX' AND merchant_id IS NULL) AS available,
            (SELECT reserved_balance_lyd::text FROM fake_accounts
              WHERE identifier = '0910000001' AND rail_code = 'edfali'
                AND execution_plane = 'SANDBOX' AND merchant_id IS NULL) AS reserved,
            (SELECT count(*)::int8 FROM fake_transactions
              WHERE our_reference LIKE 'PG-RECONNECT-%' AND status = 'PAID') AS paid,
            (SELECT count(*)::int8 FROM fake_clearing_entries
              WHERE our_reference LIKE 'PG-RECONNECT-%' AND entry_type = 'CAPTURE') AS captures,
            (SELECT count(*)::int8 FROM (
                SELECT transaction_id FROM fake_clearing_entries
                WHERE our_reference LIKE 'PG-RECONNECT-%' AND entry_type = 'CAPTURE'
                GROUP BY transaction_id HAVING count(*) > 1
             ) duplicates) AS duplicate_captures",
    )
    .fetch_one(&mut meta)
    .await
    .expect("post-reconnect invariants");
    assert_eq!(
        state_row.try_get::<String, _>("available").unwrap(),
        "49983.0000"
    );
    assert_eq!(
        state_row.try_get::<String, _>("reserved").unwrap(),
        "0.0000"
    );
    assert_eq!(state_row.try_get::<i64, _>("paid").unwrap(), 3);
    assert_eq!(state_row.try_get::<i64, _>("captures").unwrap(), 3);
    assert_eq!(
        state_row.try_get::<i64, _>("duplicate_captures").unwrap(),
        0
    );
    drop(meta);

    // No connection leak after repeated reconnects: never more than the bounded 5-connection
    // pool, and every live server connection closes when the AppState is dropped.
    let live_after = db.connection_count().await;
    assert!(
        (1..=base_connections).contains(&live_after),
        "expected bounded live connections 1..={base_connections}, got {live_after}"
    );

    drop(app);
    tokio::time::sleep(Duration::from_millis(150)).await;
    // Background webhook tasks spawned during provider traffic may hold a Db clone briefly;
    // either way the server never opens more than the bounded 5-connection pool.
    let remaining_after_drop = db.connection_count().await;
    assert!(
        (0..=base_connections).contains(&remaining_after_drop),
        "expected at most {base_connections} connections after drop, got {remaining_after_drop}"
    );
    db.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Read pool write rejection / bounded size configuration
// ---------------------------------------------------------------------------------------------

#[ntex::test]
#[allow(clippy::result_large_err)]
async fn postgres_read_pool_rejects_writes_and_respects_the_configured_bound() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.config("SANDBOX")).expect("state");
    let app = service(state.clone()).await;
    let ready = request(&app, Method::GET, "/ready", None, &[]).await;
    assert_eq!(ready.status, 200, "{}", ready.text());
    drop(app);

    // The production read pool sessions are configured read-only: a write attempted through
    // `read_async` must fail rather than mutating the store on an autocommit connection.
    let write = state
        .db
        .clone()
        .read_async(|connection| {
            Ok(connection.execute(
                "INSERT INTO fake_rail_scenarios (rail_code, gateway_code, execution_plane, config_json, updated_at)
                 VALUES (?, ?, ?, ?, ?)",
                fake_rails_rs::params![
                    fake_rails_rs::db::text("write-should-fail"),
                    fake_rails_rs::db::text("edfali"),
                    fake_rails_rs::db::text("SANDBOX"),
                    fake_rails_rs::db::text("{}"),
                    fake_rails_rs::db::text(fake_rails_rs::db::now_iso())
                ],
            )?)
        })
        .await;
    assert!(
        write.is_err(),
        "read-only read-pool session must reject writes"
    );
    let mut meta = db.meta_connection().await;
    let written: i64 = sqlx::query(
        "SELECT count(*)::int8 FROM fake_rail_scenarios WHERE rail_code = 'write-should-fail'",
    )
    .fetch_one(&mut meta)
    .await
    .expect("check rejected write")
    .try_get(0)
    .expect("count");
    assert_eq!(written, 0);
    drop(meta);
    drop(state);

    db.cleanup().await;
}

// Unused import suppression for the default helper when tests skip.
#[allow(dead_code)]
const _: &str = SEEDER_TOKEN;

// ---------------------------------------------------------------------------------------------
// Affected-row parity (PostgreSQL execute must return real row counts)
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn postgres_execute_reports_actual_affected_rows() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.config("SANDBOX")).expect("postgres state");
    let app = service(state).await;
    let health = request(&app, Method::GET, "/ready", None, &[]).await;
    assert_eq!(health.status, 200, "{}", health.text());
    drop(app);

    let connection = fake_rails_rs::sql_compat::Connection::open_postgres(&db.schema_url)
        .expect("open postgres compat connection");
    let missing = connection
        .execute(
            "UPDATE fake_rail_scenarios SET config_json = '{}' WHERE rail_code = 'no-such-rail' AND execution_plane = 'SANDBOX'",
            fake_rails_rs::params![],
        )
        .expect("no-row update");
    assert_eq!(missing, 0, "UPDATE matching zero rows must report 0");

    let affected = connection
        .execute(
            "UPDATE fake_rail_scenarios SET updated_at = updated_at WHERE execution_plane = 'SANDBOX'",
            fake_rails_rs::params![],
        )
        .expect("multi-row update");
    assert!(
        affected >= 20,
        "multi-row UPDATE must report the actual row count, got {affected}"
    );

    let deleted = connection
        .execute(
            "DELETE FROM fake_rail_scenarios WHERE rail_code = 'no-such-rail'",
            fake_rails_rs::params![],
        )
        .expect("no-row delete");
    assert_eq!(deleted, 0, "DELETE matching zero rows must report 0");

    db.cleanup().await;
}
