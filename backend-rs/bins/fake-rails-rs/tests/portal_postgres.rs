//! PostgreSQL persistence tests for revocable tester portal sessions and durable login lockout.
//!
//! Mirrors `tests/postgres.rs` schema-isolation setup without modifying that shared file. Skips
//! when PostgreSQL is unreachable unless `REQUIRE_DB_TESTS=1` is set.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Duration;

use ntex::http::{Method, Request, Response};
use ntex::web::{self, test, App, WebAppConfig};
use serde_json::{json, Value};
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::Executor;

use fake_rails_rs::config::Config;
use fake_rails_rs::http::ntex_dispatch;
use fake_rails_rs::migrations::LATEST_POSTGRES_VERSION;
use fake_rails_rs::state::AppState;

const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";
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
        let schema = format!(
            "fr_portal_test_{}",
            uuid::Uuid::new_v4().simple().to_string()[..18].to_owned()
        );
        let create_sql = format!("CREATE SCHEMA {schema}");
        pool.execute(sqlx::AssertSqlSafe(create_sql))
            .await
            .expect("create test schema");
        let mut url = url::Url::parse(&base_url).expect("valid database url");
        url.query_pairs_mut()
            .append_pair("options", &format!("-c search_path={schema}"));
        let schema_url = url.to_string();
        Some(Self {
            schema,
            schema_url,
            pool,
        })
    }

    fn config(&self) -> Config {
        let mut config = Config {
            portal_rate_limit: 1000,
            portal_account_lockout: 2,
            ..Config::test_config(":memory:")
        };
        config.store_mode = "postgres".to_owned();
        config.database_url = Some(self.schema_url.clone());
        config.execution_plane = "SANDBOX".to_owned();
        config
    }

    async fn cleanup(self) {
        let sql = format!("DROP SCHEMA IF EXISTS {} CASCADE", self.schema);
        let _ = self.pool.execute(sqlx::AssertSqlSafe(sql)).await;
    }

    async fn query_count(&self, sql: &str) -> i64 {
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
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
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
    let response = app.call(builder.to_request()).await.expect("service call");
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

#[ntex::test]
async fn portal_sessions_logout_and_lockout_persist_in_postgres() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state = AppState::new(db.config()).expect("postgres state");
    assert_eq!(
        state.db.schema_version().expect("schema version"),
        LATEST_POSTGRES_VERSION
    );
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_schema_version")
            .await,
        LATEST_POSTGRES_VERSION
    );
    let app = service(state).await;
    let login = request(
        &app,
        Method::POST,
        "/portal-api/auth/login",
        Some(json!({"username": USER, "password": PASSWORD})),
        &[],
    )
    .await;
    assert_eq!(login.status, 200, "login failed: {:?}", login.json());
    let login_body = login.json();
    let token = login_body["token"].as_str().expect("token").to_owned();
    let csrf = login_body["csrfToken"].as_str().expect("csrf").to_owned();
    assert!(!csrf.is_empty());
    let cookie = login.headers.get("set-cookie").expect("set-cookie").clone();
    assert!(cookie.contains("HttpOnly"));
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_portal_sessions")
            .await,
        1
    );
    let bearer = format!("Bearer {token}");
    let me = request(
        &app,
        Method::GET,
        "/portal-api/auth/me",
        None,
        &[("authorization", &bearer)],
    )
    .await;
    assert_eq!(me.status, 200, "me failed: {:?}", me.json());
    // Cookie auth requires CSRF on mutations in PostgreSQL too.
    let cookie_header = cookie.split(';').next().unwrap_or_default().to_owned();
    let denied = request(
        &app,
        Method::POST,
        "/portal-api/scenarios/reset",
        Some(json!({})),
        &[("cookie", &cookie_header)],
    )
    .await;
    assert_eq!(denied.status, 403);
    assert_eq!(denied.json()["code"], "CSRF_TOKEN_INVALID");
    let allowed = request(
        &app,
        Method::POST,
        "/portal-api/scenarios/reset",
        Some(json!({})),
        &[("cookie", &cookie_header), ("x-csrf-token", &csrf)],
    )
    .await;
    assert_eq!(allowed.status, 200);
    // Lock the victim account twice (portal_account_lockout = 2).
    for _ in 0..2 {
        let failed = request(
            &app,
            Method::POST,
            "/portal-api/auth/login",
            Some(json!({"username": "locked_user", "password": "wrong-password"})),
            &[],
        )
        .await;
        assert_eq!(failed.status, 401);
    }
    let locked = request(
        &app,
        Method::POST,
        "/portal-api/auth/login",
        Some(json!({"username": "locked_user", "password": "wrong-again"})),
        &[],
    )
    .await;
    assert_eq!(locked.status, 429);
    // Logout revokes the persisted session.
    let logout = request(
        &app,
        Method::POST,
        "/portal-api/auth/logout",
        Some(json!({})),
        &[("authorization", &bearer)],
    )
    .await;
    assert_eq!(logout.status, 200, "logout failed: {:?}", logout.json());
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_portal_sessions WHERE revoked_at IS NOT NULL")
            .await,
        1
    );
    let rejected = request(
        &app,
        Method::GET,
        "/portal-api/auth/me",
        None,
        &[("authorization", &bearer)],
    )
    .await;
    assert_eq!(rejected.status, 401);
    drop(app);

    // Reopen on the same schema: schema migration is idempotent, revoked sessions stay revoked
    // and durable lockout survives the restart.
    let state2 = AppState::new(db.config()).expect("reopen postgres state");
    assert_eq!(
        state2.db.schema_version().expect("schema version"),
        LATEST_POSTGRES_VERSION
    );
    assert_eq!(
        db.query_count("SELECT count(*) FROM fake_schema_version")
            .await,
        LATEST_POSTGRES_VERSION
    );
    let app2 = service(state2).await;
    let rejected_after_restart = request(
        &app2,
        Method::GET,
        "/portal-api/auth/me",
        None,
        &[("authorization", &bearer)],
    )
    .await;
    assert_eq!(rejected_after_restart.status, 401);
    let still_locked = request(
        &app2,
        Method::POST,
        "/portal-api/auth/login",
        Some(json!({"username": "locked_user", "password": "wrong-again"})),
        &[],
    )
    .await;
    assert_eq!(still_locked.status, 429);
    // A fresh login succeeds and the new session survives another restart.
    let login2 = request(
        &app2,
        Method::POST,
        "/portal-api/auth/login",
        Some(json!({"username": USER, "password": PASSWORD})),
        &[],
    )
    .await;
    assert_eq!(login2.status, 200);
    let token2 = login2.json()["token"].as_str().expect("token2").to_owned();
    drop(app2);
    let state3 = AppState::new(db.config()).expect("third postgres state");
    let app3 = service(state3).await;
    let bearer2 = format!("Bearer {token2}");
    let me2 = request(
        &app3,
        Method::GET,
        "/portal-api/auth/me",
        None,
        &[("authorization", &bearer2)],
    )
    .await;
    assert_eq!(me2.status, 200);
    drop(app3);
    db.cleanup().await;
}

#[ntex::test]
async fn concurrent_login_failures_cannot_exceed_the_lockout_threshold() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let state_a = AppState::new(db.config()).expect("postgres state a");
    let state_b = AppState::new(db.config()).expect("postgres state b");
    let app_a = service(state_a).await;
    let app_b = service(state_b).await;
    let futures = (0..8).map(|index| {
        let app = if index % 2 == 0 { &app_a } else { &app_b };
        async move {
            request(
                app,
                Method::POST,
                "/portal-api/auth/login",
                Some(json!({"username": "locked_race", "password": "wrong-password"})),
                &[],
            )
            .await
            .status
        }
    });
    let statuses = futures_util::future::join_all(futures).await;
    let invalid = statuses.iter().filter(|status| **status == 401).count();
    let locked = statuses.iter().filter(|status| **status == 429).count();
    assert_eq!(
        invalid, 2,
        "exactly the configured lockout threshold may evaluate: {statuses:?}"
    );
    assert_eq!(locked, 6, "the rest must be locked out: {statuses:?}");
    assert_eq!(
        db.query_count(
            "SELECT count(*) FROM fake_portal_login_attempts WHERE bucket = 'acct:locked_race'"
        )
        .await,
        2
    );
    drop(app_a);
    drop(app_b);
    db.cleanup().await;
}
