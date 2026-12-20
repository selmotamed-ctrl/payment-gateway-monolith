//! HTTP entrypoint: body parsing, the peer allowlist and the route table shared by the rail
//! protocol, the tester portal, the control plane, the SDK scripts and the health endpoints.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::net::IpAddr;

use ntex::http::{HeaderMap, StatusCode};
use ntex::web::{self, HttpRequest, HttpResponse};
use serde_json::{json, Map, Value};

use base64::Engine as _;

use crate::error::ApiError;
use crate::state::AppState;

pub use crate::net::{parse_trust_proxy, CidrAllowlist, TrustProxy};

/// The forwarding header Express/proxy-addr reads for `request.ip`.
pub const X_FORWARDED_FOR: &str = "x-forwarded-for";

#[derive(Debug, Clone)]
pub struct IncomingRequest {
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
    /// The real TCP peer. The `FAKE_RAILS_ALLOWED_CIDRS` decision uses this address, so no
    /// forwarded header can widen or narrow the network boundary (TS `peerAllowlist`).
    pub peer: Option<IpAddr>,
    /// The trusted-proxy resolved client (Express `request.ip`): equal to `peer` when the peer is
    /// not a trusted proxy or the header is absent/invalid. Used by the login limiter and any
    /// audit record that names the caller.
    pub client_ip: Option<IpAddr>,
}

impl IncomingRequest {
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    #[must_use]
    pub fn content_type(&self) -> Option<&str> {
        self.header("content-type")
    }

    #[must_use]
    pub fn raw_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The parsed request body. JSON objects stay objects; form bodies become string maps;
    /// multipart text parts become a string map; anything else is an empty object, matching the
    /// TS `asRecord` contract used by the rail handlers.
    #[must_use]
    pub fn json_body(&self) -> Value {
        if self.body.is_empty() {
            return Value::Object(Map::new());
        }
        let content_type = self.content_type().unwrap_or("application/json");
        if content_type.contains("application/json") || content_type.contains("+json") {
            return serde_json::from_slice(&self.body)
                .unwrap_or_else(|_| Value::Object(Map::new()));
        }
        if content_type.contains("application/x-www-form-urlencoded") {
            let mut object = Map::new();
            for (key, value) in url::form_urlencoded::parse(&self.body) {
                object.insert(key.into_owned(), Value::String(value.into_owned()));
            }
            return Value::Object(object);
        }
        if content_type.contains("multipart/form-data") {
            return Value::Object(parse_multipart(&self.body, content_type));
        }
        Value::Object(Map::new())
    }

    /// Strict JSON parse for endpoints whose body must be JSON (login, control writes).
    pub fn parse_json_strict(&self) -> Result<Value, ApiError> {
        if self.body.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        serde_json::from_slice(&self.body)
            .map_err(|_| ApiError::new(400, "SERVER_ERROR", "Internal server error"))
    }
}

pub enum ResponseBody {
    Json(Value),
    Text(String),
    Bytes(Vec<u8>),
    Empty,
    Sse { plane: String },
}

pub struct AppResponse {
    pub status: u16,
    pub content_type: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: ResponseBody,
    /// TS `SOCKET_RESET_MID_STREAM`: the peer connection is terminated without waiting for a
    /// response (`response.socket?.destroy()`). The 499 status is internal bookkeeping.
    pub abort: bool,
}

impl std::fmt::Debug for AppResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppResponse")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl AppResponse {
    #[must_use]
    pub fn json(status: u16, body: Value) -> Self {
        Self {
            status,
            content_type: Some("application/json; charset=utf-8".to_owned()),
            headers: Vec::new(),
            body: ResponseBody::Json(body),
            abort: false,
        }
    }

    #[must_use]
    pub fn text(status: u16, content_type: &str, body: String) -> Self {
        Self {
            status,
            content_type: Some(content_type.to_owned()),
            headers: Vec::new(),
            body: ResponseBody::Text(body),
            abort: false,
        }
    }

    #[must_use]
    pub fn bytes(status: u16, content_type: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            content_type: Some(content_type.to_owned()),
            headers: Vec::new(),
            body: ResponseBody::Bytes(body),
            abort: false,
        }
    }

    #[must_use]
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            content_type: None,
            headers: Vec::new(),
            body: ResponseBody::Empty,
            abort: false,
        }
    }

    /// TS `SOCKET_RESET_MID_STREAM`: no HTTP response is written; the connection is terminated.
    #[must_use]
    pub fn abort() -> Self {
        Self {
            status: 499,
            content_type: None,
            headers: Vec::new(),
            body: ResponseBody::Empty,
            abort: true,
        }
    }

    #[must_use]
    pub fn is_abort(&self) -> bool {
        self.abort
    }

    #[must_use]
    pub fn sse() -> Self {
        Self::sse_scoped("*")
    }

    #[must_use]
    pub fn sse_scoped(plane: impl Into<String>) -> Self {
        Self {
            status: 200,
            content_type: Some("text/event-stream".to_owned()),
            headers: vec![
                (
                    "cache-control".to_owned(),
                    "no-cache, no-transform".to_owned(),
                ),
                ("x-accel-buffering".to_owned(), "no".to_owned()),
            ],
            body: ResponseBody::Sse {
                plane: plane.into(),
            },
            abort: false,
        }
    }

    #[must_use]
    pub fn with_header(mut self, name: &str, value: String) -> Self {
        self.headers.push((name.to_owned(), value));
        self
    }
}

/// Parses the raw request path into percent-decoded segments (the gateway code and ids may be
/// encoded; a decoded `/` never becomes a separator).
#[must_use]
pub fn decoded_path(raw: &str) -> String {
    let segments: Vec<String> = raw
        .split('/')
        .filter(|part| !part.is_empty())
        .map(crate::rails::percent_decode)
        .collect();
    if segments.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", segments.join("/"))
    }
}

#[must_use]
pub fn parse_query(raw: &str) -> BTreeMap<String, String> {
    let mut query = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
        query.insert(key.into_owned(), value.into_owned());
    }
    query
}

#[must_use]
pub fn parse_multipart(body: &[u8], content_type: &str) -> Map<String, Value> {
    let boundary = content_type
        .split(';')
        .find_map(|part| part.trim().strip_prefix("boundary="))
        .map(|value| value.trim_matches('"').to_owned());
    let Some(boundary) = boundary else {
        return Map::new();
    };
    let text = String::from_utf8_lossy(body);
    let mut output = Map::new();
    for part in text.split(&format!("--{boundary}")) {
        let trimmed = part.trim();
        if trimmed.is_empty() || trimmed == "--" {
            continue;
        }
        let Some((headers, value)) = part.split_once("\r\n\r\n") else {
            continue;
        };
        let name = headers.split(';').find_map(|segment| {
            segment
                .trim()
                .strip_prefix("name=")
                .map(|value| value.trim_matches('"').to_owned())
        });
        if let Some(name) = name {
            output.insert(
                name,
                Value::String(value.trim_end_matches("\r\n").to_owned()),
            );
        }
    }
    output
}

// ---------------------------------------------------------------------------------------------
// Routing
// ---------------------------------------------------------------------------------------------

pub async fn route(state: &AppState, request: &IncomingRequest) -> Result<AppResponse, ApiError> {
    if request.method == "GET" && request.path == "/health" {
        let release = std::env::var("APP_RELEASE").ok();
        let commit = std::env::var("APP_COMMIT")
            .or_else(|_| std::env::var("GIT_COMMIT"))
            .ok();
        return Ok(AppResponse::json(
            200,
            json!({
                "status": "ok",
                "service": "fake-rails-back",
                "release": release,
                "commit": commit,
                "storeMode": state.config.store_mode,
                "schemaVersion": state.db.schema_version().ok(),
                "executionPlane": state.config.execution_plane,
                "ready": true,
            }),
        ));
    }
    if request.method == "GET" && request.path == "/ready" {
        return readiness_response(state);
    }
    if request.method == "GET" && request.path == "/hosted/health" {
        return Ok(AppResponse::json(
            200,
            json!({"ok": true, "service": "fake-rails-hosted"}),
        ));
    }
    if request.path == "/sdk" && request.method == "GET" {
        return Ok(AppResponse::json(
            200,
            json!({"scripts": crate::sdk::sdk_list(&state.config)}),
        ));
    }
    if let Some(name) = request.path.strip_prefix("/sdk/") {
        if request.method == "GET" {
            if let Some(script) = crate::sdk::sdk_script(&state.config, name) {
                return Ok(AppResponse::text(200, "application/javascript", script));
            }
        }
        return Err(ApiError::new(404, "NOT_FOUND", "Route not found"));
    }
    if let Some(rest) = request.path.strip_prefix("/rails/") {
        state.observe_rail_request();
        let mut parts = rest.splitn(2, '/');
        let gateway = parts.next().unwrap_or_default().to_owned();
        let rail_path = parts
            .next()
            .map_or_else(|| "/".to_owned(), |value| format!("/{value}"));
        validate_provider_json_body(request)?;
        provider_preauth(state, request, &gateway, &rail_path)?;
        let plane =
            crate::plane::resolve_provider_plane(state, &request.headers, &request.json_body())?;
        let canonical = crate::provider_auth::canonical_provider_code(&gateway);
        let merchant = request
            .header("x-pg-merchant-id")
            .or_else(|| request.header("x-merchant-id"))
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let scope = merchant.map_or_else(
            || format!("provider:{canonical}"),
            |merchant| format!("provider:{canonical}:merchant:{merchant}"),
        );
        let endpoint = format!("{} {}", request.method, rail_path);
        return with_idempotency(
            state,
            request,
            &scope,
            &endpoint,
            rail_path.as_str(),
            &plane,
            route_rails_request(state, request, &gateway, rail_path.clone()),
        )
        .await;
    }
    if let Some(rest) = request.path.strip_prefix("/providers/") {
        let mut parts = rest.splitn(3, '/');
        let provider = parts.next().unwrap_or_default().to_owned();
        let version = parts.next().unwrap_or_default();
        let tail = parts.next().unwrap_or_default();
        if provider.is_empty() || version != "v1" {
            return Err(ApiError::new(404, "NOT_FOUND", "Route not found"));
        }
        let rail_path = if tail.is_empty() {
            "/".to_owned()
        } else {
            format!("/{tail}")
        };
        state.observe_rail_request();
        validate_provider_json_body(request)?;
        provider_preauth(state, request, &provider, &rail_path)?;
        let plane =
            crate::plane::resolve_provider_plane(state, &request.headers, &request.json_body())?;
        let canonical = crate::provider_auth::canonical_provider_code(&provider);
        let merchant = request
            .header("x-pg-merchant-id")
            .or_else(|| request.header("x-merchant-id"))
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let scope = merchant.map_or_else(
            || format!("provider:{canonical}"),
            |merchant| format!("provider:{canonical}:merchant:{merchant}"),
        );
        let endpoint = format!("{} {}", request.method, rail_path);
        return with_idempotency(
            state,
            request,
            &scope,
            &endpoint,
            rail_path.as_str(),
            &plane,
            route_rails_request(state, request, &provider, rail_path.clone()),
        )
        .await;
    }
    let portal_path = request
        .path
        .strip_prefix("/portal-api/v1")
        .filter(|rest| rest.is_empty() || rest.starts_with('/'))
        .or_else(|| request.path.strip_prefix("/portal-api"));
    if let Some(rest) = portal_path {
        let relative = if rest.is_empty() { "/" } else { rest };
        let scoped = IncomingRequest {
            path: relative.to_owned(),
            ..request.clone()
        };
        // Idempotency is enforced inside the authenticated portal/control entry points, after
        // the caller has been authenticated and authorized (finding FR-05).
        return crate::portal::handle_portal(state, &scoped).await;
    }
    let control_path = request
        .path
        .strip_prefix("/control/v1")
        .filter(|rest| rest.is_empty() || rest.starts_with('/'))
        .or_else(|| request.path.strip_prefix("/control"));
    if let Some(rest) = control_path {
        let relative = if rest.is_empty() { "/" } else { rest };
        let scoped = IncomingRequest {
            path: relative.to_owned(),
            ..request.clone()
        };
        return crate::portal::handle_control(state, &scoped).await;
    }
    Err(ApiError::new(404, "NOT_FOUND", "Route not found"))
}

fn readiness_response(state: &AppState) -> Result<AppResponse, ApiError> {
    use std::sync::atomic::Ordering;
    let schema_version = state.db.schema_version()?;
    let count = |sql: &str| -> i64 { state.db.count(sql, vec![]).unwrap_or(-1) };
    let webhooks_queued =
        count("SELECT COUNT(*) FROM fake_webhook_deliveries WHERE state = 'QUEUED'");
    let webhooks_failed =
        count("SELECT COUNT(*) FROM fake_webhook_deliveries WHERE state = 'FAILED'");
    let idempotency_in_progress =
        count("SELECT COUNT(*) FROM fake_idempotency_keys WHERE state = 'IN_PROGRESS'");
    let idempotency_completed =
        count("SELECT COUNT(*) FROM fake_idempotency_keys WHERE state = 'COMPLETED'");
    let pending_transactions = count(
        "SELECT COUNT(*) FROM fake_transactions WHERE status IN ('INITIATED','AWAITING_ACTION') AND is_seeded_historical = 0",
    );
    let loops = json!({
        "autoApproval": {
            "enabled": true,
            "ticks": state.auto_approval_ticks.load(Ordering::Relaxed),
            "lastRunAtMs": state.last_auto_approval_at_ms.load(Ordering::Relaxed),
        },
        "holdSweep": {
            "enabled": true,
            "ticks": state.hold_sweep_ticks.load(Ordering::Relaxed),
            "lastRunAtMs": state.last_hold_sweep_at_ms.load(Ordering::Relaxed),
        },
    });
    let maintenance = json!({
        "idempotencyPurge": "opportunistic",
        "stepEventRetention": "bounded_body_200k",
    });
    let latest_schema_version = crate::migrations::latest_schema_version(&state.config.store_mode);
    let ready = schema_version == latest_schema_version
        && webhooks_queued >= 0
        && idempotency_in_progress >= 0;
    let body = json!({
        "status": if ready { "ready" } else { "not_ready" },
        "ready": ready,
        "service": "fake-rails-back",
        "executionPlane": state.config.execution_plane,
        "providerAuthRequired": state.config.require_provider_auth,
        "store": crate::migrations::readiness_store_json(&state.config.store_mode, schema_version),
        "storeMode": state.config.store_mode,
        "schemaVersion": schema_version,
        "latestSchemaVersion": latest_schema_version,
        "catalog": crate::migrations::support_report(&state.config.store_mode),
        "loops": loops,
        "queues": {
            "webhooksQueued": webhooks_queued,
            "webhooksFailed": webhooks_failed,
            "idempotencyInProgress": idempotency_in_progress,
            "idempotencyCompleted": idempotency_completed,
            "pendingTransactions": pending_transactions,
        },
        "metrics": {
            "railRequests": state.rail_requests.load(Ordering::Relaxed),
            "socketResets": state.socket_resets.load(Ordering::Relaxed),
            "sseClients": state.hub.client_count(),
        },
        "maintenance": maintenance,
        "at": crate::db::now_iso(),
    });
    Ok(AppResponse::json(if ready { 200 } else { 503 }, body))
}

fn validate_provider_json_body(request: &IncomingRequest) -> Result<(), ApiError> {
    if request.body.is_empty() {
        return Ok(());
    }
    let content_type = request
        .content_type()
        .unwrap_or("application/json")
        .to_ascii_lowercase();
    if content_type.contains("application/json") || content_type.contains("+json") {
        serde_json::from_slice::<serde_json::Value>(&request.body)
            .map_err(|_| ApiError::new(400, "INVALID_REQUEST", "Malformed JSON request body"))?;
    }
    Ok(())
}

/// Authenticates provider requests before an idempotency claim is taken, so an unauthorised
/// request can never create/block an Idempotency-Key row or reveal a cached replay.
fn provider_preauth(
    state: &AppState,
    request: &IncomingRequest,
    gateway: &str,
    rail_path: &str,
) -> Result<(), ApiError> {
    // Pre-auth only exists to reject an unauthorised request before `with_idempotency` takes a
    // key row. Without a mutation idempotency key no claim is taken, and `handle_rails`
    // authenticates before any database work, so skip the duplicate lookup on the hot path.
    let mutation = matches!(request.method.as_str(), "POST" | "PATCH" | "PUT" | "DELETE");
    let has_key = request
        .header(crate::idempotency::HEADER)
        .is_some_and(|value| !value.trim().is_empty());
    if !mutation || !has_key {
        return Ok(());
    }
    if crate::chaos::resolve_rail(gateway).is_none() {
        return Ok(());
    }
    if crate::rails::route_is_public(gateway, &request.method, rail_path) {
        return Ok(());
    }
    let body = request.json_body();
    let plane = crate::plane::resolve_provider_plane(state, &request.headers, &body)?;
    let auth_ctx = crate::provider_auth::ProviderAuthRequest {
        headers: &request.headers,
        method: &request.method,
        path: rail_path,
        query: &request.query,
        body: &body,
        raw_body: &request.raw_text(),
    };
    crate::provider_auth::authenticate_provider_request_http(state, gateway, &plane, &auth_ctx)?;
    Ok(())
}

async fn route_rails_request(
    state: &AppState,
    request: &IncomingRequest,
    gateway: &str,
    rail_path: String,
) -> Result<AppResponse, ApiError> {
    validate_provider_json_body(request)?;
    let rail_request = crate::rails::RailRequest {
        gateway_code: gateway.to_owned(),
        method: request.method.clone(),
        path: rail_path,
        query: request.query.clone(),
        headers: request.headers.clone(),
        body: request.json_body(),
        raw_body: request.raw_text(),
    };
    let response = crate::rails::handle_rails(state, &rail_request).await?;
    if response.abort {
        return Ok(AppResponse::abort());
    }
    let mut result = if let Some((content_type, bytes)) = response.raw_bytes.clone() {
        AppResponse::bytes(response.status, &content_type, bytes)
    } else {
        response.raw.clone().map_or_else(
            || AppResponse::json(response.status, response.body.clone()),
            |(content_type, body)| AppResponse::text(response.status, &content_type, body),
        )
    };
    for (name, value) in response.headers {
        result.headers.push((name, value));
    }
    if response.close_connection {
        result
            .headers
            .push(("connection".to_owned(), "close".to_owned()));
    }
    Ok(result)
}

fn snapshot_from_response(response: &AppResponse) -> crate::idempotency::Snapshot {
    let body = match &response.body {
        ResponseBody::Json(value) => value.to_string().into_bytes(),
        ResponseBody::Text(text) => text.clone().into_bytes(),
        ResponseBody::Bytes(bytes) => bytes.clone(),
        ResponseBody::Empty | ResponseBody::Sse { .. } => Vec::new(),
    };
    crate::idempotency::Snapshot {
        status: response.status,
        content_type: response.content_type.clone(),
        headers: response.headers.clone(),
        body,
    }
}

fn response_from_snapshot(snapshot: crate::idempotency::Snapshot) -> AppResponse {
    let body = if snapshot.body.is_empty() && snapshot.content_type.is_none() {
        ResponseBody::Empty
    } else {
        ResponseBody::Bytes(snapshot.body)
    };
    AppResponse {
        status: snapshot.status,
        content_type: snapshot.content_type,
        headers: snapshot.headers,
        body,
        abort: false,
    }
}

pub(crate) async fn with_idempotency<F>(
    state: &AppState,
    request: &IncomingRequest,
    scope: &str,
    endpoint: &str,
    fingerprint_path: &str,
    execution_plane: &str,
    future: F,
) -> Result<AppResponse, ApiError>
where
    F: std::future::Future<Output = Result<AppResponse, ApiError>>,
{
    let mutation = matches!(request.method.as_str(), "POST" | "PATCH" | "PUT" | "DELETE");
    let key = request
        .header(crate::idempotency::HEADER)
        .map(str::to_owned);
    let Some(key) = key.filter(|key| !key.trim().is_empty() && mutation) else {
        return future.await;
    };
    let fingerprint = crate::idempotency::request_fingerprint_with_content_type(
        &request.method,
        fingerprint_path,
        &request.query,
        request.content_type(),
        &request.body,
    );
    match crate::idempotency::begin_claim(
        &state.db,
        scope,
        endpoint,
        execution_plane,
        &key,
        &fingerprint,
        state.config.idempotency_ttl_seconds,
    )? {
        crate::idempotency::BeginOutcome::Replay(snapshot) => {
            let mut response = response_from_snapshot(snapshot);
            response
                .headers
                .push(("idempotent-replayed".to_owned(), "true".to_owned()));
            Ok(response)
        }
        crate::idempotency::BeginOutcome::Claimed(claim_id) => {
            let result = future.await;
            match result {
                Ok(response) => {
                    // Cache only successful terminal responses; errors are released so a
                    // corrected retry can execute with the same key.
                    if (200..300).contains(&response.status) && !response.is_abort() {
                        let snapshot = snapshot_from_response(&response);
                        if let Err(error) =
                            crate::idempotency::complete_claim(&state.db, &claim_id, &snapshot)
                        {
                            let _ = crate::idempotency::abort_claim(&state.db, &claim_id);
                            return Err(error);
                        }
                    } else {
                        let _ = crate::idempotency::abort_claim(&state.db, &claim_id);
                    }
                    Ok(response)
                }
                Err(error) => {
                    let _ = crate::idempotency::abort_claim(&state.db, &claim_id);
                    Err(error)
                }
            }
        }
    }
}

/// Builds the ntex `HttpResponse` for a routed request.
pub async fn ntex_dispatch(req: HttpRequest, payload: web::types::Payload) -> HttpResponse {
    let started = std::time::Instant::now();
    let Some(state) = req.app_value::<AppState>().cloned() else {
        return error_response(&ApiError::server_error());
    };
    let response = dispatch_request(&state, req, payload).await;
    state.metrics.observe(
        response.status().as_u16(),
        started.elapsed().as_secs_f64() * 1_000.0,
    );
    response
}

async fn dispatch_request(
    state: &AppState,
    req: HttpRequest,
    mut payload: web::types::Payload,
) -> HttpResponse {
    let peer = req.peer_addr().map(|address| address.ip());
    // The allowlist is a network boundary decided on the real peer, exactly like the TS
    // `peerAllowlist`: no forwarded header, trusted or not, can widen or narrow it.
    let peer_allowed = match peer {
        Some(address) => state.allowlist.allows(address),
        // No transport peer exists only in the in-process test harness; production refuses it.
        None => state.config.node_env != "production",
    };
    if !peer_allowed {
        return error_response(&ApiError::new(
            403,
            "FORBIDDEN_NETWORK",
            "This network is not allowed to reach Fake Rails",
        ));
    }
    let mut body = Vec::new();
    loop {
        match payload.recv().await {
            Some(Ok(chunk)) => {
                if body.len() + chunk.len() > state.config.max_body_bytes {
                    return error_response(&ApiError::new(
                        413,
                        "PAYLOAD_TOO_LARGE",
                        "Request body is too large",
                    ));
                }
                body.extend_from_slice(&chunk);
            }
            Some(Err(_)) => {
                return error_response(&ApiError::new(
                    400,
                    "PAYLOAD_ERROR",
                    "The request body could not be read",
                ))
            }
            None => break,
        }
    }
    let mut headers = BTreeMap::new();
    for (name, value) in req.headers() {
        if let Ok(value) = value.to_str() {
            headers.insert(name.as_str().to_ascii_lowercase(), value.to_owned());
        }
    }
    // Never trust a caller-supplied client-certificate header. Fetch the peer certificate from
    // the TLS transport, or (behind a trusted reverse proxy) accept the proxy-supplied
    // `$ssl_client_escaped_cert` header only when the TCP peer is a trusted proxy/loopback.
    headers.remove("x-fake-rails-client-cert");
    headers.remove("x-fake-rails-client-cert-der");
    headers.remove("x-ssl-client-cert");
    headers.remove("x-ssl-client-cert-der");
    let peer_trusted = match peer {
        Some(address) => state.trust_proxy.is_trusted(address, 0),
        None => state.config.node_env != "production",
    };
    let peer_der = req
        .io()
        .and_then(|io| io.query::<ntex_tls::PeerCertDer>().into_inner())
        .map(|certificate| certificate.0.to_vec());
    // Only the reverse proxy's verified client-certificate header is accepted, only when the
    // deployment explicitly enables proxy-forwarded client certificates and the TCP peer is a
    // configured trusted proxy. Callers can never spoof the legacy header or send the proxy
    // header from an untrusted network; Nginx overwrites X-Ssl-Client-Cert on its vhost.
    let proxy_der = if peer_trusted && state.config.trust_proxy_client_cert {
        req.headers()
            .get("x-ssl-client-cert")
            .and_then(|value| value.to_str().ok())
            .and_then(decode_client_certificate_header)
    } else {
        None
    };
    if let Some(der) = peer_der.or(proxy_der) {
        headers.insert(
            "x-fake-rails-client-cert-der".to_owned(),
            base64::engine::general_purpose::STANDARD.encode(der),
        );
    }
    let forwarded = forwarded_for(req.headers());
    let client_ip = peer.map(|address| state.trust_proxy.client_ip(address, forwarded.as_deref()));
    let request = IncomingRequest {
        method: req.method().as_str().to_owned(),
        path: decoded_path(req.path()),
        query: parse_query(req.query_string()),
        headers,
        body,
        peer,
        client_ip,
    };
    let response = match route(state, &request).await {
        Ok(response) => response,
        Err(error) => return error_response(&error),
    };
    if response.is_abort() {
        // TS destroys the socket before writing a response. ntex's safe API exposes the same
        // operation through the connection handle: `terminate` aborts the transport (the peer
        // observes an RST rather than a clean end of stream) and discards buffered output.
        state.observe_socket_reset();
        if let Some(io) = req.io() {
            io.terminate();
        }
        tracing::debug!(
            status = response.status,
            client = ?client_ip,
            "SOCKET_RESET_MID_STREAM: terminated the connection without a response"
        );
    }
    response.into_http(state)
}

/// Joins every `X-Forwarded-For` value the way Node does for Express (`", "`), so a duplicate
/// header cannot hide a hop from the left-most-untrusted scan.
/// Decodes a client-certificate header into raw DER. Accepts base64 DER, raw PEM, or a
/// URL-encoded PEM (what Nginx `$ssl_client_escaped_cert` produces).
fn decode_client_certificate_header(value: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let percent_decoded = crate::rails::percent_decode(trimmed);
    if let Some(pem) = [trimmed, percent_decoded.as_str()]
        .into_iter()
        .find(|candidate| candidate.contains("BEGIN CERTIFICATE"))
    {
        return decode_pem_certificate(pem);
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(trimmed.as_bytes())
        .ok()?;
    if decoded.starts_with(b"-----BEGIN CERTIFICATE") {
        return decode_pem_certificate(&String::from_utf8_lossy(&decoded));
    }
    Some(decoded)
}

fn decode_pem_certificate(pem: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let body: String = pem
        .lines()
        .filter(|line| !line.trim_start().starts_with("-----"))
        .map(str::trim)
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(body.as_bytes())
        .ok()
}

fn forwarded_for(headers: &HeaderMap) -> Option<String> {
    let values: Vec<&str> = headers
        .get_all(X_FORWARDED_FOR)
        .filter_map(|value| value.to_str().ok())
        .filter(|value| !value.trim().is_empty())
        .collect();
    if values.is_empty() {
        None
    } else {
        Some(values.join(", "))
    }
}

impl AppResponse {
    #[must_use]
    pub fn into_http(self, state: &AppState) -> HttpResponse {
        if let ResponseBody::Sse { plane } = &self.body {
            let mut builder = HttpResponse::builder(StatusCode::OK);
            builder.content_type("text/event-stream");
            for (name, value) in &self.headers {
                builder.header(name.as_str(), value.as_str());
            }
            builder.header("connection", "keep-alive");
            return builder.streaming(state.hub.subscribe_scoped(plane));
        }
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut builder = HttpResponse::builder(status);
        if self.abort {
            // When the connection handle is unavailable (the in-process test harness), the 499
            // answer is still closed rather than left keep-alive, matching the TS socket close.
            builder.force_close();
        }
        match self.body {
            ResponseBody::Json(value) => {
                builder.content_type(
                    self.content_type
                        .as_deref()
                        .unwrap_or("application/json; charset=utf-8"),
                );
                for (name, value) in &self.headers {
                    builder.header(name.as_str(), value.as_str());
                }
                builder.body(value.to_string())
            }
            ResponseBody::Text(text) => {
                builder.content_type(self.content_type.as_deref().unwrap_or("text/plain"));
                for (name, value) in &self.headers {
                    builder.header(name.as_str(), value.as_str());
                }
                builder.body(text)
            }
            ResponseBody::Bytes(bytes) => {
                builder.content_type(
                    self.content_type
                        .as_deref()
                        .unwrap_or("application/octet-stream"),
                );
                for (name, value) in &self.headers {
                    builder.header(name.as_str(), value.as_str());
                }
                builder.body(bytes)
            }
            ResponseBody::Empty => {
                for (name, value) in &self.headers {
                    builder.header(name.as_str(), value.as_str());
                }
                builder.build()
            }
            ResponseBody::Sse { .. } => builder.build(),
        }
    }
}

fn error_response(error: &ApiError) -> HttpResponse {
    let status = StatusCode::from_u16(error.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    HttpResponse::builder(status)
        .content_type("application/json; charset=utf-8")
        .body(error.body().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ntex::http::header::{HeaderName, HeaderValue};

    #[test]
    fn cidr_allowlist_matches_the_ts_matcher() {
        let allowed = CidrAllowlist::parse("127.0.0.1/32,10.0.0.0/8");
        assert!(allowed.allows("127.0.0.1".parse().expect("ip")));
        assert!(allowed.allows("::ffff:10.1.2.3".parse().expect("ip")));
        assert!(allowed.allows("::1".parse().expect("ip")));
        assert!(!allowed.allows("203.0.113.9".parse().expect("ip")));
        assert_eq!(parse_trust_proxy("loopback"), "loopback");
        assert_eq!(parse_trust_proxy("false"), "false");
        assert_eq!(parse_trust_proxy("2"), "2");
    }

    #[test]
    fn multipart_text_parts_are_parsed() {
        let body = b"--BOUND\r\nContent-Disposition: form-data; name=\"amount\"\r\n\r\n10.00\r\n--BOUND--\r\n";
        let parts = parse_multipart(body, "multipart/form-data; boundary=BOUND");
        assert_eq!(parts.get("amount"), Some(&json!("10.00")));
    }

    #[test]
    fn decoded_path_keeps_encoded_slashes_inside_a_segment() {
        assert_eq!(
            decoded_path("/rails/edfali/status/A%2FB"),
            "/rails/edfali/status/A/B"
        );
        assert_eq!(decoded_path("/"), "/");
    }

    #[test]
    fn abort_response_has_the_ts_status_without_a_body() {
        let response = AppResponse::abort();
        assert_eq!(response.status, 499);
        assert!(response.is_abort());
        assert!(matches!(response.body, ResponseBody::Empty));
        assert!(response.headers.is_empty());
    }

    #[test]
    fn repeated_forwarded_for_headers_are_joined_like_node() {
        let mut headers = HeaderMap::new();
        headers.append(
            HeaderName::from_static(X_FORWARDED_FOR),
            HeaderValue::from_static("203.0.113.9"),
        );
        headers.append(
            HeaderName::from_static(X_FORWARDED_FOR),
            HeaderValue::from_static("198.51.100.4"),
        );
        assert_eq!(
            forwarded_for(&headers).as_deref(),
            Some("203.0.113.9, 198.51.100.4")
        );
        assert_eq!(forwarded_for(&HeaderMap::new()), None);
    }
}
