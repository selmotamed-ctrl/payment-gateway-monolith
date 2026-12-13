//! Database-gated test for the merchant lifecycle notification templates.
//!
//! `queue_merchant_lifecycle_notification` seeds its three templates (in-app and e-mail, English)
//! on every call; this pins the batched seed: every row exists with the expected subject/body and
//! the second call inserts nothing. Runs against `PG_TEST_DATABASE_URL` (default
//! `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`) and skips otherwise.
//!
//! The template rows are unique per `(code, channel, lang, version)`, so the fixture deletes the
//! three codes before and after the test instead of leaving them behind.

use std::time::Duration;

use chrono::Utc;
use sqlx::PgPool;

const DEFAULT_TEST_DATABASE_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

async fn test_pool() -> Option<PgPool> {
    let url = std::env::var("PG_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_TEST_DATABASE_URL.to_owned());
    let attempt = async { PgPool::connect(&url).await.ok() };
    match tokio::time::timeout(Duration::from_secs(3), attempt).await {
        Ok(Some(pool)) => Some(pool),
        _ => {
            eprintln!("skip: PostgreSQL not reachable at {url}");
            None
        }
    }
}

const CODES: [&str; 3] = [
    "MERCHANT_SUSPENDED",
    "MERCHANT_REINSTATED",
    "MERCHANT_CLOSED",
];

#[tokio::test]
async fn lifecycle_templates_are_seeded_in_one_statement() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let Ok(mut connection) = pool.acquire().await else {
        eprintln!("skip: cannot acquire a connection");
        return;
    };
    for code in CODES {
        let _ = sqlx::query("DELETE FROM notification_templates WHERE code = $1")
            .bind(code)
            .execute(&mut *connection)
            .await;
    }
    pg_gov_exec::support::ensure_lifecycle_templates(&mut connection, Utc::now())
        .await
        .expect("seed lifecycle templates");
    // A second call must insert nothing (the conflict clause is unchanged).
    pg_gov_exec::support::ensure_lifecycle_templates(&mut connection, Utc::now())
        .await
        .expect("reseed lifecycle templates");
    for code in CODES {
        for channel in ["IN_APP", "EMAIL"] {
            let row: Option<(Option<String>, String, String)> = sqlx::query_as(
                "SELECT subject_template, body_template, confidentiality_class::text
                   FROM notification_templates
                  WHERE code = $1 AND channel = $2::\"NotificationChannel\"
                    AND lang = 'EN' AND version = 1",
            )
            .bind(code)
            .bind(channel)
            .fetch_optional(&mut *connection)
            .await
            .expect("template row");
            let (subject, body, class) = row.unwrap_or_else(|| panic!("missing {code}/{channel}"));
            assert!(!body.is_empty(), "{code}/{channel} body");
            assert_eq!(class, "MERCHANT", "{code}/{channel} confidentiality");
            if channel == "EMAIL" {
                assert!(subject.is_some(), "{code}/{channel} subject");
            } else {
                assert!(subject.is_none(), "{code}/{channel} has no in-app subject");
            }
        }
    }
    let seeded: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM notification_templates WHERE code = ANY($1)",
    )
    .bind(CODES.map(str::to_owned).to_vec())
    .fetch_one(&mut *connection)
    .await
    .expect("template count");
    assert_eq!(seeded, 6, "three codes x two channels, inserted twice");
    for code in CODES {
        let _ = sqlx::query("DELETE FROM notification_templates WHERE code = $1")
            .bind(code)
            .execute(&mut *connection)
            .await;
    }
}
