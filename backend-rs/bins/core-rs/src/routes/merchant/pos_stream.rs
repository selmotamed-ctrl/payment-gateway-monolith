//! Merchant POS screen SSE stream (P5-T08).
//!
//! Port of `core-back/api/internal/merchant.ts:3826` (`GET
//! /internal/merchant/pos/screens/:screenCode/stream`):
//!
//! - headers `content-type: text/event-stream`, `cache-control: no-cache, no-transform`,
//!   `connection: keep-alive`, `x-accel-buffering: no`;
//! - one `event: attempts` frame per tick carrying the merchant-safe list of the ten latest attempts
//!   of the screen's application (`merchantAttemptListSelect`), plus an empty list for a POS
//!   realtime event;
//! - a heartbeat at most once a minute: a terminal that is no longer `ACTIVE` ends the stream and a
//!   live one updates `pos_screens.last_active_at`;
//! - the stream ends after a 15-minute deadline, on a terminal change or when the client closes.
//!
//! **Deviation (documented in the task reply):** the P3/P5 shell has no Redis realtime
//! subscription on the request path, so the stream only runs the TS polling fallback (every 3 s).
//! The frames, the heartbeat, the deadline and the close rules are unchanged; a POS event shortens
//! the next tick in TS, not here.

#![forbid(unsafe_code)]

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use chrono::Utc;
use ntex::util::{Bytes, Stream};
use ntex::web::HttpRequest;
use ntex::web::HttpResponse;
use pg_domain_auth::Principal;
use serde_json::Value;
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
use crate::routes::common::database_error;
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

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let pos_read = super::policy_authorities(&POS_READ_AUTHORITIES);
    vec![MountedRoute {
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
    }]
}

/// The screen of the caller's merchant (`pos: { application: { merchantId } }`).
struct ScreenRow {
    id: Uuid,
    pos_id: Uuid,
    application_id: Uuid,
    terminal_status: String,
}

async fn load_screen(
    pool: &PgPool,
    screen_code: &str,
    merchant_id: Uuid,
) -> Result<Option<ScreenRow>, ApiError> {
    let row = sqlx::query(
        "SELECT s.id, s.pos_id, t.application_id, t.status::text AS terminal_status \
           FROM pos_screens s \
           JOIN pos_terminals t ON t.id = s.pos_id \
           JOIN applications a ON a.id = t.application_id \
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
        );
        HttpResponse::Ok()
            .content_type("text/event-stream")
            .header("cache-control", "no-cache, no-transform")
            .header("connection", "keep-alive")
            .header("x-accel-buffering", "no")
            .streaming(stream)
    })
}

/// One SSE connection over a bounded channel; the polling task ends when this is dropped.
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

/// Start the polling task and return the stream response body.
fn open(
    pool: PgPool,
    merchant_id: Uuid,
    application_id: Uuid,
    screen_id: Uuid,
    pos_id: Uuid,
) -> ScreenStream {
    let (sender, receiver) = mpsc::channel(8);
    tokio::spawn(poll_loop(
        pool,
        merchant_id,
        application_id,
        screen_id,
        pos_id,
        sender,
    ));
    ScreenStream { receiver }
}

#[allow(clippy::too_many_arguments)]
async fn poll_loop(
    pool: PgPool,
    merchant_id: Uuid,
    application_id: Uuid,
    screen_id: Uuid,
    pos_id: Uuid,
    sender: mpsc::Sender<Bytes>,
) {
    let deadline = Instant::now() + STREAM_DEADLINE;
    let mut last_heartbeat: Option<Instant> = None;
    loop {
        if Instant::now() >= deadline || sender.is_closed() {
            break;
        }
        // Heartbeat at most once a minute instead of an UPDATE every tick.
        if last_heartbeat.is_none_or(|at| at.elapsed() >= HEARTBEAT_INTERVAL) {
            last_heartbeat = Some(Instant::now());
            let terminal =
                sqlx::query("SELECT status::text AS status FROM pos_terminals WHERE id = $1")
                    .bind(pos_id)
                    .fetch_optional(&pool)
                    .await;
            match terminal {
                Ok(Some(row)) => {
                    let status: String = row.get("status");
                    if status != "ACTIVE" {
                        break;
                    }
                }
                // A vanished terminal ends the stream like an inactive one.
                Ok(None) => break,
                Err(_) => break,
            }
            if sqlx::query(
                "UPDATE pos_screens SET last_active_at = $2, updated_at = $2 WHERE id = $1",
            )
            .bind(screen_id)
            .bind(Utc::now().naive_utc())
            .execute(&pool)
            .await
            .is_err()
            {
                break;
            }
        }
        let sql = format!(
            "SELECT {ATTEMPT_COLUMNS} FROM payment_attempts pa \
              WHERE pa.merchant_id = $1 AND pa.application_id = $2 \
              ORDER BY pa.created_at DESC, pa.id DESC LIMIT $3"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(merchant_id)
            .bind(application_id)
            .bind(ATTEMPT_PAGE)
            .fetch_all(&pool)
            .await;
        let Ok(rows) = rows else {
            break;
        };
        let attempts = match rows_json(&rows, ATTEMPT_FIELDS) {
            Ok(attempts) => attempts,
            Err(_) => break,
        };
        if sender.send(attempts_frame(&attempts)).await.is_err() {
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline.saturating_duration_since(now);
        tokio::time::sleep(POLL_INTERVAL.min(remaining)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
    fn the_route_is_an_sse_merchant_read() {
        let routes = routes();
        assert_eq!(routes.len(), 1);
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
    }

    #[test]
    fn deadline_and_heartbeat_are_the_ts_values() {
        assert_eq!(POLL_INTERVAL, Duration::from_secs(3));
        assert_eq!(HEARTBEAT_INTERVAL, Duration::from_secs(60));
        assert_eq!(STREAM_DEADLINE, Duration::from_secs(15 * 60));
        assert_eq!(ATTEMPT_PAGE, 10);
    }
}
