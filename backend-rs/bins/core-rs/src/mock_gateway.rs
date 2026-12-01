//! In-process mock gateway: deterministic scenarios, request/response fixtures and a
//! loopback-free adapter usable by the flow engine.
//!
//! Port of `core-back/engine/mockGateway/MockGatewayServer.ts` (394 lines) plus the two consumers
//! that make it useful:
//!
//! | Piece | TypeScript source |
//! | :--- | :--- |
//! | [`MOCK_SCENARIOS`], [`MockGateway::run_scenario`] | `MockGatewayServer.ts:13-52`, `:267-296` |
//! | [`MockGateway`] adapter methods | `MockGatewayServer.ts:64-265` |
//! | [`MockGateway::dispatch`], [`MockHttpRequest`] | `MockGatewayServer.ts:298-338` (`handle`, `start`) |
//! | [`MockGateway::run_suite`] | `admin.ts:15632-15685` (`runSandboxScenario`, `runSandboxScenarioSuite`) |
//! | [`MockEgress`] | new: the flow engine's outbound port pointed at the mock |
//!
//! ## Design notes
//!
//! - **A real loopback server exists when requested.** [`MockGatewayServer::start`] binds
//!   `127.0.0.1:0` through `ntex` and serves the six TypeScript endpoints, so the gateway suite and
//!   an external harness can exercise the mock over HTTP. The flow engine itself reaches the
//!   gateway through [`EgressPort`], so [`MockEgress`] dispatches the call **by flow phase** and
//!   returns the same body the HTTP server would serve. No request leaves the process unless a
//!   caller explicitly starts [`MockGatewayServer`]; a dry run stays repeatable on an air-gapped
//!   host.
//! - **Deterministic outcomes.** The reference is `MOCK-` + the first 16 SHA-256 hex characters
//!   (upper case) of `"{attemptId}:{env}:{totalChargedAmount}"`, the amount is rendered with four
//!   decimals, and every scenario's outcome is a pure function of its name and the attempt. The only
//!   state is the wrong-OTP counter and the webhook dedupe set, exactly as in TypeScript.
//! - **Latency/error injection.** [`MockGatewayOptions::latency_ms`] delays every adapter call,
//!   [`MockGatewayOptions::timeout_simulation_ms`] reproduces the `CONFIRM_TIMEOUT` delay and
//!   [`MockGatewayOptions::error_status`] turns any adapter call into that HTTP error (used by the
//!   transport tests); the `CONFIRM_5XX` scenario always raises a money-uncertain 500.
//! - **Request signatures.** When [`MockGatewayOptions::webhook_secret`] is set, [`MockGateway::dispatch`]
//!   requires `x-mock-signature` = HMAC-SHA256(`"{METHOD}\n{path}\n{body}"`, secret) and answers
//!   `401`. [`sign_mock_request`] builds the header for the suite and for tests.
//! - **Secrets are never logged.** [`MockEgress`] records the exchange through
//!   `pg_crypto::redact_payload`, so a PAN, an `authorization` header, a token or an OTP in a body
//!   is `[REDACTED]` before it reaches a log line, an audit row or an API response.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use pg_crypto::redact_payload;
use pg_flow_engine::{
    EgressBody, EgressError, EgressPort, EgressRequest, EgressResponse, FlowPhase,
};
use rust_decimal::prelude::RoundingStrategy;
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::{json, Map, Value};
use tokio::sync::Mutex;

/// The fifteen sandbox scenarios (design v5 §14 gate 2), in the TypeScript order.
pub const MOCK_SCENARIOS: [&str; 15] = [
    "HAPPY_PATH",
    "WRONG_OTP_RETRY_SUCCESS",
    "EXPIRED_OTP",
    "INSUFFICIENT_FUNDS",
    "CUSTOMER_LIMIT_HIT",
    "CANCEL",
    "CONFIRM_5XX",
    "CONFIRM_TIMEOUT",
    "MALFORMED_RESPONSE",
    "DUPLICATE_WEBHOOK",
    "OUT_OF_ORDER_WEBHOOK",
    "LATE_WEBHOOK_AFTER_EXPIRY",
    "AMOUNT_MISMATCH",
    "THREE_DECIMAL_ROUNDING",
    "CROSS_ENVIRONMENT_WEBHOOK",
];

/// The amount of every sandbox attempt (`CANONICAL_AMOUNT` of `admin.ts`).
pub const CANONICAL_SANDBOX_AMOUNT: &str = "100.0000";

/// The reference prefix of the mock (`MOCK-`).
pub const MOCK_REFERENCE_PREFIX: &str = "MOCK-";

/// The signature header the deterministic request check reads.
pub const MOCK_SIGNATURE_HEADER: &str = "x-mock-signature";

/// The default delay of the `CONFIRM_TIMEOUT` scenario (the TS default of 5 ms).
pub const DEFAULT_TIMEOUT_SIMULATION_MS: u64 = 5;

/// The mock endpoint suffixes the deterministic request fixture documents.
pub const MOCK_ENDPOINTS: [&str; 6] = [
    "/pre-initiate",
    "/initiate",
    "/confirm",
    "/inquire",
    "/refund",
    "/webhook",
];

/// True when `value` names one of the fifteen scenarios.
#[must_use]
pub fn is_mock_scenario(value: &str) -> bool {
    MOCK_SCENARIOS.contains(&value)
}

/// `scenarioFor`: `context.scenario ?? context.mock_scenario`, defaulting to `HAPPY_PATH`.
#[must_use]
pub fn scenario_for_context(context: &Map<String, Value>) -> &'static str {
    for key in ["scenario", "mock_scenario"] {
        if let Some(value) = context.get(key).and_then(Value::as_str) {
            if let Some(scenario) = MOCK_SCENARIOS.iter().find(|entry| **entry == value) {
                return scenario;
            }
        }
    }
    "HAPPY_PATH"
}

/// `scenarioFromRequest`: `body.scenario` when it names a scenario, else `HAPPY_PATH`.
#[must_use]
pub fn scenario_from_request(request: &Map<String, Value>) -> &'static str {
    request
        .get("scenario")
        .and_then(Value::as_str)
        .and_then(|value| {
            MOCK_SCENARIOS
                .iter()
                .find(|entry| **entry == value)
                .copied()
        })
        .unwrap_or("HAPPY_PATH")
}

/// The adapter attempt (`AdapterAttempt` of `NativeAdapterRegistry.ts`).
#[derive(Clone, Debug)]
pub struct MockAttempt {
    pub id: String,
    pub reference: String,
    pub gateway_reference: Option<String>,
    pub status: MockStatus,
    pub env: String,
    pub currency: String,
    pub requested_amount: Decimal,
    pub total_charged_amount: Decimal,
    pub max_otp_attempts: u32,
    pub expires_at: Option<DateTime<Utc>>,
    pub context: Map<String, Value>,
}

impl MockAttempt {
    /// `sandboxAttempt(scenario)` of `admin.ts`: the canonical 100.0000 LYD sandbox attempt.
    #[must_use]
    pub fn sandbox(scenario: &str) -> Self {
        Self {
            id: format!("sandbox-{scenario}"),
            reference: format!("PA-SANDBOX-{scenario}"),
            gateway_reference: None,
            status: MockStatus::Created,
            env: "SANDBOX".to_owned(),
            currency: "LYD".to_owned(),
            requested_amount: decimal_of(CANONICAL_SANDBOX_AMOUNT),
            total_charged_amount: decimal_of(CANONICAL_SANDBOX_AMOUNT),
            max_otp_attempts: 3,
            expires_at: None,
            context: Map::from_iter([("scenario".to_owned(), Value::String(scenario.to_owned()))]),
        }
    }

    /// `attemptFromBody`: the attempt an HTTP fixture describes.
    #[must_use]
    pub fn from_body(body: &Map<String, Value>) -> Self {
        let amount = body
            .get("totalChargedAmount")
            .or_else(|| body.get("amount"))
            .map(text_value)
            .unwrap_or_else(|| "0".to_owned());
        let requested = body
            .get("requestedAmount")
            .or_else(|| body.get("amount"))
            .map(text_value)
            .unwrap_or_else(|| amount.clone());
        Self {
            id: body
                .get("attemptId")
                .or_else(|| body.get("id"))
                .map(text_value)
                .unwrap_or_else(|| "mock-attempt".to_owned()),
            reference: body
                .get("reference")
                .map(text_value)
                .unwrap_or_else(|| "mock-reference".to_owned()),
            gateway_reference: body
                .get("gatewayReference")
                .filter(|value| !value.is_null())
                .map(text_value),
            status: MockStatus::Created,
            env: body
                .get("env")
                .map(text_value)
                .unwrap_or_else(|| "SANDBOX".to_owned()),
            currency: body
                .get("currency")
                .map(text_value)
                .unwrap_or_else(|| "LYD".to_owned()),
            requested_amount: decimal_of(&requested),
            total_charged_amount: decimal_of(&amount),
            max_otp_attempts: body
                .get("maxOtpAttempts")
                .and_then(Value::as_u64)
                .and_then(|value| u32::try_from(value).ok())
                .filter(|value| *value > 0)
                .unwrap_or(3),
            expires_at: None,
            context: Map::from_iter([(
                "scenario".to_owned(),
                Value::String(scenario_from_request(body).to_owned()),
            )]),
        }
    }

    /// The scenario the attempt carries.
    #[must_use]
    pub fn scenario(&self) -> &'static str {
        scenario_for_context(&self.context)
    }
}

/// The attempt status vocabulary of the adapter registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MockStatus {
    Created,
    Initiating,
    AwaitingCustomer,
    Authorizing,
    Verifying,
    Unknown,
    Succeeded,
    Failed,
    Expired,
    Cancelled,
    PartiallyRefunded,
    Refunded,
    Disputed,
}

impl MockStatus {
    /// The Prisma enum name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "CREATED",
            Self::Initiating => "INITIATING",
            Self::AwaitingCustomer => "AWAITING_CUSTOMER",
            Self::Authorizing => "AUTHORIZING",
            Self::Verifying => "VERIFYING",
            Self::Unknown => "UNKNOWN",
            Self::Succeeded => "SUCCEEDED",
            Self::Failed => "FAILED",
            Self::Expired => "EXPIRED",
            Self::Cancelled => "CANCELLED",
            Self::PartiallyRefunded => "PARTIALLY_REFUNDED",
            Self::Refunded => "REFUNDED",
            Self::Disputed => "DISPUTED",
        }
    }

    /// The HTTP status `MockGatewayServer.handle` answers for the status.
    #[must_use]
    pub fn http_status(self) -> u16 {
        match self {
            Self::Succeeded => 200,
            Self::Failed => 422,
            _ => 202,
        }
    }
}

/// The client action a phase asks the payer for (`AdapterClientAction`).
#[derive(Clone, Debug, Serialize)]
pub struct MockClientAction {
    #[serde(rename = "type")]
    pub action_type: String,
    pub payload: Value,
}

/// The adapter result (`AdapterEngineResult`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MockResult {
    pub attempt_id: String,
    pub status: MockStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway_reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_action: Option<MockClientAction>,
    pub outputs: Value,
}

impl MockResult {
    fn new(attempt: &MockAttempt, status: MockStatus) -> Self {
        Self {
            attempt_id: attempt.id.clone(),
            status,
            gateway_reference: attempt.gateway_reference.clone(),
            canonical_error: None,
            client_action: None,
            outputs: Value::Object(Map::new()),
        }
    }

    fn with_error(mut self, error: &str) -> Self {
        self.canonical_error = Some(error.to_owned());
        self
    }

    fn with_outputs(mut self, outputs: Value) -> Self {
        self.outputs = outputs;
        self
    }
}

/// The transport failure (`ApiConsumerError`): `money_uncertain` decides whether an attempt may be
/// retried, so it is part of the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockGatewayError {
    pub message: String,
    pub status: Option<u16>,
    pub retryable: bool,
    pub money_uncertain: bool,
}

impl MockGatewayError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            status: None,
            retryable: false,
            money_uncertain: false,
        }
    }

    fn uncertain(message: impl Into<String>, status: Option<u16>) -> Self {
        Self {
            message: message.into(),
            status,
            retryable: true,
            money_uncertain: true,
        }
    }
}

/// The injection controls of the mock (`MockGatewayOptions` plus the latency/error knobs).
#[derive(Clone, Debug)]
pub struct MockGatewayOptions {
    /// Delay of the `CONFIRM_TIMEOUT` scenario, in milliseconds (`timeoutSimulationMs`).
    pub timeout_simulation_ms: u64,
    /// When set, `dispatch` requires a matching [`MOCK_SIGNATURE_HEADER`].
    pub webhook_secret: Option<String>,
    /// Adds this delay to every adapter call (latency injection, default 0).
    pub latency_ms: u64,
    /// Turns every adapter call into this HTTP error (error injection, default none).
    pub error_status: Option<u16>,
}

impl Default for MockGatewayOptions {
    fn default() -> Self {
        Self {
            timeout_simulation_ms: DEFAULT_TIMEOUT_SIMULATION_MS,
            webhook_secret: None,
            latency_ms: 0,
            error_status: None,
        }
    }
}

/// One deterministic scenario outcome (`MockScenarioResult`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MockScenarioResult {
    pub scenario: String,
    pub outcome: String,
    pub reference: String,
    pub amount: String,
    pub currency: String,
    pub environment: String,
}

/// One suite outcome (`ScenarioContractResult` of `GoLiveGateValidator.ts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScenarioOutcome {
    pub scenario: String,
    pub passed: bool,
    pub details: String,
}

/// A deterministic request the mock knows how to answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectedRequest {
    pub method: &'static str,
    pub path: &'static str,
    pub required_fields: &'static [&'static str],
}

/// The six endpoints of the mock, with the body fields each one reads.
#[must_use]
pub fn expected_requests() -> &'static [ExpectedRequest] {
    &[
        ExpectedRequest {
            method: "POST",
            path: "/pre-initiate",
            required_fields: &["attemptId"],
        },
        ExpectedRequest {
            method: "POST",
            path: "/initiate",
            required_fields: &["attemptId", "amount", "currency", "env"],
        },
        ExpectedRequest {
            method: "POST",
            path: "/confirm",
            required_fields: &["attemptId", "otp"],
        },
        ExpectedRequest {
            method: "POST",
            path: "/inquire",
            required_fields: &["attemptId", "gatewayReference"],
        },
        ExpectedRequest {
            method: "POST",
            path: "/refund",
            required_fields: &["attemptId", "amount", "adjustmentId"],
        },
        ExpectedRequest {
            method: "POST",
            path: "/webhook",
            required_fields: &["attemptId", "dedupeKey", "reference", "amount", "currency"],
        },
    ]
}

/// A request handed to [`MockGateway::dispatch`] (the HTTP fixture of `handle`).
#[derive(Clone, Debug, Default)]
pub struct MockHttpRequest {
    pub method: String,
    pub path: String,
    pub headers: BTreeMap<String, String>,
    pub body: Value,
}

impl MockHttpRequest {
    /// A `POST` fixture with a JSON body.
    #[must_use]
    pub fn post(path: &str, body: Value) -> Self {
        Self {
            method: "POST".to_owned(),
            path: path.to_owned(),
            headers: BTreeMap::new(),
            body,
        }
    }

    /// Adds a header.
    #[must_use]
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers
            .insert(name.to_ascii_lowercase(), value.to_owned());
        self
    }
}

/// The response of [`MockGateway::dispatch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockHttpResponse {
    pub status: u16,
    pub body: Value,
}

/// A real in-process HTTP server for the mock gateway (P8-T06).
///
/// The TypeScript `MockGatewayServer.start()` binds `127.0.0.1:0` with `Bun.serve` and serves
/// `/pre-initiate`, `/initiate`, `/confirm`, `/inquire`, `/refund` and `/webhook`; the fifteen
/// scenarios are selected by the request body (`scenario`, `context.scenario`, or the merchant
/// reference/phone). This server does the same through `ntex`, so the flow engine, the gateway
/// suite and an external harness can exercise the mock over real HTTP instead of an in-memory
/// shortcut.
///
/// The bind is always loopback (`127.0.0.1`) and ephemeral (`:0`); the actual port is exposed by
/// [`MockGatewayServer::port`]. Dropping the value sends the graceful-shutdown signal.
pub struct MockGatewayServer {
    base_url: String,
    port: u16,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    join: Option<tokio::task::JoinHandle<()>>,
}

impl std::fmt::Debug for MockGatewayServer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MockGatewayServer")
            .field("base_url", &self.base_url)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl MockGatewayServer {
    /// Starts the loopback server on an ephemeral port.
    ///
    /// `ntex`'s `HttpServer::run` requires the ntex system, so call this from an ntex runtime
    /// (`#[ntex::test]` or an `ntex::rt::System`). A bare `#[tokio::test]` panics with
    /// "System is not running".
    ///
    /// # Errors
    /// Returns the bind/`ntex` listener error. No task is spawned on failure.
    pub async fn start(options: MockGatewayOptions) -> Result<Self, std::io::Error> {
        if ntex::rt::System::try_current().is_none() {
            return Err(std::io::Error::other(
                "MockGatewayServer requires the ntex system; use #[ntex::test] or ntex::rt::System",
            ));
        }
        // `MockGatewayOptions` is owned by the server task from here on; the caller can no
        // longer mutate it. That matches `Bun.serve` (the options are captured at start).
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let gateway = Arc::new(Mutex::new(MockGateway::new(options)));
        let factory = Arc::clone(&gateway);
        let server = ntex::web::HttpServer::new(async move |_| {
            let gateway = Arc::clone(&factory);
            ntex::web::App::new().default_service(ntex::web::to(
                move |request: ntex::web::HttpRequest, payload: ntex::web::types::Payload| {
                    let gateway = Arc::clone(&gateway);
                    async move { mock_http_response(gateway, request, payload).await }
                },
            ))
        })
        .workers(1)
        .listen(listener, ntex::SharedCfg::new("pg-core-mock-gateway"))?
        .run();
        let (shutdown, receiver) = tokio::sync::oneshot::channel();
        let join = tokio::spawn(async move {
            let mut server = server;
            tokio::select! {
                _ = &mut server => {}
                _ = receiver => {
                    server.stop(true).await;
                }
            }
        });
        Ok(Self {
            base_url: format!("http://{address}"),
            port: address.port(),
            shutdown: Some(shutdown),
            join: Some(join),
        })
    }

    /// The `http://127.0.0.1:<port>` base URL.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The actual ephemeral port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Graceful shutdown: stops accepting, drains the in-flight request, then joins the task.
    pub async fn stop(mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(join) = self.join.take() {
            let _ = join.await;
        }
    }
}

impl Drop for MockGatewayServer {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            // The task owns the receiver; dropping the sender without a send would also stop it,
            // but an explicit send lets the server drain instead of aborting on runtime shutdown.
            let _ = shutdown.send(());
        }
    }
}

async fn mock_http_response(
    gateway: Arc<Mutex<MockGateway>>,
    request: ntex::web::HttpRequest,
    payload: ntex::web::types::Payload,
) -> ntex::web::HttpResponse {
    let method = request.method().as_str().to_owned();
    let path = request.path().to_owned();
    let mut headers = BTreeMap::new();
    for (name, value) in request.headers() {
        if let Ok(value) = value.to_str() {
            headers.insert(name.as_str().to_ascii_lowercase(), value.to_owned());
        }
    }
    let body = if method == "GET" {
        Value::Object(Map::new())
    } else {
        match crate::http::read_payload(payload, 256 * 1024).await {
            Ok(bytes) if bytes.is_empty() => Value::Object(Map::new()),
            Ok(bytes) => match serde_json::from_slice::<Value>(bytes.as_ref()) {
                Ok(value) => value,
                Err(_) => {
                    return json_http_response(400, json!({ "error": "invalid_json" }));
                }
            },
            Err(error) => {
                return json_http_response(
                    error.status,
                    json!({ "error": error.code, "message": error.message }),
                );
            }
        }
    };
    let response = {
        let mut gateway = gateway.lock().await;
        gateway
            .dispatch(MockHttpRequest {
                method,
                path,
                headers,
                body,
            })
            .await
    };
    json_http_response(response.status, response.body)
}

fn json_http_response(status: u16, body: Value) -> ntex::web::HttpResponse {
    let status = ntex::http::StatusCode::from_u16(status)
        .unwrap_or(ntex::http::StatusCode::INTERNAL_SERVER_ERROR);
    let bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"null".to_vec());
    ntex::web::HttpResponse::builder(status)
        .content_type("application/json; charset=utf-8")
        .body(ntex::util::Bytes::from(bytes))
}

/// HMAC-SHA256 of `"{METHOD}\n{path}\n{body}"`, lower-case hex.
#[must_use]
pub fn sign_mock_request(secret: &str, method: &str, path: &str, body: &Value) -> String {
    let payload = format!(
        "{}\n{}\n{}",
        method.trim().to_ascii_uppercase(),
        path,
        body_text(body)
    );
    pg_egress::sign_payload(secret, &payload, pg_egress::SignatureAlgorithm::HmacSha256)
}

/// The compact JSON text `dispatch` signs and verifies.
#[must_use]
fn body_text(body: &Value) -> String {
    serde_json::to_string(body).unwrap_or_else(|_| "null".to_owned())
}

/// The in-process gateway. One instance owns the wrong-OTP counters and the webhook dedupe set,
/// exactly like the TypeScript class.
#[derive(Debug)]
pub struct MockGateway {
    options: MockGatewayOptions,
    wrong_otp_attempts: HashMap<String, u32>,
    seen_webhook_keys: HashSet<String>,
    calls: u64,
}

impl Default for MockGateway {
    fn default() -> Self {
        Self::new(MockGatewayOptions::default())
    }
}

impl MockGateway {
    #[must_use]
    pub fn new(options: MockGatewayOptions) -> Self {
        Self {
            options,
            wrong_otp_attempts: HashMap::new(),
            seen_webhook_keys: HashSet::new(),
            calls: 0,
        }
    }

    /// The number of adapter calls the instance answered (diagnostics).
    #[must_use]
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// `preInitiate`: the read-only preflight.
    pub async fn pre_initiate(
        &mut self,
        attempt: &mut MockAttempt,
        _form_data: &Map<String, Value>,
    ) -> Result<MockResult, MockGatewayError> {
        self.before_call().await?;
        attempt.status = MockStatus::Created;
        Ok(
            MockResult::new(attempt, MockStatus::Created)
                .with_outputs(json!({ "preflight": true })),
        )
    }

    /// `initiate`: mints the mock reference and asks for the OTP.
    pub async fn initiate(
        &mut self,
        attempt: &mut MockAttempt,
        form_data: &Map<String, Value>,
    ) -> Result<MockResult, MockGatewayError> {
        self.before_call().await?;
        let scenario = attempt.scenario();
        if scenario == "CANCEL" {
            attempt.status = MockStatus::Cancelled;
            return Ok(MockResult::new(attempt, MockStatus::Cancelled)
                .with_outputs(json!({ "cancelled": true })));
        }
        let reference = reference_for(attempt);
        attempt.gateway_reference = Some(reference.clone());
        attempt.status = MockStatus::AwaitingCustomer;
        let phone = form_data
            .get("phone")
            .or_else(|| form_data.get("customer_mobile"))
            .map(text_value)
            .unwrap_or_default();
        let expires_at = attempt
            .expires_at
            .unwrap_or_else(|| Utc::now() + Duration::minutes(10));
        let mut result = MockResult::new(attempt, MockStatus::AwaitingCustomer);
        result.client_action = Some(MockClientAction {
            action_type: "SHOW_OTP_FORM".to_owned(),
            payload: json!({
                "otp_length": 4,
                "max_attempts": attempt.max_otp_attempts,
                "resend_cooldown_seconds": 30,
                "expires_at": expires_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                "masked_phone": mask_phone(&phone),
            }),
        });
        Ok(result.with_outputs(json!({
            "reference": reference,
            "scenario": scenario,
            "public": { "reference": reference },
        })))
    }

    /// `confirm`: the OTP submission. The `CONFIRM_5XX`/`CONFIRM_TIMEOUT` scenarios raise a
    /// money-uncertain transport error instead of a status.
    pub async fn confirm(
        &mut self,
        attempt: &mut MockAttempt,
        _evidence: &Map<String, Value>,
    ) -> Result<MockResult, MockGatewayError> {
        self.before_call().await?;
        let scenario = attempt.scenario();
        match scenario {
            "CONFIRM_5XX" => {
                return Err(MockGatewayError::uncertain(
                    "Mock gateway returned HTTP 500",
                    Some(500),
                ))
            }
            "CONFIRM_TIMEOUT" => {
                tokio::time::sleep(std::time::Duration::from_millis(
                    self.options.timeout_simulation_ms,
                ))
                .await;
                return Err(MockGatewayError::uncertain(
                    "Mock gateway confirmation timed out",
                    None,
                ));
            }
            "EXPIRED_OTP" | "INSUFFICIENT_FUNDS" | "CUSTOMER_LIMIT_HIT" => {
                attempt.status = MockStatus::Failed;
                return Ok(MockResult::new(attempt, MockStatus::Failed)
                    .with_error(scenario)
                    .with_outputs(json!({ "scenario": scenario })));
            }
            "CANCEL" => {
                attempt.status = MockStatus::Cancelled;
                return Ok(MockResult::new(attempt, MockStatus::Cancelled)
                    .with_outputs(json!({ "scenario": scenario })));
            }
            "WRONG_OTP_RETRY_SUCCESS" => {
                let count = self
                    .wrong_otp_attempts
                    .get(&attempt.id)
                    .copied()
                    .unwrap_or(0);
                if count == 0 {
                    self.wrong_otp_attempts.insert(attempt.id.clone(), 1);
                    attempt.status = MockStatus::AwaitingCustomer;
                    return Ok(MockResult::new(attempt, MockStatus::AwaitingCustomer)
                        .with_error("RETRYABLE_OTP")
                        .with_outputs(json!({ "scenario": scenario, "otp_attempts": 1 })));
                }
            }
            "MALFORMED_RESPONSE" => {
                attempt.status = MockStatus::Unknown;
                return Ok(MockResult::new(attempt, MockStatus::Unknown)
                    .with_error("MALFORMED_RESPONSE")
                    .with_outputs(json!({ "scenario": scenario, "malformed": true })));
            }
            _ => {}
        }
        let reference = attempt
            .gateway_reference
            .clone()
            .unwrap_or_else(|| reference_for(attempt));
        let amount = if scenario == "AMOUNT_MISMATCH" {
            attempt.total_charged_amount + Decimal::new(1, 2)
        } else {
            attempt.total_charged_amount
        };
        attempt.gateway_reference = Some(reference.clone());
        attempt.status = MockStatus::Succeeded;
        Ok(
            MockResult::new(attempt, MockStatus::Succeeded).with_outputs(json!({
                "scenario": scenario,
                "response": {
                    "status": "SUCCESS",
                    "reference": reference,
                    "amount": four_decimals(amount),
                    "currency": attempt.currency,
                    "environment": attempt.env,
                },
            })),
        )
    }

    /// `verifyCallback`: the webhook fixture. A repeated dedupe key is reported as a duplicate; a
    /// scenario may also hold the callback for verification, report a late success or reject a
    /// webhook of the wrong environment.
    pub async fn verify_callback(&mut self, channel: &str, raw_request: &Value) -> MockResult {
        let request = raw_request.as_object().cloned().unwrap_or_default();
        let attempt_id = request
            .get("attemptId")
            .or_else(|| request.get("attempt_id"))
            .map(text_value)
            .unwrap_or_else(|| "mock-attempt".to_owned());
        let scenario = scenario_from_request(&request);
        let dedupe_key = request
            .get("dedupeKey")
            .or_else(|| request.get("dedupe_key"))
            .map(text_value)
            .unwrap_or_else(|| format!("{channel}:{attempt_id}"));
        let attempt = MockAttempt {
            id: attempt_id,
            reference: "mock-reference".to_owned(),
            ..MockAttempt::sandbox(scenario)
        };
        if !self.seen_webhook_keys.insert(dedupe_key) {
            return MockResult::new(&attempt, MockStatus::Succeeded)
                .with_outputs(json!({ "duplicate": true, "scenario": "DUPLICATE_WEBHOOK" }));
        }
        if scenario == "OUT_OF_ORDER_WEBHOOK" {
            return MockResult::new(&attempt, MockStatus::Verifying)
                .with_outputs(json!({ "outOfOrder": true, "scenario": scenario }));
        }
        if scenario == "CROSS_ENVIRONMENT_WEBHOOK" {
            return MockResult::new(&attempt, MockStatus::Unknown)
                .with_error("ENVIRONMENT_MISMATCH")
                .with_outputs(json!({ "scenario": scenario }));
        }
        let outcome = if scenario == "LATE_WEBHOOK_AFTER_EXPIRY" {
            "LATE_SUCCESS"
        } else {
            scenario
        };
        MockResult::new(&attempt, MockStatus::Succeeded).with_outputs(json!({
            "scenario": scenario,
            "outcome": outcome,
            "response": {
                "status": "SUCCESS",
                "reference": request.get("reference").cloned().unwrap_or(Value::Null),
                "amount": request.get("amount").cloned().unwrap_or(Value::Null),
                "currency": request.get("currency").cloned().unwrap_or_else(|| Value::String("LYD".to_owned())),
                "environment": request.get("environment").cloned().unwrap_or_else(|| Value::String("SANDBOX".to_owned())),
            },
        }))
    }

    /// `inquire`: the read-only status inquiry.
    pub async fn inquire(
        &mut self,
        attempt: &mut MockAttempt,
    ) -> Result<MockResult, MockGatewayError> {
        self.before_call().await?;
        let scenario = attempt.scenario();
        if matches!(
            scenario,
            "INSUFFICIENT_FUNDS" | "CUSTOMER_LIMIT_HIT" | "EXPIRED_OTP"
        ) {
            attempt.status = MockStatus::Failed;
            return Ok(MockResult::new(attempt, MockStatus::Failed)
                .with_error(scenario)
                .with_outputs(json!({ "scenario": scenario })));
        }
        let reference = attempt
            .gateway_reference
            .clone()
            .unwrap_or_else(|| reference_for(attempt));
        attempt.status = MockStatus::Succeeded;
        Ok(
            MockResult::new(attempt, MockStatus::Succeeded).with_outputs(json!({
                "scenario": scenario,
                "response": {
                    "status": "SUCCESS",
                    "reference": reference,
                    "amount": four_decimals(attempt.total_charged_amount),
                    "currency": attempt.currency,
                    "environment": attempt.env,
                },
            })),
        )
    }

    /// `refund`: a full refund is `REFUNDED`, a partial one `PARTIALLY_REFUNDED`. With the
    /// `CONFIRM_5XX`/`CONFIRM_TIMEOUT` scenario the outcome is uncertain.
    pub async fn refund(
        &mut self,
        attempt: &mut MockAttempt,
        amount: Decimal,
        adjustment_id: &str,
    ) -> Result<MockResult, MockGatewayError> {
        self.before_call().await?;
        let scenario = attempt.scenario();
        if matches!(scenario, "CONFIRM_5XX" | "CONFIRM_TIMEOUT") {
            attempt.status = MockStatus::Unknown;
            return Ok(MockResult::new(attempt, MockStatus::Unknown)
                .with_error("REFUND_OUTCOME_UNKNOWN")
                .with_outputs(json!({ "scenario": scenario, "adjustmentId": adjustment_id })));
        }
        attempt.status = if amount == attempt.total_charged_amount {
            MockStatus::Refunded
        } else {
            MockStatus::PartiallyRefunded
        };
        Ok(
            MockResult::new(attempt, attempt.status).with_outputs(json!({
                "scenario": scenario,
                "adjustmentId": adjustment_id,
                "refundAmount": four_decimals(amount),
            })),
        )
    }

    /// `runScenario`: the deterministic outcome table (no state, safe to call repeatedly).
    #[must_use]
    pub fn run_scenario(&self, scenario: &str, attempt: &MockAttempt) -> MockScenarioResult {
        let scenario = if is_mock_scenario(scenario) {
            scenario
        } else {
            "HAPPY_PATH"
        };
        let failed = ["EXPIRED_OTP", "INSUFFICIENT_FUNDS", "CUSTOMER_LIMIT_HIT"];
        let unknown = ["CONFIRM_5XX", "CONFIRM_TIMEOUT", "MALFORMED_RESPONSE"];
        let outcome = if failed.contains(&scenario) {
            "FAILED"
        } else if unknown.contains(&scenario) {
            "UNKNOWN"
        } else if scenario == "CANCEL" {
            "CANCELLED"
        } else if scenario == "DUPLICATE_WEBHOOK" {
            "DUPLICATE"
        } else if scenario == "LATE_WEBHOOK_AFTER_EXPIRY" {
            "LATE_SUCCESS"
        } else {
            "SUCCEEDED"
        };
        let amount = if scenario == "AMOUNT_MISMATCH" {
            attempt.total_charged_amount + Decimal::new(1, 2)
        } else {
            attempt.total_charged_amount
        };
        MockScenarioResult {
            scenario: scenario.to_owned(),
            outcome: outcome.to_owned(),
            reference: reference_for(attempt),
            amount: four_decimals(amount),
            currency: attempt.currency.clone(),
            environment: if scenario == "CROSS_ENVIRONMENT_WEBHOOK" {
                "LIVE".to_owned()
            } else {
                attempt.env.clone()
            },
        }
    }

    /// The HTTP fixture of `MockGatewayServer.handle`: verifies the request signature when one is
    /// configured and answers `200`/`202`/`422`/`401`/`404`/`500`.
    pub async fn dispatch(&mut self, request: MockHttpRequest) -> MockHttpResponse {
        if let Some(secret) = self.options.webhook_secret.as_deref() {
            let expected = sign_mock_request(secret, &request.method, &request.path, &request.body);
            let supplied = request
                .headers
                .get(MOCK_SIGNATURE_HEADER)
                .map(String::as_str)
                .unwrap_or_default();
            if supplied != expected {
                return MockHttpResponse {
                    status: 401,
                    body: json!({ "error": "invalid_signature" }),
                };
            }
        }
        let body = request.body.as_object().cloned().unwrap_or_else(Map::new);
        let mut attempt = MockAttempt::from_body(&body);
        let path = request.path.trim_end_matches('/');
        let result = if path.ends_with("/pre-initiate") {
            self.pre_initiate(&mut attempt, &body).await
        } else if path.ends_with("/initiate") {
            self.initiate(&mut attempt, &body).await
        } else if path.ends_with("/confirm") {
            self.confirm(&mut attempt, &body).await
        } else if path.ends_with("/inquire") {
            self.inquire(&mut attempt).await
        } else if path.ends_with("/refund") {
            let amount = body
                .get("amount")
                .map(text_value)
                .unwrap_or_else(|| "0".to_owned());
            let adjustment = body
                .get("adjustmentId")
                .map(text_value)
                .unwrap_or_else(|| "mock-adjustment".to_owned());
            self.refund(&mut attempt, decimal_of(&amount), &adjustment)
                .await
        } else if path.ends_with("/webhook") {
            let channel = body
                .get("channel")
                .map(text_value)
                .unwrap_or_else(|| "webhook".to_owned());
            Ok(self.verify_callback(&channel, &Value::Object(body)).await)
        } else {
            return MockHttpResponse {
                status: 404,
                body: json!({ "error": "not_found" }),
            };
        };
        match result {
            Ok(result) => MockHttpResponse {
                status: result.status.http_status(),
                body: serde_json::to_value(&result).unwrap_or(Value::Null),
            },
            Err(error) => MockHttpResponse {
                status: error.status.unwrap_or(500),
                body: json!({
                    "error": error.message,
                    "retryable": error.retryable,
                    "moneyUncertain": error.money_uncertain,
                }),
            },
        }
    }

    /// `runSandboxScenarioSuite`: the fifteen scenarios with the TypeScript detail strings.
    ///
    /// `selected` runs only the named scenarios (unknown names are skipped); `None` runs all
    /// fifteen in declaration order, which is what the TypeScript suite does.
    pub async fn run_suite(&mut self, selected: Option<&[String]>) -> Vec<ScenarioOutcome> {
        let mut outcomes = Vec::with_capacity(MOCK_SCENARIOS.len());
        for scenario in MOCK_SCENARIOS {
            if let Some(selected) = selected {
                if !selected.iter().any(|entry| entry == scenario) {
                    continue;
                }
            }
            let details = self.run_scenario_lifecycle(scenario).await;
            outcomes.push(match details {
                Ok(details) => ScenarioOutcome {
                    scenario: scenario.to_owned(),
                    passed: true,
                    details,
                },
                Err(details) => ScenarioOutcome {
                    scenario: scenario.to_owned(),
                    passed: false,
                    details,
                },
            });
        }
        outcomes
    }

    /// `runSandboxScenario` (`admin.ts:15632`): each scenario asserts the behaviour the platform
    /// has to show, so a mock that answers wrongly is detected by the suite itself.
    async fn run_scenario_lifecycle(&mut self, scenario: &str) -> Result<String, String> {
        let mut attempt = MockAttempt::sandbox(scenario);
        if scenario == "CANCEL" {
            let cancelled = self
                .initiate(&mut attempt, &form_with_phone())
                .await
                .map_err(|error| error.message)?;
            if cancelled.status != MockStatus::Cancelled {
                return Err(format!(
                    "the initiation ended in '{}' instead of 'CANCELLED'",
                    cancelled.status.as_str()
                ));
            }
            return Ok("the initiation was cancelled".to_owned());
        }
        let initiated = self
            .initiate(&mut attempt, &form_with_phone())
            .await
            .map_err(|error| error.message)?;
        if initiated.status != MockStatus::AwaitingCustomer {
            return Err(format!(
                "the initiation ended in '{}' instead of 'AWAITING_CUSTOMER'",
                initiated.status.as_str()
            ));
        }
        let empty = Map::new();
        match scenario {
            "HAPPY_PATH" => {
                let result = self
                    .confirm(&mut attempt, &empty)
                    .await
                    .map_err(|error| error.message)?;
                if result.status != MockStatus::Succeeded {
                    return Err(format!(
                        "the confirmation ended in '{}' instead of 'SUCCEEDED'",
                        result.status.as_str()
                    ));
                }
                let settled = settled_amount(&result);
                if settled != decimal_of(CANONICAL_SANDBOX_AMOUNT) {
                    return Err(format!(
                        "the confirmed amount '{}' is not the charged amount",
                        four_decimals(settled)
                    ));
                }
                Ok("the payment succeeded with the charged amount".to_owned())
            }
            "WRONG_OTP_RETRY_SUCCESS" => {
                let first = self
                    .confirm(&mut attempt, &empty)
                    .await
                    .map_err(|error| error.message)?;
                if first.status != MockStatus::AwaitingCustomer
                    || first.canonical_error.as_deref() != Some("RETRYABLE_OTP")
                {
                    return Err("the wrong OTP was not reported as a retryable OTP".to_owned());
                }
                let second = self
                    .confirm(&mut attempt, &empty)
                    .await
                    .map_err(|error| error.message)?;
                if second.status != MockStatus::Succeeded {
                    return Err(format!(
                        "the second confirmation ended in '{}' instead of 'SUCCEEDED'",
                        second.status.as_str()
                    ));
                }
                Ok("the wrong OTP was retried and the retry succeeded".to_owned())
            }
            "EXPIRED_OTP" | "INSUFFICIENT_FUNDS" | "CUSTOMER_LIMIT_HIT" => {
                let result = self
                    .confirm(&mut attempt, &empty)
                    .await
                    .map_err(|error| error.message)?;
                if result.status != MockStatus::Failed {
                    return Err(format!(
                        "the confirmation ended in '{}' instead of 'FAILED'",
                        result.status.as_str()
                    ));
                }
                let canonical = result
                    .canonical_error
                    .clone()
                    .ok_or_else(|| "the failure carried no canonical error".to_owned())?;
                Ok(format!("the confirmation failed with '{canonical}'"))
            }
            "CONFIRM_5XX" | "CONFIRM_TIMEOUT" => {
                let uncertain = matches!(
                    self.confirm(&mut attempt, &empty).await,
                    Err(MockGatewayError {
                        money_uncertain: true,
                        ..
                    })
                );
                if !uncertain {
                    return Err("the uncertain outcome of the gateway was not detected".to_owned());
                }
                Ok("the uncertain outcome of the gateway was detected".to_owned())
            }
            "MALFORMED_RESPONSE" => {
                let result = self
                    .confirm(&mut attempt, &empty)
                    .await
                    .map_err(|error| error.message)?;
                if result.status != MockStatus::Unknown {
                    return Err(format!(
                        "the malformed answer ended in '{}' instead of 'UNKNOWN'",
                        result.status.as_str()
                    ));
                }
                Ok("the malformed answer was held as UNKNOWN".to_owned())
            }
            "AMOUNT_MISMATCH" => {
                let result = self
                    .confirm(&mut attempt, &empty)
                    .await
                    .map_err(|error| error.message)?;
                if settled_amount(&result) == decimal_of(CANONICAL_SANDBOX_AMOUNT) {
                    return Err("the mismatching amount was not detected".to_owned());
                }
                Ok("the mismatching amount was detected".to_owned())
            }
            "THREE_DECIMAL_ROUNDING" => {
                let rounded = round_amount(decimal_of(CANONICAL_SANDBOX_AMOUNT), 3, "NONE");
                if rounded != decimal_of(CANONICAL_SANDBOX_AMOUNT) {
                    return Err("the three decimal amount was not preserved".to_owned());
                }
                let result = self
                    .confirm(&mut attempt, &empty)
                    .await
                    .map_err(|error| error.message)?;
                if result.status != MockStatus::Succeeded {
                    return Err(format!(
                        "the confirmation ended in '{}' instead of 'SUCCEEDED'",
                        result.status.as_str()
                    ));
                }
                Ok("the three decimal amount was preserved".to_owned())
            }
            "DUPLICATE_WEBHOOK" => {
                let body = webhook_body(scenario, &attempt, "SANDBOX");
                let first = self.verify_callback("webhook", &body).await;
                if first.status != MockStatus::Succeeded {
                    return Err(format!(
                        "the webhook ended in '{}' instead of 'SUCCEEDED'",
                        first.status.as_str()
                    ));
                }
                let second = self.verify_callback("webhook", &body).await;
                if second.outputs.get("duplicate") != Some(&Value::Bool(true)) {
                    return Err("the duplicated webhook was not detected".to_owned());
                }
                Ok("the duplicated webhook was detected".to_owned())
            }
            "OUT_OF_ORDER_WEBHOOK" => {
                let result = self
                    .verify_callback("webhook", &webhook_body(scenario, &attempt, "SANDBOX"))
                    .await;
                if result.status != MockStatus::Verifying {
                    return Err(format!(
                        "the out of order webhook ended in '{}' instead of 'VERIFYING'",
                        result.status.as_str()
                    ));
                }
                Ok("the out of order webhook was held for verification".to_owned())
            }
            "LATE_WEBHOOK_AFTER_EXPIRY" => {
                let result = self
                    .verify_callback("webhook", &webhook_body(scenario, &attempt, "SANDBOX"))
                    .await;
                if result.status != MockStatus::Succeeded {
                    return Err(format!(
                        "the late webhook ended in '{}' instead of 'SUCCEEDED'",
                        result.status.as_str()
                    ));
                }
                if result.outputs.get("outcome").and_then(Value::as_str) != Some("LATE_SUCCESS") {
                    return Err("the late webhook was not reported as a late success".to_owned());
                }
                Ok("the late webhook was recovered".to_owned())
            }
            "CROSS_ENVIRONMENT_WEBHOOK" => {
                let result = self
                    .verify_callback("webhook", &webhook_body(scenario, &attempt, "LIVE"))
                    .await;
                let environment = result
                    .outputs
                    .get("response")
                    .and_then(|response| response.get("environment"))
                    .and_then(Value::as_str);
                if environment == Some(attempt.env.as_str()) {
                    return Err("the webhook of the wrong environment was not detected".to_owned());
                }
                Ok("the webhook of the wrong environment was detected".to_owned())
            }
            other => Err(format!(
                "The scenario '{other}' is not part of the sandbox suite"
            )),
        }
    }

    async fn before_call(&mut self) -> Result<(), MockGatewayError> {
        self.calls += 1;
        if let Some(status) = self.options.error_status {
            return Err(MockGatewayError::uncertain(
                format!("Mock gateway error injection: HTTP {status}"),
                Some(status),
            ));
        }
        if self.options.latency_ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(self.options.latency_ms)).await;
        }
        Ok(())
    }
}

/// One recorded exchange between the flow engine and the mock.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MockExchange {
    pub phase: String,
    pub method: String,
    pub url: String,
    pub request: Value,
    pub status: Option<u16>,
    pub response: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl MockExchange {
    /// A redacted view for callers that do not go through the recorder.
    #[must_use]
    pub fn redacted(&self, literal_secrets: &[&str]) -> Self {
        Self {
            phase: self.phase.clone(),
            method: self.method.clone(),
            url: redact_payload(&Value::String(self.url.clone()), literal_secrets)
                .as_str()
                .unwrap_or(&self.url)
                .to_owned(),
            request: redact_payload(&self.request, literal_secrets),
            status: self.status,
            response: redact_payload(&self.response, literal_secrets),
            error: self
                .error
                .as_ref()
                .map(|error| pg_crypto::redact_text(error, literal_secrets)),
        }
    }
}

/// The flow engine's outbound port pointed at [`MockGateway`].
///
/// One instance serves one flow phase: every HTTP step of the phase is answered by the mock
/// adapter of that phase, so the declarative flow runs unchanged while no socket is opened.
pub struct MockEgress {
    gateway: Arc<Mutex<MockGateway>>,
    phase: FlowPhase,
    exchanges: Mutex<Vec<MockExchange>>,
    literal_secrets: Vec<String>,
}

impl std::fmt::Debug for MockEgress {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MockEgress")
            .field("phase", &self.phase.as_str())
            .finish_non_exhaustive()
    }
}

impl MockEgress {
    /// Builds the port around a gateway the caller owns.
    #[must_use]
    pub fn new(gateway: MockGateway, phase: FlowPhase, literal_secrets: Vec<String>) -> Self {
        Self::shared(Arc::new(Mutex::new(gateway)), phase, literal_secrets)
    }

    /// Builds the port around a gateway shared across the phases of one dry run, so its counters
    /// and dedupe set behave like the single TypeScript instance.
    #[must_use]
    pub fn shared(
        gateway: Arc<Mutex<MockGateway>>,
        phase: FlowPhase,
        literal_secrets: Vec<String>,
    ) -> Self {
        Self {
            gateway,
            phase,
            exchanges: Mutex::new(Vec::new()),
            literal_secrets,
        }
    }

    /// The exchanges recorded so far, redacted.
    pub async fn exchanges(&self) -> Vec<MockExchange> {
        let literal: Vec<&str> = self.literal_secrets.iter().map(String::as_str).collect();
        self.exchanges
            .lock()
            .await
            .iter()
            .map(|exchange| exchange.redacted(&literal))
            .collect()
    }

    async fn record(&self, exchange: MockExchange) {
        let mut exchanges = self.exchanges.lock().await;
        if exchanges.len() < 64 {
            exchanges.push(exchange);
        }
    }
}

#[async_trait]
impl EgressPort for MockEgress {
    async fn send(&self, request: EgressRequest) -> Result<EgressResponse, EgressError> {
        let body_value = body_value(request.body.as_ref());
        let form = body_value.as_object().cloned().unwrap_or_default();
        let attempt_id = form
            .get("attemptId")
            .map(text_value)
            .unwrap_or_else(|| format!("mock-{}", request.method.as_str().to_ascii_lowercase()));
        let mut attempt = MockAttempt::from_body(&form);
        attempt.id = attempt_id;
        let mut gateway = self.gateway.lock().await;
        let outcome = match self.phase {
            FlowPhase::CredentialCheck | FlowPhase::PreInitiate => {
                gateway.pre_initiate(&mut attempt, &form).await
            }
            FlowPhase::Initiate | FlowPhase::Cancel => gateway.initiate(&mut attempt, &form).await,
            FlowPhase::Submit | FlowPhase::Capture => gateway.confirm(&mut attempt, &form).await,
            FlowPhase::Verify | FlowPhase::SettlementFetch => gateway.inquire(&mut attempt).await,
            FlowPhase::Refund => {
                let amount = form
                    .get("amount")
                    .map(text_value)
                    .unwrap_or_else(|| four_decimals(attempt.total_charged_amount));
                let adjustment = form
                    .get("adjustmentId")
                    .map(text_value)
                    .unwrap_or_else(|| "mock-adjustment".to_owned());
                gateway
                    .refund(&mut attempt, decimal_of(&amount), &adjustment)
                    .await
            }
            FlowPhase::Void => Err(MockGatewayError::new(
                "MOCK_GATEWAY_PHASE_WITHOUT_ADAPTER: VOID has no adapter method",
            )),
        };
        let url = request.url.clone();
        let method = request.method.as_str().to_owned();
        match outcome {
            Ok(result) => {
                let data = serde_json::to_value(&result).unwrap_or(Value::Null);
                let raw_text = serde_json::to_string(&data).unwrap_or_default();
                let status = result.status.http_status();
                self.record(MockExchange {
                    phase: self.phase.as_str().to_owned(),
                    method,
                    url: url.clone(),
                    request: Value::Object(form),
                    status: Some(status),
                    response: data.clone(),
                    error: None,
                })
                .await;
                Ok(EgressResponse {
                    status,
                    headers: BTreeMap::from([(
                        "content-type".to_owned(),
                        "application/json".to_owned(),
                    )]),
                    raw_text,
                    data,
                    url,
                })
            }
            Err(error) => {
                self.record(MockExchange {
                    phase: self.phase.as_str().to_owned(),
                    method,
                    url,
                    request: Value::Object(form),
                    status: error.status,
                    response: Value::Null,
                    error: Some(error.message.clone()),
                })
                .await;
                Err(EgressError {
                    message: error.message,
                    status: error.status,
                    retryable: error.retryable,
                    money_uncertain: error.money_uncertain,
                })
            }
        }
    }
}

/// `roundAmount` of `admin.ts` on a `Decimal` (never floating point).
#[must_use]
pub fn round_amount(value: Decimal, precision: u32, rounding: &str) -> Decimal {
    match rounding {
        "NONE" => value,
        "UP" => value.round_dp_with_strategy(precision, RoundingStrategy::ToPositiveInfinity),
        "DOWN" => value.round_dp_with_strategy(precision, RoundingStrategy::ToNegativeInfinity),
        _ => value.round_dp_with_strategy(precision, RoundingStrategy::MidpointAwayFromZero),
    }
}

/// `Decimal.prototype.toFixed(4)`.
#[must_use]
pub fn four_decimals(value: Decimal) -> String {
    format!("{value:.4}")
}

/// `decimal.js#toString`: no trailing zeros.
#[must_use]
fn js_decimal(value: Decimal) -> String {
    value.normalize().to_string()
}

/// The mock reference: `MOCK-` + the first 16 SHA-256 hex characters, upper case.
#[must_use]
pub fn reference_for(attempt: &MockAttempt) -> String {
    let source = format!(
        "{}:{}:{}",
        attempt.id,
        attempt.env,
        js_decimal(attempt.total_charged_amount)
    );
    let digest = pg_crypto::sha256_hex(source.as_bytes());
    format!(
        "{MOCK_REFERENCE_PREFIX}{}",
        digest[..16].to_ascii_uppercase()
    )
}

fn mask_phone(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    let visible: String = value
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let hidden = value.chars().count().saturating_sub(4);
    format!("{}{visible}", "*".repeat(hidden))
}

pub(crate) fn decimal_of(text: &str) -> Decimal {
    Decimal::from_str_exact(text.trim()).unwrap_or(Decimal::ZERO)
}

fn text_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn form_with_phone() -> Map<String, Value> {
    Map::from_iter([(
        "phone".to_owned(),
        Value::String("+218910000000".to_owned()),
    )])
}

fn webhook_body(scenario: &str, attempt: &MockAttempt, environment: &str) -> Value {
    json!({
        "attemptId": attempt.id,
        "scenario": scenario,
        "dedupeKey": format!("{scenario}:{}", attempt.id),
        "reference": attempt.reference,
        "amount": CANONICAL_SANDBOX_AMOUNT,
        "currency": "LYD",
        "environment": environment,
    })
}

fn settled_amount(result: &MockResult) -> Decimal {
    result
        .outputs
        .get("response")
        .and_then(|response| response.get("amount"))
        .and_then(Value::as_str)
        .map(decimal_of)
        .unwrap_or(Decimal::ZERO)
}

fn body_value(body: Option<&EgressBody>) -> Value {
    match body {
        None => Value::Object(Map::new()),
        Some(EgressBody::Json(value)) => value.clone(),
        Some(EgressBody::Text(text)) => json_from_text(text),
        Some(EgressBody::Form(pairs)) | Some(EgressBody::Multipart(pairs)) => Value::Object(
            pairs
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
        ),
        Some(EgressBody::Bytes(bytes)) => json_from_text(&String::from_utf8_lossy(bytes)),
    }
}

fn json_from_text(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| json!({ "body": text }))
}

/// A deterministic mock gateway for a dry run (`HAPPY_PATH`, latency 0).
#[must_use]
pub fn sandbox_gateway() -> MockGateway {
    MockGateway::new(MockGatewayOptions::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_flow_engine::HttpMethod;

    // `HttpServer::run` needs the ntex system (`ntex::rt::System`); a bare `#[tokio::test]`
    // leaves it unset and panics with "System is not running". `#[ntex::test]` starts it.
    #[ntex::test]
    async fn the_loopback_server_serves_the_six_endpoints_and_all_scenarios() {
        // reqwest is built with `rustls-no-provider`; the mock only speaks HTTP but the client
        // still constructs a TLS backend.
        pg_mtls::install_crypto_provider();
        let server = MockGatewayServer::start(MockGatewayOptions {
            latency_ms: 0,
            ..MockGatewayOptions::default()
        })
        .await
        .expect("start mock gateway");
        assert!(server.base_url().starts_with("http://127.0.0.1:"));
        assert!(server.port() > 0);
        let base = server.base_url().to_owned();
        let client = reqwest::Client::new();

        // Unknown endpoint: the TS `handle` answers 404 JSON.
        let response = client
            .post(format!("{base}/unknown"))
            .json(&json!({}))
            .send()
            .await
            .expect("unknown request");
        assert_eq!(response.status().as_u16(), 404);

        // All fifteen scenarios are reachable over real HTTP through `/initiate`.
        for scenario in MOCK_SCENARIOS {
            let body = json!({
                "attemptId": format!("http-{scenario}"),
                "reference": format!("HTTP-{scenario}"),
                "totalChargedAmount": CANONICAL_SANDBOX_AMOUNT,
                "requestedAmount": CANONICAL_SANDBOX_AMOUNT,
                "currency": "LYD",
                "environment": "SANDBOX",
                "scenario": scenario,
                "context": { "scenario": scenario },
                "amount": CANONICAL_SANDBOX_AMOUNT,
                "phone": "+218910000000"
            });
            let response = client
                .post(format!("{base}/initiate"))
                .json(&body)
                .send()
                .await
                .expect("initiate request");
            let status = response.status().as_u16();
            assert!(
                matches!(status, 200 | 202 | 422),
                "{scenario}: unexpected HTTP {status}"
            );
            let value: Value = response.json().await.expect("json body");
            assert!(value.get("status").is_some(), "{scenario}: {value}");
        }

        // The remaining four endpoint shapes.
        for path in ["/pre-initiate", "/inquire", "/refund", "/webhook"] {
            let response = client
                .post(format!("{base}{path}"))
                .json(&json!({
                    "attemptId": format!("endpoint-{path}"),
                    "reference": format!("ENDPOINT-{path}"),
                    "scenario": "HAPPY_PATH",
                    "totalChargedAmount": CANONICAL_SANDBOX_AMOUNT,
                    "currency": "LYD",
                    "environment": "SANDBOX",
                    "channel": "webhook",
                    "amount": CANONICAL_SANDBOX_AMOUNT
                }))
                .send()
                .await
                .expect("endpoint request");
            assert!(
                matches!(response.status().as_u16(), 200 | 202 | 422 | 500),
                "{path}: unexpected HTTP {}",
                response.status().as_u16()
            );
        }

        drop(client);
        server.stop().await;
    }

    #[test]
    fn the_fifteen_scenarios_are_the_ts_names_in_order() {
        let scenarios = MOCK_SCENARIOS;
        assert_eq!(scenarios.len(), 15);
        assert_eq!(scenarios[0], "HAPPY_PATH");
        assert_eq!(scenarios[14], "CROSS_ENVIRONMENT_WEBHOOK");
        assert!(scenarios.iter().all(|name| is_mock_scenario(name)));
        assert!(!is_mock_scenario("NOT_A_SCENARIO"));
        assert_eq!(expected_requests().len(), MOCK_ENDPOINTS.len());
    }

    #[test]
    fn the_reference_is_the_deterministic_mock_digest() {
        let attempt = MockAttempt::sandbox("HAPPY_PATH");
        let first = reference_for(&attempt);
        let second = reference_for(&attempt);
        assert_eq!(first, second);
        assert_eq!(first.len(), MOCK_REFERENCE_PREFIX.len() + 16);
        assert!(first.starts_with("MOCK-"));
        assert!(first[5..]
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_lowercase()));
        // The exact digest for the canonical sandbox attempt, so a change is a visible contract
        // change rather than a silent fixture drift.
        let source = format!(
            "sandbox-HAPPY_PATH:SANDBOX:{}",
            js_decimal(decimal_of("100.0000"))
        );
        assert_eq!(
            first,
            format!(
                "MOCK-{}",
                pg_crypto::sha256_hex(source.as_bytes())[..16].to_ascii_uppercase()
            )
        );
    }

    #[test]
    fn run_scenario_matches_the_ts_outcome_table() {
        let gateway = MockGateway::default();
        let attempt = MockAttempt::sandbox("HAPPY_PATH");
        let outcome = |scenario: &str| gateway.run_scenario(scenario, &attempt).outcome;
        assert_eq!(outcome("HAPPY_PATH"), "SUCCEEDED");
        assert_eq!(outcome("WRONG_OTP_RETRY_SUCCESS"), "SUCCEEDED");
        assert_eq!(outcome("EXPIRED_OTP"), "FAILED");
        assert_eq!(outcome("INSUFFICIENT_FUNDS"), "FAILED");
        assert_eq!(outcome("CUSTOMER_LIMIT_HIT"), "FAILED");
        assert_eq!(outcome("CANCEL"), "CANCELLED");
        assert_eq!(outcome("CONFIRM_5XX"), "UNKNOWN");
        assert_eq!(outcome("CONFIRM_TIMEOUT"), "UNKNOWN");
        assert_eq!(outcome("MALFORMED_RESPONSE"), "UNKNOWN");
        assert_eq!(outcome("DUPLICATE_WEBHOOK"), "DUPLICATE");
        assert_eq!(outcome("OUT_OF_ORDER_WEBHOOK"), "SUCCEEDED");
        assert_eq!(outcome("LATE_WEBHOOK_AFTER_EXPIRY"), "LATE_SUCCESS");
        assert_eq!(outcome("AMOUNT_MISMATCH"), "SUCCEEDED");
        assert_eq!(outcome("THREE_DECIMAL_ROUNDING"), "SUCCEEDED");
        assert_eq!(outcome("CROSS_ENVIRONMENT_WEBHOOK"), "SUCCEEDED");
        // An unknown name falls back to HAPPY_PATH, like `scenarioFor`.
        assert_eq!(outcome("SOMETHING_ELSE"), "SUCCEEDED");
        let mismatch = gateway.run_scenario("AMOUNT_MISMATCH", &attempt);
        assert_eq!(mismatch.amount, "100.0100");
        assert_eq!(mismatch.currency, "LYD");
        let cross = gateway.run_scenario("CROSS_ENVIRONMENT_WEBHOOK", &attempt);
        assert_eq!(cross.environment, "LIVE");
        assert_eq!(cross.reference, reference_for(&attempt));
    }

    #[test]
    fn the_suite_runs_all_fifteen_with_the_ts_details() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        let mut gateway = MockGateway::default();
        let outcomes = runtime.block_on(gateway.run_suite(None));
        assert_eq!(outcomes.len(), 15);
        for outcome in &outcomes {
            assert!(
                outcome.passed,
                "{} failed: {}",
                outcome.scenario, outcome.details
            );
            assert!(!outcome.details.is_empty());
        }
        let detail = |scenario: &str| {
            outcomes
                .iter()
                .find(|outcome| outcome.scenario == scenario)
                .map(|outcome| outcome.details.as_str())
                .unwrap_or_default()
        };
        assert_eq!(
            detail("HAPPY_PATH"),
            "the payment succeeded with the charged amount"
        );
        assert_eq!(
            detail("EXPIRED_OTP"),
            "the confirmation failed with 'EXPIRED_OTP'"
        );
        assert_eq!(
            detail("INSUFFICIENT_FUNDS"),
            "the confirmation failed with 'INSUFFICIENT_FUNDS'"
        );
        assert_eq!(detail("CANCEL"), "the initiation was cancelled");
        assert_eq!(
            detail("CONFIRM_5XX"),
            "the uncertain outcome of the gateway was detected"
        );
        assert_eq!(
            detail("MALFORMED_RESPONSE"),
            "the malformed answer was held as UNKNOWN"
        );
        assert_eq!(
            detail("DUPLICATE_WEBHOOK"),
            "the duplicated webhook was detected"
        );
        assert_eq!(
            detail("LATE_WEBHOOK_AFTER_EXPIRY"),
            "the late webhook was recovered"
        );
        assert_eq!(
            detail("CROSS_ENVIRONMENT_WEBHOOK"),
            "the webhook of the wrong environment was detected"
        );
        // 15 scenarios; the scenarios with extra inquiry/webhook legs make 26 adapter calls.
        assert_eq!(gateway.calls(), 26);
    }

    #[test]
    fn a_selected_subset_runs_only_those_scenarios() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        let mut gateway = MockGateway::default();
        let selected = vec!["HAPPY_PATH".to_owned(), "UNKNOWN_NAME".to_owned()];
        let outcomes = runtime.block_on(gateway.run_suite(Some(&selected)));
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].scenario, "HAPPY_PATH");
        assert!(outcomes[0].passed);
    }

    #[test]
    fn a_wrong_otp_is_retryable_and_the_retry_succeeds() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let mut gateway = MockGateway::default();
            let mut attempt = MockAttempt::sandbox("WRONG_OTP_RETRY_SUCCESS");
            let first = gateway
                .confirm(&mut attempt, &Map::new())
                .await
                .expect("first confirm");
            assert_eq!(first.status, MockStatus::AwaitingCustomer);
            assert_eq!(first.canonical_error.as_deref(), Some("RETRYABLE_OTP"));
            let second = gateway
                .confirm(&mut attempt, &Map::new())
                .await
                .expect("second confirm");
            assert_eq!(second.status, MockStatus::Succeeded);
            assert_eq!(second.gateway_reference.as_deref().map(str::len), Some(21));
        });
    }

    #[test]
    fn a_5xx_and_a_timeout_are_money_uncertain_transport_errors() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let mut gateway = MockGateway::new(MockGatewayOptions {
                timeout_simulation_ms: 0,
                ..MockGatewayOptions::default()
            });
            let mut attempt = MockAttempt::sandbox("CONFIRM_5XX");
            let error = gateway
                .confirm(&mut attempt, &Map::new())
                .await
                .expect_err("5xx");
            assert_eq!(error.status, Some(500));
            assert!(error.retryable && error.money_uncertain);
            let mut attempt = MockAttempt::sandbox("CONFIRM_TIMEOUT");
            let error = gateway
                .confirm(&mut attempt, &Map::new())
                .await
                .expect_err("timeout");
            assert_eq!(error.status, None);
            assert!(error.retryable && error.money_uncertain);
        });
    }

    #[test]
    fn a_duplicate_webhook_is_reported_as_a_duplicate() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let mut gateway = MockGateway::default();
            let body =
                json!({ "attemptId": "attempt-1", "dedupeKey": "dk-1", "scenario": "HAPPY_PATH" });
            let first = gateway.verify_callback("webhook", &body).await;
            assert!(first.outputs.get("duplicate").is_none());
            let second = gateway.verify_callback("webhook", &body).await;
            assert_eq!(second.outputs.get("duplicate"), Some(&Value::Bool(true)));
        });
    }

    #[test]
    fn the_http_fixture_maps_statuses_and_the_signature() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let mut gateway = MockGateway::default();
            let happy = json!({
                "attemptId": "a-1",
                "amount": CANONICAL_SANDBOX_AMOUNT,
                "currency": "LYD",
                "env": "SANDBOX",
                "scenario": "HAPPY_PATH",
            });
            let initiated = gateway
                .dispatch(MockHttpRequest::post("/v1/initiate", happy.clone()))
                .await;
            assert_eq!(initiated.status, 202);
            let confirmed = gateway
                .dispatch(MockHttpRequest::post("/v1/confirm", happy.clone()))
                .await;
            assert_eq!(confirmed.status, 200);
            let expired = gateway
                .dispatch(MockHttpRequest::post(
                    "/v1/confirm",
                    json!({ "attemptId": "a-2", "scenario": "EXPIRED_OTP" }),
                ))
                .await;
            assert_eq!(expired.status, 422);
            let missing = gateway
                .dispatch(MockHttpRequest::post("/v1/nope", json!({})))
                .await;
            assert_eq!(missing.status, 404);
            assert_eq!(missing.body, json!({ "error": "not_found" }));

            let mut signed = MockGateway::new(MockGatewayOptions {
                webhook_secret: Some("sandbox-secret".to_owned()),
                ..MockGatewayOptions::default()
            });
            let body = json!({ "attemptId": "a-3", "scenario": "HAPPY_PATH" });
            let request = MockHttpRequest::post("/v1/confirm", body.clone());
            assert_eq!(signed.dispatch(request).await.status, 401);
            let signature = sign_mock_request("sandbox-secret", "POST", "/v1/confirm", &body);
            let request = MockHttpRequest::post("/v1/confirm", body)
                .with_header(MOCK_SIGNATURE_HEADER, &signature);
            assert_eq!(signed.dispatch(request).await.status, 200);
            let wrong = MockHttpRequest::post("/v1/confirm", json!({ "attemptId": "a-4" }))
                .with_header(MOCK_SIGNATURE_HEADER, &signature);
            assert_eq!(signed.dispatch(wrong).await.status, 401);
        });
    }

    #[test]
    fn error_and_latency_injection_replace_the_outcome() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let mut gateway = MockGateway::new(MockGatewayOptions {
                latency_ms: 1,
                error_status: Some(503),
                ..MockGatewayOptions::default()
            });
            let mut attempt = MockAttempt::sandbox("HAPPY_PATH");
            let error = gateway
                .initiate(&mut attempt, &Map::new())
                .await
                .expect_err("injected");
            assert_eq!(error.status, Some(503));
            assert!(error.money_uncertain && error.retryable);
        });
    }

    #[test]
    fn phone_masking_keeps_the_last_four_digits() {
        assert_eq!(mask_phone(""), "");
        assert_eq!(mask_phone("+218910000000"), "*********0000");
        assert_eq!(mask_phone("1234"), "1234");
    }

    #[test]
    fn the_flow_engine_port_dispatches_by_phase() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let egress = MockEgress::new(
                MockGateway::default(),
                FlowPhase::Initiate,
                vec!["super-secret".to_owned()],
            );
            let request = EgressRequest {
                method: HttpMethod::Post,
                url: "https://mock.invalid/v1/initiate".to_owned(),
                headers: BTreeMap::new(),
                body: Some(EgressBody::Json(json!({
                    "attemptId": "a-1",
                    "amount": CANONICAL_SANDBOX_AMOUNT,
                    "currency": "LYD",
                    "env": "SANDBOX",
                }))),
                timeout_ms: 1_000,
                side_effect: pg_flow_engine::SideEffect::ReadOnly,
                retry_policy: pg_flow_engine::RetryPolicy::Never,
                point_of_no_return: false,
            };
            let response = egress.send(request.clone()).await.expect("initiate");
            assert_eq!(response.status, 202);
            assert_eq!(
                response.data.get("status").and_then(Value::as_str),
                Some("AWAITING_CUSTOMER")
            );
            let exchanges = egress.exchanges().await;
            assert_eq!(exchanges.len(), 1);
            assert_eq!(exchanges[0].phase, "INITIATE");

            // A PAN in the evidence is redacted before it can be recorded.
            let mut car_request = request;
            car_request.body = Some(EgressBody::Json(json!({
                "attemptId": "a-2",
                "amount": CANONICAL_SANDBOX_AMOUNT,
                "card_number": "4111111111111111",
            })));
            let _ = egress.send(car_request).await.expect("initiate");
            let exchanges = egress.exchanges().await;
            assert_eq!(
                exchanges[1].request.get("card_number"),
                Some(&Value::String("[REDACTED]".to_owned()))
            );
            assert!(!serde_json::to_string(&exchanges)
                .unwrap()
                .contains("4111111111111111"));
        });
    }

    #[test]
    fn a_submit_phase_5xx_is_an_egress_error_with_the_status() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let egress = MockEgress::new(MockGateway::default(), FlowPhase::Submit, Vec::new());
            let request = EgressRequest {
                method: HttpMethod::Post,
                url: "https://mock.invalid/v1/confirm".to_owned(),
                headers: BTreeMap::new(),
                body: Some(EgressBody::Json(json!({
                    "attemptId": "a-1",
                    "scenario": "CONFIRM_5XX",
                }))),
                timeout_ms: 1_000,
                side_effect: pg_flow_engine::SideEffect::MovesMoney,
                retry_policy: pg_flow_engine::RetryPolicy::Never,
                point_of_no_return: true,
            };
            let error = egress.send(request).await.expect_err("5xx");
            assert_eq!(error.status, Some(500));
            assert!(error.money_uncertain);
        });
    }

    #[test]
    fn void_has_no_adapter_and_says_so() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let egress = MockEgress::new(MockGateway::default(), FlowPhase::Void, Vec::new());
            let request = EgressRequest {
                method: HttpMethod::Post,
                url: "https://mock.invalid/v1/void".to_owned(),
                headers: BTreeMap::new(),
                body: None,
                timeout_ms: 1_000,
                side_effect: pg_flow_engine::SideEffect::ReadOnly,
                retry_policy: pg_flow_engine::RetryPolicy::Never,
                point_of_no_return: false,
            };
            let error = egress.send(request).await.expect_err("no adapter");
            assert!(error.message.contains("MOCK_GATEWAY_PHASE_WITHOUT_ADAPTER"));
        });
    }
}
