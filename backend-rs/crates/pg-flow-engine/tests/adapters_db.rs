//! Database-gated integration tests for the flow-engine adapters.
//!
//! They run against `PG_TEST_DATABASE_URL` (default
//! `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`, schema 46) and print a
//! `SKIP:` line when the database is unreachable.
//!
//! Every fixture and every write happens inside one transaction that is rolled back at the end, so
//! the append-only journal (`journal_entries`, `journal_lines`), `operator_case_events` and
//! `outbox_events` are never left behind.

mod adapters_support;

use adapters_support::{dec, seed, test_pool, CURRENCY};
use pg_domain_flow::PaymentStatus;
use pg_domain_ledger::LedgerScenario;
use pg_flow_engine::adapters::{
    ledger::confirmation_template, PgCaseSink, PgFlowProvider, PgFlowStore, PgLedgerAdapter,
    PgSlotStore,
};
use pg_flow_engine::{
    Attempt, AttemptPatch, CasePriority, ConfirmationPosting, EngineError, Environment, FeeBearer,
    FlowPhase, OperatorCaseInput, OwnershipMode, ScenarioPosting, StepLogRecord, StoreError,
};
use sqlx::PgPool;
use uuid::Uuid;

async fn prepare(pool: &PgPool) -> sqlx::Transaction<'_, sqlx::Postgres> {
    pool.begin().await.expect("transaction")
}

// ---------------------------------------------------------------------------------------------
// FlowStore
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn loads_the_pinned_attempt_projection() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let store = PgFlowStore::new(pool.clone());

    let attempt = store
        .load_attempt_on(&mut tx, &fixture.attempt_id.to_string())
        .await
        .expect("load attempt")
        .expect("attempt exists");

    assert_eq!(attempt.id, fixture.attempt_id.to_string());
    assert_eq!(attempt.reference, fixture.reference);
    assert_eq!(attempt.status, PaymentStatus::Created);
    assert_eq!(attempt.env, Environment::Live);
    assert_eq!(attempt.currency, CURRENCY);
    assert_eq!(attempt.ownership_mode, OwnershipMode::PlatformClearing);
    assert_eq!(attempt.fee_bearer, FeeBearer::MerchantAbsorbs);
    assert!(attempt.fee_accrual, "route cost_model accrues the fee");
    assert_eq!(attempt.max_otp_attempts, Some(3));
    assert_eq!(attempt.mismatch_tolerance, Some(dec("0.0100")));
    assert_eq!(
        attempt.gateway_id,
        Some(fixture.gateway_id.to_string()),
        "the gateway is derived from the pinned version"
    );
    assert_eq!(
        attempt.context.get("customer_mobile"),
        Some(&serde_json::json!("0912345678"))
    );
    assert_eq!(attempt.requested_amount, dec("100.0000"));
    assert_eq!(attempt.total_charged_amount, dec("100.0000"));
    assert!(attempt.context_ciphertext.is_none());

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn compare_and_set_status_writes_detect_a_stale_reader() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let store = PgFlowStore::new(pool.clone());
    let attempt_id = fixture.attempt_id.to_string();

    let mut patch =
        AttemptPatch::status(PaymentStatus::Authorizing).expected(PaymentStatus::Created);
    patch.point_of_no_return = Some(true);
    let updated = store
        .update_attempt_on(&mut tx, &attempt_id, patch)
        .await
        .expect("claim");
    assert_eq!(updated.status, PaymentStatus::Authorizing);
    assert!(updated.point_of_no_return);

    let stale = store
        .update_attempt_on(
            &mut tx,
            &attempt_id,
            AttemptPatch::status(PaymentStatus::Failed).expected(PaymentStatus::Created),
        )
        .await
        .expect_err("stale write must fail");
    match stale {
        StoreError::StateConflict { expected, observed } => {
            assert_eq!(expected, "CREATED");
            assert_eq!(observed, "AUTHORIZING");
        }
        other => panic!("expected a state conflict, got {other:?}"),
    }

    let terminal = store
        .update_attempt_on(
            &mut tx,
            &attempt_id,
            AttemptPatch::status(PaymentStatus::Succeeded).expected(PaymentStatus::Authorizing),
        )
        .await
        .expect("terminal write");
    assert_eq!(terminal.status, PaymentStatus::Succeeded);
    assert!(terminal.terminal_at.is_some());

    let outbox: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE topic = 'attempt.transitioned' AND aggregate_id = $1",
    )
    .bind(&attempt_id)
    .fetch_one(&mut *tx)
    .await
    .expect("outbox count");
    assert!(outbox >= 1, "the terminal write emits attempt.transitioned");

    let first_terminal: Option<chrono::NaiveDateTime> =
        sqlx::query_scalar("SELECT first_terminal_at FROM payment_attempts WHERE id = $1")
            .bind(fixture.attempt_id)
            .fetch_one(&mut *tx)
            .await
            .expect("first_terminal_at");
    assert!(first_terminal.is_some());

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn claim_authorizing_is_a_single_writer_and_honours_the_idempotency_hash() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let store = PgFlowStore::new(pool.clone());
    let attempt_id = fixture.attempt_id.to_string();
    let hash = "a".repeat(64);

    assert!(store
        .claim_authorizing_on(&mut tx, &attempt_id, Some(&hash))
        .await
        .expect("first claim"));
    assert!(!store
        .claim_authorizing_on(&mut tx, &attempt_id, Some(&hash))
        .await
        .expect("second claim"));

    // Rewind the status only; the stored hash must still refuse the repeated confirm.
    sqlx::query("UPDATE payment_attempts SET status = 'CREATED' WHERE id = $1")
        .bind(fixture.attempt_id)
        .execute(&mut *tx)
        .await
        .expect("rewind");
    assert!(!store
        .claim_authorizing_on(&mut tx, &attempt_id, Some(&hash))
        .await
        .expect("repeat with the same key"));

    let stored: Option<String> = sqlx::query_scalar(
        "SELECT customer_fields_masked #>> '{confirm_idempotency_key_hash}' \
           FROM payment_attempts WHERE id = $1",
    )
    .bind(fixture.attempt_id)
    .fetch_one(&mut *tx)
    .await
    .expect("stored hash");
    assert_eq!(stored.as_deref(), Some(hash.as_str()));

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn claim_finalize_allows_a_late_success_only_once_the_status_is_unchanged() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let store = PgFlowStore::new(pool.clone());
    let attempt_id = fixture.attempt_id.to_string();

    sqlx::query(
        "UPDATE payment_attempts SET status = 'FAILED', terminal_at = now(), first_terminal_at = now() \
          WHERE id = $1",
    )
    .bind(fixture.attempt_id)
    .execute(&mut *tx)
    .await
    .expect("mark failed");

    assert!(store
        .claim_finalize_on(&mut tx, &attempt_id, PaymentStatus::Failed)
        .await
        .expect("late-success claim"));

    sqlx::query("UPDATE payment_attempts SET status = 'SUCCEEDED' WHERE id = $1")
        .bind(fixture.attempt_id)
        .execute(&mut *tx)
        .await
        .expect("mark succeeded");
    assert!(!store
        .claim_finalize_on(&mut tx, &attempt_id, PaymentStatus::Failed)
        .await
        .expect("claimed by a later reader"));
    assert!(!store
        .claim_finalize_on(&mut tx, &attempt_id, PaymentStatus::Created)
        .await
        .expect("wrong status"));

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn a_finalize_claim_is_single_writer_until_the_marker_is_cleared() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let store = PgFlowStore::new(pool.clone());
    let attempt_id = fixture.attempt_id.to_string();

    sqlx::query("UPDATE payment_attempts SET status = 'AUTHORIZING' WHERE id = $1")
        .bind(fixture.attempt_id)
        .execute(&mut *tx)
        .await
        .expect("mark authorizing");

    assert!(store
        .claim_finalize_on(&mut tx, &attempt_id, PaymentStatus::Authorizing)
        .await
        .expect("first claim"));
    // An in-flight (or interrupted) finalize keeps the marker and refuses a second writer even
    // though the status has not moved; otherwise a concurrent callback would commit the slot twice.
    assert!(!store
        .claim_finalize_on(&mut tx, &attempt_id, PaymentStatus::Authorizing)
        .await
        .expect("second claim"));

    // Clearing the marker (the engine does this when the slot commit rolled back) re-arms the claim.
    store
        .update_attempt_on(
            &mut tx,
            &attempt_id,
            AttemptPatch {
                clear_substatus: true,
                expected_status: Some(PaymentStatus::Authorizing),
                ..AttemptPatch::default()
            },
        )
        .await
        .expect("release claim");
    assert!(store
        .claim_finalize_on(&mut tx, &attempt_id, PaymentStatus::Authorizing)
        .await
        .expect("retry claim"));

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn cancel_is_a_single_conditional_transition() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let store = PgFlowStore::new(pool.clone());
    let attempt_id = fixture.attempt_id.to_string();

    let first = store
        .cancel_attempt_on(&mut tx, &attempt_id)
        .await
        .expect("cancel");
    assert_eq!(first.status, PaymentStatus::Cancelled);
    assert!(first.released);

    let second = store
        .cancel_attempt_on(&mut tx, &attempt_id)
        .await
        .expect("repeat cancel");
    assert_eq!(second.status, PaymentStatus::Cancelled);
    assert!(!second.released);

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn records_step_logs_in_the_caller_transaction() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let store = PgFlowStore::new(pool.clone());

    store
        .record_step_on(
            &mut tx,
            StepLogRecord {
                attempt_id: fixture.attempt_id.to_string(),
                gateway_version_id: Some(fixture.gateway_version_id.to_string()),
                phase: FlowPhase::Initiate,
                step_id: fixture.step_id.to_string(),
                step_order: 0,
                redacted_request: serde_json::json!({"mobile_number": "0912345678"}),
                redacted_response_text: "{\"status\":\"OTP_SENT\"}".to_owned(),
                http_status: Some(200),
                duration_ms: 42,
                outcome: "SUCCEEDED".to_owned(),
                created_at: chrono::Utc::now(),
            },
        )
        .await
        .expect("record step");

    let (step_order, status, outcome, response): (i32, Option<i32>, String, String) =
        sqlx::query_as(
            "SELECT step_order, http_status, outcome, redacted_response_text \
           FROM attempt_step_logs WHERE attempt_id = $1",
        )
        .bind(fixture.attempt_id)
        .fetch_one(&mut *tx)
        .await
        .expect("step log row");
    assert_eq!(step_order, 0);
    assert_eq!(status, Some(200));
    assert_eq!(outcome, "SUCCEEDED");
    assert!(response.contains("OTP_SENT"));

    tx.rollback().await.expect("rollback");
}

// ---------------------------------------------------------------------------------------------
// FlowProvider
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn materialises_the_stored_flow_through_materialize_flow() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let attempt = fixture.attempt();
    let provider = PgFlowProvider::new(pool.clone()).without_cache();

    let steps = provider
        .load_steps_on(&mut tx, FlowPhase::Initiate, &attempt)
        .await
        .expect("flow steps");
    assert_eq!(steps.len(), 1);
    let step = &steps[0];
    assert_eq!(step.id, fixture.step_id.to_string());
    assert_eq!(step.order_index, 0);
    assert_eq!(
        step.url_template.as_deref(),
        Some("https://sandbox.adapters.test/verify"),
        "the named base URL is resolved and its trailing slash dropped"
    );
    assert_eq!(step.content_type.as_deref(), Some("application/json"));
    assert_eq!(
        step.side_effect,
        pg_flow_engine::SideEffect::SendsNotification
    );
    assert_eq!(
        step.retry_policy,
        pg_flow_engine::RetryPolicy::SafeWithCooldown
    );
    assert_eq!(step.parameters.len(), 1);
    assert_eq!(step.parameters[0].key, "mobile_number");
    assert_eq!(
        step.parameters[0].source,
        pg_flow_engine::ParameterSource::CustomerField
    );
    assert_eq!(step.outputs.len(), 1);
    assert_eq!(step.outputs[0].name, "process_id");
    assert_eq!(step.outputs[0].store_as, pg_flow_engine::OutputStore::State);
    assert_eq!(step.status_rules.len(), 1);
    assert_eq!(
        step.status_rules[0].canonical_status,
        pg_flow_engine::CanonicalStepStatus::AwaitingCustomer
    );

    let empty = provider
        .load_steps_on(&mut tx, FlowPhase::Submit, &attempt)
        .await
        .expect("no submit flow");
    assert!(empty.is_empty());

    tx.rollback().await.expect("rollback");
}

// ---------------------------------------------------------------------------------------------
// SlotStore
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn slot_reservation_commit_and_suspense_overflow_are_atomic() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let attempt = fixture.attempt();
    let slots = PgSlotStore::new(pool.clone());

    let reservation = slots.reserve_on(&mut tx, &attempt).await.expect("reserve");
    assert_eq!(
        reservation.reservation_id,
        format!("{}:{}", fixture.link_id, fixture.attempt_id)
    );
    assert_eq!(reservation.link_id, Some(fixture.link_id.to_string()));

    let busy = slots
        .reserve_on(&mut tx, &attempt)
        .await
        .expect_err("only one slot");
    assert!(busy.to_string().contains("no available slot"), "{busy}");

    let (locked,): (i32,) =
        sqlx::query_as("SELECT active_locked_count FROM payment_links WHERE id = $1")
            .bind(fixture.link_id)
            .fetch_one(&mut *tx)
            .await
            .expect("locked count");
    assert_eq!(locked, 1);

    let commit = slots.commit_on(&mut tx, &attempt).await.expect("commit");
    assert_eq!(commit.outcome, pg_flow_engine::SlotOutcome::Committed);
    let (confirmed, locked, state): (i32, i32, String) = sqlx::query_as(
        "SELECT confirmed_count, active_locked_count, state::text \
           FROM payment_links WHERE id = $1",
    )
    .bind(fixture.link_id)
    .fetch_one(&mut *tx)
    .await
    .expect("link counters");
    assert_eq!(confirmed, 1);
    assert_eq!(locked, 0);
    assert_eq!(state, "COMPLETED");
    let success_count: i32 =
        sqlx::query_scalar("SELECT success_count FROM attempt_groups WHERE id = $1")
            .bind(fixture.attempt_group_id)
            .fetch_one(&mut *tx)
            .await
            .expect("attempt group success count");
    assert_eq!(success_count, 1);

    // A second settlement on a single-use link is real money without a slot: SUSPENSE.
    let overflow = slots
        .commit_on(&mut tx, &attempt)
        .await
        .expect("suspense commit");
    assert_eq!(overflow.outcome, pg_flow_engine::SlotOutcome::Suspense);
    let success_after_suspense: i32 =
        sqlx::query_scalar("SELECT success_count FROM attempt_groups WHERE id = $1")
            .bind(fixture.attempt_group_id)
            .fetch_one(&mut *tx)
            .await
            .expect("attempt group success count after suspense");
    assert_eq!(
        success_after_suspense, 1,
        "the suspense path must not increment attempt_groups.success_count"
    );
    assert_eq!(overflow.reason.as_deref(), Some("SLOT_ALREADY_SETTLED"));
    let journal_entry_id = overflow.journal_entry_id.expect("suspense journal");
    assert!(Uuid::parse_str(&journal_entry_id).is_ok());
    let adjustment = overflow.adjustment_id.expect("refund draft");
    let operator_case = overflow.operator_case_id.expect("operator case");

    let (ref_type, ref_id): (String, String) =
        sqlx::query_as("SELECT ref_type::text, ref_id FROM journal_entries WHERE id = $1")
            .bind(Uuid::parse_str(&journal_entry_id).expect("uuid"))
            .fetch_one(&mut *tx)
            .await
            .expect("journal entry");
    assert_eq!(ref_type, "PAYMENT_ATTEMPT");
    assert_eq!(ref_id, fixture.attempt_id.to_string());

    let state: String = sqlx::query_scalar("SELECT state::text FROM adjustments WHERE id = $1")
        .bind(Uuid::parse_str(&adjustment).expect("uuid"))
        .fetch_one(&mut *tx)
        .await
        .expect("adjustment");
    assert_eq!(state, "PENDING_REVIEW");

    let (kind, priority, case_state, events): (String, String, String, i64) = sqlx::query_as(
        "SELECT c.kind::text, c.priority::text, c.state::text, \
                (SELECT count(*) FROM operator_case_events e WHERE e.case_id = c.id) \
           FROM operator_cases c WHERE c.id = $1",
    )
    .bind(Uuid::parse_str(&operator_case).expect("uuid"))
    .fetch_one(&mut *tx)
    .await
    .expect("operator case");
    assert_eq!(kind, "LATE_SUCCESS");
    assert_eq!(priority, "P1");
    assert_eq!(case_state, "OPEN");
    assert_eq!(events, 1);

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn slot_commit_increments_attempt_group_success_count_once() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let slots = PgSlotStore::new(pool.clone());

    // A non-infinite two-slot link with a second attempt sharing the same attempt group.
    sqlx::query("UPDATE payment_links SET use_count = 2 WHERE id = $1")
        .bind(fixture.link_id)
        .execute(&mut *tx)
        .await
        .expect("widen link slots");
    let second_attempt_id = Uuid::now_v7();
    let second_reference = format!("ADAPTERS-{second_attempt_id}");
    sqlx::query(
        r#"
INSERT INTO payment_attempts
    (id, updated_at, reference, link_id, attempt_group_id, application_id, merchant_id, rail_id,
     route_id, credential_set_id, gateway_version_id, commission_profile_id, env, mode, sub_mode,
     status, requested_amount, surcharge_amount, total_charged_amount, fee_bearer, settlement_target,
     wallet_id, wallet_gl_account_id, currency, customer_fields_masked, context_ciphertext,
     expires_at, grace_expires_at)
SELECT $1, now(), $2, link_id, attempt_group_id, application_id, merchant_id, rail_id, route_id,
       credential_set_id, gateway_version_id, commission_profile_id, env, mode, sub_mode, status,
       requested_amount, surcharge_amount, total_charged_amount, fee_bearer, settlement_target,
       wallet_id, wallet_gl_account_id, currency, customer_fields_masked, context_ciphertext,
       expires_at, grace_expires_at
  FROM payment_attempts WHERE id = $3
"#,
    )
    .bind(second_attempt_id)
    .bind(&second_reference)
    .bind(fixture.attempt_id)
    .execute(&mut *tx)
    .await
    .expect("insert second attempt");

    let first = fixture.attempt();
    let commit = slots
        .commit_on(&mut tx, &first)
        .await
        .expect("first commit");
    assert_eq!(commit.outcome, pg_flow_engine::SlotOutcome::Committed);
    let success_count: i32 =
        sqlx::query_scalar("SELECT success_count FROM attempt_groups WHERE id = $1")
            .bind(fixture.attempt_group_id)
            .fetch_one(&mut *tx)
            .await
            .expect("success count after first commit");
    assert_eq!(success_count, 1);
    let (confirmed, locked, state): (i32, i32, String) = sqlx::query_as(
        "SELECT confirmed_count, active_locked_count, state::text \
           FROM payment_links WHERE id = $1",
    )
    .bind(fixture.link_id)
    .fetch_one(&mut *tx)
    .await
    .expect("link counters after first commit");
    assert_eq!(confirmed, 1);
    assert_eq!(locked, 0);
    assert_eq!(state, "PENDING");

    let mut second = fixture.attempt();
    second.id = second_attempt_id.to_string();
    second.reference = second_reference;

    sqlx::query("SAVEPOINT second_commit")
        .execute(&mut *tx)
        .await
        .expect("savepoint");
    let error = slots
        .commit_on(&mut tx, &second)
        .await
        .expect_err("the second success in the group must be refused");
    assert!(
        matches!(error, StoreError::AttemptGroupAlreadySucceeded { .. }),
        "expected the typed group error, got {error:?}"
    );
    let engine = EngineError::from(error);
    assert_eq!(engine.status, 409);
    assert_eq!(engine.code, "ATTEMPT_GROUP_ALREADY_SUCCEEDED");
    let details = engine.details.expect("details");
    assert_eq!(details["constraint"], "attempt_groups_single_success");
    assert_eq!(details["linkId"], fixture.link_id.to_string());
    assert!(!details["customerFingerprint"]
        .as_str()
        .unwrap_or_default()
        .is_empty());
    sqlx::query("ROLLBACK TO SAVEPOINT second_commit")
        .execute(&mut *tx)
        .await
        .expect("rollback to savepoint");

    let success_after: i32 =
        sqlx::query_scalar("SELECT success_count FROM attempt_groups WHERE id = $1")
            .bind(fixture.attempt_group_id)
            .fetch_one(&mut *tx)
            .await
            .expect("success count after rollback");
    assert_eq!(success_after, 1);
    let (confirmed_after, locked_after): (i32, i32) = sqlx::query_as(
        "SELECT confirmed_count, active_locked_count FROM payment_links WHERE id = $1",
    )
    .bind(fixture.link_id)
    .fetch_one(&mut *tx)
    .await
    .expect("link counters after rollback");
    assert_eq!(confirmed_after, 1);
    assert_eq!(locked_after, 0);
    let posted: i64 =
        sqlx::query_scalar("SELECT count(*)::bigint FROM journal_entries WHERE ref_id = $1")
            .bind(second_attempt_id.to_string())
            .fetch_one(&mut *tx)
            .await
            .expect("journal entries for second attempt");
    assert_eq!(posted, 0, "no money posted for the rejected second success");

    tx.rollback().await.expect("rollback");
}

// ---------------------------------------------------------------------------------------------
// Ledger
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn ledger_posts_join_the_callers_transaction_and_roll_back_with_it() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let ledger = PgLedgerAdapter::new(pool.clone());
    let posting = ConfirmationPosting {
        attempt_id: fixture.attempt_id.to_string(),
        ownership_mode: OwnershipMode::PlatformClearing,
        fee_bearer: FeeBearer::MerchantAbsorbs,
        fee_accrual: false,
        amount: dec("100.0000"),
        surcharge_amount: dec("0.0000"),
        commission_amount: dec("3.0000"),
        merchant_amount: dec("97.0000"),
        gateway_fee_amount: Some(dec("1.0000")),
        provider_fee_amount: Some(dec("1.0000")),
        scenario: LedgerScenario::PlatformHeldConfirmation,
        merchant_id: Some(fixture.merchant_id.to_string()),
        gateway_id: Some(fixture.gateway_id.to_string()),
        credential_set_id: Some(fixture.credential_set_id.to_string()),
        wallet_gl_account_id: Some(fixture.wallet_gl_id.to_string()),
        currency: CURRENCY.to_owned(),
        env: Environment::Live,
    };
    // The template must balance before the database sees it.
    assert!(matches!(
        confirmation_template(&posting).expect("template"),
        pg_flow_engine::adapters::ScenarioTemplate::Post(_)
    ));

    let posted = ledger
        .post_confirmation_on(&mut tx, &posting)
        .await
        .expect("post confirmation");
    assert!(Uuid::parse_str(&posted.entry_id).is_ok());
    assert!(!posted.idempotent);
    assert!(!posted.entry_id.is_empty());

    let replay = ledger
        .post_confirmation_on(&mut tx, &posting)
        .await
        .expect("idempotent replay");
    assert_eq!(replay.entry_id, posted.entry_id);
    assert!(replay.idempotent);

    let lines: i64 =
        sqlx::query_scalar("SELECT count(*) FROM journal_lines WHERE entry_id = $1::uuid")
            .bind(&posted.entry_id)
            .fetch_one(&mut *tx)
            .await
            .expect("journal lines");
    assert_eq!(lines, 4, "treasury, provider fee, wallet and income");

    let scenario = ScenarioPosting {
        scenario: LedgerScenario::SuspenseSettlement,
        stage: None,
        ref_id: format!("{}-scenario", fixture.attempt_id),
        amount: dec("10.0000"),
        commission_amount: dec("0.0000"),
        merchant_amount: dec("0.0000"),
        ownership_mode: Some(OwnershipMode::PlatformClearing),
        merchant_id: Some(fixture.merchant_id.to_string()),
        gateway_id: Some(fixture.gateway_id.to_string()),
        credential_set_id: Some(fixture.credential_set_id.to_string()),
        wallet_gl_account_id: None,
        currency: CURRENCY.to_owned(),
        env: Environment::Live,
    };
    let scheduled = ledger
        .post_scenario_on(&mut tx, &scenario)
        .await
        .expect("post scenario");
    assert!(Uuid::parse_str(&scheduled.entry_id).is_ok());

    let reference = fixture.attempt_id.to_string();
    tx.rollback().await.expect("rollback");

    // A fresh connection cannot see the rolled-back posting.
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM journal_entries WHERE ref_id = $1")
            .bind(&reference)
            .fetch_one(&pool)
            .await
            .expect("count after rollback");
    assert_eq!(remaining, 0, "the posting joined the caller's transaction");
}

#[tokio::test]
async fn case_sink_writes_one_case_and_its_opened_event() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = prepare(&pool).await;
    let fixture = seed(&mut tx).await;
    let sink = PgCaseSink::new(pool.clone());
    let id = sink
        .open_on(
            &mut tx,
            &OperatorCaseInput {
                kind: "CONFLICT".to_owned(),
                priority: CasePriority::P1,
                attempt_id: fixture.attempt_id.to_string(),
                title: "Conflicting trusted signals".to_owned(),
                detail: "A failure arrived after a trusted success.".to_owned(),
                sla_due_at: chrono::Utc::now() + chrono::Duration::hours(4),
            },
        )
        .await
        .expect("open case");
    let (kind, priority, events): (String, String, i64) = sqlx::query_as(
        "SELECT c.kind::text, c.priority::text, \
                (SELECT count(*) FROM operator_case_events e WHERE e.case_id = c.id) \
           FROM operator_cases c WHERE c.id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .expect("case");
    assert_eq!(kind, "CONFLICT");
    assert_eq!(priority, "P1");
    assert_eq!(events, 1);
    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn finalize_no_key_update_with_ledger_entry_does_not_block_for_key_share() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let index_def: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes \
          WHERE schemaname = 'public' AND indexname = 'payment_attempts_ledger_entry_id_key'",
    )
    .fetch_one(&pool)
    .await
    .expect("indexdef");
    assert!(
        index_def.contains("WHERE (ledger_entry_id IS NOT NULL)"),
        "expected partial unique index on ledger_entry_id, got: {index_def}"
    );

    let pair: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT pa.id, je.id \
           FROM (SELECT id FROM payment_attempts WHERE ledger_entry_id IS NULL LIMIT 1) pa \
          CROSS JOIN ( \
                SELECT id FROM journal_entries j \
                 WHERE NOT EXISTS (SELECT 1 FROM payment_attempts p WHERE p.ledger_entry_id = j.id) \
                 LIMIT 1 \
          ) je",
    )
    .fetch_optional(&pool)
    .await
    .expect("find attempt and unused journal entry");
    let (attempt_id, entry_id, created_fixture) = match pair {
        Some((attempt_id, entry_id)) => (attempt_id, entry_id, None),
        None => {
            let mut setup_tx = pool.begin().await.expect("setup tx");
            let fixture = seed(&mut setup_tx).await;
            let entry_id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO journal_entries (id, updated_at, ref_type, ref_id, description) \
                 VALUES ($1, now(), 'ADJUSTMENT', $2, 'two-session lock test')",
            )
            .bind(entry_id)
            .bind(format!("lock-test-{entry_id}"))
            .execute(&mut *setup_tx)
            .await
            .expect("insert journal entry");
            setup_tx.commit().await.expect("commit setup fixture");
            (fixture.attempt_id, entry_id, Some(fixture))
        }
    };

    let store = PgFlowStore::new(pool.clone());
    let mut tx1 = pool.begin().await.expect("tx1");
    let loaded = store
        .load_attempt_for_update_on(&mut tx1, &attempt_id.to_string())
        .await
        .expect("load_attempt_for_update_on");
    assert!(loaded.is_some());
    sqlx::query(
        "UPDATE payment_attempts SET status = 'SUCCEEDED', ledger_entry_id = $2, updated_at = now() \
          WHERE id = $1",
    )
    .bind(attempt_id)
    .bind(entry_id)
    .execute(&mut *tx1)
    .await
    .expect("tx1 update ledger_entry_id");

    // A second session must be able to take FOR KEY SHARE immediately without blocking on tx1.
    let mut tx2 = pool.begin().await.expect("tx2");
    sqlx::query("SET LOCAL lock_timeout = '500ms'")
        .execute(&mut *tx2)
        .await
        .expect("set lock_timeout");
    let locked: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM payment_attempts WHERE id = $1 FOR KEY SHARE")
            .bind(attempt_id)
            .fetch_optional(&mut *tx2)
            .await
            .expect("tx2 FOR KEY SHARE must not block behind tx1 FOR NO KEY UPDATE");
    assert_eq!(locked, Some(1));

    tx2.rollback().await.expect("rollback tx2");
    tx1.rollback().await.expect("rollback tx1");

    if let Some(fixture) = created_fixture {
        // Remove the committed mutable fixture rows in reverse dependency order; the empty
        // `journal_entries` row is append-only and leaves ledger balance parity unchanged.
        for (sql, id) in [
            (
                "DELETE FROM payment_attempts WHERE id = $1",
                fixture.attempt_id,
            ),
            (
                "DELETE FROM status_rules WHERE gateway_version_id = $1",
                fixture.gateway_version_id,
            ),
            (
                "DELETE FROM step_outputs WHERE step_id = $1",
                fixture.step_id,
            ),
            (
                "DELETE FROM step_parameters WHERE step_id = $1",
                fixture.step_id,
            ),
            ("DELETE FROM flow_steps WHERE id = $1", fixture.step_id),
            ("DELETE FROM flows WHERE id = $1", fixture.flow_id),
            (
                "DELETE FROM attempt_groups WHERE id = $1",
                fixture.attempt_group_id,
            ),
            ("DELETE FROM payment_links WHERE id = $1", fixture.link_id),
            ("DELETE FROM rail_routes WHERE id = $1", fixture.route_id),
            (
                "DELETE FROM commission_profiles WHERE id = $1",
                fixture.commission_profile_id,
            ),
            (
                "DELETE FROM gateway_versions WHERE id = $1",
                fixture.gateway_version_id,
            ),
            (
                "DELETE FROM credential_sets WHERE id = $1",
                fixture.credential_set_id,
            ),
            ("DELETE FROM gateways WHERE id = $1", fixture.gateway_id),
            ("DELETE FROM rails WHERE id = $1", fixture.rail_id),
            (
                "DELETE FROM applications WHERE id = $1",
                fixture.application_id,
            ),
            ("DELETE FROM wallets WHERE id = $1", fixture.wallet_id),
            ("DELETE FROM merchants WHERE id = $1", fixture.merchant_id),
            ("DELETE FROM users WHERE id = $1", fixture.user_id),
        ] {
            let _ = sqlx::query(sql).bind(id).execute(&pool).await;
        }
        let _ = sqlx::query("DELETE FROM gl_accounts WHERE id = ANY($1::uuid[])")
            .bind(
                [
                    fixture.wallet_gl_id,
                    fixture.treasury_id,
                    fixture.income_id,
                    fixture.provider_fee_id,
                    fixture.gateway_clearing_id,
                    fixture.suspense_id,
                ]
                .as_slice(),
            )
            .execute(&pool)
            .await;
    }
}

/// The in-memory attempt used by the provider test keeps the fixture's ids.
#[allow(dead_code)]
fn fixture_attempt(fixture: &adapters_support::Fixture) -> Attempt {
    fixture.attempt()
}
