//! Background loops: automatic async-rail approval and expired-hold sweeping.
//! Ported from `engine/chaos/AutoApprovalScheduler.ts` and the `releaseExpiredHolds` interval in
//! `index.ts`.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::accounts::{capture_hold_conn, release_expired_holds};
use crate::chaos::{canonical_rail_code, scenario_map_in_plane, Scenario};
use crate::db::{now_iso, text, Transaction};
use crate::sql_compat::OptionalExtension;
use crate::state::AppState;
use crate::webhook::{DispatchInput, WebhookBehavior, WebhookService};

/// Approves every pending async rail whose scenario delay has elapsed.
///
/// Runs once per second. The hot path is deliberately two cheap reads: the configured
/// auto-approval delays (one row per rail) and, only when at least one is enabled, the pending
/// live transactions. Synthetic historical rows are never auto-approved: they mirror the seeded
/// core history, have no account holds, and would otherwise starve live tester traffic.
pub fn run_auto_approval_tick(state: &AppState, now_ms: i64) -> crate::error::ApiResult<usize> {
    let mut approved = 0usize;
    for plane in ["SANDBOX", "LIVE"] {
        let scenarios = scenario_map_in_plane(&state.db, plane)?;
        let auto_approval_configured = scenarios.values().any(|scenario| {
            scenario
                .auto_approve_async_after_sec
                .is_some_and(|delay| delay.is_finite() && delay > 0.0)
        });
        if !auto_approval_configured {
            // No rail in this plane is configured for auto-approval: do not scan transactions.
            continue;
        }
        let rows = state.db.query_json(
            "SELECT * FROM fake_transactions
              WHERE execution_plane = ? AND status IN ('AWAITING_ACTION','INITIATED')
                AND is_seeded_historical = 0
              ORDER BY created_at ASC LIMIT 200",
            vec![text(plane)],
        )?;
        for row in rows {
            let Some(rail_code) = row.get("rail_code").and_then(serde_json::Value::as_str) else {
                continue;
            };
            // Never auto-approve OTP-pull payments: those require a customer OTP submission.
            let collection_mode = row
                .get("collection_mode")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_ascii_uppercase();
            if matches!(collection_mode.as_str(), "OTP_PULL" | "HYBRID") {
                continue;
            }
            let canonical = canonical_rail_code(rail_code);
            let Some(scenario) = scenarios.get(&canonical) else {
                continue;
            };
            let Some(delay_seconds) = scenario
                .auto_approve_async_after_sec
                .filter(|delay| delay.is_finite() && *delay > 0.0)
            else {
                continue;
            };
            let Some(created_at) = row.get("created_at").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let Ok(created) = chrono::DateTime::parse_from_rfc3339(created_at) else {
                continue;
            };
            let delay_ms = (delay_seconds.clamp(0.0, crate::chaos::MAX_AUTO_APPROVE_AFTER_SEC)
                * 1000.0) as i64;
            if now_ms < created.timestamp_millis().saturating_add(delay_ms) {
                continue;
            }
            let Some(transaction) = transaction_from_row(&row) else {
                continue;
            };
            match approve_pending_transaction(state, &transaction, plane, scenario) {
                Ok(Some(deliveries)) => {
                    if !deliveries.is_empty() {
                        state.webhooks.finalize_dispatch(&deliveries);
                    }
                    approved += 1;
                }
                Ok(None) => {
                    // Status changed (cancelled/expired/paid) before the transaction ran.
                }
                Err(error) => {
                    tracing::warn!(
                        transaction_id = %transaction.id,
                        %error,
                        "auto-approval failed; leaving the transaction pending"
                    );
                }
            }
        }
    }
    state
        .auto_approval_ticks
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    state
        .last_auto_approval_at_ms
        .store(now_ms.max(0) as u64, std::sync::atomic::Ordering::Relaxed);
    Ok(approved)
}

/// Atomically approves one pending transaction: re-checks the expected pending status, captures
/// the account hold, updates the transaction with a status/plane CAS and inserts prepared webhook
/// deliveries in one transaction. Returns `Ok(None)` when the transaction is no longer pending; any
/// error rolls the whole transaction (including the hold capture) back.
fn approve_pending_transaction(
    state: &AppState,
    transaction: &Transaction,
    plane: &str,
    scenario: &Scenario,
) -> crate::error::ApiResult<Option<Vec<crate::webhook::PreparedDelivery>>> {
    let today = state.db.business_date();
    state.db.transaction(|connection| {
        let current_status: Option<String> = connection
            .prepare_cached(
                "SELECT status FROM fake_transactions
                  WHERE id = ? AND execution_plane = ?
                    AND status IN ('AWAITING_ACTION','INITIATED')",
            )?
            .query_row(
                crate::params![transaction.id.clone(), plane.to_owned()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(current_status) = current_status else {
            return Ok(None);
        };
        let settled = transaction.normalized_amount_lyd.clone();
        let captured = capture_hold_conn(
            connection,
            &today,
            &transaction.id,
            Some(settled.as_str()),
        )?;
        if captured.is_none() {
            return Err(crate::error::ApiError::new(
                409,
                "CAPTURE_HOLD_NOT_ACTIVE",
                "Capture requires an active held test-customer account hold",
            ));
        }
        let updated_at = now_iso();
        let changed = connection
            .prepare_cached(
                "UPDATE fake_transactions
                    SET status = 'PAID', settled_amount_lyd = ?, updated_at = ?
                  WHERE id = ? AND execution_plane = ? AND status = ?",
            )?
            .execute(crate::params![
                settled.clone(),
                updated_at.clone(),
                transaction.id.clone(),
                plane.to_owned(),
                current_status,
            ])?;
        if changed != 1 {
            return Err(crate::error::ApiError::new(
                409,
                "INVALID_STATE",
                "Concurrent transaction state transition rejected; refresh the transaction status",
            ));
        }
        let updated = Transaction {
            status: "PAID".to_owned(),
            settled_amount_lyd: Some(settled),
            updated_at,
            ..transaction.clone()
        };
        let signing_key_id = crate::provider_auth::resolve_signing_key_id_conn(
            connection,
            &updated.gateway_code,
            &updated.rail_code,
            &updated.execution_plane,
            updated.merchant_id.as_deref(),
        )?;
        let signer = match signing_key_id.as_deref() {
            Some(key_id) => crate::webhook::WebhookSigner::KeyId(key_id),
            None => crate::webhook::WebhookSigner::Legacy,
        };
        let deliveries = state.webhooks.prepare_dispatch(&DispatchInput {
            transaction: &updated,
            event: "payment.paid",
            payload: json!({
                "reference": updated.our_reference,
                "our_reference": updated.our_reference,
                "provider_reference": updated.provider_reference,
                "transaction_id": updated.provider_reference,
                "amount": updated.settled_amount_lyd.clone().unwrap_or_else(|| updated.normalized_amount_lyd.clone()),
                "currency": updated.currency,
                "status": "PAID",
                "execution_plane": updated.execution_plane,
            }),
            url: None,
            behavior: WebhookBehavior {
                delay_seconds: scenario.webhook_behavior.delay_seconds,
                ..WebhookBehavior::default()
            },
            headers: std::collections::BTreeMap::new(),
            signer,
        })?;
        if !deliveries.is_empty() {
            WebhookService::insert_deliveries_conn(connection, &deliveries)?;
        }
        Ok(Some(deliveries))
    })
}

fn transaction_from_row(row: &serde_json::Value) -> Option<Transaction> {
    let text = |field: &str| row.get(field).and_then(serde_json::Value::as_str);
    Some(Transaction {
        id: text("id")?.to_owned(),
        gateway_code: text("gateway_code")?.to_owned(),
        rail_code: text("rail_code")?.to_owned(),
        execution_plane: text("execution_plane").unwrap_or("SANDBOX").to_owned(),
        env: text("env").unwrap_or("SANDBOX").to_owned(),
        our_reference: text("our_reference")?.to_owned(),
        provider_reference: text("provider_reference")?.to_owned(),
        network_reference: text("network_reference").map(str::to_owned),
        idempotency_key: text("idempotency_key").map(str::to_owned),
        requested_amount_wire: text("requested_amount_wire").unwrap_or_default().to_owned(),
        normalized_amount_lyd: text("normalized_amount_lyd").unwrap_or_default().to_owned(),
        settled_amount_lyd: text("settled_amount_lyd").map(str::to_owned),
        gateway_fee_lyd: text("gateway_fee_lyd").unwrap_or("0.0000").to_owned(),
        currency: text("currency").unwrap_or("LYD").to_owned(),
        collection_mode: text("collection_mode").unwrap_or("OTP_PULL").to_owned(),
        customer_identifier_masked: text("customer_identifier_masked").map(str::to_owned),
        expected_otp: text("expected_otp").map(str::to_owned),
        merchant_id: text("merchant_id").map(str::to_owned),
        qr_payload: text("qr_payload").map(str::to_owned),
        deep_link_url: text("deep_link_url").map(str::to_owned),
        redirect_url: text("redirect_url").map(str::to_owned),
        account_id: text("account_id").map(str::to_owned),
        held_amount_lyd: text("held_amount_lyd").map(str::to_owned),
        status: text("status")?.to_owned(),
        assigned_fail_phase: text("assigned_fail_phase").map(str::to_owned),
        assigned_failure_mode: text("assigned_failure_mode").map(str::to_owned),
        inquiry_override_status: text("inquiry_override_status").map(str::to_owned),
        return_url: text("return_url").map(str::to_owned),
        cancel_url: text("cancel_url").map(str::to_owned),
        webhook_url: text("webhook_url").map(str::to_owned),
        is_seeded_historical: row
            .get("is_seeded_historical")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0),
        created_at: text("created_at").unwrap_or_default().to_owned(),
        updated_at: text("updated_at").unwrap_or_default().to_owned(),
    })
}

/// Starts the process-local background loops (never used by the in-process tests).
pub fn spawn_background(state: Arc<AppState>) {
    state.webhooks.resume_queued();
    let approval_state = state.clone();
    tokio::spawn(async move {
        let interval_ms: u64 = std::env::var("FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(1000)
            .max(250);
        loop {
            tokio::time::sleep(Duration::from_millis(interval_ms)).await;
            let now = chrono::Utc::now().timestamp_millis();
            let _ = run_auto_approval_tick(&approval_state, now);
        }
    });
    let hold_state = state;
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let now = now_iso();
            let _ = release_expired_holds(&hold_state.db, &now);
            let _ = crate::idempotency::purge_expired(&hold_state.db);
            let _ = crate::portal::prune_portal_state(
                &hold_state,
                chrono::Utc::now().timestamp_millis(),
            );
            purge_retention(&hold_state);
            hold_state
                .hold_sweep_ticks
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            hold_state.last_hold_sweep_at_ms.store(
                chrono::Utc::now().timestamp_millis().max(0) as u64,
                std::sync::atomic::Ordering::Relaxed,
            );
        }
    });
}

/// Applies configured retention windows to verbose audit tables. Disabled with 0 days.
pub fn purge_retention(state: &AppState) {
    if state.config.step_event_retention_days > 0 {
        let cutoff = (chrono::Utc::now()
            - chrono::Duration::days(state.config.step_event_retention_days))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let _ = state.db.execute(
            "DELETE FROM fake_step_events WHERE created_at < ?",
            vec![text(cutoff)],
        );
    }
    if state.config.webhook_delivery_retention_days > 0 {
        let cutoff = (chrono::Utc::now()
            - chrono::Duration::days(state.config.webhook_delivery_retention_days))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let _ = state.db.execute(
            "DELETE FROM fake_webhook_deliveries
             WHERE state IN ('SENT','FAILED') AND created_at < ?",
            vec![text(cutoff)],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::reserve_account_funds;
    use crate::accounts::Reserve;
    use crate::chaos::save_scenario;
    use crate::config::Config;
    use crate::db::insert_transaction;

    fn fresh_state(name: &str) -> AppState {
        let path = format!("/tmp/{name}.sqlite");
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{path}{suffix}"));
        }
        AppState::new(Config::test_config(path)).expect("state")
    }

    fn transaction(state: &AppState, reference: &str) -> Transaction {
        let now = now_iso();
        let row = Transaction {
            id: crate::db::uuid_v7(),
            gateway_code: "mobicash".to_owned(),
            rail_code: "mobicash".to_owned(),
            execution_plane: "SANDBOX".to_owned(),
            env: "SANDBOX".to_owned(),
            our_reference: reference.to_owned(),
            provider_reference: format!("FK-{reference}"),
            network_reference: None,
            idempotency_key: None,
            requested_amount_wire: "10.00".to_owned(),
            normalized_amount_lyd: "10.0000".to_owned(),
            settled_amount_lyd: None,
            gateway_fee_lyd: "0.0000".to_owned(),
            currency: "LYD".to_owned(),
            collection_mode: "QR_DISPLAY".to_owned(),
            customer_identifier_masked: None,
            expected_otp: Some("123456".to_owned()),
            merchant_id: None,
            qr_payload: None,
            deep_link_url: None,
            redirect_url: None,
            account_id: None,
            held_amount_lyd: None,
            status: "AWAITING_ACTION".to_owned(),
            assigned_fail_phase: None,
            assigned_failure_mode: None,
            inquiry_override_status: None,
            return_url: None,
            cancel_url: None,
            webhook_url: None,
            is_seeded_historical: 0,
            created_at: now.clone(),
            updated_at: now,
        };
        insert_transaction(&state.db, &row).expect("insert");
        row
    }

    #[tokio::test]
    async fn auto_approval_settles_after_the_configured_delay() {
        let state = fresh_state("auto-approval");
        let transaction = transaction(&state, "AUTO-1");
        let rich = crate::accounts::get_account(
            &state.db,
            state
                .db
                .query_json(
                    "SELECT id FROM fake_accounts WHERE rail_code = 'mobicash' AND status = 'ACTIVE' ORDER BY created_at ASC LIMIT 1",
                    vec![],
                )
                .expect("account")
                .first()
                .and_then(|row| row.get("id"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default(),
        )
        .expect("get")
        .expect("account");
        reserve_account_funds(
            &state.db,
            &Reserve {
                rail_code: "mobicash",
                gateway_code: "mobicash",
                identifier: Some(&rich.identifier),
                transaction_id: &transaction.id,
                amount_lyd: "10.0000",
                merchant_id: None,
                currency: None,
                execution_plane: None,
            },
        )
        .expect("reserve");
        let mut scenario = crate::chaos::get_scenario(&state.db, "mobicash").expect("scenario");
        scenario.auto_approve_async_after_sec = Some(0.0);
        save_scenario(&state.db, &scenario).expect("save");
        // A zero delay is deliberately ignored (TS `<= 0` means off).
        assert_eq!(
            run_auto_approval_tick(&state, chrono::Utc::now().timestamp_millis() + 60_000)
                .expect("tick"),
            0
        );
        let mut scenario = crate::chaos::get_scenario(&state.db, "mobicash").expect("scenario");
        scenario.auto_approve_async_after_sec = Some(1.0);
        save_scenario(&state.db, &scenario).expect("save");
        let approved =
            run_auto_approval_tick(&state, chrono::Utc::now().timestamp_millis() + 60_000)
                .expect("tick");
        assert_eq!(approved, 1);
        let row = crate::db::find_transaction_by_id(&state.db, &transaction.id)
            .expect("query")
            .expect("row");
        assert_eq!(row.status, "PAID");
        assert_eq!(row.settled_amount_lyd.as_deref(), Some("10.0000"));
    }

    #[test]
    fn no_configured_auto_approval_leaves_pending_rows_untouched() {
        let state = fresh_state("auto-approval-default");
        let transaction = transaction(&state, "NOAUTO-1");
        assert_eq!(
            run_auto_approval_tick(&state, i64::MAX / 2).expect("tick"),
            0
        );
        let row = crate::db::find_transaction_by_id(&state.db, &transaction.id)
            .expect("query")
            .expect("row");
        assert_eq!(row.status, "AWAITING_ACTION");
    }

    #[test]
    fn seeded_historical_rows_are_never_auto_approved() {
        let state = fresh_state("auto-approval-seeded");
        let transaction = transaction(&state, "SEEDED-1");
        state
            .db
            .execute(
                "UPDATE fake_transactions SET is_seeded_historical = 1 WHERE id = ?",
                vec![crate::db::text(transaction.id.clone())],
            )
            .expect("mark");
        let mut scenario = crate::chaos::get_scenario(&state.db, "mobicash").expect("scenario");
        scenario.auto_approve_async_after_sec = Some(1.0);
        save_scenario(&state.db, &scenario).expect("save");
        assert_eq!(
            run_auto_approval_tick(&state, chrono::Utc::now().timestamp_millis() + 60_000)
                .expect("tick"),
            0
        );
        let row = crate::db::find_transaction_by_id(&state.db, &transaction.id)
            .expect("query")
            .expect("row");
        assert_eq!(row.status, "AWAITING_ACTION");
    }

    fn setup_pending_with_hold(
        state: &AppState,
        reference: &str,
    ) -> (Transaction, String, String, String) {
        let transaction = transaction(state, reference);
        let rich = crate::accounts::get_account(
            &state.db,
            state
                .db
                .query_json(
                    "SELECT id FROM fake_accounts WHERE rail_code = 'mobicash' AND status = 'ACTIVE' ORDER BY created_at ASC LIMIT 1",
                    vec![],
                )
                .expect("account")
                .first()
                .and_then(|row| row.get("id"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default(),
        )
        .expect("get")
        .expect("account");
        let pre_reserve_available = rich.available_balance_lyd.clone();
        reserve_account_funds(
            &state.db,
            &Reserve {
                rail_code: "mobicash",
                gateway_code: "mobicash",
                identifier: Some(&rich.identifier),
                transaction_id: &transaction.id,
                amount_lyd: "10.0000",
                merchant_id: None,
                currency: None,
                execution_plane: None,
            },
        )
        .expect("reserve");
        let mut scenario = crate::chaos::get_scenario(&state.db, "mobicash").expect("scenario");
        scenario.auto_approve_async_after_sec = Some(1.0);
        save_scenario(&state.db, &scenario).expect("save");
        let account_id = rich.id.clone();
        let after_reserve = crate::accounts::get_account(&state.db, &account_id)
            .expect("account")
            .expect("account after reserve");
        (
            transaction,
            account_id,
            pre_reserve_available,
            after_reserve.available_balance_lyd,
        )
    }

    #[test]
    fn auto_approval_rechecks_status_and_rolls_back_capture_when_update_fails() {
        let state = fresh_state("auto-approval-atomic");
        let (transaction, account_id, _pre_reserve, available) =
            setup_pending_with_hold(&state, "ATOMIC-1");
        let scenario = crate::chaos::get_scenario(&state.db, "mobicash").expect("scenario");

        // A cancelled transaction is not approved by an in-flight tick.
        state
            .db
            .execute(
                "UPDATE fake_transactions SET status = 'CANCELLED' WHERE id = ? AND status IN ('AWAITING_ACTION','INITIATED')",
                vec![crate::db::text(transaction.id.clone())],
            )
            .expect("cancel");
        let pending = approve_pending_transaction(&state, &transaction, "SANDBOX", &scenario)
            .expect("approve");
        assert!(pending.is_none(), "cancelled transaction must not approve");
        let hold: String = state
            .db
            .query_one_json(
                "SELECT state FROM fake_account_holds WHERE transaction_id = ?",
                vec![crate::db::text(transaction.id.clone())],
            )
            .expect("hold")
            .expect("row")
            .get("state")
            .and_then(serde_json::Value::as_str)
            .expect("state")
            .to_owned();
        assert_eq!(
            hold, "HELD",
            "cancelled transaction hold must not be captured"
        );
        assert_eq!(
            state
                .db
                .query_json(
                    "SELECT count(*) AS c FROM fake_webhook_deliveries WHERE transaction_id = ?",
                    vec![crate::db::text(transaction.id.clone())]
                )
                .expect("count")[0]["c"],
            json!(0)
        );

        // Restore pending, then inject a failure after hold capture (the status update raises):
        // the whole transaction including the hold capture must roll back.
        state
            .db
            .execute(
                "UPDATE fake_transactions SET status = 'AWAITING_ACTION' WHERE id = ?",
                vec![crate::db::text(transaction.id.clone())],
            )
            .expect("restore");
        state
            .db
            .execute(
                "CREATE TRIGGER fail_auto_approval_update BEFORE UPDATE OF status ON fake_transactions \
                 WHEN NEW.status = 'PAID' BEGIN SELECT RAISE(ABORT, 'simulated crash'); END",
                vec![],
            )
            .expect("trigger");
        let failed = approve_pending_transaction(&state, &transaction, "SANDBOX", &scenario);
        assert!(
            failed.is_err(),
            "injected update failure must abort approval"
        );
        state
            .db
            .execute("DROP TRIGGER fail_auto_approval_update", vec![])
            .expect("drop trigger");
        let row = crate::db::find_transaction_by_id(&state.db, &transaction.id)
            .expect("query")
            .expect("row");
        assert_eq!(row.status, "AWAITING_ACTION");
        let hold = state
            .db
            .query_one_json(
                "SELECT state FROM fake_account_holds WHERE transaction_id = ?",
                vec![crate::db::text(transaction.id.clone())],
            )
            .expect("hold")
            .expect("row");
        assert_eq!(hold["state"], "HELD", "hold capture must roll back");
        let account = crate::accounts::get_account(&state.db, &account_id)
            .expect("account")
            .expect("row");
        assert_eq!(account.available_balance_lyd, available);
        let deliveries = state
            .db
            .query_json(
                "SELECT count(*) AS c FROM fake_webhook_deliveries WHERE transaction_id = ?",
                vec![crate::db::text(transaction.id.clone())],
            )
            .expect("count");
        assert_eq!(deliveries[0]["c"], json!(0));

        // A clean tick afterwards captures the hold, marks PAID and inserts the delivery row.
        assert_eq!(
            run_auto_approval_tick(&state, chrono::Utc::now().timestamp_millis() + 60_000)
                .expect("tick"),
            1
        );
        let row = crate::db::find_transaction_by_id(&state.db, &transaction.id)
            .expect("query")
            .expect("row");
        assert_eq!(row.status, "PAID");
        assert_eq!(row.settled_amount_lyd.as_deref(), Some("10.0000"));
        let deliveries = state
            .db
            .query_json(
                "SELECT state, request_headers_json FROM fake_webhook_deliveries WHERE transaction_id = ?",
                vec![crate::db::text(transaction.id.clone())],
            )
            .expect("deliveries");
        assert_eq!(deliveries.len(), 1);
        assert_eq!(deliveries[0]["state"], "QUEUED");
        assert!(deliveries[0]["request_headers_json"]
            .as_str()
            .unwrap_or_default()
            .contains("x-fake-rails-event"));
    }

    #[test]
    fn concurrent_auto_approval_ticks_approve_once_and_capture_once() {
        use std::sync::Arc;
        let state = fresh_state("auto-approval-concurrent");
        let (transaction, account_id, _pre_reserve, available) =
            setup_pending_with_hold(&state, "CONCURRENT-1");
        let initial_available = available;
        let now = chrono::Utc::now().timestamp_millis() + 60_000;
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            let state = state.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                run_auto_approval_tick(&state, now).expect("tick")
            }));
        }
        let approved: usize = handles
            .into_iter()
            .map(|handle| handle.join().expect("thread"))
            .sum();
        assert_eq!(approved, 1, "exactly one tick may approve the transaction");
        let row = crate::db::find_transaction_by_id(&state.db, &transaction.id)
            .expect("query")
            .expect("row");
        assert_eq!(row.status, "PAID");
        let deliveries = state
            .db
            .query_json(
                "SELECT count(*) AS c FROM fake_webhook_deliveries WHERE transaction_id = ?",
                vec![crate::db::text(transaction.id.clone())],
            )
            .expect("count");
        assert_eq!(deliveries[0]["c"], json!(1));
        let hold = state
            .db
            .query_one_json(
                "SELECT state FROM fake_account_holds WHERE transaction_id = ?",
                vec![crate::db::text(transaction.id.clone())],
            )
            .expect("hold")
            .expect("row");
        assert_eq!(hold["state"], "CAPTURED");
        let account = crate::accounts::get_account(&state.db, &account_id)
            .expect("account")
            .expect("row");
        assert_eq!(account.daily_spent_lyd, "10.0000");
        assert_eq!(account.available_balance_lyd, initial_available);
        assert_eq!(account.reserved_balance_lyd, "0.0000");
    }

    #[test]
    fn auto_approval_vs_cancel_race_never_leaves_captured_funds_on_a_cancelled_row() {
        use std::sync::{Arc, Barrier};
        for iteration in 0..5 {
            let state = fresh_state(&format!("auto-approval-cancel-race-{iteration}"));
            let (transaction, account_id, pre_reserve_available, _post_reserve_available) =
                setup_pending_with_hold(&state, &format!("RACE-{iteration}"));
            let now = chrono::Utc::now().timestamp_millis() + 60_000;
            let barrier = Arc::new(Barrier::new(2));
            let tick_state = state.clone();
            let tick_barrier = barrier.clone();
            let tick = std::thread::spawn(move || {
                tick_barrier.wait();
                run_auto_approval_tick(&tick_state, now).expect("tick")
            });
            let cancel_state = state.clone();
            let cancel_transaction_id = transaction.id.clone();
            let cancel_barrier = barrier.clone();
            let cancel = std::thread::spawn(move || {
                cancel_barrier.wait();
                cancel_state
                    .db
                    .transaction(|connection| {
                        let changed = connection
                            .prepare_cached(
                                "UPDATE fake_transactions SET status = 'CANCELLED', settled_amount_lyd = NULL, updated_at = ?
                                  WHERE id = ? AND status IN ('AWAITING_ACTION','INITIATED')",
                            )?
                            .execute(crate::params![
                                crate::db::now_iso(),
                                cancel_transaction_id.clone()
                            ])?;
                        if changed == 1 {
                            let _ = crate::accounts::release_hold_conn(
                                connection,
                                &cancel_transaction_id,
                                "cancelled while auto-approval raced",
                            )?;
                        }
                        Ok(())
                    })
                    .expect("cancel");
            });
            let approved = tick.join().expect("tick thread");
            cancel.join().expect("cancel thread");
            let row = crate::db::find_transaction_by_id(&state.db, &transaction.id)
                .expect("query")
                .expect("row");
            let hold = state
                .db
                .query_one_json(
                    "SELECT state FROM fake_account_holds WHERE transaction_id = ?",
                    vec![crate::db::text(transaction.id.clone())],
                )
                .expect("hold")
                .expect("row");
            let deliveries = state
                .db
                .query_json(
                    "SELECT count(*) AS c FROM fake_webhook_deliveries WHERE transaction_id = ?",
                    vec![crate::db::text(transaction.id.clone())],
                )
                .expect("count");
            let account = crate::accounts::get_account(&state.db, &account_id)
                .expect("account")
                .expect("row");
            match row.status.as_str() {
                "CANCELLED" => {
                    assert_eq!(approved, 0, "cancelled row must not be approved");
                    assert_eq!(hold["state"], "RELEASED");
                    assert_eq!(deliveries[0]["c"], json!(0));
                    assert_eq!(account.available_balance_lyd, pre_reserve_available);
                }
                "PAID" => {
                    assert_eq!(approved, 1);
                    assert_eq!(hold["state"], "CAPTURED");
                    assert_eq!(deliveries[0]["c"], json!(1));
                }
                other => panic!("unexpected final status {other}"),
            }
        }
    }

    #[test]
    fn pending_scan_uses_the_partial_index() {
        let state = fresh_state("auto-approval-plan");
        let plan = state
            .db
            .query_json(
                "EXPLAIN QUERY PLAN SELECT * FROM fake_transactions
                  WHERE status IN ('AWAITING_ACTION','INITIATED') AND is_seeded_historical = 0
                  ORDER BY created_at ASC LIMIT 200",
                vec![],
            )
            .expect("plan");
        let details: Vec<&str> = plan
            .iter()
            .filter_map(|row| row.get("detail").and_then(serde_json::Value::as_str))
            .collect();
        assert!(
            details
                .iter()
                .any(|detail| detail.contains("idx_fake_tx_pending_created")),
            "the tick query must use the partial index, plan was {details:?}"
        );
    }
}
