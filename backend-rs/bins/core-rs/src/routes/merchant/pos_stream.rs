//! Merchant POS screen SSE stream (P5-T08).
//!
//! Port of `core-back/api/internal/merchant.ts:3826` (`GET
//! /internal/merchant/pos/screens/:screenCode/stream`):
//!
//! - the screen is resolved inside the caller's merchant (`pos: { application: { merchantId } }`),
//!   the principal's application scope is enforced and a screen of an inactive/blocked terminal
//!   does not authenticate;
//! - headers `content-type: text/event-stream`, `cache-control: no-cache, no-transform`,
//!   `connection: keep-alive`, `x-accel-buffering: no`;
//! - one `event: attempts` frame per tick carrying the merchant-safe list of the ten latest attempts
//!   of the screen's application (`merchantAttemptListSelect`);
//! - a realtime attempt transition (`realtime:attempt`) that belongs to the merchant is re-read
//!   through `payment_attempts(merchant_id, application_id)` before it is streamed, so a screen
//!   never receives another application's attempt; a `realtime:pos` event for the merchant/application
//!   sends an empty list to shorten the tick, exactly like the TS handler;
//! - a heartbeat at most once a minute: a terminal that is no longer `ACTIVE` ends the stream and a
//!   live one updates `pos_screens.last_active_at`;
//! - the three-second database poll stays the fallback next to the subscription (Redis absent, a
//!   lost event, a slow consumer); the stream ends after a 15-minute deadline or when the client
//!   closes.
//!
//! Isolation: the fleet-wide `realtime:attempt` event carries only `merchantId`. Every event is
//! filtered on the authenticated merchant **and** the attempt is re-read with both `merchant_id` and
//! `application_id`, so a bug in a publisher can never leak another merchant's payment to a screen.

#![forbid(unsafe_code)]

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::time::Instant;

use chrono::Utc;
use ntex::util::{Bytes, Stream};
use ntex::web::HttpRequest;
use ntex::web::HttpResponse;
use pg_domain_auth::Principal;
use pg_flow_engine::EngineError;
use pg_redis::{RealtimeAttemptEvent, RealtimePosEvent, RealtimeSubscription};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::super::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use super::account_writes::assert_pos_terminal_active;
use super::{
    application_scope, assert_application_in_scope, assert_merchant_authority, path_segment,
    require_merchant_session, rows_json, ATTEMPT_COLUMNS, ATTEMPT_FIELDS,
};
use crate::http::error_response;
use crate::routes::common::{database_error, json_ok};
use crate::routes::merchant::tenant::begin_merchant_tx;
use crate::state::AppState;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy, RateClass, ScopeRule};

/// POS read authorities (`merchant.ts:3697`).
pub const POS_READ_AUTHORITIES: [&str; 3] = ["pos:manage", "merchant:read", "merchant:write"];

/// The TS poll cadence (`setTimeout(..., 3000)`).
pub const POLL_INTERVAL: Duration = Duration::from_secs(3);
/// Heartbeat cadence (`Date.now() - lastHeartbeatAt >= 60_000`).
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(60);
/// Stream deadline (`Date.now() + 15 * 60 * 1000`).
pub const STREAM_DEADLINE: Duration = Duration::from_secs(15 * 60);
/// Rows per frame (`take: 10`).
const ATTEMPT_PAGE: i64 = 10;
/// Frames buffered for one connection before realtime frames start being dropped.
const STREAM_BUFFER: usize = 8;

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let pos_read = super::policy_authorities(&POS_READ_AUTHORITIES);
    let pos_write = super::policy_authorities(&["pos:manage"]);
    vec![
        MountedRoute {
            // The stream is a read but owns the connection; the policy class is `Sse`.
            policy: Policy::new(
                "GET",
                "/internal/merchant/pos/screens/:screenCode/stream",
                Channel::Merchant,
                Authn::Session,
                "core-back/api/internal/merchant.ts:3826",
            )
            .authorities(&pos_read.iter().map(String::as_str).collect::<Vec<_>>())
            .merchant_scope(ScopeRule::Required)
            .rate_class(RateClass::Sse)
            .body(BodyRule::None),
            handler: Handler::Custom(screen_stream),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            // Cashier cancel: the latest non-terminal attempt of the screen's application.
            policy: Policy::new(
                "POST",
                "/internal/merchant/pos/screens/:screenCode/cancel",
                Channel::Merchant,
                Authn::Session,
                "core-back/api/internal/merchant.ts:4270",
            )
            .authorities(&pos_write.iter().map(String::as_str).collect::<Vec<_>>())
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(cancel_screen),
            guard: PrincipalGuard::Merchant,
        },
    ]
}

/// The screen of the caller's merchant (`pos: { application: { merchantId } }`).
struct ScreenRow {
    id: Uuid,
    pos_id: Uuid,
    application_id: Uuid,
    terminal_status: String,
    merchant_name: Option<String>,
}

async fn load_screen(
    pool: &PgPool,
    screen_code: &str,
    merchant_id: Uuid,
) -> Result<Option<ScreenRow>, ApiError> {
    let row = sqlx::query(
        "SELECT s.id, s.pos_id, t.application_id, t.status::text AS terminal_status, \
                m.trade_name AS merchant_name \
           FROM pos_screens s \
           JOIN pos_terminals t ON t.id = s.pos_id \
           JOIN applications a ON a.id = t.application_id \
           JOIN merchants m ON m.id = a.merchant_id \
          WHERE s.screen_code = $1 AND a.merchant_id = $2 LIMIT 1",
    )
    .bind(screen_code)
    .bind(merchant_id)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?;
    Ok(row.map(|row| ScreenRow {
        id: row.get("id"),
        pos_id: row.get("pos_id"),
        application_id: row.get("application_id"),
        terminal_status: row.get("terminal_status"),
        merchant_name: row.try_get("merchant_name").unwrap_or(None),
    }))
}

/// `GET /internal/merchant/pos/screens/:screenCode/stream`.
pub fn screen_stream<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: ntex::web::types::Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let result = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &POS_READ_AUTHORITIES)?;
            Ok((principal, merchant_id))
        })();
        let (principal, merchant_id) = match result {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let screen_code = path_segment(request, 5).unwrap_or_default();
        let screen = match load_screen(&state.pools.main, screen_code, merchant_id).await {
            Ok(Some(screen)) => screen,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(404, "POS_SCREEN_NOT_FOUND", "The POS screen does not exist"),
                )
            }
            Err(error) => return error_response(request, error),
        };
        if let Err(error) = assert_application_in_scope(
            application_scope(principal).as_deref(),
            Some(screen.application_id),
        ) {
            return error_response(request, error);
        }
        // A screen of an inactive or blocked terminal does not authenticate.
        if let Err(error) = assert_pos_terminal_active(Some(screen.terminal_status.as_str())) {
            return error_response(request, error);
        }
        let stream = open(
            state.pools.main.clone(),
            merchant_id,
            screen.application_id,
            screen.id,
            screen.pos_id,
            screen_code.to_owned(),
            screen.merchant_name.clone(),
        );
        HttpResponse::Ok()
            .content_type("text/event-stream")
            .header("cache-control", "no-cache, no-transform")
            .header("connection", "keep-alive")
            .header("x-accel-buffering", "no")
            .streaming(stream)
    })
}

/// `POST /internal/merchant/pos/screens/:screenCode/cancel`.
///
/// Cancels the latest pending attempt of the screen's application through the flow engine, so the
/// link counter, the attempt status and the realtime publisher stay consistent. Pressing cancel
/// twice (or after the payment settled) is a no-op that reports `cancelled: false`.
pub fn cancel_screen<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: ntex::web::types::Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let result = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["pos:manage"])?;
            Ok((principal, merchant_id))
        })();
        let (principal, merchant_id) = match result {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let screen_code = path_segment(request, 5).unwrap_or_default();
        let screen = match load_screen(&state.pools.main, screen_code, merchant_id).await {
            Ok(Some(screen)) => screen,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(404, "POS_SCREEN_NOT_FOUND", "The POS screen does not exist"),
                )
            }
            Err(error) => return error_response(request, error),
        };
        if let Err(error) = assert_application_in_scope(
            application_scope(principal).as_deref(),
            Some(screen.application_id),
        ) {
            return error_response(request, error);
        }
        if let Err(error) = assert_pos_terminal_active(Some(screen.terminal_status.as_str())) {
            return error_response(request, error);
        }
        let pending: Option<Uuid> = match sqlx::query_scalar(
            "SELECT pa.id FROM payment_attempts pa
              WHERE pa.merchant_id = $1 AND pa.application_id = $2
                AND pa.terminal_at IS NULL AND pa.point_of_no_return = false
                AND (pa.substatus IS NULL OR pa.substatus <> 'AML_HOLD')
                AND pa.status::text NOT IN ('SUCCEEDED', 'AUTHORIZING', 'REFUNDED', 'PARTIALLY_REFUNDED',
                                            'FAILED', 'EXPIRED', 'CANCELLED', 'BLOCKED', 'DISPUTED')
              ORDER BY pa.created_at DESC, pa.id DESC LIMIT 1",
        )
        .bind(merchant_id)
        .bind(screen.application_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, database_error(error)),
        };
        let Some(attempt_id) = pending else {
            return json_ok(&json!({
                "screenCode": screen_code,
                "attemptId": Value::Null,
                "cancelled": false,
                "reason": "NO_PENDING_ATTEMPT",
            }));
        };
        let attempt = match state.checkout.load_attempt(&attempt_id.to_string()).await {
            Ok(Some(attempt)) => attempt,
            Ok(None) => {
                return json_ok(&json!({
                    "screenCode": screen_code,
                    "attemptId": Value::Null,
                    "cancelled": false,
                    "reason": "NO_PENDING_ATTEMPT",
                }))
            }
            Err(error) => return error_response(request, error),
        };
        let engine = match state.checkout.engine(&attempt).await {
            Ok(engine) => engine,
            Err(error) => return error_response(request, error),
        };
        match engine.cancel(&attempt.id).await {
            Ok(cancelled) => {
                // Cashier cancels are money-adjacent (a slot is released): leave an audit trail even
                // though the engine already owns the atomic status write.
                let actor = crate::routes::write_support::AuditActor {
                    id: principal
                        .user_id
                        .as_deref()
                        .and_then(|value| Uuid::parse_str(value).ok())
                        .unwrap_or_else(Uuid::nil),
                    role: principal
                        .role
                        .clone()
                        .unwrap_or_else(|| "MERCHANT_CASHIER".to_owned()),
                    email: None,
                    merchant_id: Some(merchant_id),
                    request_id: crate::http::request_id(request),
                    client_ip: crate::routes::write_support::client_ip(request),
                    user_agent: request
                        .headers()
                        .get("x-client-user-agent")
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_owned),
                };
                if let Ok(mut tx) = begin_merchant_tx(state, merchant_id).await {
                    let audited = crate::routes::write_support::write_audit_on(
                        &mut tx,
                        &actor,
                        state.pools.audit.is_some(),
                        "MERCHANT_POS_SCREEN_CANCELLED",
                        "POS_SCREEN",
                        screen_code,
                        json!({}),
                        json!({
                            "attemptId": cancelled.attempt_id,
                            "status": cancelled.status.as_str(),
                            "applicationId": screen.application_id.to_string(),
                        }),
                    )
                    .await;
                    if audited.is_ok() {
                        let _ = tx.commit().await;
                    }
                }
                json_ok(&json!({
                    "screenCode": screen_code,
                    "attemptId": cancelled.attempt_id,
                    "cancelled": true,
                    "status": cancelled.status.as_str(),
                }))
            }
            // A payment that reached its point of no return is a conflict, not a server failure.
            Err(error) => {
                let mapped = engine_api_error(error);
                error_response(request, mapped)
            }
        }
    })
}

fn engine_api_error(error: EngineError) -> ApiError {
    let EngineError {
        status,
        code,
        message,
        details,
    } = error;
    let mapped = ApiError::new(status, code, message);
    match details {
        Some(details) => mapped.with_details(details),
        None => mapped,
    }
}

/// One SSE connection over a bounded channel; the stream task ends when this is dropped.
pub struct ScreenStream {
    receiver: mpsc::Receiver<Bytes>,
}

impl Stream for ScreenStream {
    type Item = Result<Bytes, io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.receiver.poll_recv(cx).map(|frame| frame.map(Ok))
    }
}

/// One `event: attempts` frame, byte-for-byte the TS `JSON.stringify(list)` shape.
#[must_use]
pub fn attempts_frame(attempts: &[Value]) -> Bytes {
    let data = Value::Array(attempts.to_vec());
    Bytes::from(format!(
        "event: attempts\ndata: {data}\n\n",
        data = serde_json::to_string(&data).unwrap_or_else(|_| "[]".to_owned())
    ))
}

/// One `event: screen` frame: the cashier display (QR + countdown) of the latest attempt.
#[must_use]
pub fn screen_frame(screen_code: &str, merchant_name: Option<&str>, attempts: &[Value]) -> Bytes {
    let latest = attempts.first();
    let screen = json!({
        "screenCode": screen_code,
        "merchantName": merchant_name,
        "linkKey": latest.and_then(|row| row.get("linkKey")).cloned().unwrap_or(Value::Null),
        "amount": latest
            .and_then(|row| row.get("totalChargedAmount"))
            .cloned()
            .unwrap_or(Value::Null),
        "currency": latest.and_then(|row| row.get("currency")).cloned().unwrap_or(Value::Null),
        "railCode": latest.and_then(|row| row.get("railCode")).cloned().unwrap_or(Value::Null),
        "status": latest.and_then(|row| row.get("status")).cloned().unwrap_or(Value::Null),
        "reference": latest.and_then(|row| row.get("reference")).cloned().unwrap_or(Value::Null),
        "expiresAt": latest.and_then(|row| row.get("expiresAt")).cloned().unwrap_or(Value::Null),
        "updatedAt": latest.and_then(|row| row.get("updatedAt")).cloned().unwrap_or(Value::Null),
    });
    Bytes::from(format!(
        "event: screen\ndata: {}\n\n",
        serde_json::to_string(&json!({ "screen": screen }))
            .unwrap_or_else(|_| "{\"screen\":null}".to_owned())
    ))
}

/// The TS merchant filter for a realtime transition: the event must name this merchant.
///
/// TS compares the payload's optional `merchantId` against the session merchant; an absent id never
/// matches (`undefined !== merchantId`).
#[must_use]
pub fn attempt_event_matches_merchant(event: &RealtimeAttemptEvent, merchant_key: &str) -> bool {
    event.transition.merchant_id.as_deref() == Some(merchant_key)
}

/// The TS POS filter: same merchant, and an absent application matches every application of the
/// merchant (`if (event.applicationId && ...)`).
#[must_use]
pub fn pos_event_matches(
    event: &RealtimePosEvent,
    merchant_key: &str,
    application_key: &str,
) -> bool {
    event.merchant_id == merchant_key
        && event
            .application_id
            .as_deref()
            .is_none_or(|application| application == application_key)
}

/// A terminal that is no longer `ACTIVE` ends an open stream (`merchant.ts:3889`).
#[must_use]
pub fn terminal_allows_stream(status: &str) -> bool {
    status == "ACTIVE"
}

/// Whether the attempt belongs to this screen's merchant **and** application.
async fn attempt_in_screen(
    pool: &PgPool,
    attempt_id: &str,
    merchant_id: Uuid,
    application_id: Uuid,
) -> bool {
    let Ok(attempt_id) = Uuid::parse_str(attempt_id) else {
        return false;
    };
    let row = sqlx::query(
        "SELECT id FROM payment_attempts WHERE id = $1 AND merchant_id = $2 AND application_id = $3",
    )
    .bind(attempt_id)
    .bind(merchant_id)
    .bind(application_id)
    .fetch_optional(pool)
    .await;
    matches!(row, Ok(Some(_)))
}

/// The single-attempt frame the TS handler sends on a transition (`merchant.ts:3864`).
#[must_use]
fn transition_frame(event: &RealtimeAttemptEvent) -> Bytes {
    let attempt = serde_json::json!({
        "id": &event.transition.attempt_id,
        "status": &event.transition.status,
        "substatus": &event.transition.substatus,
    });
    attempts_frame(&[attempt])
}

/// Start the stream task and return the stream response body.
#[allow(clippy::too_many_arguments)]
fn open(
    pool: PgPool,
    merchant_id: Uuid,
    application_id: Uuid,
    screen_id: Uuid,
    pos_id: Uuid,
    screen_code: String,
    merchant_name: Option<String>,
) -> ScreenStream {
    let (sender, receiver) = mpsc::channel(STREAM_BUFFER);
    // Subscribe synchronously, before the task starts: a transition published while this handler
    // is writing headers is still delivered.
    let bus = crate::state::realtime_bus();
    let attempts = bus.subscribe_attempt();
    let pos = bus.subscribe_pos();
    tokio::spawn(drive(
        pool,
        merchant_id,
        application_id,
        screen_id,
        pos_id,
        screen_code,
        merchant_name,
        sender,
        attempts,
        pos,
    ));
    ScreenStream { receiver }
}

#[allow(clippy::too_many_arguments)]
async fn drive(
    pool: PgPool,
    merchant_id: Uuid,
    application_id: Uuid,
    screen_id: Uuid,
    pos_id: Uuid,
    screen_code: String,
    merchant_name: Option<String>,
    sender: mpsc::Sender<Bytes>,
    attempts_subscription: RealtimeSubscription<RealtimeAttemptEvent>,
    pos_subscription: RealtimeSubscription<RealtimePosEvent>,
) {
    let merchant_key = merchant_id.to_string();
    let application_key = application_id.to_string();
    let deadline = Instant::now() + STREAM_DEADLINE;
    let mut last_heartbeat: Option<Instant> = None;
    let mut next_poll = Instant::now();
    let mut attempts_subscription = Some(attempts_subscription);
    let mut pos_subscription = Some(pos_subscription);

    loop {
        if sender.is_closed() || Instant::now() >= deadline {
            break;
        }
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => break,
            event = recv_attempt(&mut attempts_subscription), if attempts_subscription.is_some() => {
                let Some(event) = event else {
                    attempts_subscription = None;
                    continue;
                };
                if !attempt_event_matches_merchant(&event, &merchant_key) {
                    continue;
                }
                // Re-read with both ids: the fleet-wide event carries only the merchant, and a
                // screen must never stream another application's attempt.
                if !attempt_in_screen(&pool, &event.transition.attempt_id, merchant_id, application_id).await {
                    continue;
                }
                if sender.send(transition_frame(&event)).await.is_err() {
                    break;
                }
            }
            event = recv_pos(&mut pos_subscription), if pos_subscription.is_some() => {
                let Some(event) = event else {
                    pos_subscription = None;
                    continue;
                };
                if !pos_event_matches(&event, &merchant_key, &application_key) {
                    continue;
                }
                // The TS handler sends an empty list so the screen refreshes immediately.
                if sender.send(attempts_frame(&[])).await.is_err() {
                    break;
                }
            }
            _ = tokio::time::sleep_until(next_poll) => {
                next_poll = Instant::now() + POLL_INTERVAL;
                if !heartbeat(&pool, screen_id, pos_id, &mut last_heartbeat).await {
                    break;
                }
                let rows = latest_attempts(&pool, merchant_id, application_id).await;
                let Ok(rows) = rows else {
                    break;
                };
                let attempts = match pos_attempts_json(&rows) {
                    Ok(attempts) => attempts,
                    Err(_) => break,
                };
                // The screen frame first: it carries the link key the QR encodes and the expiry the
                // countdown needs, which the attempt list alone does not provide.
                if sender
                    .send(screen_frame(
                        &screen_code,
                        merchant_name.as_deref(),
                        &attempts,
                    ))
                    .await
                    .is_err()
                {
                    break;
                }
                if sender.send(attempts_frame(&attempts)).await.is_err() {
                    break;
                }
            }
        }
    }
}

/// Heartbeat and terminal check; `false` ends the stream.
async fn heartbeat(
    pool: &PgPool,
    screen_id: Uuid,
    pos_id: Uuid,
    last_heartbeat: &mut Option<Instant>,
) -> bool {
    if last_heartbeat.is_some_and(|at| at.elapsed() < HEARTBEAT_INTERVAL) {
        return true;
    }
    *last_heartbeat = Some(Instant::now());
    // A terminal deactivated or blocked while the stream is open ends it.
    let terminal = sqlx::query("SELECT status::text AS status FROM pos_terminals WHERE id = $1")
        .bind(pos_id)
        .fetch_optional(pool)
        .await;
    match terminal {
        Ok(Some(row)) => {
            let status: String = row.get("status");
            if !terminal_allows_stream(&status) {
                return false;
            }
        }
        // A vanished terminal ends the stream like an inactive one.
        Ok(None) => return false,
        Err(_) => return false,
    }
    sqlx::query("UPDATE pos_screens SET last_active_at = $2, updated_at = $2 WHERE id = $1")
        .bind(screen_id)
        .bind(Utc::now().naive_utc())
        .execute(pool)
        .await
        .is_ok()
}

/// The ten latest attempts of the screen's application, filtered on the merchant column.
///
/// `payment_links` supplies the public link key the QR encodes and `rails` the display code; both
/// joins are by primary key of columns the attempt already carries.
async fn latest_attempts(
    pool: &PgPool,
    merchant_id: Uuid,
    application_id: Uuid,
) -> Result<Vec<sqlx::postgres::PgRow>, sqlx::Error> {
    let sql = format!(
        "SELECT {ATTEMPT_COLUMNS}, r.code AS rail_code, l.key AS link_key \
           FROM payment_attempts pa \
           JOIN payment_links l ON l.id = pa.link_id \
           JOIN rails r ON r.id = pa.rail_id \
          WHERE pa.merchant_id = $1 AND pa.application_id = $2 \
          ORDER BY pa.created_at DESC, pa.id DESC LIMIT $3"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(merchant_id)
        .bind(application_id)
        .bind(ATTEMPT_PAGE)
        .fetch_all(pool)
        .await
}

/// The merchant-safe attempt rows plus `railCode`/`linkKey` for the POS display.
fn pos_attempts_json(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Value>, ApiError> {
    let mut attempts = rows_json(rows, ATTEMPT_FIELDS)?;
    for (value, row) in attempts.iter_mut().zip(rows.iter()) {
        let Value::Object(map) = value else {
            continue;
        };
        let rail_code: Option<String> = row.try_get("rail_code").unwrap_or(None);
        let link_key: Option<String> = row.try_get("link_key").unwrap_or(None);
        map.insert(
            "railCode".to_owned(),
            rail_code.map_or(Value::Null, Value::String),
        );
        map.insert(
            "linkKey".to_owned(),
            link_key.map_or(Value::Null, Value::String),
        );
    }
    Ok(attempts)
}

async fn recv_attempt(
    subscription: &mut Option<RealtimeSubscription<RealtimeAttemptEvent>>,
) -> Option<RealtimeAttemptEvent> {
    match subscription.as_mut() {
        Some(subscription) => subscription.recv().await,
        None => std::future::pending().await,
    }
}

async fn recv_pos(
    subscription: &mut Option<RealtimeSubscription<RealtimePosEvent>>,
) -> Option<RealtimePosEvent> {
    match subscription.as_mut() {
        Some(subscription) => subscription.recv().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_domain_auth::PrincipalKind;
    use pg_redis::AttemptTransitionEvent;
    use serde_json::json;

    fn merchant() -> Uuid {
        Uuid::parse_str("018f0000-0000-7000-8000-0000000000aa").expect("uuid")
    }

    fn application() -> Uuid {
        Uuid::parse_str("018f0000-0000-7000-8000-0000000000bb").expect("uuid")
    }

    fn session(merchant_id: Option<&str>, app_scope: &[Uuid], authorities: &[&str]) -> Principal {
        let mut principal = crate::routes::sandbox::support::session_principal(
            merchant_id,
            "MERCHANT_ADMIN",
            authorities,
            PrincipalKind::Session,
        );
        principal.app_scope_ids = app_scope.iter().map(Uuid::to_string).collect();
        principal
    }

    #[test]
    fn attempts_frame_matches_the_ts_shape() {
        let attempts = vec![
            json!({
                "id": "018f0000-0000-7000-8000-000000000001",
                "reference": "PG-1",
                "status": "SUCCEEDED",
                "substatus": null,
            }),
            json!({
                "id": "018f0000-0000-7000-8000-000000000002",
                "reference": "PG-2",
                "status": "AWAITING_CUSTOMER",
                "substatus": "OTP_SENT",
            }),
        ];
        let frame = attempts_frame(&attempts);
        let text = String::from_utf8_lossy(&frame);
        assert_eq!(
            text,
            "event: attempts\ndata: [{\"id\":\"018f0000-0000-7000-8000-000000000001\",\
             \"reference\":\"PG-1\",\"status\":\"SUCCEEDED\",\"substatus\":null},\
             {\"id\":\"018f0000-0000-7000-8000-000000000002\",\"reference\":\"PG-2\",\
             \"status\":\"AWAITING_CUSTOMER\",\"substatus\":\"OTP_SENT\"}]\n\n"
        );
    }

    #[test]
    fn an_empty_pos_event_frame_is_an_empty_list() {
        let frame = attempts_frame(&[]);
        assert_eq!(
            String::from_utf8_lossy(&frame),
            "event: attempts\ndata: []\n\n"
        );
    }

    #[test]
    fn a_transition_frame_has_the_ts_id_status_substatus_shape() {
        let event = RealtimeAttemptEvent::from_transition(
            AttemptTransitionEvent::new(
                "018f0000-0000-7000-8000-000000000001",
                "AUTHORIZING",
                Some("m-1"),
            )
            .with_substatus(Some("OTP_SENT")),
            "2026-11-29T09:00:00.000Z",
        );
        let text = String::from_utf8_lossy(&transition_frame(&event)).into_owned();
        assert_eq!(
            text,
            "event: attempts\ndata: [{\"id\":\"018f0000-0000-7000-8000-000000000001\",\
             \"status\":\"AUTHORIZING\",\"substatus\":\"OTP_SENT\"}]\n\n"
        );
    }

    #[test]
    fn another_merchants_transition_never_reaches_a_screen() {
        let event = RealtimeAttemptEvent::from_transition(
            AttemptTransitionEvent::new("a-1", "SUCCEEDED", Some("merchant-b")),
            "2026-11-29T09:00:00.000Z",
        );
        assert!(!attempt_event_matches_merchant(&event, "merchant-a"));
        assert!(attempt_event_matches_merchant(&event, "merchant-b"));
        // A transition without a merchant id never matches (TS `undefined !== merchantId`).
        let anonymous = RealtimeAttemptEvent::from_transition(
            AttemptTransitionEvent::new("a-1", "SUCCEEDED", None),
            "2026-11-29T09:00:00.000Z",
        );
        assert!(!attempt_event_matches_merchant(&anonymous, "merchant-a"));
    }

    #[test]
    fn pos_events_are_scoped_to_the_merchant_and_application() {
        let event = RealtimePosEvent {
            application_id: Some("app-b".to_owned()),
            screen_code: Some("SCREEN-1".to_owned()),
            ..RealtimePosEvent::new("merchant-b")
        };
        assert!(!pos_event_matches(&event, "merchant-a", "app-a"));
        assert!(!pos_event_matches(&event, "merchant-b", "app-a"));
        assert!(pos_event_matches(&event, "merchant-b", "app-b"));

        // TS lets an event without an application refresh every screen of the merchant.
        let merchant_wide = RealtimePosEvent::new("merchant-b");
        assert!(pos_event_matches(&merchant_wide, "merchant-b", "app-a"));
        assert!(!pos_event_matches(&merchant_wide, "merchant-a", "app-a"));
    }

    #[test]
    fn only_an_active_terminal_keeps_the_stream_open() {
        assert!(terminal_allows_stream("ACTIVE"));
        assert!(!terminal_allows_stream("INACTIVE"));
        assert!(!terminal_allows_stream("BLOCKED"));
    }

    #[test]
    fn a_missing_principal_is_auth_required() {
        let error = require_merchant_session(None).expect_err("401");
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "AUTH_REQUIRED");
    }

    #[test]
    fn an_api_token_cannot_open_a_screen_stream() {
        let principal = session(Some(&merchant().to_string()), &[], &["merchant:read"]);
        let mut token = principal;
        token.kind = PrincipalKind::ApiToken;
        let error = require_merchant_session(Some(&token)).expect_err("403");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "API_TOKEN_SCOPE_VIOLATION");
    }

    #[test]
    fn a_pos_authority_is_required() {
        let principal = session(Some(&merchant().to_string()), &[], &["link:read"]);
        let error = assert_merchant_authority(&principal, &POS_READ_AUTHORITIES).expect_err("403");
        assert_eq!(error.status, 403);
        let allowed = session(
            Some(&merchant().to_string()),
            &[],
            &["pos:manage", "merchant:read", "merchant:write"],
        );
        assert!(assert_merchant_authority(&allowed, &POS_READ_AUTHORITIES).is_ok());
    }

    #[test]
    fn a_scoped_session_cannot_open_another_applications_screen() {
        let other = Uuid::parse_str("018f0000-0000-7000-8000-0000000000cc").expect("uuid");
        let principal = session(Some(&merchant().to_string()), &[other], &["pos:manage"]);
        let scope = application_scope(&principal).expect("scoped");
        let error = assert_application_in_scope(Some(&scope), Some(application()))
            .expect_err("outside the scope");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "APP_SCOPE_VIOLATION");
        assert!(assert_application_in_scope(Some(&scope), Some(other)).is_ok());
        // An unrestricted session passes every application of its merchant.
        let unrestricted = session(Some(&merchant().to_string()), &[], &["pos:manage"]);
        assert!(application_scope(&unrestricted).is_none());
        assert!(assert_application_in_scope(None, Some(application())).is_ok());
    }

    #[test]
    fn the_route_is_an_sse_merchant_read() {
        let routes = routes();
        assert_eq!(routes.len(), 2);
        let route = &routes[0];
        assert_eq!(route.policy.method, "GET");
        assert_eq!(
            route.policy.path,
            "/internal/merchant/pos/screens/:screenCode/stream"
        );
        assert_eq!(route.policy.rate_class, RateClass::Sse);
        assert_eq!(route.policy.body, BodyRule::None);
        assert_eq!(route.guard, PrincipalGuard::Merchant);
        assert!(route
            .policy
            .authorities
            .iter()
            .any(|authority| authority == "pos:manage"));
        assert_eq!(
            POS_READ_AUTHORITIES,
            ["pos:manage", "merchant:read", "merchant:write"]
        );

        // The cashier cancel is a session write guarded by the POS authority.
        let cancel = &routes[1];
        assert_eq!(cancel.policy.method, "POST");
        assert_eq!(
            cancel.policy.path,
            "/internal/merchant/pos/screens/:screenCode/cancel"
        );
        assert_eq!(cancel.guard, PrincipalGuard::Merchant);
        assert!(cancel
            .policy
            .authorities
            .iter()
            .any(|authority| authority == "pos:manage"));
    }

    #[test]
    fn the_screen_frame_carries_the_link_key_and_the_expiry() {
        let attempt = json!({
            "id": "018f0000-0000-7000-8000-000000000001",
            "reference": "PG-1",
            "status": "AWAITING_CUSTOMER",
            "currency": "LYD",
            "totalChargedAmount": "25.0000",
            "railCode": "EDFALI",
            "linkKey": "pl_abc",
            "expiresAt": "2026-12-02T10:15:00.000Z",
            "updatedAt": "2026-12-02T10:00:00.000Z",
        });
        let frame = screen_frame("SCR-1", Some("Merchant One"), &[attempt]);
        let text = String::from_utf8_lossy(&frame);
        assert!(text.starts_with("event: screen\ndata: "));
        let data = text
            .trim()
            .strip_prefix("event: screen\ndata: ")
            .expect("data line");
        let payload: Value = serde_json::from_str(data).expect("json");
        assert_eq!(payload["screen"]["screenCode"], "SCR-1");
        assert_eq!(payload["screen"]["merchantName"], "Merchant One");
        assert_eq!(payload["screen"]["linkKey"], "pl_abc");
        assert_eq!(payload["screen"]["railCode"], "EDFALI");
        assert_eq!(payload["screen"]["amount"], "25.0000");
        assert_eq!(payload["screen"]["expiresAt"], "2026-12-02T10:15:00.000Z");

        // No attempt yet: the frame still names the screen, with null content.
        let empty = String::from_utf8_lossy(&screen_frame("SCR-1", None, &[])).into_owned();
        let payload: Value =
            serde_json::from_str(empty.trim().trim_start_matches("event: screen\ndata: "))
                .expect("json");
        assert_eq!(payload["screen"]["screenCode"], "SCR-1");
        assert!(payload["screen"]["linkKey"].is_null());
    }

    #[test]
    fn deadline_and_heartbeat_are_the_ts_values() {
        assert_eq!(POLL_INTERVAL, Duration::from_secs(3));
        assert_eq!(HEARTBEAT_INTERVAL, Duration::from_secs(60));
        assert_eq!(STREAM_DEADLINE, Duration::from_secs(15 * 60));
        assert_eq!(ATTEMPT_PAGE, 10);
    }
}
