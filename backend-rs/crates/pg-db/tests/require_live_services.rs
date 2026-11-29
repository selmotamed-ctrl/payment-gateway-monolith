//! CI guard against silent database/Redis skips (chapter 8 §4, GAP-014).
//!
//! Many suites print `SKIP:` and return when PostgreSQL or Redis is unreachable so local runs work
//! without services. That is useful locally but hides a broken CI service container. When
//! `REQUIRE_DB_TESTS=1` (set by the Rust CI job) this test fails if either service is missing, so
//! the job cannot pass with every DB suite skipped.

use std::time::Duration;

use sqlx::postgres::PgPoolOptions;

#[tokio::test]
async fn live_postgres_and_redis_are_required_in_ci() {
    if std::env::var("REQUIRE_DB_TESTS").as_deref() != Ok("1") {
        println!("SKIP: REQUIRE_DB_TESTS is not 1");
        return;
    }

    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL is required in CI");
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&database_url)
        .await
        .expect("PostgreSQL must be reachable when REQUIRE_DB_TESTS=1");
    let version: i32 = sqlx::query_scalar("SELECT version FROM schema_versions WHERE id = 1")
        .fetch_one(&pool)
        .await
        .expect("the test database must be migrated before the suite runs");
    assert!(version >= 46, "unexpected schema version {version}");
    pool.close().await;

    let redis_url = std::env::var("STORAGE_TEST_REDIS_URL")
        .unwrap_or_else(|_| "redis://127.0.0.1:56379".into());
    let client = redis::Client::open(redis_url).expect("valid STORAGE_TEST_REDIS_URL");
    let mut connection = client
        .get_multiplexed_async_connection()
        .await
        .expect("Redis must be reachable when REQUIRE_DB_TESTS=1");
    let pong: String = redis::cmd("PING")
        .query_async(&mut connection)
        .await
        .expect("Redis PING must succeed");
    assert_eq!(pong, "PONG");
}
