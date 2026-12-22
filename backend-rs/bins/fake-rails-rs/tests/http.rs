//! HTTP integration tests for the Rust Fake Rails daemon, ported from `fake-rails-back/test/**`.
//!
//! The app is served through `ntex::web::test::init_service` with a fresh in-memory SQLite store per
//! test (the daemon itself uses a WAL file; the persistence path is covered separately).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::time::Duration;

use ntex::http::{Method, Request, Response};
use ntex::web::{self, test, App, WebAppConfig};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use fake_rails_rs::config::Config;
use fake_rails_rs::http::ntex_dispatch;
use fake_rails_rs::state::AppState;

const USER: &str = "tester_admin";
const PASSWORD: &str = "Strong-Tester-Pass-2026!";
const SEEDER_TOKEN: &str = "seed-Hv3Tn8Yq1Dz6Mk4Pw9Xc2Lb7Rg5Fj0Ua";

fn config() -> Config {
    Config {
        portal_rate_limit: 100,
        ..Config::test_config(":memory:")
    }
}

fn state_with(config: Config) -> AppState {
    AppState::new(config).expect("state")
}

fn state() -> AppState {
    state_with(config())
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

async fn open_stream(app: &Pipeline, request: Request) -> (u16, BTreeMap<String, String>) {
    let response = app.call(request).await.expect("stream call");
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
    // Dropping the response cancels the never-ending SSE body instead of blocking the test.
    drop(response);
    (status, headers)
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

async fn seeder_handshake(app: &Pipeline, plane: &str) -> Reply {
    let headers = [
        ("x-fake-rails-seeder-token", SEEDER_TOKEN),
        ("x-pg-plane", plane),
    ];
    request(
        app,
        Method::POST,
        "/portal-api/internal/seeder-handshake",
        Some(json!({"check": "PRE_FLIGHT_SEEDER_SYNC"})),
        &headers,
    )
    .await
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

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

async fn authed(
    app: &Pipeline,
    method: Method,
    uri: &str,
    body: Option<Value>,
    token: &str,
) -> Reply {
    let header = bearer(token);
    request(app, method, uri, body, &[("authorization", &header)]).await
}

// ---------------------------------------------------------------------------------------------
// Health, auth and seeder
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn health_endpoints_match_the_ts_payloads() {
    let app = service(state()).await;
    let health = request(&app, Method::GET, "/health", None, &[]).await;
    assert_eq!(health.status, 200);
    assert_eq!(health.json()["service"], "fake-rails-back");
    assert_eq!(health.json()["status"], "ok");
    let hosted = request(&app, Method::GET, "/hosted/health", None, &[]).await;
    assert_eq!(hosted.status, 200);
    assert_eq!(hosted.json()["service"], "fake-rails-hosted");
}

#[ntex::test]
async fn login_rejects_a_wrong_password_and_issues_a_three_segment_jwt() {
    let app = service(state()).await;
    let bad = request(
        &app,
        Method::POST,
        "/portal-api/auth/login",
        Some(json!({"username": USER, "password": "wrong-password"})),
        &[],
    )
    .await;
    assert_eq!(bad.status, 401);
    assert_eq!(bad.json()["code"], "INVALID_CREDENTIALS");

    let token = login(&app).await;
    assert_eq!(token.split('.').count(), 3);
    let me = authed(&app, Method::GET, "/portal-api/auth/me", None, &token).await;
    assert_eq!(me.status, 200);
    assert_eq!(me.json()["user"]["role"], "FAKE_RAILS_TESTER");
}

#[ntex::test]
async fn protected_routes_require_the_tester_session() {
    let app = service(state()).await;
    assert_eq!(
        request(&app, Method::GET, "/portal-api/transactions", None, &[])
            .await
            .status,
        401
    );
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/portal-api/transactions",
            None,
            &[("authorization", "Bearer garbage")]
        )
        .await
        .status,
        401
    );
    let token = login(&app).await;
    assert_eq!(
        authed(&app, Method::GET, "/portal-api/transactions", None, &token)
            .await
            .status,
        200
    );
}

#[ntex::test]
async fn seeder_handshake_authenticates_with_the_shared_token() {
    let app = service(state()).await;
    let missing = request(
        &app,
        Method::POST,
        "/portal-api/internal/seeder-handshake",
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(missing.status, 401);
    let reply = request(
        &app,
        Method::POST,
        "/portal-api/internal/seeder-handshake",
        Some(json!({"check": "PRE_FLIGHT_SEEDER_SYNC", "executionPlane": "LIVE", "plane": "LIVE"})),
        &[
            ("x-fake-rails-seeder-token", SEEDER_TOKEN),
            ("x-pg-plane", "LIVE"),
        ],
    )
    .await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["ok"], true);
    assert_eq!(reply.json()["rails"], 20);
    assert_eq!(reply.json()["check"], "PRE_FLIGHT_SEEDER_SYNC");
    assert_eq!(reply.json()["executionPlane"], "LIVE");
    assert_eq!(reply.json()["transactionCount"], 0);
}

#[ntex::test]
async fn session_token_is_never_accepted_from_the_query_string() {
    let app = service(state()).await;
    let token = login(&app).await;
    let reply = request(
        &app,
        Method::GET,
        &format!("/portal-api/auth/me?token={token}"),
        None,
        &[],
    )
    .await;
    assert_eq!(reply.status, 401);
    let ticket = authed(
        &app,
        Method::POST,
        "/portal-api/transactions/stream-ticket",
        None,
        &token,
    )
    .await;
    assert_eq!(ticket.status, 200);
    let ticket = ticket.json()["ticket"].as_str().expect("ticket").to_owned();
    assert_eq!(ticket.split('.').count(), 3);
    // The ticket is not a session.
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/portal-api/auth/me",
            None,
            &[("authorization", &bearer(&ticket))]
        )
        .await
        .status,
        401
    );
    // A valid ticket opens the SSE stream once; reuse is rejected before streaming.
    let stream_request =
        test::TestRequest::with_uri(&format!("/portal-api/transactions/stream?ticket={ticket}"))
            .method(Method::GET)
            .peer_addr("127.0.0.1:12345".parse().expect("peer"));
    let (stream_status, stream_headers) = open_stream(&app, stream_request.to_request()).await;
    assert_eq!(stream_status, 200);
    assert_eq!(
        stream_headers.get("content-type").map(String::as_str),
        Some("text/event-stream")
    );
    let reused = request(
        &app,
        Method::GET,
        &format!("/portal-api/transactions/stream?ticket={ticket}"),
        None,
        &[],
    )
    .await;
    assert_eq!(reused.status, 401);
}

// ---------------------------------------------------------------------------------------------
// OTP rails
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn an_otp_rail_initiates_confirms_and_settles() {
    let app = service(state()).await;
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "API-TEST-1", "amount": "100.00", "phone": "0911234567"})),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200);
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    assert_eq!(otp.len(), 4);
    assert_eq!(verify.json()["status"], "AWAITING_CUSTOMER");

    let confirm = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "API-TEST-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200);
    assert_eq!(confirm.json()["status"], "PAID");

    let status = request(
        &app,
        Method::GET,
        "/rails/edfali/status/API-TEST-1",
        None,
        &[],
    )
    .await;
    assert_eq!(status.status, 200);
    assert_eq!(status.json()["status"], "PAID");
    assert_eq!(status.json()["result"], "SUCCESS");
}

#[ntex::test]
async fn an_otp_rail_echoes_invoice_no_and_the_attempt_environment() {
    let app = service(state()).await;
    let reference = "INV-OTP-ECHO-1";
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"invoice_no": reference, "amount": "25.00", "mobile_number": "0910000001", "env": "SANDBOX"})),
        &[],
    )
    .await;
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let confirm = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"invoice_no": reference, "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200);
    let body = confirm.json();
    assert_eq!(body["status"], "PAID");
    assert_eq!(body["reference"], reference);
    assert_eq!(body["env"], "SANDBOX");
    assert_eq!(body["environment"], "SANDBOX");
    let inquiry = request(
        &app,
        Method::GET,
        &format!("/rails/edfali/status/{reference}"),
        None,
        &[],
    )
    .await;
    assert_eq!(inquiry.json()["env"], "SANDBOX");
    assert_eq!(inquiry.json()["environment"], "SANDBOX");
}

#[ntex::test]
async fn the_core_environment_header_selects_the_live_plane() {
    let app = service(state()).await;
    let reference = "INV-OTP-LIVE-1";
    let headers = [("x-pg-environment", "LIVE")];
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"invoice_no": reference, "amount": "15.00", "mobile_number": "0910000001"})),
        &headers,
    )
    .await;
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let confirm = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"invoice_no": reference, "otp": otp})),
        &headers,
    )
    .await;
    assert_eq!(confirm.json()["status"], "PAID");
    assert_eq!(confirm.json()["env"], "LIVE");
    assert_eq!(confirm.json()["environment"], "LIVE");
    let inquiry = request(
        &app,
        Method::GET,
        &format!("/rails/edfali/status/{reference}"),
        None,
        &headers,
    )
    .await;
    assert_eq!(inquiry.json()["env"], "LIVE");
    // Plane isolation: an unqualified inquiry on the SANDBOX default must not read a LIVE row.
    let cross_plane = request(
        &app,
        Method::GET,
        &format!("/rails/edfali/status/{reference}"),
        None,
        &[],
    )
    .await;
    assert_eq!(cross_plane.status, 404, "{}", cross_plane.text());
}

#[ntex::test]
async fn a_wrong_otp_keeps_the_attempt_awaiting_the_customer() {
    let app = service(state()).await;
    request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "API-TEST-WRONG-OTP", "amount": "10.00", "phone": "0911234567"})),
        &[],
    )
    .await;
    let confirm = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "API-TEST-WRONG-OTP", "otp": "0000"})),
        &[],
    )
    .await;
    assert_eq!(confirm.json()["status"], "AWAITING_CUSTOMER");
    assert_eq!(confirm.json()["retryable"], true);
}

#[ntex::test]
async fn a_sadad_flow_reserves_reveals_and_captures_a_real_test_account() {
    let app = service(state()).await;
    let accounts = request(
        &app,
        Method::GET,
        "/control/accounts?railCode=sadad",
        None,
        &[],
    )
    .await;
    let accounts = accounts.json()["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let rich = accounts
        .iter()
        .find(|account| account["available_balance_lyd"] == "50000.0000")
        .expect("rich account")
        .clone();
    let identifier = rich["identifier"].as_str().expect("identifier").to_owned();
    let reference = "API-V2-CAPTURE";
    let verify = request(
        &app,
        Method::POST,
        "/rails/sadad/verify",
        Some(json!({"reference": reference, "amount": "200.00", "phone": identifier})),
        &[],
    )
    .await;
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let helper = request(
        &app,
        Method::GET,
        &format!("/control/checkout-helper/{reference}"),
        None,
        &[],
    )
    .await;
    let secret = &helper.json()["activeAttemptSecrets"];
    assert_eq!(secret["expectedOtp"], otp);
    assert_eq!(secret["boundAccountIdentifier"], identifier);
    assert_eq!(secret["heldAmountLyd"], "200.0000");
    let confirm = request(
        &app,
        Method::POST,
        "/rails/sadad/confirm",
        Some(json!({"reference": reference, "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.json()["status"], "PAID");
    let after = request(
        &app,
        Method::GET,
        "/control/accounts?railCode=sadad",
        None,
        &[],
    )
    .await;
    let after = after.json()["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let updated = after
        .iter()
        .find(|account| account["identifier"] == identifier)
        .expect("account")
        .clone();
    assert_eq!(updated["available_balance_lyd"], "49800.0000");
    assert_eq!(updated["daily_spent_lyd"], "200.0000");
}

// ---------------------------------------------------------------------------------------------
// Chaos and scenarios
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn a_persisted_chaos_scenario_drives_the_next_confirm() {
    let app = service(state()).await;
    let token = login(&app).await;
    let put = authed(
        &app,
        Method::PUT,
        "/portal-api/scenarios/edfali",
        Some(json!({
            "enabled": true,
            "overallFailureChancePercent": 100,
            "phaseBreakdown": {
                "initiateFailWeight": 0, "submitFailWeight": 100, "verifyFailWeight": 0,
                "webhookFailWeight": 0, "refundFailWeight": 0
            },
            "failureModeWeights": {
                "TERMINAL_DECLINE_INSUFFICIENT_FUNDS": 0, "LIMIT_EXCEEDED_CUSTOMER_CEILING": 0,
                "WRONG_OTP_RETRYABLE": 0, "HTTP_500_GATEWAY_FAULT": 0,
                "TIMEOUT_HANG_ABOVE_STEP_TTL": 100, "SOCKET_RESET_MID_STREAM": 0,
                "MALFORMED_OR_UNMAPPED_200_BODY": 0, "RATE_LIMIT_HTTP_429": 0,
                "AMOUNT_ROUNDING_MISMATCH": 0, "CONFLICTING_WEBHOOK_VS_INQUIRY": 0
            }
        })),
        &token,
    )
    .await;
    assert_eq!(put.status, 200);
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "API-TEST-CHAOS", "amount": "10.00", "phone": "0911234567"})),
        &[],
    )
    .await;
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let confirm = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "API-TEST-CHAOS", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 504);
    assert_eq!(confirm.json()["error"], "gateway_timeout");
}

#[ntex::test]
async fn the_scenario_catalog_covers_all_twenty_rails_and_presets() {
    let app = service(state()).await;
    let token = login(&app).await;
    let rails = [
        "edfali",
        "sadad",
        "mobicash",
        "moamalat",
        "ly_pay",
        "onepay",
        "tlync",
        "mypay",
        "dpay",
        "plutu",
        "yussor_pay",
        "sahara_pay",
        "masrefy_pay",
        "hawelli",
        "gpay_libya",
        "numo_pay",
        "libyana",
        "mpgs",
        "evopay",
        "neompay",
    ];
    let catalog = authed(&app, Method::GET, "/portal-api/scenarios", None, &token).await;
    let mut codes: Vec<String> = catalog.json()["rails"]
        .as_array()
        .expect("rails")
        .iter()
        .map(|rail| rail["railCode"].as_str().unwrap_or_default().to_owned())
        .collect();
    codes.sort();
    let mut expected: Vec<String> = rails.iter().map(|rail| (*rail).to_owned()).collect();
    expected.sort();
    assert_eq!(codes, expected);

    for rail in rails {
        let put = authed(
            &app,
            Method::PUT,
            &format!("/portal-api/scenarios/{rail}"),
            Some(json!({
                "enabled": true,
                "overallFailureChancePercent": 0,
                "phaseBreakdown": {
                    "initiateFailWeight": 0, "submitFailWeight": 0, "verifyFailWeight": 0,
                    "webhookFailWeight": 0, "refundFailWeight": 0
                }
            })),
            &token,
        )
        .await;
        assert_eq!(put.status, 200, "{rail}");
        let get = authed(
            &app,
            Method::GET,
            &format!("/portal-api/scenarios/{rail}"),
            None,
            &token,
        )
        .await;
        assert_eq!(
            get.json()["scenario"]["overallFailureChancePercent"].as_f64(),
            Some(0.0)
        );
        let preset = authed(
            &app,
            Method::POST,
            &format!("/portal-api/scenarios/preset/{rail}/timeout_on_confirm"),
            None,
            &token,
        )
        .await;
        assert_eq!(preset.status, 200, "{rail}");
        assert_eq!(
            preset.json()["scenario"]["overallFailureChancePercent"].as_f64(),
            Some(100.0)
        );
        assert_eq!(
            preset.json()["scenario"]["phaseBreakdown"]["submitFailWeight"].as_f64(),
            Some(100.0)
        );
    }

    assert_eq!(
        authed(
            &app,
            Method::POST,
            "/portal-api/scenarios/preset/edfali/not-a-preset",
            None,
            &token
        )
        .await
        .status,
        400
    );
    assert_eq!(
        authed(
            &app,
            Method::POST,
            "/portal-api/scenarios/preset/not-a-rail/healthy",
            None,
            &token
        )
        .await
        .status,
        404
    );
    let global = authed(
        &app,
        Method::POST,
        "/portal-api/scenarios/global/healthy",
        None,
        &token,
    )
    .await;
    assert_eq!(global.status, 200);
    assert_eq!(
        global.json()["scenarios"].as_array().map(Vec::len),
        Some(20)
    );
    let reset = authed(
        &app,
        Method::POST,
        "/portal-api/scenarios/reset",
        None,
        &token,
    )
    .await;
    assert_eq!(reset.status, 200);
    assert_eq!(reset.json()["scenarios"].as_array().map(Vec::len), Some(20));
    assert_eq!(
        authed(
            &app,
            Method::GET,
            "/portal-api/scenarios/edfali/audit",
            None,
            &token
        )
        .await
        .status,
        200
    );
}

// ---------------------------------------------------------------------------------------------
// Transactions, webhooks, statements
// ---------------------------------------------------------------------------------------------

async fn create_transaction(app: &Pipeline, reference: &str) -> String {
    let verify = request(
        app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": reference, "amount": "100.00", "phone": "0911234567"})),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200);
    verify.json()["transaction_id"]
        .as_str()
        .expect("transaction id")
        .to_owned()
}

#[ntex::test]
async fn the_transaction_lifecycle_actions_match_the_ts_portal() {
    let app = service(state()).await;
    let token = login(&app).await;
    let id = create_transaction(&app, "EXH-TX-1").await;
    let detail = authed(
        &app,
        Method::GET,
        &format!("/portal-api/transactions/{id}"),
        None,
        &token,
    )
    .await;
    assert_eq!(detail.status, 200);
    assert_eq!(detail.json()["transaction"]["status"], "AWAITING_ACTION");
    let approve = authed(
        &app,
        Method::POST,
        &format!("/portal-api/transactions/{id}/action"),
        Some(json!({"action": "APPROVE"})),
        &token,
    )
    .await;
    assert_eq!(approve.status, 200);
    assert_eq!(approve.json()["transaction"]["status"], "PAID");

    let reject_id = create_transaction(&app, "EXH-TX-REJECT").await;
    let reject = authed(
        &app,
        Method::POST,
        &format!("/portal-api/transactions/{reject_id}/action"),
        Some(json!({"action": "REJECT"})),
        &token,
    )
    .await;
    assert_eq!(reject.json()["transaction"]["status"], "FAILED");

    let cancel_id = create_transaction(&app, "EXH-TX-CANCEL").await;
    let cancel = authed(
        &app,
        Method::POST,
        &format!("/portal-api/transactions/{cancel_id}/action"),
        Some(json!({"action": "CANCEL"})),
        &token,
    )
    .await;
    assert_eq!(cancel.json()["transaction"]["status"], "CANCELLED");

    let force_id = create_transaction(&app, "EXH-TX-FORCE").await;
    let force = authed(
        &app,
        Method::POST,
        &format!("/portal-api/transactions/{force_id}/action"),
        Some(json!({"action": "FORCE_OUTCOME", "phase": "SUBMIT", "failureMode": "TIMEOUT_HANG_ABOVE_STEP_TTL"})),
        &token,
    )
    .await;
    assert_eq!(force.status, 200);
    assert_eq!(
        force.json()["transaction"]["assigned_failure_mode"],
        "TIMEOUT_HANG_ABOVE_STEP_TTL"
    );
    assert_eq!(
        authed(
            &app,
            Method::GET,
            &format!("/portal-api/transactions/{force_id}/events"),
            None,
            &token
        )
        .await
        .status,
        200
    );
    assert!(
        authed(&app, Method::GET, "/portal-api/transactions", None, &token)
            .await
            .json()["total"]
            .as_i64()
            .unwrap_or_default()
            > 0
    );
    assert_eq!(
        authed(
            &app,
            Method::GET,
            "/portal-api/transactions/summary",
            None,
            &token
        )
        .await
        .status,
        200
    );
}

#[ntex::test]
async fn webhooks_queue_duplicates_replay_tampering_and_disputes() {
    let app = service(state()).await;
    let token = login(&app).await;
    let id = create_transaction(&app, "EXH-TX-WEBHOOK").await;
    let detail = authed(
        &app,
        Method::GET,
        &format!("/portal-api/transactions/{id}"),
        None,
        &token,
    )
    .await;
    let internal_id = detail.json()["transaction"]["id"]
        .as_str()
        .expect("internal id")
        .to_owned();
    let fire = authed(
        &app,
        Method::POST,
        &format!("/portal-api/webhooks/{internal_id}/fire"),
        Some(json!({"event": "payment.paid", "duplicateCount": 3})),
        &token,
    )
    .await;
    assert_eq!(fire.status, 202);
    assert_eq!(fire.json()["deliveries"].as_array().map(Vec::len), Some(3));
    let list = authed(
        &app,
        Method::GET,
        &format!("/portal-api/webhooks?transactionId={internal_id}"),
        None,
        &token,
    )
    .await;
    let delivery = list.json()["deliveries"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|item| item["id"].as_str())
        .expect("delivery")
        .to_owned();
    let replay = authed(
        &app,
        Method::POST,
        &format!("/portal-api/webhooks/{delivery}/replay?tamper=true"),
        None,
        &token,
    )
    .await;
    assert_eq!(replay.status, 200);
    let replayed_headers = replay.json()["delivery"]["request_headers_json"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    assert!(replayed_headers.contains("forged-signature-0000"));
    assert!(replayed_headers.contains("\"x-fake-rails-signature-valid\":\"false\""));
    let dispute = authed(
        &app,
        Method::POST,
        &format!("/portal-api/webhooks/{internal_id}/dispute"),
        None,
        &token,
    )
    .await;
    assert_eq!(dispute.status, 202);
}

#[ntex::test]
async fn a_webhook_url_off_the_allowlist_is_refused_before_anything_is_stored() {
    let app = service(state()).await;
    for target in [
        "http://169.254.169.254/latest/meta-data/",
        "http://127.0.0.1:4000/internal",
        "http://localhost:1/x",
    ] {
        let reply = request(
            &app,
            Method::POST,
            "/rails/tlync/payment/create",
            Some(json!({
                "reference": "SSRF-1",
                "amount": "10.00",
                "return_url": "https://merchant.test/return",
                "webhook_url": target,
            })),
            &[],
        )
        .await;
        assert_eq!(reply.status, 400, "{target}");
        assert_eq!(reply.json()["code"], "WEBHOOK_URL_NOT_ALLOWED");
    }
    let allowed = request(
        &app,
        Method::POST,
        "/rails/tlync/payment/create",
        Some(json!({
            "reference": "SSRF-OK",
            "amount": "10.00",
            "webhook_url": "http://receiver.lab.internal/hook",
        })),
        &[],
    )
    .await;
    assert!(allowed.status < 300);
}

#[ntex::test]
async fn statements_generate_csv_json_xlsx_and_reject_an_invalid_window() {
    let app = service(state()).await;
    let token = login(&app).await;
    create_transaction(&app, "STMT-1").await;
    let _ = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "STMT-2", "amount": "12.00", "phone": "0911234567"})),
        &[],
    )
    .await;
    // Settle one attempt so the statement has a line.
    let id = create_transaction(&app, "STMT-3").await;
    authed(
        &app,
        Method::POST,
        &format!("/portal-api/transactions/{id}/action"),
        Some(json!({"action": "APPROVE"})),
        &token,
    )
    .await;

    let json_statement = authed(
        &app,
        Method::POST,
        "/portal-api/statements/generate",
        Some(json!({
            "gatewayCode": "edfali",
            "format": "json",
            "from": "2020-01-01T00:00:00.000Z",
            "to": "2030-01-01T00:00:00.000Z",
            "anomalies": {"feeVariancePercent": 0, "addUnrecorded": true}
        })),
        &token,
    )
    .await;
    assert_eq!(json_statement.status, 200);
    let lines = json_statement.json()["lines"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(lines.iter().any(|line| line["our_reference"]
        .as_str()
        .unwrap_or("")
        .starts_with("UNRECORDED-")));

    let csv = authed(
        &app,
        Method::POST,
        "/portal-api/statements/generate",
        Some(json!({"gatewayCode": "edfali", "format": "csv"})),
        &token,
    )
    .await;
    assert_eq!(csv.status, 200);
    assert!(csv
        .headers
        .get("content-type")
        .unwrap_or(&String::new())
        .contains("text/csv"));
    assert!(csv.text().starts_with("provider_reference,our_reference"));

    let xlsx = authed(
        &app,
        Method::POST,
        "/portal-api/statements/generate",
        Some(json!({"gatewayCode": "edfali", "format": "xlsx"})),
        &token,
    )
    .await;
    assert_eq!(xlsx.status, 200);
    assert_eq!(&xlsx.body[..2], b"PK");
    assert!(xlsx
        .headers
        .get("content-type")
        .unwrap_or(&String::new())
        .contains("spreadsheetml"));

    let invalid = authed(
        &app,
        Method::POST,
        "/portal-api/statements/generate",
        Some(json!({"gatewayCode": "edfali", "from": "2026-06-01", "to": "2026-01-01"})),
        &token,
    )
    .await;
    assert_eq!(invalid.status, 400);
    assert!(
        authed(&app, Method::GET, "/portal-api/statements", None, &token)
            .await
            .json()["statements"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default()
            > 0
    );
    // The gateway-side statement endpoint (used by core reconciliation).
    let gateway_csv = request(
        &app,
        Method::GET,
        "/rails/edfali/statement?format=csv",
        None,
        &[],
    )
    .await;
    assert_eq!(gateway_csv.status, 200);
    assert!(gateway_csv
        .headers
        .get("content-type")
        .unwrap_or(&String::new())
        .contains("text/csv"));
    let gateway_json = request(
        &app,
        Method::GET,
        "/rails/edfali/statement?format=json",
        None,
        &[],
    )
    .await;
    assert_eq!(gateway_json.json()["gateway"], "edfali");
}

#[ntex::test]
async fn bulk_seed_inserts_historical_transactions_and_events() {
    let app = service(state()).await;
    let token = login(&app).await;
    let reply = request(
        &app,
        Method::POST,
        "/portal-api/internal/bulk-seed",
        Some(json!({
            "transactions": [{
                "id": "00000000-0000-7000-8000-000000000001",
                "gateway_code": "moamalat",
                "rail_code": "moamalat",
                "env": "LIVE",
                "our_reference": "SEED-REF-1",
                "provider_reference": "FK-SEED-1",
                "requested_amount_wire": "10500",
                "normalized_amount_lyd": "10.5000",
                "settled_amount_lyd": "10.5000",
                "currency": "LYD",
                "collection_mode": "EMBEDDED",
                "status": "PAID",
                "is_seeded_historical": 1,
                "created_at": "2024-01-01T10:00:00.000Z",
                "updated_at": "2024-01-01T10:01:00.000Z"
            }],
            "events": [{
                "id": "00000000-0000-7000-8000-000000000002",
                "transaction_id": "00000000-0000-7000-8000-000000000001",
                "gateway_code": "moamalat",
                "phase": "INITIATE",
                "method": "POST",
                "path": "/rails/moamalat/FilterTransactions",
                "created_at": "2024-01-01T10:00:00.000Z"
            }]
        })),
        &[("x-fake-rails-seeder-token", SEEDER_TOKEN)],
    )
    .await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["insertedTransactions"], 1);
    assert_eq!(reply.json()["insertedEvents"], 1);
    let list = authed(
        &app,
        Method::GET,
        "/portal-api/transactions?reference=SEED-REF-1",
        None,
        &token,
    )
    .await;
    assert_eq!(list.json()["total"], 1);
    assert_eq!(list.json()["rows"][0]["our_reference"], "SEED-REF-1");
    // NDJSON body is accepted too (express.text + parseNdjson).
    let ndjson = format!(
        "{}\n",
        json!({
            "id": "00000000-0000-7000-8000-000000000003",
            "gateway_code": "edfali",
            "rail_code": "edfali",
            "our_reference": "SEED-NDJSON-1",
            "provider_reference": "FK-SEED-NDJSON-1",
            "requested_amount_wire": "5",
            "normalized_amount_lyd": "5.0000",
            "collection_mode": "OTP_PULL",
            "status": "PAID",
            "created_at": "2024-01-01T10:00:00.000Z",
            "updated_at": "2024-01-01T10:01:00.000Z"
        })
    );
    let builder = test::TestRequest::with_uri("/portal-api/internal/bulk-seed")
        .method(Method::POST)
        .peer_addr("127.0.0.1:12345".parse().expect("peer"))
        .header("content-type", "text/plain")
        .header("x-fake-rails-seeder-token", SEEDER_TOKEN)
        .payload(ndjson);
    let ndjson_reply = send(&app, builder.to_request()).await;
    assert_eq!(ndjson_reply.status, 200);
    assert_eq!(ndjson_reply.json()["insertedTransactions"], 1);

    // The handshake count and bulk seed are plane-scoped; the default plane is SANDBOX.
    let live_empty = seeder_handshake(&app, "LIVE").await;
    assert_eq!(live_empty.json()["executionPlane"], "LIVE");
    assert_eq!(live_empty.json()["transactionCount"], 0);
    let sandbox = seeder_handshake(&app, "SANDBOX").await;
    assert_eq!(sandbox.json()["executionPlane"], "SANDBOX");
    assert_eq!(sandbox.json()["transactionCount"], 2);

    let live_seed = request(
        &app,
        Method::POST,
        "/portal-api/internal/bulk-seed",
        Some(json!({
            "transactions": [{
                "id": "00000000-0000-7000-8000-000000000004",
                "gateway_code": "edfali",
                "rail_code": "edfali",
                "our_reference": "SEED-LIVE-1",
                "provider_reference": "FK-SEED-LIVE-1",
                "requested_amount_wire": "5",
                "normalized_amount_lyd": "5.0000",
                "collection_mode": "OTP_PULL",
                "status": "PAID",
                "created_at": "2024-01-01T10:00:00.000Z",
                "updated_at": "2024-01-01T10:01:00.000Z"
            }]
        })),
        &[
            ("x-fake-rails-seeder-token", SEEDER_TOKEN),
            ("x-pg-plane", "LIVE"),
        ],
    )
    .await;
    assert_eq!(live_seed.status, 200);
    assert_eq!(live_seed.json()["insertedTransactions"], 1);
    assert_eq!(
        seeder_handshake(&app, "LIVE").await.json()["transactionCount"],
        1
    );
    assert_eq!(
        seeder_handshake(&app, "SANDBOX").await.json()["transactionCount"],
        2
    );
    let sandbox_list = authed(
        &app,
        Method::GET,
        "/portal-api/transactions?reference=SEED-LIVE-1",
        None,
        &token,
    )
    .await;
    assert_eq!(sandbox_list.json()["total"], 0);
    let live_list = request(
        &app,
        Method::GET,
        "/portal-api/transactions?plane=LIVE&reference=SEED-LIVE-1",
        None,
        &[("authorization", &format!("Bearer {token}"))],
    )
    .await;
    assert_eq!(live_list.json()["total"], 1);
    assert_eq!(live_list.json()["rows"][0]["execution_plane"], "LIVE");
}

// ---------------------------------------------------------------------------------------------
// SDK, hosted pages
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn sdk_scripts_are_served_with_their_drop_in_api_and_sri() {
    let app = service(state()).await;
    let index = request(&app, Method::GET, "/sdk", None, &[]).await;
    assert_eq!(index.status, 200);
    let scripts = index.json()["scripts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(scripts.len(), 2);
    assert!(scripts
        .iter()
        .all(|script| script["sri"].as_str().unwrap_or("").starts_with("sha384-")));
    let script = request(&app, Method::GET, "/sdk/moamalat-lightbox.js", None, &[]).await;
    assert_eq!(script.status, 200);
    assert!(script.text().contains("Lightbox.Checkout.configure"));
    assert_eq!(
        request(&app, Method::GET, "/sdk/nope.js", None, &[])
            .await
            .status,
        404
    );
    let mpgs = request(&app, Method::GET, "/sdk/mpgs-session.js", None, &[]).await;
    assert!(mpgs.text().contains("PaymentSession"));
}

#[ntex::test]
async fn hosted_session_hides_the_otp_and_requires_the_action_token() {
    let app = service(state()).await;
    let verify = request(
        &app,
        Method::POST,
        "/rails/tlync/payment/create",
        Some(json!({"reference": "HOSTED-1", "amount": "55.00", "return_url": "https://merchant.test/return"})),
        &[],
    )
    .await;
    let transaction_id = verify.json()["transaction_id"]
        .as_str()
        .expect("transaction")
        .to_owned();
    assert_eq!(verify.json()["status"], "AWAITING_CUSTOMER");
    assert!(verify.json()["redirect_url"]
        .as_str()
        .unwrap_or("")
        .starts_with("http://127.0.0.1:8444/hosted/redirect/"));
    let session = request(
        &app,
        Method::GET,
        &format!("/portal-api/hosted/session/{transaction_id}"),
        None,
        &[],
    )
    .await;
    assert_eq!(session.status, 200);
    let session_body = session.json();
    assert!(session_body["transaction"]["our_reference"].is_string());
    assert!(session_body["transaction"].get("expected_otp").is_none());
    assert!(session_body["transaction"].get("webhook_url").is_none());
    let action_token = session_body["action_token"]
        .as_str()
        .expect("action token")
        .to_owned();
    let path = format!("/portal-api/hosted/session/{transaction_id}/action");
    assert_eq!(
        request(
            &app,
            Method::POST,
            &path,
            Some(json!({"action": "APPROVE"})),
            &[]
        )
        .await
        .status,
        401
    );
    assert_eq!(
        request(
            &app,
            Method::POST,
            &path,
            Some(json!({"action": "APPROVE"})),
            &[("x-hosted-action-token", "not-a-token")]
        )
        .await
        .status,
        401
    );
    let approved = request(
        &app,
        Method::POST,
        &path,
        Some(json!({"action": "APPROVE"})),
        &[("x-hosted-action-token", &action_token)],
    )
    .await;
    assert_eq!(approved.status, 200);
    assert_eq!(approved.json()["transaction"]["status"], "PAID");
    assert!(approved.json()["transaction"].get("expected_otp").is_none());
}

// ---------------------------------------------------------------------------------------------
// Accounts, clearing and the control plane
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn control_plane_lists_and_adjusts_the_seeded_test_customers() {
    let app = service(state()).await;
    let list = request(
        &app,
        Method::GET,
        "/control/accounts?railCode=sadad",
        None,
        &[],
    )
    .await;
    assert_eq!(list.status, 200);
    let accounts = list.json()["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(accounts.len(), 5);
    assert!(accounts
        .iter()
        .any(|account| account["available_balance_lyd"] == "50000.0000"));
    assert!(accounts.iter().any(|account| account["status"] == "FROZEN"));
    let onepay = request(
        &app,
        Method::GET,
        "/control/accounts?railCode=onepay",
        None,
        &[],
    )
    .await;
    let target = onepay.json()["accounts"]
        .as_array()
        .and_then(|accounts| {
            accounts
                .iter()
                .find(|account| account["available_balance_lyd"] == "50000.0000")
        })
        .expect("target")
        .clone();
    let id = target["id"].as_str().expect("id").to_owned();
    let patched = request(
        &app,
        Method::PATCH,
        &format!("/control/accounts/{id}"),
        Some(json!({"quickPreset": "SET_ZERO"})),
        &[],
    )
    .await;
    assert_eq!(patched.status, 200);
    assert_eq!(patched.json()["account"]["available_balance_lyd"], "0.0000");
    request(
        &app,
        Method::PATCH,
        &format!("/control/accounts/{id}"),
        Some(json!({"quickPreset": "TOP_UP_5000"})),
        &[],
    )
    .await;
    let restored = request(
        &app,
        Method::GET,
        &format!("/control/accounts/{id}"),
        None,
        &[],
    )
    .await;
    assert_eq!(
        restored.json()["account"]["available_balance_lyd"],
        "5000.0000"
    );
    // Paginated mode, movements/holds, restore refusal for a shared preset, and reset.
    let page = request(
        &app,
        Method::GET,
        "/control/accounts?page=1&pageSize=10&search=091",
        None,
        &[],
    )
    .await;
    assert_eq!(page.status, 200);
    assert_eq!(page.json()["pageSize"], 10);
    let movements = request(
        &app,
        Method::GET,
        &format!("/control/accounts/{id}/movements"),
        None,
        &[],
    )
    .await;
    assert!(!movements.json()["movements"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .is_empty());
    assert_eq!(
        request(
            &app,
            Method::GET,
            &format!("/control/accounts/{id}/holds"),
            None,
            &[]
        )
        .await
        .status,
        200
    );
    assert_eq!(
        request(
            &app,
            Method::POST,
            &format!("/control/accounts/{id}/restore"),
            None,
            &[]
        )
        .await
        .status,
        409
    );
    let reset = request(
        &app,
        Method::POST,
        "/control/accounts/reset",
        Some(json!({"merchantId": "11111111-1111-4111-8111-111111111111"})),
        &[],
    )
    .await;
    assert_eq!(reset.status, 200);
    assert_eq!(reset.json()["ok"], true);
}

#[ntex::test]
async fn accounts_can_be_created_patched_and_listed_with_their_ledger() {
    let app = service(state()).await;
    let created = request(
        &app,
        Method::POST,
        "/control/accounts",
        Some(json!({
            "railCode": "sadad",
            "gatewayCode": "sadad",
            "identifier": "0918887777",
            "holderName": "Custom Test Customer",
            "availableBalanceLyd": "321.5000",
            "staticOtp": "424242"
        })),
        &[],
    )
    .await;
    assert_eq!(created.status, 201, "{}", created.text());
    let account = created.json()["account"].clone();
    assert_eq!(account["available_balance_lyd"], "321.5000");
    assert_eq!(account["static_otp"], "424242");
    let id = account["id"].as_str().expect("id").to_owned();
    let duplicate = request(
        &app,
        Method::POST,
        "/control/accounts",
        Some(json!({
            "railCode": "sadad",
            "gatewayCode": "sadad",
            "identifier": "0918887777",
            "holderName": "Another"
        })),
        &[],
    )
    .await;
    assert_eq!(duplicate.status, 409);
    let patched = request(
        &app,
        Method::PATCH,
        &format!("/control/accounts/{id}"),
        Some(
            json!({"availableBalanceLyd": "300.0000", "status": "FROZEN", "reason": "test freeze"}),
        ),
        &[],
    )
    .await;
    assert_eq!(patched.status, 200);
    assert_eq!(
        patched.json()["account"]["available_balance_lyd"],
        "300.0000"
    );
    assert_eq!(patched.json()["account"]["status"], "FROZEN");
    // A static OTP overrides the derived OTP on the next initiate.
    let verify = request(
        &app,
        Method::POST,
        "/rails/sadad/verify",
        Some(json!({"reference": "ACCT-OTP-1", "amount": "5.00", "phone": "0918887777"})),
        &[],
    )
    .await;
    assert_eq!(verify.json()["status"], "FAILED");
    assert_eq!(verify.json()["error_code"], "ACCOUNT_FROZEN");
}

#[ntex::test]
async fn clearing_pools_statements_and_marking_work_end_to_end() {
    let app = service(state()).await;
    let token = login(&app).await;
    let accounts = request(
        &app,
        Method::GET,
        "/control/accounts?railCode=mobicash",
        None,
        &[],
    )
    .await;
    let rich = accounts.json()["accounts"]
        .as_array()
        .and_then(|accounts| {
            accounts
                .iter()
                .find(|account| account["available_balance_lyd"] == "50000.0000")
        })
        .expect("rich")
        .clone();
    let identifier = rich["identifier"].as_str().expect("identifier").to_owned();
    let verify = request(
        &app,
        Method::POST,
        "/rails/mobicash/open",
        Some(json!({"reference": "CLEAR-1", "amount": "40.00", "phone": identifier})),
        &[],
    )
    .await;
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    request(
        &app,
        Method::POST,
        "/rails/mobicash/confirm",
        Some(json!({"reference": "CLEAR-1", "otp": otp})),
        &[],
    )
    .await;
    let pools = request(&app, Method::GET, "/control/clearing/pools", None, &[]).await;
    assert_eq!(pools.status, 200);
    let statement = request(
        &app,
        Method::POST,
        "/control/clearing/generate-statement",
        Some(json!({"gatewayCode": "mobicash"})),
        &[],
    )
    .await;
    assert_eq!(statement.status, 200);
    assert_eq!(statement.json()["totals"]["grossLyd"], "40.0000");
    let entry_ids: Vec<Value> = statement.json()["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|row| row["id"].as_str().map(|id| json!(id)))
        .collect();
    assert!(!entry_ids.is_empty());
    let included = request(
        &app,
        Method::POST,
        "/control/clearing/mark-included",
        Some(json!({"entryIds": entry_ids, "runId": "RUN-1"})),
        &[],
    )
    .await;
    assert_eq!(included.json()["updated"], 1);
    assert_eq!(
        request(
            &app,
            Method::POST,
            "/control/clearing/mark-included",
            Some(json!({"entryIds": [], "runId": ""})),
            &[]
        )
        .await
        .status,
        400
    );
    let settled = request(
        &app,
        Method::POST,
        "/control/clearing/settle",
        Some(json!({"gatewayCode": "mobicash"})),
        &[],
    )
    .await;
    assert_eq!(settled.json()["ok"], true);
    // The demo control plane is also reachable from the authenticated portal.
    assert_eq!(
        authed(
            &app,
            Method::GET,
            "/portal-api/accounts?railCode=edfali",
            None,
            &token
        )
        .await
        .status,
        200
    );
}

#[ntex::test]
async fn checkout_helper_simulates_push_approval_variance_and_decline() {
    let app = service(state()).await;
    let created = request(
        &app,
        Method::POST,
        "/rails/onepay/qr",
        Some(json!({"reference": "PUSH-1", "amount": "30.00", "phone": "0915000001"})),
        &[],
    )
    .await;
    assert_eq!(created.status, 200);
    assert_eq!(
        created.json()["qr_code"]
            .as_str()
            .unwrap_or("")
            .split('|')
            .next(),
        Some("EMVCO")
    );
    let helper = request(
        &app,
        Method::GET,
        "/control/checkout-helper/PUSH-1",
        None,
        &[],
    )
    .await;
    assert_eq!(
        helper.json()["activeAttemptSecrets"]["canSimulateMobilePushOrQrApproval"],
        true
    );
    let approved = request(
        &app,
        Method::POST,
        "/control/checkout-helper/PUSH-1/simulate-action",
        Some(json!({"action": "APPROVE_WITH_VARIANCE"})),
        &[],
    )
    .await;
    assert_eq!(approved.status, 200);
    let listed = request(
        &app,
        Method::GET,
        "/control/transactions?reference=PUSH-1",
        None,
        &[],
    )
    .await;
    assert_eq!(listed.json()["rows"][0]["status"], "PAID");
    assert_eq!(listed.json()["rows"][0]["settled_amount_lyd"], "30.0500");
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/checkout-helper/does-not-exist",
            None,
            &[]
        )
        .await
        .json()["activeAttemptSecrets"],
        Value::Null
    );
    assert_eq!(
        request(
            &app,
            Method::POST,
            "/control/checkout-helper/does-not-exist/simulate-action",
            Some(json!({"action": "APPROVE_WITH_VARIANCE"})),
            &[]
        )
        .await
        .status,
        404
    );
}

#[ntex::test]
async fn the_control_plane_requires_its_token_when_configured() {
    let state = state_with(Config {
        control_token: Some("control-token-for-tests-012345".to_owned()),
        ..config()
    });
    let app = service(state).await;
    assert_eq!(
        request(&app, Method::GET, "/control/accounts", None, &[])
            .await
            .status,
        401
    );
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/accounts",
            None,
            &[("x-fake-rails-control-token", "wrong-token-wrong-token")]
        )
        .await
        .status,
        401
    );
    let reply = request(
        &app,
        Method::GET,
        "/control/accounts?railCode=edfali",
        None,
        &[(
            "x-fake-rails-control-token",
            "control-token-for-tests-012345",
        )],
    )
    .await;
    assert_eq!(reply.status, 200);
}

// ---------------------------------------------------------------------------------------------
// Remaining rail families and generic protocol behaviour
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn redirect_embedded_push_and_wallet_rails_answer_their_protocol_shapes() {
    let app = service(state()).await;
    // Redirect (T-LYNC).
    let create = request(
        &app,
        Method::POST,
        "/rails/tlync/payment/create",
        Some(
            json!({"merchantRef": "T-1", "amount": "10.00", "return_url": "https://m.test/return"}),
        ),
        &[],
    )
    .await;
    assert_eq!(create.status, 200);
    assert!(create.json()["redirect_url"]
        .as_str()
        .unwrap_or("")
        .contains("/hosted/redirect/"));
    // Embedded / hosted session (MPGS).
    let session = request(
        &app,
        Method::POST,
        "/rails/mpgs/session",
        Some(json!({"reference": "MPGS-1", "amount": "11.00"})),
        &[],
    )
    .await;
    assert_eq!(session.status, 200);
    assert_eq!(session.json()["status"], "AWAITING_CUSTOMER");
    let confirm = request(
        &app,
        Method::POST,
        "/rails/mpgs/order/MPGS-1/confirm",
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(confirm.json()["status"], "PAID");
    let order = request(&app, Method::GET, "/rails/mpgs/order/MPGS-1", None, &[]).await;
    assert_eq!(order.json()["status"], "PAID");
    let refund = request(
        &app,
        Method::POST,
        "/rails/mpgs/order/MPGS-1/refund",
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(refund.json()["status"], "REFUNDED");
    // Push approval with a token + cancel.
    let token = request(
        &app,
        Method::POST,
        "/rails/mypay/auth/token",
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(token.json()["token_type"], "Bearer");
    assert_eq!(token.json()["expires_in"], 600);
    let request_push = request(
        &app,
        Method::POST,
        "/rails/hawelli/request",
        Some(json!({"reference": "PUSH-H-1", "amount": "20.00"})),
        &[],
    )
    .await;
    assert_eq!(request_push.status, 200);
    assert!(request_push.json()["pay_code"].is_string());
    let cancel = request(
        &app,
        Method::POST,
        "/rails/hawelli/cancel",
        Some(json!({"reference": "PUSH-H-1"})),
        &[],
    )
    .await;
    assert_eq!(cancel.json()["status"], "CANCELLED");
    // CBL LYPay token + funds transfer + enquiry.
    request(
        &app,
        Method::POST,
        "/rails/cbl_lypay/api/v1/auth/token",
        Some(json!({})),
        &[],
    )
    .await;
    request(
        &app,
        Method::POST,
        "/rails/cbl_lypay/api/v1/payments/funds-transfers",
        Some(json!({"reference": "LY-1", "amount": "12.00"})),
        &[],
    )
    .await;
    let enquiry = request(
        &app,
        Method::GET,
        "/rails/cbl_lypay/api/v1/payments/funds-transfers/enquiry?reference=LY-1",
        None,
        &[],
    )
    .await;
    assert_eq!(enquiry.status, 200);
    // NeomPay ledger export.
    let export = request(&app, Method::GET, "/rails/neompay/ledger-export", None, &[]).await;
    assert_eq!(export.json()["gateway"], "neompay");
    assert!(export.json()["entries"].is_array());
}

#[ntex::test]
async fn unknown_gateways_and_endpoints_return_the_ts_error_codes() {
    let app = service(state()).await;
    let unknown = request(
        &app,
        Method::POST,
        "/rails/not-a-rail/verify",
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.json()["code"], "UNKNOWN_GATEWAY");
    let endpoint = request(
        &app,
        Method::POST,
        "/rails/edfali/not-an-endpoint",
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(endpoint.status, 404);
    assert_eq!(endpoint.json()["code"], "UNKNOWN_RAIL_ENDPOINT");
    assert_eq!(
        request(&app, Method::GET, "/nothing-here", None, &[])
            .await
            .status,
        404
    );
}

#[ntex::test]
async fn period_and_otp_magic_values_drive_the_fifteen_scenario_contract() {
    let app = service(state()).await;
    let scenario = |otp: &str, amount: &str, phone: &str| json!({"reference": format!("MAGIC-{otp}-{amount}"), "amount": amount, "phone": phone, "otp": otp});
    // Magic OTP 999999: terminal decline (HTTP 200 business failure) on a 6-digit OTP rail.
    request(
        &app,
        Method::POST,
        "/rails/sadad/verify",
        Some(scenario("999999", "10.00", "0911234567")),
        &[],
    )
    .await;
    let decline = request(
        &app,
        Method::POST,
        "/rails/sadad/confirm",
        Some(scenario("999999", "10.00", "0911234567")),
        &[],
    )
    .await;
    assert_eq!(decline.json()["status"], "FAILED");
    assert_eq!(decline.json()["error"], "INSUFFICIENT_FUNDS");
    // Magic phone 9905: HTTP 500 gateway fault at SUBMIT.
    let reference = "MAGIC-PHONE-9905";
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": reference, "amount": "10.00", "phone": "0911239905"})),
        &[],
    )
    .await;
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let fault = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": reference, "otp": otp, "phone": "0911239905"})),
        &[],
    )
    .await;
    assert_eq!(fault.status, 500);
    // Magic OTP 500500: HTTP 500.
    request(
        &app,
        Method::POST,
        "/rails/sadad/verify",
        Some(json!({"reference": "MAGIC-500500", "amount": "10.00", "phone": "0911234567"})),
        &[],
    )
    .await;
    let fault = request(
        &app,
        Method::POST,
        "/rails/sadad/confirm",
        Some(json!({"reference": "MAGIC-500500", "otp": "500500"})),
        &[],
    )
    .await;
    assert_eq!(fault.status, 500);
}

#[ntex::test]
async fn persisted_sqlite_survives_a_restart() {
    let path = std::env::temp_dir().join(format!(
        "fake-rails-rs-http-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    ));
    {
        let state = AppState::new(Config {
            db_path: path.to_string_lossy().into_owned(),
            ..config()
        })
        .expect("state");
        let app = service(state).await;
        request(
            &app,
            Method::POST,
            "/rails/edfali/verify",
            Some(json!({"reference": "PERSIST-1", "amount": "10.00", "phone": "0911234567"})),
            &[],
        )
        .await;
    }
    let state = AppState::new(Config {
        db_path: path.to_string_lossy().into_owned(),
        ..config()
    })
    .expect("reopen");
    let app = service(state).await;
    let found = request(
        &app,
        Method::GET,
        "/rails/edfali/status/PERSIST-1",
        None,
        &[],
    )
    .await;
    assert_eq!(found.json()["status"], "PENDING");
    drop(app);
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.to_string_lossy()));
    }
}

#[ntex::test]
async fn per_account_lockout_applies_regardless_of_the_source_address() {
    let state = state_with(Config {
        portal_account_lockout: 3,
        ..config()
    });
    let app = service(state).await;
    let mut locked = false;
    for index in 0..7 {
        let reply = request(
            &app,
            Method::POST,
            "/portal-api/auth/login",
            Some(json!({"username": "victim_user", "password": format!("wrong-{index}")})),
            &[("x-forwarded-for", "203.0.113.1")],
        )
        .await;
        assert!(reply.status == 401 || reply.status == 429);
        locked = reply.status == 429;
        if locked {
            break;
        }
    }
    assert!(locked, "the per-account lockout must trip");
    let again = request(
        &app,
        Method::POST,
        "/portal-api/auth/login",
        Some(json!({"username": "victim_user", "password": "wrong-again"})),
        &[("x-forwarded-for", "198.51.100.77")],
    )
    .await;
    assert_eq!(again.status, 429);
}

#[ntex::test]
async fn malformed_json_login_is_a_400_server_error_like_express() {
    let app = service(state()).await;
    let builder = test::TestRequest::with_uri("/portal-api/auth/login")
        .method(Method::POST)
        .peer_addr("127.0.0.1:12345".parse().expect("peer"))
        .header("content-type", "application/json")
        .payload("{not-json");
    let reply = send(&app, builder.to_request()).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json()["code"], "SERVER_ERROR");
}

#[ntex::test]
async fn otp_static_account_otp_is_honoured_on_confirm() {
    let app = service(state()).await;
    // Adjust the rich account's static OTP, then confirm with it.
    let accounts = request(
        &app,
        Method::GET,
        "/control/accounts?railCode=edfali",
        None,
        &[],
    )
    .await;
    let rich = accounts.json()["accounts"]
        .as_array()
        .and_then(|accounts| {
            accounts
                .iter()
                .find(|account| account["available_balance_lyd"] == "50000.0000")
        })
        .expect("rich")
        .clone();
    let identifier = rich["identifier"].as_str().expect("identifier").to_owned();
    let account_id = rich["id"].as_str().expect("id").to_owned();
    request(
        &app,
        Method::PATCH,
        &format!("/control/accounts/{account_id}"),
        Some(json!({"staticOtp": "7777", "reason": "static otp test"})),
        &[],
    )
    .await;
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "STATIC-OTP-1", "amount": "2.00", "phone": identifier})),
        &[],
    )
    .await;
    assert_eq!(verify.json()["otp"], "7777");
    let confirm = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "STATIC-OTP-1", "otp": "7777"})),
        &[],
    )
    .await;
    assert_eq!(confirm.json()["status"], "PAID");
}

#[ntex::test]
async fn socket_reset_aborts_the_tcp_connection_instead_of_writing_a_499() {
    let state = state();
    let mut scenario =
        fake_rails_rs::chaos::get_scenario(&state.db, "edfali").expect("default scenario");
    scenario.overall_failure_chance_percent = 100.0;
    scenario.phase_breakdown = fake_rails_rs::chaos::PhaseBreakdown {
        initiate_fail_weight: 100.0,
        submit_fail_weight: 0.0,
        verify_fail_weight: 0.0,
        webhook_fail_weight: 0.0,
        refund_fail_weight: 0.0,
    };
    let mut weights = fake_rails_rs::chaos::FailureModeWeights::default();
    for mode in fake_rails_rs::chaos::ALL_FAILURE_MODES {
        weights.set(mode, 0.0);
    }
    weights.set(
        fake_rails_rs::chaos::FailureMode::SocketResetMidStream,
        100.0,
    );
    scenario.failure_mode_weights = weights;
    fake_rails_rs::chaos::save_scenario(&state.db, &scenario).expect("save scenario");
    let metrics = state.metrics.clone();
    let server_state = state.clone();
    let server = test::server(async move |_: &()| {
        App::default()
            .with_config(WebAppConfig::new().set_value(server_state.clone()))
            .service(web::resource("/{tail}*").to(ntex_dispatch))
    });
    let addr = server.addr();

    // Control: the same real TCP listener writes a normal HTTP response for `/health`.
    let mut healthy = tokio::net::TcpStream::connect(addr).await.expect("connect");
    healthy
        .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .expect("write health");
    let mut healthy_response = Vec::new();
    tokio::time::timeout(
        Duration::from_secs(5),
        healthy.read_to_end(&mut healthy_response),
    )
    .await
    .expect("health timeout")
    .expect("read health");
    let healthy_text = String::from_utf8_lossy(&healthy_response);
    assert!(
        healthy_text.starts_with("HTTP/1.1 200"),
        "the harness must read a normal response: {healthy_text}"
    );

    // SOCKET_RESET_MID_STREAM: the connection is aborted (RST/EOF) and no HTTP bytes are written.
    let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
    stream
        .write_all(
            b"POST /rails/edfali/verify HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 67\r\nConnection: close\r\n\r\n{\"reference\":\"SOCKET-RESET-1\",\"amount\":\"1.00\",\"phone\":\"0910000001\"}",
        )
        .await
        .expect("write reset request");
    let mut aborted = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut aborted))
        .await
        .expect("abort timeout");
    if let Err(error) = &read {
        assert!(
            matches!(
                error.kind(),
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe
            ),
            "unexpected transport error: {error}"
        );
    }
    assert!(
        aborted.is_empty(),
        "the socket reset must not deliver an HTTP response, got: {}",
        String::from_utf8_lossy(&aborted)
    );
    assert!(
        metrics
            .render()
            .contains("pg_fake_rails_socket_resets_total 1"),
        "the reset counter must record exactly one abort"
    );
}

#[ntex::test]
async fn the_login_limiter_keys_on_the_trusted_proxy_client_not_the_peer() {
    let state = state_with(Config {
        portal_rate_limit: 2,
        portal_account_lockout: 100,
        ..config()
    });
    let app = service(state).await;
    // Loopback is a trusted proxy: the forwarded client is the limiter identity.
    let mut first_address_locked = false;
    for index in 0..4 {
        let reply = request(
            &app,
            Method::POST,
            "/portal-api/auth/login",
            Some(json!({"username": format!("user-a-{index}"), "password": "wrong"})),
            &[("x-forwarded-for", "203.0.113.10")],
        )
        .await;
        first_address_locked = reply.status == 429;
        if first_address_locked {
            break;
        }
    }
    assert!(
        first_address_locked,
        "the forwarded client bucket must trip"
    );
    let other_client = request(
        &app,
        Method::POST,
        "/portal-api/auth/login",
        Some(json!({"username": "user-b", "password": "wrong"})),
        &[("x-forwarded-for", "203.0.113.11")],
    )
    .await;
    assert_eq!(
        other_client.status, 401,
        "a different trusted-proxy client must have its own bucket"
    );
    // A spoofed header from an untrusted peer is ignored: all attempts share the peer bucket.
    let mut untrusted_locked = false;
    for index in 0..4 {
        let builder = test::TestRequest::with_uri("/portal-api/auth/login")
            .method(Method::POST)
            .peer_addr("10.0.0.50:4444".parse().expect("peer"))
            .header("content-type", "application/json")
            .header("x-forwarded-for", format!("192.0.2.{index}"))
            .payload(
                json!({"username": format!("user-c-{index}"), "password": "wrong"}).to_string(),
            );
        let reply = send(&app, builder.to_request()).await;
        untrusted_locked = reply.status == 429;
        if untrusted_locked {
            break;
        }
    }
    assert!(
        untrusted_locked,
        "an untrusted peer must not reset its limiter bucket with X-Forwarded-For"
    );
}

#[ntex::test]
async fn http_metrics_observe_real_requests() {
    let state = state();
    let metrics = state.metrics.clone();
    let app = service(state).await;
    assert_eq!(
        request(&app, Method::GET, "/health", None, &[])
            .await
            .status,
        200
    );
    let rendered = metrics.render();
    assert!(
        rendered.contains("pg_fake_rails_http_requests_total 1"),
        "{rendered}"
    );
    assert!(
        rendered.contains("pg_fake_rails_uptime_seconds"),
        "{rendered}"
    );
}

#[ntex::test]
async fn stored_step_events_redact_authorization_cookie_and_api_key_headers() {
    let app = service(state()).await;
    let token = login(&app).await;
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "REDACT-1", "amount": "1.00", "phone": "0910000001"})),
        &[
            ("authorization", "Bearer super-secret-token"),
            ("cookie", "tester=session-cookie"),
            ("x-api-key", "key-123456"),
            ("x-gateway-id", "edfali-test"),
        ],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let transaction_id = verify.json()["transaction_id"]
        .as_str()
        .expect("transaction id")
        .to_owned();
    let events = authed(
        &app,
        Method::GET,
        &format!("/portal-api/transactions/{transaction_id}/events"),
        None,
        &token,
    )
    .await;
    assert_eq!(events.status, 200, "{}", events.text());
    let raw = events.text();
    for secret in ["super-secret-token", "session-cookie", "key-123456"] {
        assert!(
            !raw.contains(secret),
            "stored step events leaked {secret}: {raw}"
        );
    }
    assert!(raw.contains("[REDACTED]"), "{raw}");
    // A non-sensitive gateway header keeps its value as request evidence.
    assert!(raw.contains("edfali-test"), "{raw}");
}

// ---------------------------------------------------------------------------------------------
// Standalone engine redesign: readiness, provider auth, idempotency, lifecycle, plane isolation
// ---------------------------------------------------------------------------------------------

#[ntex::test]
async fn provider_refund_reference_is_unique_durable_and_replayed_by_adjustment_identity() {
    let state = state();
    let app = service(state.clone()).await;
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "DUR-REF-1", "amount": "100.00", "phone": "0910000001"})),
        &[],
    )
    .await;
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let confirmed = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "DUR-REF-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirmed.json()["status"], "PAID");

    let refund_body = json!({
        "reference": "DUR-REF-1",
        "amount": "30.00",
        "adjustment_id": "adj-durable-0001",
        "reason": "durable refund"
    });
    let first = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(refund_body.clone()),
        &[("idempotency-key", "adj-durable-0001")],
    )
    .await;
    assert_eq!(first.status, 200, "{}", first.text());
    let ref_one = first.json()["provider_refund_ref"]
        .as_str()
        .expect("provider refund ref")
        .to_owned();
    assert!(ref_one.starts_with("RF-"), "{ref_one}");
    assert_eq!(first.json()["remaining_amount"], "70.0000");

    // The same logical refund replays the stored response and provider reference (including after
    // the HTTP idempotency cache TTL would have expired: the durable fake_refunds row is used).
    let replay = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(refund_body.clone()),
        &[("idempotency-key", "adj-durable-0001")],
    )
    .await;
    assert_eq!(replay.status, 200, "{}", replay.text());
    assert_eq!(replay.json()["provider_refund_ref"], ref_one);
    assert_eq!(replay.json()["remaining_amount"], "70.0000");
    let stored: i64 = state
        .db
        .count(
            "SELECT COUNT(*) FROM fake_refunds WHERE provider_refund_ref = ?",
            vec![fake_rails_rs::db::text(ref_one.clone())],
        )
        .expect("count");
    assert_eq!(stored, 1);
    let remaining_after_replay: i64 = state
        .db
        .count(
            "SELECT COUNT(*) FROM fake_transactions WHERE our_reference = 'DUR-REF-1' AND settled_amount_lyd = '70.0000'",
            vec![],
        )
        .expect("transaction remaining");
    assert_eq!(remaining_after_replay, 1);

    // Reusing the same identity with a different amount is a conflict, not a second refund.
    let conflict = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(json!({
            "reference": "DUR-REF-1",
            "amount": "10.00",
            "adjustment_id": "adj-durable-0001"
        })),
        &[("idempotency-key", "adj-durable-0001")],
    )
    .await;
    assert_eq!(conflict.status, 409, "{}", conflict.text());
    assert_eq!(conflict.json()["code"], "IDEMPOTENCY_CONFLICT");

    // A second logical partial refund in the same millisecond receives a distinct reference.
    let second = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(json!({
            "reference": "DUR-REF-1",
            "amount": "20.00",
            "adjustment_id": "adj-durable-0002"
        })),
        &[("idempotency-key", "adj-durable-0002")],
    )
    .await;
    assert_eq!(second.status, 200, "{}", second.text());
    let ref_two = second.json()["provider_refund_ref"]
        .as_str()
        .expect("second provider refund ref")
        .to_owned();
    assert_ne!(ref_one, ref_two);
    assert_eq!(second.json()["remaining_amount"], "50.0000");
    let total: i64 = state
        .db
        .count("SELECT COUNT(*) FROM fake_refunds", vec![])
        .expect("refund rows");
    assert_eq!(total, 2);

    // A full refund reaches terminal REFUNDED; its retry must still replay the stored response
    // before lifecycle validation (durable identity survives terminal state and cache TTL).
    let full_body = json!({
        "reference": "DUR-REF-1",
        "amount": "50.00",
        "adjustment_id": "adj-durable-0003"
    });
    let full = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(full_body.clone()),
        &[("idempotency-key", "adj-durable-0003")],
    )
    .await;
    assert_eq!(full.status, 200, "{}", full.text());
    assert_eq!(full.json()["status"], "REFUNDED");
    let full_ref = full.json()["provider_refund_ref"]
        .as_str()
        .expect("full refund ref")
        .to_owned();
    assert_ne!(full_ref, ref_one);
    assert_ne!(full_ref, ref_two);
    let replay_full = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(full_body),
        &[("idempotency-key", "adj-durable-0003")],
    )
    .await;
    assert_eq!(replay_full.status, 200, "{}", replay_full.text());
    assert_eq!(replay_full.json()["provider_refund_ref"], full_ref);
    assert_eq!(replay_full.json()["status"], "REFUNDED");
    assert_eq!(
        state
            .db
            .count("SELECT COUNT(*) FROM fake_refunds", vec![])
            .expect("refund rows"),
        3
    );
}

#[ntex::test]
async fn ready_and_health_report_store_schema_plane_and_queue_metrics() {
    let app = service(state()).await;
    let health = request(&app, Method::GET, "/health", None, &[]).await;
    assert_eq!(health.status, 200);
    let health_body = health.json();
    assert_eq!(health_body["status"], "ok");
    assert_eq!(health_body["storeMode"], "sqlite");
    assert_eq!(health_body["schemaVersion"], 9);
    assert_eq!(health_body["executionPlane"], "SANDBOX");
    let ready = request(&app, Method::GET, "/ready", None, &[]).await;
    assert_eq!(ready.status, 200);
    let body = ready.json();
    assert_eq!(body["ready"], true);
    assert_eq!(body["status"], "ready");
    assert_eq!(body["store"]["mode"], "sqlite");
    assert_eq!(body["store"]["schemaVersion"], 9);
    assert_eq!(body["store"]["latestSchemaVersion"], 9);
    assert_eq!(body["store"]["supported"], true);
    assert_eq!(body["catalog"]["postgresSchemaCommitted"], true);
    assert!(body["catalog"]["postgresSchemaBytes"].as_u64().unwrap_or(0) > 1000);
    assert_eq!(body["schemaVersion"], 9);
    assert_eq!(body["executionPlane"], "SANDBOX");
    assert_eq!(body["loops"]["autoApproval"]["enabled"], true);
    assert_eq!(body["loops"]["holdSweep"]["enabled"], true);
    assert!(body["queues"]["webhooksQueued"].is_i64());
    assert!(body["queues"]["idempotencyInProgress"].is_i64());
    assert!(body["queues"]["pendingTransactions"].is_i64());
    assert_eq!(body["metrics"]["sseClients"], 0);

    // Postgres store mode requires a reachable database; a malformed URL is rejected by config
    // validation and a syntactically valid but unreachable URL fails closed at open with an
    // explicit storage error instead of falling back to SQLite.
    let mut pg_invalid = config();
    pg_invalid.store_mode = "postgres".to_owned();
    pg_invalid.database_url = Some("not-a-valid-postgres-url".to_owned());
    match fake_rails_rs::state::AppState::new(pg_invalid) {
        Ok(_) => panic!("a malformed postgres URL must fail config validation"),
        Err(error) => assert_eq!(error.code, "CONFIG_ERROR"),
    }
    let mut pg = config();
    pg.store_mode = "postgres".to_owned();
    pg.database_url = Some(
        "postgresql://postgres@localhost/fake_rails?host=/nonexistent-fake-rails-socket-dir"
            .to_owned(),
    );
    match fake_rails_rs::state::AppState::new(pg) {
        Ok(_) => panic!("an unreachable postgres store must fail closed"),
        Err(error) => assert_eq!(error.code, "DB_OPEN_FAILED"),
    }
    let mut pg_missing = config();
    pg_missing.store_mode = "postgres".to_owned();
    pg_missing.database_url = None;
    match fake_rails_rs::state::AppState::new(pg_missing) {
        Ok(_) => panic!("postgres store without a database url must fail"),
        Err(error) => assert_eq!(error.code, "CONFIG_ERROR"),
    }
    let mut bad_plane = config();
    bad_plane.execution_plane = "MARS".to_owned();
    match fake_rails_rs::state::AppState::new(bad_plane) {
        Ok(_) => panic!("invalid plane must fail validation"),
        Err(error) => assert_eq!(error.code, "CONFIG_ERROR"),
    }
}

#[ntex::test]
async fn control_credentials_provider_auth_rotation_revocation_and_provider_paths() {
    let app = service(state()).await;
    let listed_providers = request(&app, Method::GET, "/control/providers", None, &[]).await;
    assert_eq!(listed_providers.status, 200);
    assert_eq!(
        listed_providers.json()["providers"]
            .as_array()
            .map(Vec::len),
        Some(20)
    );
    let detail = request(&app, Method::GET, "/control/providers/edfali", None, &[]).await;
    assert_eq!(detail.status, 200);
    assert!(detail.json()["provider"]["endpoints"]
        .as_array()
        .is_some_and(|items| !items.is_empty()));
    assert_eq!(
        request(&app, Method::GET, "/control/providers/nope", None, &[])
            .await
            .status,
        404
    );

    // Issue a provider credential through the control API.
    let issued = request(
        &app,
        Method::POST,
        "/control/credentials",
        Some(json!({"provider": "edfali", "label": "integration-test"})),
        &[],
    )
    .await;
    assert_eq!(issued.status, 201, "{}", issued.text());
    let issued_body = issued.json();
    let credential_id = issued_body["credential"]["id"]
        .as_str()
        .expect("credential id")
        .to_owned();
    let key_id = issued_body["apiKey"].as_str().expect("apiKey").to_owned();
    let secret = issued_body["apiSecret"]
        .as_str()
        .expect("apiSecret")
        .to_owned();
    let token = issued_body["token"].as_str().expect("token").to_owned();
    assert_eq!(issued_body["credential"]["status"], "ACTIVE");
    assert_eq!(issued_body["credential"]["executionPlane"], "SANDBOX");
    assert!(!issued.text().contains("secret_hash"));
    assert!(!issued.text().contains("provider-credential:v1"));

    // The credential metadata listing never returns the secret hash.
    let list = request(
        &app,
        Method::GET,
        "/control/credentials?provider=edfali",
        None,
        &[],
    )
    .await;
    assert_eq!(list.status, 200);
    assert_eq!(list.json()["credentials"].as_array().map(Vec::len), Some(1));
    assert!(!list.text().contains("secret_hash"));
    assert!(!list.text().contains(&secret));

    // Credentials exist for edfali, so provider auth is required for /rails and /providers APIs.
    let verify_body = json!({"reference": "AUTH-1", "amount": "10.00", "phone": "0910000001"});
    let unauth = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(verify_body.clone()),
        &[],
    )
    .await;
    assert_eq!(unauth.status, 401);
    assert_eq!(unauth.json()["code"], "UNAUTHENTICATED");
    let provider_path_unauth = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(verify_body.clone()),
        &[],
    )
    .await;
    assert_eq!(provider_path_unauth.status, 401);
    assert_eq!(provider_path_unauth.json()["code"], "UNAUTHENTICATED");
    let wrong = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(verify_body.clone()),
        &[(
            "authorization",
            &format!("Bearer {key_id}.wrong-secret-value"),
        )],
    )
    .await;
    assert_eq!(wrong.status, 401);
    assert_eq!(wrong.json()["code"], "UNAUTHENTICATED");
    // No transaction was created by any rejected request.
    let count = request(
        &app,
        Method::GET,
        "/control/transactions?reference=AUTH-1",
        None,
        &[],
    )
    .await;
    assert_eq!(count.json()["total"], 0);

    // Bearer <keyId>.<secret> authenticates and settles the payment.
    let bearer_header = format!("Bearer {token}");
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(verify_body.clone()),
        &[("authorization", &bearer_header)],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let confirm = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "AUTH-1", "otp": otp})),
        &[("x-api-key", &key_id), ("x-api-secret", &secret)],
    )
    .await;
    assert_eq!(confirm.status, 200);
    assert_eq!(confirm.json()["status"], "PAID");

    // The same provider credential authenticates /providers/{provider}/v1/* paths.
    let provider_verify = request(
        &app,
        Method::POST,
        "/providers/edfali/v1/verify",
        Some(json!({"reference": "AUTH-PROVIDER-1", "amount": "7.00", "phone": "0910000001"})),
        &[("authorization", &bearer_header)],
    )
    .await;
    assert_eq!(provider_verify.status, 200, "{}", provider_verify.text());

    // Rotate: old token is revoked (403), new token works.
    let rotated = request(
        &app,
        Method::POST,
        &format!("/control/credentials/{credential_id}/rotate"),
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(rotated.status, 200, "{}", rotated.text());
    let new_token = rotated.json()["token"]
        .as_str()
        .expect("new token")
        .to_owned();
    let old_used = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "AUTH-OLD-1", "amount": "1.00", "phone": "0910000001"})),
        &[("authorization", &bearer_header)],
    )
    .await;
    assert_eq!(old_used.status, 403);
    assert_eq!(old_used.json()["code"], "FORBIDDEN_CREDENTIAL");
    let new_bearer = format!("Bearer {new_token}");
    let after_rotate = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "AUTH-NEW-1", "amount": "1.00", "phone": "0910000001"})),
        &[("authorization", &new_bearer)],
    )
    .await;
    assert_eq!(after_rotate.status, 200, "{}", after_rotate.text());

    // Revoke the rotated credential: new token is refused with 403.
    let new_id = rotated.json()["credential"]["id"]
        .as_str()
        .expect("new id")
        .to_owned();
    let revoked = request(
        &app,
        Method::POST,
        &format!("/control/credentials/{new_id}/revoke"),
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(revoked.status, 200);
    assert_eq!(revoked.json()["credential"]["status"], "REVOKED");
    let after_revoke = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "AUTH-REVOKED-1", "amount": "1.00", "phone": "0910000001"})),
        &[("authorization", &new_bearer)],
    )
    .await;
    assert_eq!(after_revoke.status, 403);
    assert_eq!(after_revoke.json()["code"], "FORBIDDEN_CREDENTIAL");

    // Credentials on another plane do not satisfy SANDBOX and are plane-scoped.
    let live_issued = request(
        &app,
        Method::POST,
        "/control/credentials?plane=LIVE",
        Some(json!({"provider": "sadad", "label": "live-test"})),
        &[],
    )
    .await;
    assert_eq!(live_issued.status, 201, "{}", live_issued.text());
    assert_eq!(live_issued.json()["credential"]["executionPlane"], "LIVE");
    let live_list_sandbox = request(
        &app,
        Method::GET,
        "/control/credentials?plane=SANDBOX&provider=sadad",
        None,
        &[],
    )
    .await;
    assert_eq!(
        live_list_sandbox.json()["credentials"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    let live_list_live = request(
        &app,
        Method::GET,
        "/control/credentials?plane=LIVE&provider=sadad",
        None,
        &[],
    )
    .await;
    assert_eq!(
        live_list_live.json()["credentials"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

#[ntex::test]
async fn bootstrap_env_provider_credentials_authenticate_requests() {
    let state = state_with(Config {
        provider_api_key: Some("frk_bootstrap_test".to_owned()),
        provider_api_secret: Some("Pq7Lm4Tz8Rv3Nx6Kd2Ws".to_owned()),
        ..config()
    });
    let app = service(state).await;
    let unauth = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "BOOT-1", "amount": "2.00", "phone": "0910000001"})),
        &[],
    )
    .await;
    assert_eq!(unauth.status, 401);
    let auth = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "BOOT-1", "amount": "2.00", "phone": "0910000001"})),
        &[(
            "authorization",
            "Bearer frk_bootstrap_test.Pq7Lm4Tz8Rv3Nx6Kd2Ws",
        )],
    )
    .await;
    assert_eq!(auth.status, 200, "{}", auth.text());
    let provider_auth = request(
        &app,
        Method::POST,
        "/providers/sadad/v1/verify",
        Some(json!({"reference": "BOOT-2", "amount": "3.00", "phone": "0910000001"})),
        &[
            ("x-api-key", "frk_bootstrap_test"),
            ("x-api-secret", "Pq7Lm4Tz8Rv3Nx6Kd2Ws"),
        ],
    )
    .await;
    assert_eq!(provider_auth.status, 200, "{}", provider_auth.text());
}

#[ntex::test]
async fn idempotency_replays_provider_and_control_requests_and_blocks_conflicts() {
    let state = state();
    let db = state.db.clone();
    let app = service(state.clone()).await;
    let token = login(&app).await;
    let body = json!({"reference": "IDEM-1", "amount": "10.00", "phone": "0910000001"});
    let first = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(body.clone()),
        &[("idempotency-key", "verify-key-1")],
    )
    .await;
    assert_eq!(first.status, 200, "{}", first.text());
    let first_json = first.json();
    let second = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(body.clone()),
        &[("idempotency-key", "verify-key-1")],
    )
    .await;
    assert_eq!(second.status, 200);
    assert_eq!(second.json(), first_json);
    assert_eq!(
        second
            .headers
            .get("idempotent-replayed")
            .map(String::as_str),
        Some("true")
    );
    assert!(!first.headers.contains_key("idempotent-replayed"));
    // Only one transaction was created and no second side effect happened.
    let listed = request(
        &app,
        Method::GET,
        "/control/transactions?reference=IDEM-1",
        None,
        &[],
    )
    .await;
    assert_eq!(listed.json()["total"], 1);
    // Same key + different body is a 409 conflict and creates nothing.
    let conflict = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "IDEM-1B", "amount": "11.00", "phone": "0910000001"})),
        &[("idempotency-key", "verify-key-1")],
    )
    .await;
    assert_eq!(conflict.status, 409);
    assert_eq!(conflict.json()["code"], "IDEMPOTENCY_CONFLICT");
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/transactions?reference=IDEM-1B",
            None,
            &[]
        )
        .await
        .json()["total"],
        0
    );

    // Confirm replay returns the original response and does not add events/deliveries.
    let otp = first.json()["otp"].as_str().expect("otp").to_owned();
    let tx_ref = first.json()["transaction_id"]
        .as_str()
        .expect("transaction id")
        .to_owned();
    let confirm_body = json!({"reference": "IDEM-1", "otp": otp});
    let auth_header = bearer(&token);
    let confirm_first = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(confirm_body.clone()),
        &[
            ("authorization", &auth_header),
            ("idempotency-key", "confirm-key-1"),
        ],
    )
    .await;
    assert_eq!(confirm_first.status, 200, "{}", confirm_first.text());
    assert_eq!(confirm_first.json()["status"], "PAID");
    let detail_before = authed(
        &app,
        Method::GET,
        &format!("/portal-api/transactions/{tx_ref}"),
        None,
        &token,
    )
    .await;
    let events_before = detail_before.json()["events"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0);
    let confirm_second = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(confirm_body.clone()),
        &[
            ("authorization", &auth_header),
            ("idempotency-key", "confirm-key-1"),
        ],
    )
    .await;
    assert_eq!(confirm_second.status, 200);
    assert_eq!(confirm_second.json(), confirm_first.json());
    let detail_after = authed(
        &app,
        Method::GET,
        &format!("/portal-api/transactions/{tx_ref}"),
        None,
        &token,
    )
    .await;
    assert_eq!(
        detail_after.json()["events"].as_array().map(Vec::len),
        Some(events_before)
    );

    // An in-flight key returns 409 IDEMPOTENCY_IN_PROGRESS.
    let inflight_body =
        json!({"reference": "IDEM-INFLIGHT", "amount": "5.00", "phone": "0910000001"});
    let fingerprint = fake_rails_rs::idempotency::request_fingerprint_with_content_type(
        "POST",
        "/verify",
        &BTreeMap::new(),
        Some("application/json"),
        inflight_body.to_string().as_bytes(),
    );
    db.execute(
        "INSERT INTO fake_idempotency_keys
           (id, scope, endpoint, gateway_code, execution_plane, idempotency_key, request_hash,
            state, created_at, updated_at, expires_at)
         VALUES ('inflight-1', 'provider:edfali', 'POST /verify', NULL, 'SANDBOX',
                 'inflight-key', ?, 'IN_PROGRESS', ?, ?, '2999-01-01T00:00:00.000Z')",
        vec![
            fake_rails_rs::db::text(fingerprint),
            fake_rails_rs::db::text(fake_rails_rs::db::now_iso()),
            fake_rails_rs::db::text(fake_rails_rs::db::now_iso()),
        ],
    )
    .expect("insert in-flight claim");
    let inflight = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(inflight_body.clone()),
        &[("idempotency-key", "inflight-key")],
    )
    .await;
    assert_eq!(inflight.status, 409);
    assert_eq!(inflight.json()["code"], "IDEMPOTENCY_IN_PROGRESS");

    // Expired record is ignored/replaced and the new body is accepted even with the same key.
    db.execute(
        "UPDATE fake_idempotency_keys SET expires_at = '2000-01-01T00:00:00.000Z'
         WHERE idempotency_key = 'verify-key-1'",
        vec![],
    )
    .expect("expire");
    let expired_retry = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "IDEM-EXPIRED-1", "amount": "12.00", "phone": "0910000001"})),
        &[("idempotency-key", "verify-key-1")],
    )
    .await;
    assert_eq!(expired_retry.status, 200);
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/transactions?reference=IDEM-EXPIRED-1",
            None,
            &[]
        )
        .await
        .json()["total"],
        1
    );

    // Control-plane mutation idempotency replays the stored 201 response.
    let account_body = json!({
        "railCode": "sadad",
        "gatewayCode": "sadad",
        "identifier": "0917000001",
        "holderName": "Idempotent Account",
        "availableBalanceLyd": "123.0000"
    });
    let create_first = request(
        &app,
        Method::POST,
        "/control/accounts",
        Some(account_body.clone()),
        &[("idempotency-key", "account-key-1")],
    )
    .await;
    assert_eq!(create_first.status, 201);
    let create_second = request(
        &app,
        Method::POST,
        "/control/accounts",
        Some(account_body.clone()),
        &[("idempotency-key", "account-key-1")],
    )
    .await;
    assert_eq!(create_second.status, 201);
    assert_eq!(create_second.json(), create_first.json());
    let search = request(
        &app,
        Method::GET,
        "/control/accounts?search=0917000001",
        None,
        &[],
    )
    .await;
    assert_eq!(search.json()["accounts"].as_array().map(Vec::len), Some(1));
}

#[ntex::test]
async fn lifecycle_guards_unknown_refs_otp_capture_void_and_partial_refunds() {
    let app = service(state()).await;
    // Unknown references never create rows.
    for (method, uri, body) in [
        (
            Method::POST,
            "/rails/edfali/confirm",
            json!({"reference": "UNKNOWN-CONFIRM", "otp": "1234"}),
        ),
        (
            Method::POST,
            "/rails/edfali/refund",
            json!({"reference": "UNKNOWN-REFUND"}),
        ),
        (
            Method::POST,
            "/rails/hawelli/cancel",
            json!({"reference": "UNKNOWN-CANCEL"}),
        ),
    ] {
        let reply = request(&app, method, uri, Some(body), &[]).await;
        assert_eq!(reply.status, 404, "{uri}");
        assert_eq!(reply.json()["code"], "UNKNOWN_REFERENCE");
    }
    let unknown_status = request(
        &app,
        Method::GET,
        "/rails/edfali/status/UNKNOWN-STATUS",
        None,
        &[],
    )
    .await;
    assert_eq!(unknown_status.status, 404);
    let total = request(&app, Method::GET, "/control/transactions", None, &[]).await;
    assert_eq!(total.json()["total"], 0);

    // Missing OTP is rejected without changing state; valid OTP settles once.
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "LIFE-1", "amount": "100.00", "phone": "0910000001"})),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200);
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let missing_otp = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "LIFE-1"})),
        &[],
    )
    .await;
    assert_eq!(missing_otp.status, 400);
    assert_eq!(missing_otp.json()["code"], "OTP_REQUIRED");
    assert_eq!(
        request(&app, Method::GET, "/rails/edfali/status/LIFE-1", None, &[])
            .await
            .json()["status"],
        "PENDING"
    );
    let confirmed = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "LIFE-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirmed.json()["status"], "PAID");
    let double_confirm = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "LIFE-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(double_confirm.status, 409);
    assert_eq!(double_confirm.json()["code"], "INVALID_STATE");
    let cancel_paid = request(
        &app,
        Method::POST,
        "/rails/edfali/cancel",
        Some(json!({"reference": "LIFE-1"})),
        &[],
    )
    .await;
    assert_eq!(cancel_paid.status, 409);
    assert_eq!(cancel_paid.json()["code"], "INVALID_STATE");

    // Partial refunds respect cumulative captured amount and terminal transitions.
    let partial_one = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(json!({"reference": "LIFE-1", "amount": "40.00"})),
        &[],
    )
    .await;
    assert_eq!(partial_one.status, 200, "{}", partial_one.text());
    assert_eq!(partial_one.json()["status"], "PARTIALLY_REFUNDED");
    assert_eq!(partial_one.json()["remaining_amount"], "60.0000");
    assert_eq!(partial_one.json()["partial"], true);
    let partial_two = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(json!({"reference": "LIFE-1", "amount": "30.00"})),
        &[],
    )
    .await;
    assert_eq!(partial_two.json()["remaining_amount"], "30.0000");
    let over_refund = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(json!({"reference": "LIFE-1", "amount": "31.00"})),
        &[],
    )
    .await;
    assert_eq!(over_refund.status, 409);
    assert_eq!(over_refund.json()["code"], "REFUND_EXCEEDS_CAPTURED_AMOUNT");
    let final_refund = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(json!({"reference": "LIFE-1", "amount": "30.00"})),
        &[],
    )
    .await;
    assert_eq!(final_refund.status, 200);
    assert_eq!(final_refund.json()["status"], "REFUNDED");
    assert_eq!(final_refund.json()["remaining_amount"], "0.0000");
    let refund_after_full = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(json!({"reference": "LIFE-1"})),
        &[],
    )
    .await;
    assert_eq!(refund_after_full.status, 409);
    assert_eq!(refund_after_full.json()["code"], "INVALID_STATE");

    // Cancel and refund-after-release guards.
    request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "LIFE-CANCEL", "amount": "5.00", "phone": "0910000001"})),
        &[],
    )
    .await;
    let cancelled = request(
        &app,
        Method::POST,
        "/rails/edfali/cancel",
        Some(json!({"reference": "LIFE-CANCEL"})),
        &[],
    )
    .await;
    assert_eq!(cancelled.json()["status"], "CANCELLED");
    let refund_after_cancel = request(
        &app,
        Method::POST,
        "/rails/edfali/refund",
        Some(json!({"reference": "LIFE-CANCEL"})),
        &[],
    )
    .await;
    assert_eq!(refund_after_cancel.status, 409);
    assert_eq!(refund_after_cancel.json()["code"], "INVALID_STATE");

    // Generic void and capture endpoints.
    request(
        &app,
        Method::POST,
        "/rails/hawelli/request",
        Some(json!({"reference": "LIFE-VOID", "amount": "20.00"})),
        &[],
    )
    .await;
    let voided = request(
        &app,
        Method::POST,
        "/rails/hawelli/void",
        Some(json!({"reference": "LIFE-VOID"})),
        &[],
    )
    .await;
    assert_eq!(voided.json()["status"], "VOIDED");
    assert_eq!(
        request(
            &app,
            Method::POST,
            "/rails/hawelli/cancel",
            Some(json!({"reference": "LIFE-VOID"})),
            &[]
        )
        .await
        .status,
        409
    );
    request(
        &app,
        Method::POST,
        "/rails/hawelli/request",
        Some(json!({"reference": "LIFE-CAPTURE", "amount": "20.00"})),
        &[],
    )
    .await;
    let captured = request(
        &app,
        Method::POST,
        "/rails/hawelli/capture",
        Some(json!({"reference": "LIFE-CAPTURE"})),
        &[],
    )
    .await;
    assert_eq!(captured.json()["status"], "PAID");
    let captured_again = request(
        &app,
        Method::POST,
        "/rails/hawelli/capture",
        Some(json!({"reference": "LIFE-CAPTURE"})),
        &[],
    )
    .await;
    assert_eq!(captured_again.status, 409);
}

#[ntex::test]
async fn capture_of_a_released_hold_fails_atomically_and_keeps_the_transaction_pending() {
    let state = state();
    let db = state.db.clone();
    let app = service(state).await;
    let request_push = request(
        &app,
        Method::POST,
        "/rails/hawelli/request",
        Some(json!({"reference": "REL-HOLD-1", "amount": "20.00"})),
        &[],
    )
    .await;
    assert_eq!(request_push.status, 200);
    let released = db
        .execute(
            "UPDATE fake_account_holds SET state = 'RELEASED'
             WHERE transaction_id = (SELECT id FROM fake_transactions WHERE our_reference = 'REL-HOLD-1')",
            vec![],
        )
        .expect("release hold row");
    assert_eq!(released, 1);
    let confirm = request(
        &app,
        Method::POST,
        "/rails/hawelli/confirm",
        Some(json!({"reference": "REL-HOLD-1"})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 409);
    assert_eq!(confirm.json()["code"], "CAPTURE_HOLD_NOT_ACTIVE");
    let listed = request(
        &app,
        Method::GET,
        "/control/transactions?reference=REL-HOLD-1",
        None,
        &[],
    )
    .await;
    assert_eq!(listed.json()["rows"][0]["status"], "AWAITING_ACTION");
}

#[ntex::test]
async fn hosted_action_tokens_are_single_use_and_respect_the_state_machine() {
    let app = service(state()).await;
    let create = request(
        &app,
        Method::POST,
        "/rails/tlync/payment/create",
        Some(json!({"reference": "HOSTED-REUSE-1", "amount": "10.00", "return_url": "https://m.test/return"})),
        &[],
    )
    .await;
    let id = create.json()["transaction_id"]
        .as_str()
        .expect("transaction id")
        .to_owned();
    let session = request(
        &app,
        Method::GET,
        &format!("/portal-api/hosted/session/{id}"),
        None,
        &[],
    )
    .await;
    assert_eq!(session.status, 200);
    let action_token = session.json()["action_token"]
        .as_str()
        .expect("action token")
        .to_owned();
    let path = format!("/portal-api/hosted/session/{id}/action");
    let approved = request(
        &app,
        Method::POST,
        &path,
        Some(json!({"action": "APPROVE"})),
        &[("x-hosted-action-token", &action_token)],
    )
    .await;
    assert_eq!(approved.status, 200);
    assert_eq!(approved.json()["transaction"]["status"], "PAID");
    let reused = request(
        &app,
        Method::POST,
        &path,
        Some(json!({"action": "CANCEL"})),
        &[("x-hosted-action-token", &action_token)],
    )
    .await;
    assert_eq!(reused.status, 401);
    assert_eq!(reused.json()["code"], "HOSTED_ACTION_TOKEN_REQUIRED");
    // A fresh session token still cannot cancel an already paid transaction.
    let session2 = request(
        &app,
        Method::GET,
        &format!("/portal-api/hosted/session/{id}"),
        None,
        &[],
    )
    .await;
    let token2 = session2.json()["action_token"]
        .as_str()
        .expect("token2")
        .to_owned();
    let cancel_paid = request(
        &app,
        Method::POST,
        &path,
        Some(json!({"action": "CANCEL"})),
        &[("x-hosted-action-token", &token2)],
    )
    .await;
    assert_eq!(cancel_paid.status, 409);
    assert_eq!(cancel_paid.json()["code"], "INVALID_STATE");
}

#[ntex::test]
async fn execution_plane_namespace_isolates_accounts_scenarios_transactions_and_resets() {
    let app = service(state()).await;
    // Custom accounts in both planes.
    let sandbox_account = request(
        &app,
        Method::POST,
        "/control/accounts",
        Some(json!({
            "railCode": "sadad",
            "gatewayCode": "sadad",
            "identifier": "0919000001",
            "holderName": "Sandbox Custom",
            "availableBalanceLyd": "111.0000"
        })),
        &[],
    )
    .await;
    assert_eq!(sandbox_account.status, 201);
    assert_eq!(
        sandbox_account.json()["account"]["execution_plane"],
        "SANDBOX"
    );
    let live_account = request(
        &app,
        Method::POST,
        "/control/accounts?plane=LIVE",
        Some(json!({
            "railCode": "sadad",
            "gatewayCode": "sadad",
            "identifier": "0919000002",
            "holderName": "Live Custom",
            "availableBalanceLyd": "222.0000"
        })),
        &[],
    )
    .await;
    assert_eq!(live_account.status, 201, "{}", live_account.text());
    assert_eq!(live_account.json()["account"]["execution_plane"], "LIVE");
    let live_id = live_account.json()["account"]["id"]
        .as_str()
        .expect("live id")
        .to_owned();
    // Plane-scoped reads and an explicit invalid plane.
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/accounts?search=0919000002",
            None,
            &[]
        )
        .await
        .json()["accounts"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/accounts?plane=LIVE&search=0919000002",
            None,
            &[]
        )
        .await
        .json()["accounts"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    let bad_plane = request(&app, Method::GET, "/control/accounts?plane=MARS", None, &[]).await;
    assert_eq!(bad_plane.status, 400);
    assert_eq!(bad_plane.json()["code"], "INVALID_EXECUTION_PLANE");

    // Scenario updates are per-plane and SANDBOX reset never touches LIVE.
    let scenario_body = json!({"overallFailureChancePercent": 77});
    let put_live = request(
        &app,
        Method::PUT,
        "/control/scenarios/edfali?plane=LIVE",
        Some(scenario_body.clone()),
        &[],
    )
    .await;
    assert_eq!(put_live.status, 200);
    assert_eq!(
        put_live.json()["scenario"]["overallFailureChancePercent"],
        77.0
    );
    assert_eq!(
        request(&app, Method::GET, "/control/scenarios/edfali", None, &[])
            .await
            .json()["scenario"]["overallFailureChancePercent"],
        0.0
    );
    let sandbox_reset_scenarios =
        request(&app, Method::POST, "/control/scenarios/reset", None, &[]).await;
    assert_eq!(sandbox_reset_scenarios.status, 200);
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/scenarios/edfali?plane=LIVE",
            None,
            &[]
        )
        .await
        .json()["scenario"]["overallFailureChancePercent"],
        77.0
    );

    // Provider transaction namespaces.
    request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "PLANE-TX-SBX", "amount": "3.00", "phone": "0910000001"})),
        &[],
    )
    .await;
    request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "PLANE-TX-LIVE", "amount": "3.00", "phone": "0910000001"})),
        &[("x-pg-environment", "LIVE")],
    )
    .await;
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/transactions?reference=PLANE-TX-LIVE",
            None,
            &[]
        )
        .await
        .json()["total"],
        0
    );
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/transactions?reference=PLANE-TX-LIVE&plane=LIVE",
            None,
            &[]
        )
        .await
        .json()["total"],
        1
    );
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/transactions?reference=PLANE-TX-SBX",
            None,
            &[]
        )
        .await
        .json()["total"],
        1
    );

    // SANDBOX account reset removes SANDBOX accounts only; LIVE rows survive.
    let reset = request(
        &app,
        Method::POST,
        "/control/accounts/reset",
        Some(json!({})),
        &[],
    )
    .await;
    assert_eq!(reset.status, 200, "{}", reset.text());
    assert_eq!(reset.json()["plane"], "SANDBOX");
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/accounts?search=0919000001",
            None,
            &[]
        )
        .await
        .json()["accounts"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/accounts?plane=LIVE&search=0919000002",
            None,
            &[]
        )
        .await
        .json()["accounts"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    let live_get = request(
        &app,
        Method::GET,
        &format!("/control/accounts/{live_id}?plane=LIVE"),
        None,
        &[],
    )
    .await;
    assert_eq!(live_get.status, 200);
    assert_eq!(
        request(
            &app,
            Method::GET,
            &format!("/control/accounts/{live_id}"),
            None,
            &[]
        )
        .await
        .status,
        404
    );
    // Explicit body plane resets the LIVE namespace without touching SANDBOX presets.
    let live_reset = request(
        &app,
        Method::POST,
        "/control/accounts/reset?plane=LIVE",
        Some(json!({"plane": "LIVE"})),
        &[],
    )
    .await;
    assert_eq!(live_reset.status, 200);
    assert_eq!(live_reset.json()["plane"], "LIVE");
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/control/accounts?plane=LIVE&search=0919000002",
            None,
            &[]
        )
        .await
        .json()["accounts"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    assert_eq!(
        request(&app, Method::GET, "/control/accounts", None, &[])
            .await
            .json()["accounts"]
            .as_array()
            .map(Vec::len),
        Some(100)
    );
}

#[ntex::test]
async fn step_event_bodies_are_redacted_and_statements_escape_formula_references() {
    let app = service(state()).await;
    let token = login(&app).await;
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({
            "reference": "=CMD|ref",
            "amount": "10.00",
            "mobile_number": "0910000001",
            "otp": "999999",
            "pan": "6280000100000017",
            "pin": "1234",
            "card_number": "5123450000000008",
            "access_token": "tok-very-secret"
        })),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200);
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let tx_ref = verify.json()["our_reference"]
        .as_str()
        .expect("our_reference")
        .to_owned();
    let detail = authed(
        &app,
        Method::GET,
        &format!("/portal-api/transactions/{}", tx_ref.replace('|', "%7C")),
        None,
        &token,
    )
    .await;
    assert_eq!(detail.status, 200, "{}", detail.text());
    let events = detail.json()["events"].clone();
    let raw_events = events.to_string();
    assert!(raw_events.contains("[REDACTED]"), "{raw_events}");
    for secret in [
        "6280000100000017",
        "5123450000000008",
        "tok-very-secret",
        "\\\"pin\\\":\\\"1234\\\"",
        &format!("\\\"otp\\\":\\\"{otp}\\\""),
        &format!("\\\"expected_otp\\\":\\\"{otp}\\\""),
    ] {
        assert!(
            !raw_events.contains(secret),
            "event leaked {secret}: {raw_events}"
        );
    }
    // Settle the attempt so it appears in the formatted statement.
    let confirm = request(
        &app,
        Method::POST,
        "/rails/edfali/confirm",
        Some(json!({"reference": "=CMD|ref", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200);
    assert_eq!(confirm.json()["status"], "PAID");
    // Formatted statement escapes the formula-like reference with a leading apostrophe quote.
    let statement = authed(
        &app,
        Method::POST,
        "/portal-api/statements/generate",
        Some(json!({
            "gatewayCode": "edfali",
            "format": "json",
            "from": "2020-01-01T00:00:00.000Z",
            "to": "2030-01-01T00:00:00.000Z"
        })),
        &token,
    )
    .await;
    assert_eq!(statement.status, 200);
    let _ = statement;
    let csv = authed(
        &app,
        Method::POST,
        "/portal-api/statements/generate",
        Some(json!({
            "gatewayCode": "edfali",
            "format": "csv",
            "from": "2020-01-01T00:00:00.000Z",
            "to": "2030-01-01T00:00:00.000Z"
        })),
        &token,
    )
    .await;
    assert_eq!(csv.status, 200);
    assert!(
        csv.text().contains("'=CMD|ref") || csv.text().contains("\\\"'=CMD|ref\\\""),
        "{}",
        csv.text()
    );
}

#[ntex::test]
async fn provider_docs_openapi_asyncapi_and_nested_credentials_endpoints() {
    let app = service(state()).await;
    let openapi = request(
        &app,
        Method::GET,
        "/portal-api/providers/edfali/openapi.json",
        None,
        &[],
    )
    .await;
    // Portal provider docs require a tester session, like the rest of the portal API.
    assert_eq!(openapi.status, 401);
    let token = login(&app).await;
    let openapi = authed(
        &app,
        Method::GET,
        "/portal-api/providers/edfali/openapi.json",
        None,
        &token,
    )
    .await;
    assert_eq!(openapi.status, 200, "{}", openapi.text());
    assert_eq!(openapi.json()["openapi"], "3.1.0");
    assert!(openapi.json()["paths"]
        .get("/providers/edfali/v1/verify")
        .is_some());
    assert!(openapi.json()["paths"]
        .get("/providers/edfali/v1/confirm")
        .and_then(|path| path.get("post"))
        .is_some());
    let asyncapi = authed(
        &app,
        Method::GET,
        "/portal-api/providers/edfali/asyncapi.json",
        None,
        &token,
    )
    .await;
    assert_eq!(asyncapi.status, 200);
    assert_eq!(asyncapi.json()["asyncapi"], "3.0.0");
    assert!(asyncapi.json()["channels"].get("payment.paid").is_some());
    let docs = authed(
        &app,
        Method::GET,
        "/portal-api/providers/edfali/docs",
        None,
        &token,
    )
    .await;
    assert_eq!(docs.status, 200);
    assert!(docs.text().contains("/providers/edfali/v1/verify"));
    // Control-plane nested credential route and DELETE alias.
    let issued = request(
        &app,
        Method::POST,
        "/control/v1/providers/edfali/credentials",
        Some(json!({"label": "nested"})),
        &[],
    )
    .await;
    assert_eq!(issued.status, 201, "{}", issued.text());
    let credential_id = issued.json()["credential"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let listed = request(
        &app,
        Method::GET,
        "/control/providers/edfali/credentials",
        None,
        &[],
    )
    .await;
    assert_eq!(listed.status, 200);
    assert_eq!(
        listed.json()["credentials"].as_array().map(Vec::len),
        Some(1)
    );
    let deleted = request(
        &app,
        Method::DELETE,
        &format!("/control/credentials/{credential_id}"),
        None,
        &[],
    )
    .await;
    assert_eq!(deleted.status, 200);
    assert_eq!(deleted.json()["credential"]["status"], "REVOKED");
}

#[ntex::test]
async fn control_transaction_actions_support_void_capture_and_partial_refund() {
    let app = service(state()).await;
    let verify = request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "CTL-ACT-1", "amount": "10.00", "phone": "0910000001"})),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200);
    let listed = request(
        &app,
        Method::GET,
        "/control/transactions?reference=CTL-ACT-1",
        None,
        &[],
    )
    .await;
    let id = listed.json()["rows"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let voided = request(
        &app,
        Method::POST,
        &format!("/control/transactions/{id}/action"),
        Some(json!({"action": "VOID"})),
        &[],
    )
    .await;
    assert_eq!(voided.status, 200, "{}", voided.text());
    assert_eq!(voided.json()["transaction"]["status"], "VOIDED");
    let refund_void = request(
        &app,
        Method::POST,
        &format!("/control/transactions/{id}/action"),
        Some(json!({"action": "REFUND"})),
        &[],
    )
    .await;
    assert_eq!(refund_void.status, 409);

    request(
        &app,
        Method::POST,
        "/rails/edfali/verify",
        Some(json!({"reference": "CTL-ACT-2", "amount": "10.00", "phone": "0910000001"})),
        &[],
    )
    .await;
    let listed = request(
        &app,
        Method::GET,
        "/control/transactions?reference=CTL-ACT-2",
        None,
        &[],
    )
    .await;
    let id = listed.json()["rows"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let captured = request(
        &app,
        Method::POST,
        &format!("/control/transactions/{id}/action"),
        Some(json!({"action": "CAPTURE"})),
        &[],
    )
    .await;
    assert_eq!(captured.status, 200, "{}", captured.text());
    assert_eq!(captured.json()["transaction"]["status"], "PAID");
    let partial = request(
        &app,
        Method::POST,
        &format!("/control/transactions/{id}/action"),
        Some(json!({"action": "REFUND", "amount": "4.00"})),
        &[],
    )
    .await;
    assert_eq!(partial.status, 200, "{}", partial.text());
    assert_eq!(
        partial.json()["transaction"]["status"],
        "PARTIALLY_REFUNDED"
    );
    assert_eq!(
        partial.json()["transaction"]["settled_amount_lyd"],
        "6.0000"
    );
    let over = request(
        &app,
        Method::POST,
        &format!("/control/transactions/{id}/action"),
        Some(json!({"action": "REFUND", "amount": "7.00"})),
        &[],
    )
    .await;
    assert_eq!(over.status, 409);
    let final_refund = request(
        &app,
        Method::POST,
        &format!("/control/transactions/{id}/action"),
        Some(json!({"action": "REFUND", "amount": "6.00"})),
        &[],
    )
    .await;
    assert_eq!(final_refund.status, 200, "{}", final_refund.text());
    assert_eq!(final_refund.json()["transaction"]["status"], "REFUNDED");
}
