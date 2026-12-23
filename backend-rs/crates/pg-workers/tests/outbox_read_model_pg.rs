//! Live-PostgreSQL projection test for the outbox attempt read models.
//!
//! Run with `REQUIRE_DB_TESTS=1 cargo test -p pg-workers --test outbox_read_model_pg -- --nocapture`
//! against the migrated scratch database. The test rolls its transaction back and leaves no rows.

use std::str::FromStr;
use std::time::Duration;

use chrono::NaiveDate;
use pg_workers::outbox::{
    apply_attempt_read_model_deltas, AttemptReadModelDeltas, MerchantDailyDelta, RouteDailyDelta,
};
use rust_decimal::Decimal;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use uuid::Uuid;

const DEFAULT_TEST_DATABASE_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

fn database_url() -> Result<String, String> {
    if let Ok(url) = std::env::var("PG_TEST_DATABASE_URL") {
        if !url.trim().is_empty() {
            return Ok(url);
        }
    }
    if let Ok(url) = std::env::var("DATABASE_URL") {
        if !url.trim().is_empty() {
            return Ok(url);
        }
    }
    Err("PG_TEST_DATABASE_URL and DATABASE_URL are unset".to_owned())
}

async fn test_pool() -> Option<PgPool> {
    let strict = std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1");
    let url = match database_url() {
        Ok(url) => url,
        Err(error) => {
            if strict {
                panic!("REQUIRE_DB_TESTS=1 but {error}");
            }
            eprintln!("SKIP: {error} ({DEFAULT_TEST_DATABASE_URL} not used automatically)");
            return None;
        }
    };
    let connect = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(3))
        .connect(&url);
    let pool = match tokio::time::timeout(Duration::from_secs(3), connect).await {
        Ok(Ok(pool)) => pool,
        Ok(Err(error)) => {
            if strict {
                panic!("REQUIRE_DB_TESTS=1 but PostgreSQL connect failed at {url}: {error}");
            }
            eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
            return None;
        }
        Err(_) => {
            if strict {
                panic!("REQUIRE_DB_TESTS=1 but PostgreSQL connect timed out at {url}");
            }
            eprintln!("SKIP: PostgreSQL connect timed out at {url}");
            return None;
        }
    };
    let probe = sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&pool);
    match tokio::time::timeout(Duration::from_secs(3), probe).await {
        Ok(Ok(_)) => Some(pool),
        Ok(Err(error)) => {
            if strict {
                panic!("REQUIRE_DB_TESTS=1 but PostgreSQL probe failed at {url}: {error}");
            }
            eprintln!("SKIP: PostgreSQL probe failed at {url}: {error}");
            None
        }
        Err(_) => {
            if strict {
                panic!("REQUIRE_DB_TESTS=1 but PostgreSQL probe timed out at {url}");
            }
            eprintln!("SKIP: PostgreSQL probe timed out at {url}");
            None
        }
    }
}

fn decimal(value: &str) -> Decimal {
    Decimal::from_str(value).expect("valid decimal")
}

#[tokio::test]
async fn relay_transaction_updates_merchant_and_route_read_models() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let merchant_id = Uuid::new_v4();
    let route_id = Uuid::new_v4();
    let day = NaiveDate::from_ymd_opt(2099, 1, 15).expect("valid far-future date");
    let mut tx = pool.begin().await.expect("begin projection transaction");

    let inserted = AttemptReadModelDeltas {
        merchants: vec![MerchantDailyDelta {
            merchant_id,
            day,
            currency: "LYD".to_owned(),
            attempt_count: 1,
            success_count: 0,
            failure_count: 0,
            gross_amount: decimal("125.0000"),
            net_amount: decimal("121.2500"),
            success_amount: Decimal::ZERO,
            success_net_amount: Decimal::ZERO,
        }],
        routes: vec![RouteDailyDelta {
            route_id,
            day,
            currency: "LYD".to_owned(),
            attempt_count: 1,
            success_count: 0,
            volume_amount: decimal("125.0000"),
        }],
    };
    apply_attempt_read_model_deltas(&mut tx, &inserted)
        .await
        .expect("apply inserted deltas");

    let merchant_row = sqlx::query(
        "SELECT attempt_count, success_count, failure_count, gross_amount::text AS gross_amount, \
                net_amount::text AS net_amount, success_amount::text AS success_amount, \
                success_net_amount::text AS success_net_amount \
           FROM rm_merchant_daily_stats \
          WHERE merchant_id = $1 AND day = $2 AND currency = 'LYD'",
    )
    .bind(merchant_id)
    .bind(day)
    .fetch_one(&mut *tx)
    .await
    .expect("inserted merchant read-model row");
    assert_eq!(merchant_row.get::<i32, _>("attempt_count"), 1);
    assert_eq!(merchant_row.get::<i32, _>("success_count"), 0);
    assert_eq!(merchant_row.get::<i32, _>("failure_count"), 0);
    assert_eq!(merchant_row.get::<String, _>("gross_amount"), "125.0000");
    assert_eq!(merchant_row.get::<String, _>("net_amount"), "121.2500");
    assert_eq!(merchant_row.get::<String, _>("success_amount"), "0.0000");
    assert_eq!(
        merchant_row.get::<String, _>("success_net_amount"),
        "0.0000"
    );

    let route_row = sqlx::query(
        "SELECT attempt_count, success_count, volume_amount::text AS volume_amount \
           FROM rm_route_daily_volumes \
          WHERE route_id = $1 AND day = $2 AND currency = 'LYD'",
    )
    .bind(route_id)
    .bind(day)
    .fetch_one(&mut *tx)
    .await
    .expect("inserted route read-model row");
    assert_eq!(route_row.get::<i32, _>("attempt_count"), 1);
    assert_eq!(route_row.get::<i32, _>("success_count"), 0);
    assert_eq!(route_row.get::<String, _>("volume_amount"), "125.0000");

    let succeeded = AttemptReadModelDeltas {
        merchants: vec![MerchantDailyDelta {
            merchant_id,
            day,
            currency: "LYD".to_owned(),
            attempt_count: 0,
            success_count: 1,
            failure_count: 0,
            gross_amount: Decimal::ZERO,
            net_amount: Decimal::ZERO,
            success_amount: decimal("125.0000"),
            success_net_amount: decimal("121.2500"),
        }],
        routes: vec![RouteDailyDelta {
            route_id,
            day,
            currency: "LYD".to_owned(),
            attempt_count: 0,
            success_count: 1,
            volume_amount: Decimal::ZERO,
        }],
    };
    apply_attempt_read_model_deltas(&mut tx, &succeeded)
        .await
        .expect("apply succeeded deltas");

    let merchant_row = sqlx::query(
        "SELECT attempt_count, success_count, failure_count, gross_amount::text AS gross_amount, \
                net_amount::text AS net_amount, success_amount::text AS success_amount, \
                success_net_amount::text AS success_net_amount \
           FROM rm_merchant_daily_stats \
          WHERE merchant_id = $1 AND day = $2 AND currency = 'LYD'",
    )
    .bind(merchant_id)
    .bind(day)
    .fetch_one(&mut *tx)
    .await
    .expect("updated merchant read-model row");
    assert_eq!(merchant_row.get::<i32, _>("attempt_count"), 1);
    assert_eq!(merchant_row.get::<i32, _>("success_count"), 1);
    assert_eq!(merchant_row.get::<i32, _>("failure_count"), 0);
    assert_eq!(merchant_row.get::<String, _>("gross_amount"), "125.0000");
    assert_eq!(merchant_row.get::<String, _>("net_amount"), "121.2500");
    assert_eq!(merchant_row.get::<String, _>("success_amount"), "125.0000");
    assert_eq!(
        merchant_row.get::<String, _>("success_net_amount"),
        "121.2500"
    );

    let route_row = sqlx::query(
        "SELECT attempt_count, success_count, volume_amount::text AS volume_amount \
           FROM rm_route_daily_volumes \
          WHERE route_id = $1 AND day = $2 AND currency = 'LYD'",
    )
    .bind(route_id)
    .bind(day)
    .fetch_one(&mut *tx)
    .await
    .expect("updated route read-model row");
    assert_eq!(route_row.get::<i32, _>("attempt_count"), 1);
    assert_eq!(route_row.get::<i32, _>("success_count"), 1);
    assert_eq!(route_row.get::<String, _>("volume_amount"), "125.0000");

    let merchant_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rm_merchant_daily_stats \
          WHERE merchant_id = $1 AND day = $2 AND currency = 'LYD' \
            AND attempt_count = 1 AND success_count = 1 AND failure_count = 0 \
            AND gross_amount = 125.0000 AND net_amount = 121.2500 \
            AND success_amount = 125.0000 AND success_net_amount = 121.2500",
    )
    .bind(merchant_id)
    .bind(day)
    .fetch_one(&mut *tx)
    .await
    .expect("merchant read-model exact row count");
    assert_eq!(merchant_rows, 1);
    let route_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rm_route_daily_volumes \
          WHERE route_id = $1 AND day = $2 AND currency = 'LYD' \
            AND attempt_count = 1 AND success_count = 1 AND volume_amount = 125.0000",
    )
    .bind(route_id)
    .bind(day)
    .fetch_one(&mut *tx)
    .await
    .expect("route read-model exact row count");
    assert_eq!(route_rows, 1);

    tx.rollback()
        .await
        .expect("rollback projection transaction");

    let merchant_rows_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rm_merchant_daily_stats \
          WHERE merchant_id = $1 AND day = $2 AND currency = 'LYD'",
    )
    .bind(merchant_id)
    .bind(day)
    .fetch_one(&pool)
    .await
    .expect("merchant read-model count after rollback");
    let route_rows_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rm_route_daily_volumes \
          WHERE route_id = $1 AND day = $2 AND currency = 'LYD'",
    )
    .bind(route_id)
    .bind(day)
    .fetch_one(&pool)
    .await
    .expect("route read-model count after rollback");
    assert_eq!(merchant_rows_after, 0);
    assert_eq!(route_rows_after, 0);

    println!(
        "OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2"
    );
}
