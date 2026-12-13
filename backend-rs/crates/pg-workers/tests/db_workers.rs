//! Database-gated integration tests for the concrete workers.
//!
//! They run against `PG_TEST_DATABASE_URL` (default
//! `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`, schema 46) and skip with
//! a message when that database is unreachable, so `cargo test -p pg-workers` is green on a machine
//! without PostgreSQL. Every test creates uniquely-named rows and removes them again; the
//! append-only tables are cleaned through the maintenance settings in
//! `pg_workers::db::APPEND_ONLY_CLEANUP_SQL` (superuser only).

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use pg_workers::cases::{platform_subject_key, MonitorPriority};
use pg_workers::checkpoint::{CheckpointService, ShardCaptureStatus};
use pg_workers::db::{now_tz, APPEND_ONLY_CLEANUP_SQL};
use pg_workers::inbox::{
    InboundError, InboundEventHandler, InboundEventRow, InboundInboxWorker, InboundOutcome,
    InboxConfig,
};
use pg_workers::monitor::{
    MonitorCaseClear, MonitorCaseRaise, MonitorCaseSink, MonitorConfig, MonitorContext,
    PgMonitorCaseSink, PlatformMonitorCheck, PlatformMonitorWorker,
};
use pg_workers::monitor_checks::{
    BackgroundJobQueueAgeCheck, CheckpointStalenessCheck, CommunicationReadinessCheck,
    CommunicationSettingsSource, CommunicationSnapshot, JournalDefaultPartitionCheck,
    KybScanBacklogCheck, ObjectStorageCheck, ObjectStorageHealth, ObjectStorageProbe,
    OldestPendingCheck, StaleUnknownCheck, UnscheduledRefundCheck, WorkerStalenessCheck,
};
use pg_workers::outbox::{
    enqueue_outbox_event, OutboxConsumer, OutboxEnvelope, OutboxRegistry, OutboxRelayConfig,
    OutboxRelayWorker, OutboxRetention,
};
use pg_workers::runtime::WorkerError;
use sqlx::{PgPool, Row};

const DEFAULT_TEST_DATABASE_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

async fn test_pool() -> Option<PgPool> {
    let url = std::env::var("PG_TEST_DATABASE_URL")
        .unwrap_or_else(|_| DEFAULT_TEST_DATABASE_URL.to_owned());
    let attempt = async {
        PgPool::connect(&url)
            .await
            .map_err(|error| error.to_string())
    };
    let pool = match tokio::time::timeout(Duration::from_secs(3), attempt).await {
        Ok(Ok(pool)) => pool,
        _ => {
            eprintln!("skip: PostgreSQL not reachable at {url}");
            return None;
        }
    };
    let version: Result<String, _> = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&pool)
        .await;
    if version.is_err() {
        eprintln!("skip: PostgreSQL session failed");
        return None;
    }
    Some(pool)
}

struct TestNoticeCipher;

impl pg_workers::notices::NoticeAddressCipher for TestNoticeCipher {
    fn seal(
        &self,
        address: &str,
        _associated_data: &str,
    ) -> Result<String, pg_workers::runtime::WorkerError> {
        Ok(format!("sealed:{}", address.len()))
    }
}

#[tokio::test]
async fn queued_notice_writes_both_channels_in_one_statement() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let Ok(mut conn) = pool.acquire().await else {
        eprintln!("skip: cannot acquire a connection");
        return;
    };
    let suffix = uuid::Uuid::now_v7().simple().to_string();
    let merchant_id = uuid::Uuid::now_v7();
    let user_id = uuid::Uuid::now_v7();
    let email = format!("notice-{suffix}@example.test");
    let event_key = format!("test-{suffix}");
    let event_pattern = format!("notice:{event_key}:%");
    let _ = sqlx::query("DELETE FROM notifications WHERE event_id LIKE $1")
        .bind(&event_pattern)
        .execute(&mut *conn)
        .await;
    sqlx::query(
        "INSERT INTO merchants
           (id, updated_at, legal_name, trade_name, status, kyb_status, risk_tier,
            onboarding_channel, country, contact_email, negative_balance_ceiling)
         VALUES ($1, now(), $2, $2, 'ACTIVE', 'VERIFIED', 'STANDARD', 'SELF_SERVICE', 'LY', $3, 0)",
    )
    .bind(merchant_id)
    .bind(format!("Notice Fixture {suffix}"))
    .bind(&email)
    .execute(&mut *conn)
    .await
    .expect("insert merchant");
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, status, merchant_id)
         VALUES ($1, now(), $2, 'MERCHANT_ADMIN', '[]'::jsonb, 'ACTIVE', $3)",
    )
    .bind(user_id)
    .bind(&email)
    .bind(merchant_id)
    .execute(&mut *conn)
    .await
    .expect("insert merchant admin");
    let definition = pg_workers::notices::join_request_draft_expired_notice();
    let cipher = TestNoticeCipher;
    let input = pg_workers::notices::QueueNoticeInput {
        definition: &definition,
        event_key: &event_key,
        payload: serde_json::json!({ "test": true }),
        user_id: None,
        merchant_id: Some(merchant_id),
        channels: None,
        lang: pg_types::generated::enums::NotificationLang::En,
        cipher: Some(&cipher),
        merchant_cache: None,
    };
    let created = pg_workers::notices::queue_notice(&mut conn, &input)
        .await
        .expect("queue the notice");
    assert_eq!(created, 2, "in-app and e-mail in one statement");
    let again = pg_workers::notices::queue_notice(&mut conn, &input)
        .await
        .expect("repeat the notice");
    assert_eq!(again, 0, "the event ids make a repeat a no-op");
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT channel::text, address_masked, address_ciphertext
           FROM notifications WHERE event_id LIKE $1 ORDER BY channel::text",
    )
    .bind(&event_pattern)
    .fetch_all(&mut *conn)
    .await
    .expect("notification rows");
    assert_eq!(rows.len(), 2, "one row per channel");
    assert_eq!(rows[0].0, "EMAIL");
    assert!(
        rows[0].1.ends_with("@example.test") && !rows[0].1.contains(&suffix),
        "the e-mail address is masked: {}",
        rows[0].1
    );
    assert!(rows[0].2.starts_with("sealed:"), "the e-mail is sealed");
    assert_eq!(rows[1].0, "IN_APP");
    assert_eq!(rows[1].1, "in-app");
    assert!(rows[1].2.is_empty());
    let _ = sqlx::query("DELETE FROM notifications WHERE event_id LIKE $1")
        .bind(&event_pattern)
        .execute(&mut *conn)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await;
    let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
        .bind(merchant_id)
        .execute(&mut *conn)
        .await;
}

#[tokio::test]
async fn kyb_notice_writes_both_channels_in_one_statement() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let Ok(mut conn) = pool.acquire().await else {
        eprintln!("skip: cannot acquire a connection");
        return;
    };
    let suffix = uuid::Uuid::now_v7().simple().to_string();
    let merchant_id = uuid::Uuid::now_v7();
    let user_id = uuid::Uuid::now_v7();
    let email = format!("kyb-{suffix}@example.test");
    let event_key = format!("kybtest-{suffix}");
    let event_pattern = format!("kyb:{event_key}:%");
    let _ = sqlx::query("DELETE FROM notifications WHERE event_id LIKE $1")
        .bind(&event_pattern)
        .execute(&mut *conn)
        .await;
    sqlx::query(
        "INSERT INTO merchants
           (id, updated_at, legal_name, trade_name, status, kyb_status, risk_tier,
            onboarding_channel, country, contact_email, negative_balance_ceiling)
         VALUES ($1, now(), $2, $2, 'ACTIVE', 'VERIFIED', 'STANDARD', 'SELF_SERVICE', 'LY', $3, 0)",
    )
    .bind(merchant_id)
    .bind(format!("KYB Fixture {suffix}"))
    .bind(&email)
    .execute(&mut *conn)
    .await
    .expect("insert merchant");
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, status, merchant_id)
         VALUES ($1, now(), $2, 'MERCHANT_ADMIN', '[]'::jsonb, 'ACTIVE', $3)",
    )
    .bind(user_id)
    .bind(&email)
    .bind(merchant_id)
    .execute(&mut *conn)
    .await
    .expect("insert merchant admin");
    let definition = pg_workers::compliance_workers::notify::kyb_doc_expiring_notice();
    let cipher = TestNoticeCipher;
    let created = pg_workers::compliance_workers::notify::queue_kyb_notice(
        &mut conn,
        &definition,
        &event_key,
        &serde_json::json!({ "documentType": "COMMERCIAL_REGISTRY" }),
        merchant_id,
        Some(&cipher),
    )
    .await
    .expect("queue the KYB notice");
    assert_eq!(created, 2, "in-app and e-mail in one statement");
    let again = pg_workers::compliance_workers::notify::queue_kyb_notice(
        &mut conn,
        &definition,
        &event_key,
        &serde_json::json!({ "documentType": "COMMERCIAL_REGISTRY" }),
        merchant_id,
        Some(&cipher),
    )
    .await
    .expect("repeat the KYB notice");
    assert_eq!(again, 0, "the event ids make a repeat a no-op");
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT channel::text, address_masked FROM notifications
          WHERE event_id LIKE $1 ORDER BY channel::text",
    )
    .bind(&event_pattern)
    .fetch_all(&mut *conn)
    .await
    .expect("notification rows");
    assert_eq!(rows.len(), 2, "one row per channel");
    let find = |channel: &str| {
        rows.iter()
            .find(|row| row.0 == channel)
            .map(|row| row.1.clone())
            .unwrap_or_default()
    };
    let email_masked = find("EMAIL");
    assert!(
        email_masked.ends_with("@example.test") && !email_masked.contains(&suffix),
        "the e-mail address is masked: {email_masked}"
    );
    // This path stores the masked recipient on both rows (the in-app row keeps the masked
    // address rather than the literal "in-app" the generic notice path writes).
    let in_app_masked = find("IN_APP");
    assert!(
        !in_app_masked.is_empty() && !in_app_masked.contains(&suffix),
        "the in-app address is masked: {in_app_masked}"
    );
    let _ = sqlx::query("DELETE FROM notifications WHERE event_id LIKE $1")
        .bind(&event_pattern)
        .execute(&mut *conn)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await;
    let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
        .bind(merchant_id)
        .execute(&mut *conn)
        .await;
}

#[tokio::test]
async fn address_notice_writes_every_channel_in_one_statement() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let Ok(mut conn) = pool.acquire().await else {
        eprintln!("skip: cannot acquire a connection");
        return;
    };
    let suffix = uuid::Uuid::now_v7().simple().to_string();
    let event_key = format!("addrtest-{suffix}");
    let event_pattern = format!("notice:{event_key}:%");
    let _ = sqlx::query("DELETE FROM notifications WHERE event_id LIKE $1")
        .bind(&event_pattern)
        .execute(&mut *conn)
        .await;
    let definition = pg_workers::notices::join_request_draft_expired_notice();
    let channels = [
        pg_types::generated::enums::NotificationChannel::InApp,
        pg_types::generated::enums::NotificationChannel::Email,
        pg_types::generated::enums::NotificationChannel::Sms,
    ];
    let email = format!("addr-{suffix}@example.test");
    let phone = "+218910000001";
    let cipher = TestNoticeCipher;
    let input = pg_workers::notices::AddressNoticeInput {
        definition: &definition,
        event_key: &event_key,
        email: Some(&email),
        phone: Some(phone),
        channels: &channels,
        lang: pg_types::generated::enums::NotificationLang::En,
        cipher: Some(&cipher),
    };
    let created = pg_workers::notices::queue_address_notice(&mut conn, &input)
        .await
        .expect("queue the address notice");
    assert_eq!(created, 3, "in-app, e-mail and SMS in one statement");
    let again = pg_workers::notices::queue_address_notice(&mut conn, &input)
        .await
        .expect("repeat the address notice");
    assert_eq!(again, 0, "the event ids make a repeat a no-op");
    struct AddressRow {
        channel: String,
        masked: String,
        ciphertext: String,
        recipient_user_id: Option<uuid::Uuid>,
        recipient_merchant_id: Option<uuid::Uuid>,
    }
    let rows: Vec<AddressRow> = sqlx::query(
        "SELECT channel::text AS channel, address_masked, address_ciphertext, recipient_user_id,
                recipient_merchant_id
           FROM notifications WHERE event_id LIKE $1 ORDER BY channel::text",
    )
    .bind(&event_pattern)
    .fetch_all(&mut *conn)
    .await
    .expect("notification rows")
    .into_iter()
    .map(|row| AddressRow {
        channel: row.try_get("channel").expect("channel"),
        masked: row.try_get("address_masked").expect("masked"),
        ciphertext: row.try_get("address_ciphertext").expect("ciphertext"),
        recipient_user_id: row.try_get("recipient_user_id").expect("user id"),
        recipient_merchant_id: row.try_get("recipient_merchant_id").expect("merchant id"),
    })
    .collect();
    let _ = sqlx::query("DELETE FROM notifications WHERE event_id LIKE $1")
        .bind(&event_pattern)
        .execute(&mut *conn)
        .await;
    assert_eq!(rows.len(), 3, "one row per channel");
    let by_channel = |channel: &str| {
        rows.iter()
            .find(|row| row.channel == channel)
            .unwrap_or_else(|| panic!("missing {channel}"))
    };
    assert_eq!(by_channel("IN_APP").masked, "in-app");
    let email_row = by_channel("EMAIL");
    assert!(
        email_row.masked.ends_with("@example.test") && !email_row.masked.contains(&suffix),
        "the e-mail address is masked: {}",
        email_row.masked
    );
    assert!(email_row.ciphertext.starts_with("sealed:"));
    let sms_row = by_channel("SMS");
    assert!(!sms_row.masked.contains("910000001"), "the phone is masked");
    assert!(sms_row.ciphertext.starts_with("sealed:"));
    for row in &rows {
        assert!(
            row.recipient_user_id.is_none() && row.recipient_merchant_id.is_none(),
            "no recipient ids"
        );
    }
}

#[tokio::test]
async fn silent_stage_claims_are_one_statement_and_idempotent() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let subject = format!("stage-test-{}", uuid::Uuid::now_v7().simple());
    let mut tx = pool.begin().await.expect("stage tx");
    let stages = vec!["D30".to_owned(), "D7".to_owned()];
    let created = pg_workers::lifecycle_workers::claim_stages(
        &mut tx,
        "ACCESS_TOKEN",
        &subject,
        &stages,
        Some(&serde_json::json!({ "silent": true })),
    )
    .await
    .expect("claim stages");
    assert_eq!(created, 2, "both silent stages in one statement");
    let again = pg_workers::lifecycle_workers::claim_stages(
        &mut tx,
        "ACCESS_TOKEN",
        &subject,
        &stages,
        Some(&serde_json::json!({ "silent": true })),
    )
    .await
    .expect("repeat claim");
    assert_eq!(again, 0, "the conflict clause makes a repeat a no-op");
    // The subject's own stage is then claimed (or already claimed) exactly once.
    assert!(pg_workers::lifecycle_workers::claim_stage(
        &mut tx,
        "ACCESS_TOKEN",
        &subject,
        "D1",
        None
    )
    .await
    .expect("own stage"));
    assert!(!pg_workers::lifecycle_workers::claim_stage(
        &mut tx,
        "ACCESS_TOKEN",
        &subject,
        "D1",
        None
    )
    .await
    .expect("own stage repeat"));
    let rows: Vec<(String, bool)> = sqlx::query_as(
        "SELECT stage, COALESCE((detail_json->>'silent')::boolean, false) FROM deadline_stages
          WHERE subject_type = 'ACCESS_TOKEN' AND subject_id = $1 ORDER BY stage",
    )
    .bind(&subject)
    .fetch_all(&mut *tx)
    .await
    .expect("stage rows");
    assert_eq!(rows.len(), 3, "two silent stages and the own stage");
    let silent: Vec<&str> = rows
        .iter()
        .filter(|(_, silent)| *silent)
        .map(|(stage, _)| stage.as_str())
        .collect();
    assert_eq!(
        silent,
        vec!["D30", "D7"],
        "the silent stages carry the detail"
    );
    pg_workers::lifecycle_workers::claim_stages(&mut tx, "ACCESS_TOKEN", &subject, &[], None)
        .await
        .expect("empty stage list");
    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn staff_notice_writes_every_recipient_in_one_statement() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let Ok(mut conn) = pool.acquire().await else {
        eprintln!("skip: cannot acquire a connection");
        return;
    };
    let suffix = uuid::Uuid::now_v7().simple().to_string();
    let event_key = format!("stafftest-{suffix}");
    let event_pattern = format!("notice:{event_key}:%");
    let _ = sqlx::query("DELETE FROM notifications WHERE event_id LIKE $1")
        .bind(&event_pattern)
        .execute(&mut *conn)
        .await;
    let with_email = uuid::Uuid::now_v7();
    let without_email = uuid::Uuid::now_v7();
    for (id, email) in [
        (with_email, Some(format!("staff-{suffix}@example.test"))),
        (without_email, None),
    ] {
        sqlx::query(
            "INSERT INTO users (id, updated_at, email, role, authorities_map, status)
             VALUES ($1, now(), $2, 'OPERATOR', '[]'::jsonb, 'ACTIVE')",
        )
        .bind(id)
        .bind(email.as_deref().unwrap_or(""))
        .execute(&mut *conn)
        .await
        .expect("insert staff user");
    }
    let definition = pg_workers::notices::join_request_draft_expired_notice();
    let cipher = TestNoticeCipher;
    let recipients = [with_email, without_email];
    let created = pg_workers::lifecycle_workers::notify_staff(
        &mut conn,
        &definition,
        &event_key,
        &serde_json::json!({ "test": true }),
        &recipients,
        Some(&cipher),
    )
    .await
    .expect("queue the staff notice");
    assert_eq!(
        created, 3,
        "two channels for the e-mailed user, one for the other"
    );
    let again = pg_workers::lifecycle_workers::notify_staff(
        &mut conn,
        &definition,
        &event_key,
        &serde_json::json!({ "test": true }),
        &recipients,
        Some(&cipher),
    )
    .await
    .expect("repeat the staff notice");
    assert_eq!(again, 0, "the event ids make a repeat a no-op");
    let rows: Vec<(String, String, String, Option<uuid::Uuid>)> = sqlx::query_as(
        "SELECT event_id, channel::text, address_masked, recipient_user_id
           FROM notifications WHERE event_id LIKE $1 ORDER BY event_id",
    )
    .bind(&event_pattern)
    .fetch_all(&mut *conn)
    .await
    .expect("notification rows");
    let _ = sqlx::query("DELETE FROM notifications WHERE event_id LIKE $1")
        .bind(&event_pattern)
        .execute(&mut *conn)
        .await;
    for id in [with_email, without_email] {
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(id)
            .execute(&mut *conn)
            .await;
    }
    assert_eq!(rows.len(), 3, "one row per addressable channel");
    let with_email_rows: Vec<&(String, String, String, Option<uuid::Uuid>)> = rows
        .iter()
        .filter(|row| row.3 == Some(with_email))
        .collect();
    assert_eq!(with_email_rows.len(), 2, "in-app and e-mail");
    assert!(with_email_rows
        .iter()
        .any(|row| row.1 == "EMAIL" && row.2.ends_with("@example.test")));
    assert!(with_email_rows
        .iter()
        .any(|row| row.1 == "IN_APP" && row.2 == "in-app"));
    let without_rows: Vec<&(String, String, String, Option<uuid::Uuid>)> = rows
        .iter()
        .filter(|row| row.3 == Some(without_email))
        .collect();
    assert_eq!(without_rows.len(), 1, "no e-mail address, in-app only");
    assert_eq!(without_rows[0].1, "IN_APP");
}

#[tokio::test]
async fn notice_templates_are_seeded_in_one_statement() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let definition = pg_workers::notices::join_request_draft_expired_notice();
    let code = definition.code;
    let mut connection = match pool.acquire().await {
        Ok(connection) => connection,
        Err(error) => {
            eprintln!("skip: {error}");
            return;
        }
    };
    let _ = sqlx::query("DELETE FROM notification_templates WHERE code = $1")
        .bind(code)
        .execute(&mut *connection)
        .await;
    pg_workers::notices::ensure_notice_templates(&mut connection, &[&definition])
        .await
        .expect("seed notice templates");
    // A second call must insert nothing (the conflict clause is unchanged).
    pg_workers::notices::ensure_notice_templates(&mut connection, &[&definition])
        .await
        .expect("reseed notice templates");
    for template in &definition.templates {
        let row: Option<(Option<String>, String, String)> = sqlx::query_as(
            "SELECT subject_template, body_template, confidentiality_class::text
               FROM notification_templates
              WHERE code = $1 AND channel = $2::\"NotificationChannel\"
                AND lang = $3::\"NotificationLang\" AND version = 1",
        )
        .bind(code)
        .bind(template.channel.as_str())
        .bind(template.lang.as_str())
        .fetch_optional(&mut *connection)
        .await
        .expect("template row");
        let (subject, body, class) = row.expect("the template row exists");
        assert_eq!(subject.as_deref(), template.subject, "{code} subject");
        assert_eq!(body, template.body, "{code} body");
        assert_eq!(
            class,
            format!("{:?}", definition.audience).to_uppercase(),
            "{code} confidentiality"
        );
    }
    let seeded: i64 =
        sqlx::query_scalar("SELECT count(*)::bigint FROM notification_templates WHERE code = $1")
            .bind(code)
            .fetch_one(&mut *connection)
            .await
            .expect("template count");
    assert_eq!(
        seeded,
        i64::try_from(definition.templates.len()).unwrap_or(0),
        "one row per template, inserted twice"
    );
    let _ = sqlx::query("DELETE FROM notification_templates WHERE code = $1")
        .bind(code)
        .execute(&mut *connection)
        .await;
}

async fn exec_cleanup(pool: &PgPool, statements: &[(&str, Vec<String>)]) {
    let Ok(mut tx) = pool.begin().await else {
        return;
    };
    let _ = sqlx::query(APPEND_ONLY_CLEANUP_SQL).execute(&mut *tx).await;
    for (sql, values) in statements {
        let mut query = sqlx::query(sqlx::AssertSqlSafe(*sql));
        for value in values {
            query = query.bind(value.as_str());
        }
        let _ = query.execute(&mut *tx).await;
    }
    let _ = tx.commit().await;
}

// -------------------------------------------------------------------------------------------
// Outbox relay
// -------------------------------------------------------------------------------------------

struct FlakyConsumer {
    failing_aggregate: String,
}

#[async_trait]
impl OutboxConsumer for FlakyConsumer {
    async fn consume(
        &self,
        _conn: &mut sqlx::PgConnection,
        events: &[OutboxEnvelope],
    ) -> Result<(), WorkerError> {
        if events
            .iter()
            .any(|event| event.aggregate_id == self.failing_aggregate)
        {
            return Err(WorkerError::Failed("poison event".to_owned()));
        }
        Ok(())
    }
}

#[tokio::test]
async fn outbox_relay_parks_a_poison_event_and_requeues_it() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let suffix = uuid::Uuid::now_v7().to_string();
    let topic = format!("test.worker.{suffix}");
    let good = format!("good-{suffix}");
    let bad = format!("bad-{suffix}");

    let mut conn = pool.acquire().await.expect("connection");
    for aggregate in [&good, &bad] {
        let event = OutboxEnvelope {
            id: String::new(),
            topic: topic.clone(),
            aggregate_type: "TEST".to_owned(),
            aggregate_id: aggregate.clone(),
            merchant_id: None,
            payload: serde_json::json!({ "suffix": suffix }),
        };
        enqueue_outbox_event(&mut conn, &event, now_tz())
            .await
            .expect("enqueue");
    }
    drop(conn);

    let registry = Arc::new(OutboxRegistry::new().with_per_event(
        &topic,
        Arc::new(FlakyConsumer {
            failing_aggregate: bad.clone(),
        }),
    ));
    let relay = OutboxRelayWorker::new(
        pool.clone(),
        registry,
        OutboxRelayConfig {
            interval_ms: 10,
            max_idle_interval_ms: 20,
            batch_size: 100,
            max_attempts: 2,
            retention: None,
            topics: Some(vec![topic.clone()]),
        },
    );

    // First drain: the good event is acknowledged, the bad one has attempt 1.
    let processed = relay.drain().await.expect("first drain");
    assert_eq!(processed, 1);
    let attempts: i32 =
        sqlx::query_scalar("SELECT attempts FROM outbox_events WHERE aggregate_id = $1")
            .bind(&bad)
            .fetch_one(&pool)
            .await
            .expect("attempts");
    assert_eq!(attempts, 1);
    let parked: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT parked_at FROM outbox_events WHERE aggregate_id = $1")
            .bind(&bad)
            .fetch_one(&pool)
            .await
            .expect("parked");
    assert!(parked.is_none());

    // Second drain parks it, audits it and opens one keyed case for the topic.
    relay.drain().await.expect("second drain");
    let row = sqlx::query("SELECT attempts, parked_at FROM outbox_events WHERE aggregate_id = $1")
        .bind(&bad)
        .fetch_one(&pool)
        .await
        .expect("parked row");
    assert_eq!(row.get::<i32, _>("attempts"), 2);
    assert!(row
        .get::<Option<chrono::DateTime<Utc>>, _>("parked_at")
        .is_some());

    let subject_key = format!("outbox.parked:{topic}");
    let case_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM operator_cases WHERE subject_key = $1 AND state <> 'RESOLVED'",
    )
    .bind(&subject_key)
    .fetch_one(&pool)
    .await
    .expect("case count");
    assert_eq!(case_count, 1);
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'OUTBOX_EVENT_PARKED' AND entity_id = $1",
    )
    .bind(
        sqlx::query_scalar::<_, i64>("SELECT id FROM outbox_events WHERE aggregate_id = $1")
            .bind(&bad)
            .fetch_one(&pool)
            .await
            .expect("bad id")
            .to_string(),
    )
    .fetch_one(&pool)
    .await
    .expect("audit count");
    assert_eq!(audit_count, 1);

    // A parked event is invisible to the next drain; requeue brings it back with attempts reset.
    let processed = relay.drain().await.expect("third drain");
    assert_eq!(processed, 0);
    let requeued = relay.requeue_parked(Some(&topic)).await.expect("requeue");
    assert_eq!(requeued, 1);
    let attempts: i32 =
        sqlx::query_scalar("SELECT attempts FROM outbox_events WHERE aggregate_id = $1")
            .bind(&bad)
            .fetch_one(&pool)
            .await
            .expect("reset attempts");
    assert_eq!(attempts, 0);

    exec_cleanup(
        &pool,
        &[
            (
                "DELETE FROM operator_case_events WHERE case_id IN (SELECT id FROM operator_cases WHERE subject_key = $1)",
                vec![subject_key.clone()],
            ),
            (
                "DELETE FROM operator_cases WHERE subject_key = $1",
                vec![subject_key.clone()],
            ),
            (
                "DELETE FROM audit_log WHERE action = 'OUTBOX_EVENT_PARKED' AND entity_id IN (SELECT id::text FROM outbox_events WHERE topic = $1)",
                vec![topic.clone()],
            ),
            ("DELETE FROM outbox_events WHERE topic = $1", vec![topic.clone()]),
        ],
    )
    .await;
}

#[tokio::test]
async fn outbox_prune_never_touches_pending_rows() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let suffix = uuid::Uuid::now_v7().to_string();
    let topic = format!("test.prune.{suffix}");
    let mut conn = pool.acquire().await.expect("connection");
    // The pending row is inserted FIRST so it owns a lower id than the processed row: the bounded
    // prune walks only below the oldest pending id, so the processed row must survive it.
    let pending_aggregate = format!("pending-{suffix}");
    let processed_aggregate = format!("processed-{suffix}");
    for (aggregate, processed) in [(&pending_aggregate, false), (&processed_aggregate, true)] {
        let event = OutboxEnvelope {
            id: String::new(),
            topic: topic.clone(),
            aggregate_type: "TEST".to_owned(),
            aggregate_id: aggregate.clone(),
            merchant_id: None,
            payload: serde_json::json!({}),
        };
        enqueue_outbox_event(&mut conn, &event, now_tz() - chrono::Duration::days(1))
            .await
            .expect("enqueue");
        if processed {
            sqlx::query(
                "UPDATE outbox_events SET processed_at = now() - interval '1 day' WHERE aggregate_id = $1",
            )
            .bind(&event.aggregate_id)
            .execute(&mut *conn)
            .await
            .expect("mark processed");
        }
    }
    drop(conn);

    let relay = OutboxRelayWorker::new(
        pool.clone(),
        Arc::new(OutboxRegistry::new().with_known_topic(&topic)),
        OutboxRelayConfig {
            retention: Some(OutboxRetention {
                retention_ms: 60_000,
                prune_interval_ms: 0,
                prune_batch_size: 100,
            }),
            topics: Some(vec![topic.clone()]),
            ..OutboxRelayConfig::default()
        },
    );
    let _ = relay.prune(Utc::now()).await.expect("prune");
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE topic = $1")
        .bind(&topic)
        .fetch_one(&pool)
        .await
        .expect("remaining");
    assert_eq!(
        remaining, 2,
        "the pending row pins the prune boundary and is never deleted"
    );
    let pending: String = sqlx::query_scalar(
        "SELECT aggregate_id FROM outbox_events WHERE topic = $1 AND processed_at IS NULL",
    )
    .bind(&topic)
    .fetch_one(&pool)
    .await
    .expect("pending id");
    assert_eq!(pending, pending_aggregate);

    exec_cleanup(
        &pool,
        &[(
            "DELETE FROM outbox_events WHERE topic = $1",
            vec![topic.clone()],
        )],
    )
    .await;
}

// -------------------------------------------------------------------------------------------
// Inbound inbox
// -------------------------------------------------------------------------------------------

struct RecordingHandler;

#[async_trait]
impl InboundEventHandler for RecordingHandler {
    async fn handle(&self, _event: &InboundEventRow) -> Result<InboundOutcome, InboundError> {
        Ok(InboundOutcome::processed())
    }
}

#[tokio::test]
async fn inbound_results_require_the_claim_owner() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let reference: Option<(uuid::Uuid, uuid::Uuid)> = sqlx::query_as(
        "SELECT v.gateway_id, c.id AS channel_id
           FROM confirmation_channels c
           JOIN gateway_versions v ON v.id = c.gateway_version_id
          ORDER BY c.created_at ASC LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .expect("reference rows");
    let Some((gateway_id, channel_id)) = reference else {
        eprintln!("skip: no confirmation channel in the test database");
        return;
    };

    let suffix = uuid::Uuid::now_v7().to_string();
    let owner = InboundInboxWorker::new(
        pool.clone(),
        InboxConfig {
            batch_size: 10,
            ..InboxConfig::default()
        }
        .with_worker_id("test-owner"),
        Arc::new(RecordingHandler),
    );
    let intruder = InboundInboxWorker::new(
        pool.clone(),
        InboxConfig::default().with_worker_id("test-intruder"),
        Arc::new(RecordingHandler),
    );

    let persisted = owner
        .persist_inbound_event(pg_workers::inbox::PersistInboundEvent {
            channel_id,
            gateway_id,
            env: "LIVE",
            raw_body: b"{\"event\":\"test\"}",
            headers: serde_json::json!({ "content-type": "application/json" }),
            source_ip: Some("127.0.0.1"),
            verified: true,
            verification_error: None,
            dedupe_key: &format!("test-inbox-{suffix}"),
            attempt_id: None,
        })
        .await
        .expect("persist");
    assert!(!persisted.duplicate);
    let duplicate = owner
        .persist_inbound_event(pg_workers::inbox::PersistInboundEvent {
            channel_id,
            gateway_id,
            env: "LIVE",
            raw_body: b"{\"event\":\"test\"}",
            headers: serde_json::json!({}),
            source_ip: None,
            verified: true,
            verification_error: None,
            dedupe_key: &format!("test-inbox-{suffix}"),
            attempt_id: None,
        })
        .await
        .expect("duplicate persist");
    assert!(duplicate.duplicate);
    assert_eq!(duplicate.id, persisted.id);

    // Claim as the owner directly (never drain the whole shared inbox).
    sqlx::query(
        "UPDATE inbound_events SET claimed_at = now(), claimed_by = 'test-owner', updated_at = now() WHERE id = $1",
    )
    .bind(persisted.id)
    .execute(&pool)
    .await
    .expect("claim");

    let event = sqlx::query_as::<_, InboundEventRow>(
        "SELECT id, channel_id, gateway_id, env, raw_body_bytes, redacted_headers_json, source_ip,
                verified, verification_error, dedupe_key, attempt_id, received_at, processed_at,
                processing_result, claimed_at, claimed_by
           FROM inbound_events WHERE id = $1",
    )
    .bind(persisted.id)
    .fetch_one(&pool)
    .await
    .expect("claimed row");

    assert!(!intruder
        .mark_processed(&event, "PROCESSED")
        .await
        .expect("intruder write"));
    let processed_at: Option<chrono::NaiveDateTime> =
        sqlx::query_scalar("SELECT processed_at FROM inbound_events WHERE id = $1")
            .bind(persisted.id)
            .fetch_one(&pool)
            .await
            .expect("processed_at");
    assert!(processed_at.is_none());

    assert!(owner
        .mark_processed(&event, "PROCESSED")
        .await
        .expect("owner write"));
    let row = sqlx::query(
        "SELECT processed_at, processing_result, claimed_by FROM inbound_events WHERE id = $1",
    )
    .bind(persisted.id)
    .fetch_one(&pool)
    .await
    .expect("finalized row");
    assert!(row
        .get::<Option<chrono::NaiveDateTime>, _>("processed_at")
        .is_some());
    assert_eq!(row.get::<String, _>("processing_result"), "PROCESSED");
    assert!(row.get::<Option<String>, _>("claimed_by").is_none());

    let _ = sqlx::query("DELETE FROM inbound_events WHERE dedupe_key = $1")
        .bind(format!("test-inbox-{suffix}"))
        .execute(&pool)
        .await;
}

// -------------------------------------------------------------------------------------------
// Ledger checkpoints
// -------------------------------------------------------------------------------------------

#[tokio::test]
async fn checkpoint_capture_advances_and_records_parity() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let gl_account_id = uuid::Uuid::now_v7();
    let seed_key = format!("test-checkpoint-{}", uuid::Uuid::now_v7());
    sqlx::query(
        "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, currency, shard_count, seed_key)
         VALUES ($1, now(), now(), 'TREASURY', 'LYD', 1, $2)",
    )
    .bind(gl_account_id)
    .bind(&seed_key)
    .execute(&pool)
    .await
    .expect("gl account");
    sqlx::query(
        "INSERT INTO gl_account_shards (gl_account_id, shard_id, current_balance, line_seq, updated_at)
         VALUES ($1, 0, 0, 0, now())
         ON CONFLICT (gl_account_id, shard_id) DO UPDATE SET current_balance = 0, line_seq = 0",
    )
    .bind(gl_account_id)
    .execute(&pool)
    .await
    .expect("shard");

    let service = CheckpointService::new(pool.clone());
    let noop = service
        .capture_shard(gl_account_id, 0)
        .await
        .expect("empty capture");
    assert_eq!(noop.status, ShardCaptureStatus::Noop);

    // The projection claims a sequence and a balance the journal does not back.
    sqlx::query(
        "INSERT INTO gl_shard_checkpoints
             (gl_account_id, shard_id, checkpoint_balance, checkpoint_seq, checkpoint_at, verified_at,
              status, failure_kind, consecutive_failures)
         VALUES ($1, 0, 99, 5, now(), now(), 'OK', NULL, 0)
         ON CONFLICT (gl_account_id, shard_id) DO UPDATE SET checkpoint_balance = 99, checkpoint_seq = 5",
    )
    .bind(gl_account_id)
    .execute(&pool)
    .await
    .expect("checkpoint");
    sqlx::query("UPDATE gl_account_shards SET current_balance = 100, line_seq = 5 WHERE gl_account_id = $1 AND shard_id = 0")
        .bind(gl_account_id)
        .execute(&pool)
        .await
        .expect("projection");

    let parity = service
        .capture_shard(gl_account_id, 0)
        .await
        .expect("parity capture");
    assert_eq!(parity.status, ShardCaptureStatus::Parity);
    assert!(!parity.drift.is_zero());
    assert!(parity.first_failure);
    let failures: i32 = sqlx::query_scalar(
        "SELECT consecutive_failures FROM gl_shard_checkpoints WHERE gl_account_id = $1 AND shard_id = 0",
    )
    .bind(gl_account_id)
    .fetch_one(&pool)
    .await
    .expect("failures");
    assert_eq!(failures, 1);

    // The worker's candidate query excludes the failed shard until the retry window elapses.
    let candidates = service
        .find_candidates(0, 1, 600, 100)
        .await
        .expect("candidates");
    assert!(candidates
        .iter()
        .all(|candidate| candidate.gl_account_id != gl_account_id));

    exec_cleanup(
        &pool,
        &[
            (
                "DELETE FROM gl_shard_checkpoints WHERE gl_account_id = $1::uuid",
                vec![gl_account_id.to_string()],
            ),
            (
                "DELETE FROM gl_account_shards WHERE gl_account_id = $1::uuid",
                vec![gl_account_id.to_string()],
            ),
            (
                "DELETE FROM gl_accounts WHERE id = $1::uuid",
                vec![gl_account_id.to_string()],
            ),
        ],
    )
    .await;
}

// -------------------------------------------------------------------------------------------
// Monitor checks: every SQL predicate against the real schema
// -------------------------------------------------------------------------------------------

struct HealthyVault;
#[async_trait]
impl ObjectStorageProbe for HealthyVault {
    async fn health(&self) -> Result<ObjectStorageHealth, String> {
        Ok(ObjectStorageHealth {
            ok: true,
            mode: "LOCAL".to_owned(),
            root_dir_or_url: "/tmp/vault".to_owned(),
            error: None,
        })
    }
}

struct ConfiguredComms;
#[async_trait]
impl CommunicationSettingsSource for ConfiguredComms {
    async fn configuration(&self) -> Result<CommunicationSnapshot, String> {
        Ok(CommunicationSnapshot {
            email_configured: true,
            ..CommunicationSnapshot::default()
        })
    }
}

#[tokio::test]
async fn platform_checks_execute_against_the_schema() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let ctx = MonitorContext {
        now: Utc::now(),
        registry: pg_workers::health::WorkerSnapshot::new(),
        pool: &pool,
    };
    let checks: Vec<Box<dyn PlatformMonitorCheck>> = vec![
        Box::new(OldestPendingCheck::outbox(300_000)),
        Box::new(OldestPendingCheck::audit_outbox(300_000)),
        Box::new(BackgroundJobQueueAgeCheck::new(
            300_000,
            MonitorPriority::P1,
        )),
        Box::new(KybScanBacklogCheck::new(7_200_000, MonitorPriority::P2)),
        Box::new(JournalDefaultPartitionCheck::new(
            1_000,
            MonitorPriority::P1,
        )),
        Box::new(StaleUnknownCheck::new(24, 5)),
        Box::new(UnscheduledRefundCheck::new(15, 5)),
        Box::new(CheckpointStalenessCheck::new(
            900_000,
            2.0,
            100,
            MonitorPriority::P2,
        )),
        Box::new(ObjectStorageCheck::new(Arc::new(HealthyVault), 1_800_000)),
        Box::new(CommunicationReadinessCheck::new(Arc::new(ConfiguredComms))),
    ];
    for check in checks {
        let result = check
            .run(&ctx)
            .await
            .unwrap_or_else(|error| panic!("{}: {error}", check.id()));
        // A seeded database legitimately has more stale shards than the check's LIMIT, so only the
        // scans with an unbounded subject set must report completeness.
        if check.id() != "checkpoint_stale" {
            assert!(
                result.complete,
                "{} must report a complete scan",
                check.id()
            );
        }
    }
}

// -------------------------------------------------------------------------------------------
// Platform monitor sink
// -------------------------------------------------------------------------------------------

#[tokio::test]
async fn monitor_sink_is_idempotent_per_subject_and_clears() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let suffix = uuid::Uuid::now_v7().to_string();
    let subject_key = platform_subject_key("worker_stale", Some(&format!("TestWorker-{suffix}")));
    let sink = PgMonitorCaseSink::new(
        pool.clone(),
        pg_workers::monitor::MonitorSinkConfig::default(),
    );
    let raise = MonitorCaseRaise {
        subject_key: subject_key.clone(),
        title: "Worker has stopped succeeding".to_owned(),
        detail: "TestWorker has had no successful tick for 10 min".to_owned(),
        priority: MonitorPriority::P1,
        now: Utc::now(),
    };
    assert!(sink.raise(&raise).await.expect("first raise"));
    assert!(!sink.raise(&raise).await.expect("second raise"));
    let active = sink
        .list_active_keys("platform.worker_stale")
        .await
        .expect("active keys");
    assert!(active.contains(&subject_key));

    let cases: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM operator_cases WHERE subject_key = $1 AND kind = 'MANUAL_REVIEW' AND state = 'OPEN'",
    )
    .bind(&subject_key)
    .fetch_one(&pool)
    .await
    .expect("case count");
    assert_eq!(cases, 1);

    sink.clear(&MonitorCaseClear {
        subject_key: subject_key.clone(),
        detail: "Condition no longer observed by the platform monitor".to_owned(),
        now: Utc::now(),
    })
    .await
    .expect("clear");
    let state: String =
        sqlx::query_scalar("SELECT state::text FROM operator_cases WHERE subject_key = $1")
            .bind(&subject_key)
            .fetch_one(&pool)
            .await
            .expect("state");
    assert_eq!(state, "RESOLVED");
    let code: Option<String> =
        sqlx::query_scalar("SELECT resolution_code FROM operator_cases WHERE subject_key = $1")
            .bind(&subject_key)
            .fetch_one(&pool)
            .await
            .expect("code");
    assert_eq!(code.as_deref(), Some("SOURCE_CLEARED"));
    assert!(sink
        .list_active_keys("platform.worker_stale")
        .await
        .expect("active after clear")
        .is_empty());

    // A cleared condition re-raises as a new case.
    assert!(sink.raise(&raise).await.expect("re-raise"));
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM operator_cases WHERE subject_key = $1 AND state <> 'RESOLVED'",
    )
    .bind(&subject_key)
    .fetch_one(&pool)
    .await
    .expect("open after re-raise");
    assert_eq!(open, 1);

    exec_cleanup(
        &pool,
        &[
            (
                "DELETE FROM audit_log WHERE entity_type = 'OPERATOR_CASE' AND entity_id IN (SELECT id::text FROM operator_cases WHERE subject_key = $1)",
                vec![subject_key.clone()],
            ),
            (
                "DELETE FROM operator_case_events WHERE case_id IN (SELECT id FROM operator_cases WHERE subject_key = $1)",
                vec![subject_key.clone()],
            ),
            (
                "DELETE FROM operator_cases WHERE subject_key = $1",
                vec![subject_key.clone()],
            ),
        ],
    )
    .await;
}

#[tokio::test]
async fn monitor_worker_raises_a_keyed_case_for_a_stale_worker() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let suffix = uuid::Uuid::now_v7().to_string();
    let check_id = format!("wprobe_{}", &suffix.replace('-', "")[..10]);
    // A dedicated check id keeps the test independent of the real worker names.
    struct LeakyCheck {
        id: &'static str,
        snapshot: pg_workers::health::WorkerSnapshot,
    }
    #[async_trait]
    impl pg_workers::monitor::PlatformMonitorCheck for LeakyCheck {
        fn id(&self) -> &'static str {
            self.id
        }
        async fn run(
            &self,
            _ctx: &pg_workers::monitor::MonitorContext<'_>,
        ) -> Result<pg_workers::monitor::MonitorCheckResult, WorkerError> {
            Ok(pg_workers::monitor::MonitorCheckResult::complete(
                WorkerStalenessCheck::findings(Utc::now(), &self.snapshot),
            ))
        }
    }
    // The check id must be a stable 'static string; use a shared leak for this test only.
    let leaked: &'static str = Box::leak(check_id.clone().into_boxed_str());
    let snapshot = pg_workers::health::WorkerSnapshot::new();
    let mut state = pg_workers::health::WorkerState::new("TestStaleWorker", false);
    state.running = true;
    state.interval_ms = 1_000;
    state.started_at = Some(
        (Utc::now() - chrono::Duration::seconds(600))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    );
    snapshot.register(state);

    let sink = Arc::new(PgMonitorCaseSink::new(
        pool.clone(),
        pg_workers::monitor::MonitorSinkConfig::default(),
    ));
    let worker = PlatformMonitorWorker::new(
        pool.clone(),
        vec![Arc::new(LeakyCheck {
            id: leaked,
            snapshot,
        })],
        sink,
        pg_workers::health::WorkerSnapshot::new(),
        MonitorConfig {
            interval_ms: 10,
            check_timeout_ms: 1_000,
            check_failure_threshold: 1,
        },
    )
    .expect("monitor");
    let summary = worker.tick_once().await.expect("tick");
    assert_eq!(
        summary.raised,
        vec![format!("platform.{leaked}:TestStaleWorker")]
    );

    exec_cleanup(
        &pool,
        &[
            (
                "DELETE FROM audit_log WHERE entity_type = 'OPERATOR_CASE' AND entity_id IN (SELECT id::text FROM operator_cases WHERE subject_key = $1)",
                vec![format!("platform.{leaked}:TestStaleWorker")],
            ),
            (
                "DELETE FROM operator_case_events WHERE case_id IN (SELECT id FROM operator_cases WHERE subject_key = $1)",
                vec![format!("platform.{leaked}:TestStaleWorker")],
            ),
            (
                "DELETE FROM operator_cases WHERE subject_key = $1",
                vec![format!("platform.{leaked}:TestStaleWorker")],
            ),
        ],
    )
    .await;
}
