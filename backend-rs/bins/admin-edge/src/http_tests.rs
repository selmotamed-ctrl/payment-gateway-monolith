//! HTTP-level tests against the real ntex app with a fake core transport.
//!
//! These port the parts of `admin-back/test/*.test.ts` that do not need a live core:
//! `admin-ui-completion` forwarding and authority guards, `security-regressions` (LAN, limits,
//! headers, byte caps), `backups` (job limiter and relay), uploads and sandbox routing.

#![cfg(test)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use bytes::Bytes;
use ntex::http::StatusCode;
use ntex::web::{self, test, App, WebAppConfig};
use pg_upstream::HeaderSet;
use serde_json::{json, Value};

use crate::client::{CoreClient, CoreRequest, CoreResponse, NodeSender, SendError};
use crate::config::Config;
use crate::dispatch;

struct Recorded {
    node: String,
    method: String,
    path: String,
    query: Vec<(String, String)>,
    headers: HeaderSet,
    body: Bytes,
}

#[derive(Default)]
struct FakeCore {
    requests: Mutex<Vec<Recorded>>,
    responses: Mutex<VecDeque<(u16, Value)>>,
    response_headers: Mutex<VecDeque<HeaderSet>>,
}

impl FakeCore {
    fn enqueue(&self, status: u16, body: Value) {
        self.enqueue_with_headers(status, body, &[]);
    }

    fn enqueue_with_headers(&self, status: u16, body: Value, headers: &[(&str, &str)]) {
        self.responses
            .lock()
            .expect("lock")
            .push_back((status, body));
        self.response_headers
            .lock()
            .expect("lock")
            .push_back(HeaderSet::from_pairs(headers));
    }

    fn requests(&self) -> Vec<Recorded> {
        let mut guard = self.requests.lock().expect("lock");
        std::mem::take(&mut *guard)
    }

    fn count(&self) -> usize {
        self.requests.lock().expect("lock").len()
    }
}

#[async_trait]
impl NodeSender for FakeCore {
    async fn send(
        &self,
        node: &str,
        request: &CoreRequest,
        _timeout: Duration,
    ) -> Result<CoreResponse, SendError> {
        let body = request.body.clone().unwrap_or_default();
        self.requests.lock().expect("lock").push(Recorded {
            node: node.to_owned(),
            method: request.method.as_str().to_owned(),
            path: request.path.clone(),
            query: request
                .query
                .iter()
                .map(|(key, value)| (key.clone(), value.as_text()))
                .collect(),
            headers: request.headers.clone(),
            body,
        });
        let (status, payload) = self
            .responses
            .lock()
            .expect("lock")
            .pop_front()
            .unwrap_or((200, json!({ "ok": true })));
        let mut headers = HeaderSet::new();
        headers.set("content-type", "application/json");
        headers.set("x-pg-served-by", "core-1");
        if let Some(extra) = self.response_headers.lock().expect("lock").pop_front() {
            for (name, value) in extra.entries() {
                headers.set(name, value);
            }
        }
        Ok(CoreResponse {
            status,
            headers,
            body: Bytes::from(serde_json::to_vec(&payload).unwrap_or_default()),
        })
    }
}

fn config(extra: &[(&str, &str)]) -> Config {
    let mut env = pg_config::Env::process()
        .with_value("CORE_BACK_URLS", "https://core-a.internal:4000")
        .with_value(
            "SANDBOX_CORE_BACK_URLS",
            "https://core-sandbox.internal:4005",
        )
        .with_value("MTLS_CLIENT_CERT_PATH", "/certs/client.pem")
        .with_value("MTLS_CLIENT_KEY_PATH", "/certs/client.key")
        .with_value("MTLS_CA_CERT_PATH", "/certs/ca.pem")
        .with_value("ADMIN_LAN_CIDRS", "127.0.0.0/8,::1/128");
    for (key, value) in extra {
        env = env.with_value(*key, *value);
    }
    Config::from_env(&env).expect("config")
}

struct Harness {
    core: Arc<FakeCore>,
    state: Arc<crate::dispatch::AppState>,
}

impl Harness {
    async fn new(extra: &[(&str, &str)]) -> Self {
        let config = Arc::new(config(extra));
        let core = Arc::new(FakeCore::default());
        let client = Arc::new(CoreClient::new(&config, core.clone()));
        let state = Arc::new(crate::dispatch::AppState::new(
            config.clone(),
            client,
            crate::routes::table(),
            crate::routes::uploads(),
        ));
        Self { core, state }
    }

    async fn call_peer(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        content_type: Option<&str>,
        body: Option<Vec<u8>>,
        peer: &str,
    ) -> ntex::http::Response {
        let app_config = WebAppConfig::new().set_value(self.state.clone());
        let app = test::init_service(
            App::new()
                .with_config(app_config)
                .service(web::resource("/{tail}*").to(dispatch::handle)),
        )
        .await;
        let mut request = test::TestRequest::get()
            .method(ntex::http::Method::from_bytes(method.as_bytes()).expect("method"))
            .uri(uri)
            .peer_addr(peer.parse().expect("peer"))
            .header("x-request-id", "req-test-1");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        if let Some(content_type) = content_type {
            request = request.header("content-type", content_type);
        }
        if let Some(body) = body {
            request = request.payload(body);
        }
        test::call_service(&app, request.to_request()).await
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        content_type: Option<&str>,
        body: Option<Vec<u8>>,
    ) -> ntex::http::Response {
        self.call_peer(method, uri, token, content_type, body, "127.0.0.1:5555")
            .await
    }

    async fn call_headers(
        &self,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: Option<Vec<u8>>,
    ) -> ntex::http::Response {
        let app_config = WebAppConfig::new().set_value(self.state.clone());
        let app = test::init_service(
            App::new()
                .with_config(app_config)
                .service(web::resource("/{tail}*").to(dispatch::handle)),
        )
        .await;
        let mut request = test::TestRequest::get()
            .method(ntex::http::Method::from_bytes(method.as_bytes()).expect("method"))
            .uri(uri)
            .peer_addr("127.0.0.1:5555".parse().expect("peer"))
            .header("x-request-id", "req-test-1");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Some(body) = body {
            request = request.payload(body);
        }
        test::call_service(&app, request.to_request()).await
    }

    /// A request with no caller headers at all (no `x-request-id`).
    async fn call_bare(&self, method: &str, uri: &str) -> ntex::http::Response {
        let app_config = WebAppConfig::new().set_value(self.state.clone());
        let app = test::init_service(
            App::new()
                .with_config(app_config)
                .service(web::resource("/{tail}*").to(dispatch::handle)),
        )
        .await;
        let request = test::TestRequest::get()
            .method(ntex::http::Method::from_bytes(method.as_bytes()).expect("method"))
            .uri(uri)
            .peer_addr("127.0.0.1:5555".parse().expect("peer"));
        test::call_service(&app, request.to_request()).await
    }

    async fn json(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Value,
    ) -> (StatusCode, Value) {
        let response = self
            .call(
                method,
                uri,
                token,
                Some("application/json"),
                Some(serde_json::to_vec(&body).expect("json")),
            )
            .await;
        let status = response.status();
        let bytes = test::read_body(response).await;
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }
}

fn token(claims: Value) -> String {
    let header = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(json!({"alg":"HS256","typ":"JWT"}).to_string());
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.to_string());
    format!("{header}.{payload}.{}", "A".repeat(43))
}

fn staff() -> String {
    token(json!({
        "typ":"session","iss":"payment-gateway-core","aud":"payment-gateway-admin",
        "sub":"u-1","role":"SECURITY_ADMIN",
        "authorities":[
            "merchant:read","merchant:write","gateway:read","gateway:write","security:read",
            "security:write","settings:read","settings:write","finance:read","finance:write",
            "reconciliation:read","reconciliation:write","kyb:read","kyb:write",
            "user:read","user:write","approval:read","approval:check","case:read","case:write",
            "operator:read","operator:write","attempt:read","attempt:inquire","dispute:read",
            "dispute:write","cashout:read","cashout:review","commission:read","commission:write",
            "velocity:read","velocity:write","credential:read","credential:write",
            "system:storage:read","system:storage:admin","system:storage:legal-hold","report_engine:author",
            "report_engine:run","report:review","report:approve","aml:read","aml:write"
        ],
        "exp": 4_102_444_800u64
    }))
}

fn scoped(authorities: &[&str]) -> String {
    token(json!({
        "typ":"session","iss":"payment-gateway-core","aud":"payment-gateway-admin",
        "sub":"u-scoped","role":"SUPPORT","authorities":authorities,
        "exp": 4_102_444_800u64
    }))
}

fn expired() -> String {
    token(json!({
        "typ":"session","iss":"payment-gateway-core","aud":"payment-gateway-admin",
        "sub":"u-1","role":"SECURITY_ADMIN","authorities":["*"],"exp":1
    }))
}

async fn body_text(response: ntex::http::Response) -> String {
    String::from_utf8_lossy(&test::read_body(response).await).to_string()
}

fn header_of(response: &ntex::http::Response, name: &str) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

#[ntex::test]
async fn health_and_security_headers() {
    let harness = Harness::new(&[]).await;
    let response = harness.call("GET", "/health", None, None, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("x-content-type-options")
            .and_then(|value| value.to_str().ok()),
        Some("nosniff")
    );
    // Chapter 2 §2: the resolved id is echoed on every response, exactly once.
    assert_eq!(
        header_of(&response, "x-request-id").as_deref(),
        Some("req-test-1")
    );
    assert_eq!(response.headers().get_all("x-request-id").count(), 1);
    let body = body_text(response).await;
    assert!(body.contains("\"service\":\"admin-back\""));
    assert!(body.contains("\"impl\":\"rust\""));
}

#[ntex::test]
async fn request_id_is_generated_when_absent_and_echoed_once() {
    let harness = Harness::new(&[]).await;
    let response = harness.call_bare("GET", "/health").await;
    assert_eq!(response.status(), StatusCode::OK);
    let generated = header_of(&response, "x-request-id").expect("generated id");
    assert_eq!(generated.len(), 36, "a UUIDv4 when the caller sends none");
    assert_eq!(response.headers().get_all("x-request-id").count(), 1);
}

#[ntex::test]
async fn core_rate_limit_headers_survive_the_error_mapping() {
    let harness = Harness::new(&[]).await;
    harness.core.enqueue_with_headers(
        429,
        json!({"code":"CORE_RATE_LIMITED","message":"slow down"}),
        &[
            ("retry-after", "30"),
            ("ratelimit-limit", "10"),
            ("ratelimit-remaining", "0"),
        ],
    );
    let response = harness
        .call("GET", "/api/v1/admin/wallets", Some(&staff()), None, None)
        .await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(header_of(&response, "retry-after").as_deref(), Some("30"));
    assert_eq!(
        header_of(&response, "ratelimit-limit").as_deref(),
        Some("10")
    );
    assert_eq!(response.headers().get_all("retry-after").count(), 1);
    // The error envelope is still the edge envelope.
    let body: Value = serde_json::from_slice(&test::read_body(response).await).expect("json");
    assert_eq!(body["code"], json!("CORE_RATE_LIMITED"));
}

#[ntex::test]
async fn lan_guard_refuses_non_private_peers_before_auth() {
    let harness = Harness::new(&[]).await;
    let response = harness
        .call_peer(
            "GET",
            "/api/v1/admin/wallets",
            None,
            None,
            None,
            "8.8.8.8:1234",
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body: Value = serde_json::from_slice(&test::read_body(response).await).expect("json");
    assert_eq!(body["code"], "ADMIN_LAN_ONLY");
    assert_eq!(body["details"]["clientIp"], "8.8.8.8");
}

#[ntex::test]
async fn session_and_authority_hints_fail_closed() {
    let harness = Harness::new(&[]).await;
    let (status, body) = harness
        .json("GET", "/api/v1/admin/wallets", None, json!({}))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "AUTH_REQUIRED");

    let (status, body) = harness
        .json("GET", "/api/v1/admin/wallets", Some(&expired()), json!({}))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "AUTH_INVALID");
    assert_eq!(harness.core.count(), 0);

    let token = scoped(&["user:read"]);
    let (status, body) = harness
        .json("GET", "/api/v1/admin/wallets", Some(&token), json!({}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "EDGE_AUTHORITY_DENIED");
    assert_eq!(harness.core.count(), 0);

    let token = scoped(&["merchant:read"]);
    let (status, _) = harness
        .json(
            "GET",
            "/api/v1/admin/wallets?page=2",
            Some(&token),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(core[0].method, "GET");
    assert_eq!(core[0].path, "/internal/admin/wallets");
    assert_eq!(core[0].query, vec![("page".to_owned(), "2".to_owned())]);
    assert_eq!(core[0].headers.get("x-real-client-ip"), Some("127.0.0.1"));
    assert_eq!(core[0].headers.get("x-edge-service"), Some("admin-back"));
}

#[ntex::test]
async fn configured_authority_hints_can_only_restrict() {
    let harness = Harness::new(&[("ADMIN_AUTHORITY_HINTS", "security:read")]).await;
    let token = staff();
    let (status, body) = harness
        .json("GET", "/api/v1/admin/wallets", Some(&token), json!({}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "EDGE_AUTHORITY_DENIED");
}

#[ntex::test]
async fn protected_reads_are_forwarded_and_core_errors_are_mapped() {
    let harness = Harness::new(&[]).await;
    harness.core.enqueue(
        409,
        json!({"code":"CONFLICT","message":"nope","reference":"core-ref","details":{"x":1}}),
    );
    let (status, body) = harness
        .json(
            "GET",
            "/api/v1/admin/wallets/0192f6a0-1111-7111-8111-111111111111",
            Some(&staff()),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "CONFLICT");
    assert_eq!(body["reference"], "core-ref");
    assert_eq!(body["details"]["x"], 1);
}

#[ntex::test]
async fn unknown_route_is_a_404_with_the_express_body() {
    let harness = Harness::new(&[]).await;
    let (status, body) = harness
        .json("GET", "/api/v1/admin/nope", Some(&staff()), json!({}))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "NOT_FOUND");
    assert_eq!(body["message"], "No route matches GET /api/v1/admin/nope");
    assert_eq!(harness.core.count(), 0);
}

#[ntex::test]
async fn strict_schemas_reject_unknown_keys_before_core() {
    let harness = Harness::new(&[]).await;
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/gateways",
            Some(&staff()),
            json!({"code":"edfali","name":"Edfali","surprise":true}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "VALIDATION_FAILED");
    assert_eq!(body["details"][0]["code"], "unrecognized_keys");
    assert_eq!(harness.core.count(), 0);
}

#[ntex::test]
async fn contract_translation_reaches_core_with_canonical_fields() {
    let harness = Harness::new(&[]).await;
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/gateways",
            Some(&staff()),
            json!({"code":"Edfali","name":"Edfali","category":"bank","aliases":["Edfali"]}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let core = harness.core.requests();
    let body: Value = serde_json::from_slice(&core[0].body).expect("json");
    assert_eq!(body["code"], "edfali");
    assert_eq!(body["operator"], "bank");
    assert_eq!(body["kind"], "DIRECT");
}

#[ntex::test]
async fn report_engine_prefix_accepts_more_than_four_megabytes() {
    let harness = Harness::new(&[]).await;
    let big = "x".repeat(4 * 1024 * 1024 + 1000);
    let response = harness
        .call(
            "POST",
            "/api/v1/admin/report-engine/specs/verify",
            Some(&staff()),
            Some("application/json"),
            Some(serde_json::to_vec(&json!({ "specJson": big })).expect("json")),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert!(core[0].body.len() > 4 * 1024 * 1024);

    // The same size on a normal route is refused with 413.
    let big = "x".repeat(4 * 1024 * 1024 + 1000);
    let response = harness
        .call(
            "POST",
            "/api/v1/admin/gateways/spec-verify",
            Some(&staff()),
            Some("application/json"),
            Some(serde_json::to_vec(&json!({ "spec": big })).expect("json")),
        )
        .await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body: Value = serde_json::from_slice(&test::read_body(response).await).expect("json");
    assert_eq!(body["code"], "PAYLOAD_TOO_LARGE");
}

#[ntex::test]
async fn malformed_json_is_a_400_bad_request() {
    let harness = Harness::new(&[]).await;
    let response = harness
        .call(
            "POST",
            "/api/v1/admin/gateways",
            Some(&staff()),
            Some("application/json"),
            Some(b"{not json".to_vec()),
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_slice(&test::read_body(response).await).expect("json");
    assert_eq!(body["code"], "BAD_REQUEST");
}

#[ntex::test]
async fn admin_rate_limit_is_enforced() {
    let harness = Harness::new(&[("ADMIN_RATE_LIMIT_MAX", "2")]).await;
    for _ in 0..2 {
        let (status, _) = harness
            .json("GET", "/api/v1/admin/wallets", Some(&staff()), json!({}))
            .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, body) = harness
        .json("GET", "/api/v1/admin/wallets", Some(&staff()), json!({}))
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], "RATE_LIMITED");
}

#[ntex::test]
async fn admin_rate_limit_groups_ipv6_clients_by_56() {
    // `rateLimitKey` keys every limiter on `ipKeyGenerator(ip)`: IPv4 exact, IPv6 grouped by
    // /56, so rotating host addresses inside one prefix cannot multiply the budget.
    let harness = Harness::new(&[
        ("ADMIN_LAN_CIDRS", "127.0.0.0/8,::1/128,2001:db8::/32"),
        ("ADMIN_RATE_LIMIT_MAX", "2"),
    ])
    .await;
    let auth = staff();
    let uri = "/api/v1/admin/wallets";
    // Two different hosts inside one /56 share the budget.
    for peer in [
        "[2001:db8:abcd:1201::1]:5555",
        "[2001:db8:abcd:12ff::9]:5555",
    ] {
        let response = harness
            .call_peer("GET", uri, Some(&auth), None, None, peer)
            .await;
        assert_ne!(response.status(), StatusCode::TOO_MANY_REQUESTS, "{peer}");
    }
    let refused = harness
        .call_peer(
            "GET",
            uri,
            Some(&auth),
            None,
            None,
            "[2001:db8:abcd:12aa::7]:5555",
        )
        .await;
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    // A different /56 keeps its own budget.
    let other_prefix = harness
        .call_peer(
            "GET",
            uri,
            Some(&auth),
            None,
            None,
            "[2001:db8:abcd:1301::1]:5555",
        )
        .await;
    assert_ne!(other_prefix.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[ntex::test]
async fn admin_rate_limit_refusals_carry_the_draft6_headers() {
    // `express-rate-limit` with `standardHeaders: true` (normalised to `draft-6`).
    let harness = Harness::new(&[("ADMIN_RATE_LIMIT_MAX", "1")]).await;
    let auth = staff();
    let first = harness
        .call("GET", "/api/v1/admin/wallets", Some(&auth), None, None)
        .await;
    assert_ne!(first.status(), StatusCode::TOO_MANY_REQUESTS);
    let refused = harness
        .call("GET", "/api/v1/admin/wallets", Some(&auth), None, None)
        .await;
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        header_of(&refused, "ratelimit-policy").as_deref(),
        Some("1;w=60")
    );
    assert_eq!(header_of(&refused, "ratelimit-limit").as_deref(), Some("1"));
    assert_eq!(
        header_of(&refused, "ratelimit-remaining").as_deref(),
        Some("0")
    );
    assert!(header_of(&refused, "ratelimit-reset").is_some());
    assert!(header_of(&refused, "retry-after").is_some());
}

#[ntex::test]
async fn auth_rate_limit_refusals_carry_the_draft6_headers() {
    let harness = Harness::new(&[
        ("AUTH_RATE_LIMIT_MAX", "1"),
        ("AUTH_RATE_LIMIT_WINDOW_MS", "900000"),
    ])
    .await;
    let login =
        serde_json::to_vec(&json!({"identifier":"ops@example.com","password":"wrong-password"}))
            .expect("json");
    let first = harness
        .call(
            "POST",
            "/api/v1/admin/auth/login",
            None,
            Some("application/json"),
            Some(login.clone()),
        )
        .await;
    assert_ne!(first.status(), StatusCode::TOO_MANY_REQUESTS);
    let refused = harness
        .call(
            "POST",
            "/api/v1/admin/auth/login",
            None,
            Some("application/json"),
            Some(login),
        )
        .await;
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    // `AUTH_RATE_LIMIT_WINDOW_MS` is 15 minutes, so the policy window is 900 s.
    assert_eq!(
        header_of(&refused, "ratelimit-policy").as_deref(),
        Some("1;w=900")
    );
    assert_eq!(header_of(&refused, "ratelimit-limit").as_deref(), Some("1"));
    assert!(header_of(&refused, "retry-after").is_some());
}

#[ntex::test]
async fn the_session_read_is_outside_the_login_limiter() {
    // The portal calls `GET /auth/me` on every page load; with a login budget of one it must
    // still answer, while a second login attempt is refused.
    let harness = Harness::new(&[("AUTH_RATE_LIMIT_MAX", "1")]).await;
    let token = staff();
    for _ in 0..5 {
        harness.core.enqueue(200, json!({"id":"u-1"}));
        let response = harness
            .call("GET", "/api/v1/admin/auth/me", Some(&token), None, None)
            .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let login =
        serde_json::to_vec(&json!({"identifier":"ops@example.com","password":"wrong-password"}))
            .expect("json");
    let first = harness
        .call(
            "POST",
            "/api/v1/admin/auth/login",
            None,
            Some("application/json"),
            Some(login.clone()),
        )
        .await;
    assert_ne!(first.status(), StatusCode::TOO_MANY_REQUESTS);
    let refused = harness
        .call(
            "POST",
            "/api/v1/admin/auth/login",
            None,
            Some("application/json"),
            Some(login),
        )
        .await;
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[ntex::test]
async fn auth_limit_counts_failures_only() {
    let harness = Harness::new(&[("AUTH_RATE_LIMIT_MAX", "2")]).await;
    harness
        .core
        .enqueue(401, json!({"code":"INVALID_CREDENTIALS","message":"nope"}));
    harness
        .core
        .enqueue(401, json!({"code":"INVALID_CREDENTIALS","message":"nope"}));
    let login = json!({"identifier":"admin@example.com","password":"Password123!"});
    let (status, _) = harness
        .json("POST", "/api/v1/admin/auth/login", None, login.clone())
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = harness
        .json("POST", "/api/v1/admin/auth/login", None, login.clone())
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // Two failures consumed the per-address budget for a limit of two.
    let (status, body) = harness
        .json("POST", "/api/v1/admin/auth/login", None, login)
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], "RATE_LIMITED");
}

#[ntex::test]
async fn backup_jobs_have_their_own_limiter_and_relay_status() {
    let harness = Harness::new(&[("BACKUP_JOB_RATE_LIMIT_MAX", "2")]).await;
    harness
        .core
        .enqueue(202, json!({"jobId":"job-1","status":"QUEUED"}));
    let trigger = json!({"target":"all","kind":"full"});
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/system/backups/trigger",
            Some(&staff()),
            trigger.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["jobId"], "job-1");
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/system/backups/trigger",
            Some(&staff()),
            trigger.clone(),
        )
        .await;
    assert!(status.is_success());
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/system/backups/trigger",
            Some(&staff()),
            trigger,
        )
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], "RATE_LIMITED");
}

#[ntex::test]
async fn sandbox_requests_use_the_sandbox_pool_and_rewrite_the_path() {
    let harness = Harness::new(&[]).await;
    let merchant = "0192f6a0-1111-7111-8111-111111111111";
    let (status, _) = harness
        .json(
            "POST",
            &format!("/api/v1/admin/sandbox/merchants/{merchant}/seed"),
            Some(&staff()),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(core[0].node, "https://core-sandbox.internal:4005");
    assert_eq!(core[0].path, "/internal/sandbox/merchant/seed-demo");
    assert_eq!(
        core[0].query,
        vec![("merchantId".to_owned(), merchant.to_owned())]
    );
    assert_eq!(core[0].headers.get("x-execution-plane"), Some("SANDBOX"));
    assert_eq!(core[0].headers.get("x-sandbox-proxy"), Some("admin-back"));
}

/// `admin-back/api/sandboxProxy.ts` builds the forwarded headers with three spreads in the order
/// body → query → header; the LAST spread wins, so the caller header overrides the query value
/// and the query value overrides the body field.
#[ntex::test]
async fn sandbox_merchant_selector_prefers_header_then_query_then_body() {
    let harness = Harness::new(&[]).await;
    let auth = format!("Bearer {}", staff());
    let from_body = "0192f6a0-1111-7111-8111-111111111111";
    let from_query = "0192f6a0-2222-7222-8222-222222222222";
    let from_header = "0192f6a0-3333-7333-8333-333333333333";
    let uri = format!("/api/v1/admin/sandbox/merchants?merchantId={from_query}");
    let payload = serde_json::to_vec(&json!({ "merchantId": from_body })).expect("json");

    let headers = [
        ("authorization", auth.as_str()),
        ("content-type", "application/json"),
        ("x-sandbox-merchant-id", from_header),
    ];
    let response = harness
        .call_headers("POST", &uri, &headers, Some(payload.clone()))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(
        core[0].headers.get("x-sandbox-merchant-id"),
        Some(from_header)
    );

    // Without the caller header the query value wins over the body field.
    let headers = [
        ("authorization", auth.as_str()),
        ("content-type", "application/json"),
    ];
    let response = harness
        .call_headers("POST", &uri, &headers, Some(payload.clone()))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(
        core[0].headers.get("x-sandbox-merchant-id"),
        Some(from_query)
    );

    // With neither a header nor a query value the body field is used.
    let response = harness
        .call_headers(
            "POST",
            "/api/v1/admin/sandbox/merchants",
            &headers,
            Some(payload),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(
        core[0].headers.get("x-sandbox-merchant-id"),
        Some(from_body)
    );
}

#[ntex::test]
async fn sandbox_repeated_prefix_is_not_collapsed() {
    let harness = Harness::new(&[]).await;
    let auth = format!("Bearer {}", staff());
    let headers = [
        ("authorization", auth.as_str()),
        ("content-type", "application/json"),
    ];
    let response = harness
        .call_headers(
            "POST",
            "/api/v1/admin/sandbox/sandbox/reset",
            &headers,
            Some(b"{}".to_vec()),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(core[0].path, "/internal/sandbox/admin/sandbox/reset");

    let response = harness
        .call_headers(
            "POST",
            "/api/v1/admin/sandbox/sandbox/mirror/approvals/bulk-reject",
            &headers,
            Some(b"{}".to_vec()),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(
        core[0].path,
        "/internal/sandbox/admin/sandbox/mirror/approvals/bulk-reject"
    );
}

#[ntex::test]
async fn sandbox_pinned_merchant_cannot_be_overridden_by_query_or_header() {
    let harness = Harness::new(&[]).await;
    let auth = format!("Bearer {}", staff());
    let pinned = "0192f6a0-1111-7111-8111-111111111111";
    let injected = "0192f6a0-2222-7222-8222-222222222222";
    let uri = format!("/api/v1/admin/sandbox/merchants/{pinned}/seed?merchantId={injected}");
    let headers = [
        ("authorization", auth.as_str()),
        ("content-type", "application/json"),
    ];
    let response = harness
        .call_headers("POST", &uri, &headers, Some(b"{}".to_vec()))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(
        core[0].query,
        vec![("merchantId".to_owned(), pinned.to_owned())]
    );
    assert_eq!(core[0].headers.get("x-sandbox-merchant-id"), Some(pinned));

    let bad_header = [
        ("authorization", auth.as_str()),
        ("content-type", "application/json"),
        ("x-sandbox-merchant-id", injected),
    ];
    let mismatch = harness
        .call_headers("POST", &uri, &bad_header, Some(b"{}".to_vec()))
        .await;
    assert_eq!(mismatch.status(), StatusCode::BAD_REQUEST);
    let non_uuid = [
        ("authorization", auth.as_str()),
        ("content-type", "application/json"),
        ("x-sandbox-merchant-id", "not-a-uuid"),
    ];
    let invalid = harness
        .call_headers(
            "POST",
            "/api/v1/admin/sandbox/merchants",
            &non_uuid,
            Some(b"{}".to_vec()),
        )
        .await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
}

/// The TS mirror branch sends only `x-execution-plane`/`x-sandbox-proxy`; the merchant selector
/// belongs to the control (non-mirror) branch only.
#[ntex::test]
async fn sandbox_mirror_never_forwards_the_merchant_selector() {
    let harness = Harness::new(&[]).await;
    let auth = format!("Bearer {}", staff());
    let headers = [
        ("authorization", auth.as_str()),
        (
            "x-sandbox-merchant-id",
            "0192f6a0-3333-7333-8333-333333333333",
        ),
    ];
    let response = harness
        .call_headers(
            "GET",
            "/api/v1/admin/sandbox/mirror/merchants?merchantId=0192f6a0-2222-7222-8222-222222222222",
            &headers,
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(core[0].path, "/internal/admin/merchants");
    assert_eq!(core[0].headers.get("x-execution-plane"), Some("SANDBOX"));
    assert_eq!(core[0].headers.get("x-sandbox-proxy"), Some("admin-back"));
    assert_eq!(core[0].headers.get("x-sandbox-merchant-id"), None);
}

#[ntex::test]
async fn sandbox_mirror_relays_the_core_response() {
    let harness = Harness::new(&[]).await;
    harness
        .core
        .enqueue(404, json!({"code":"NOT_FOUND","message":"missing"}));
    let (status, body) = harness
        .json(
            "GET",
            "/api/v1/admin/sandbox/mirror/reconciliation/runs/summary",
            Some(&staff()),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "NOT_FOUND");
    let core = harness.core.requests();
    assert_eq!(core[0].path, "/internal/admin/reconciliation/summary");
    assert_eq!(core[0].node, "https://core-sandbox.internal:4005");
}

#[ntex::test]
async fn sandbox_without_a_node_fails_closed() {
    let env = pg_config::Env::process()
        .with_value("CORE_BACK_URL", "https://core-a.internal:4000")
        .with_value("MTLS_CLIENT_CERT_PATH", "/certs/client.pem")
        .with_value("MTLS_CLIENT_KEY_PATH", "/certs/client.key")
        .with_value("MTLS_CA_CERT_PATH", "/certs/ca.pem")
        .with_value("ADMIN_LAN_CIDRS", "127.0.0.0/8");
    let config = Arc::new(Config::from_env(&env).expect("config"));
    let core = Arc::new(FakeCore::default());
    let client = Arc::new(CoreClient::new(&config, core.clone()));
    let state = Arc::new(crate::dispatch::AppState::new(
        config,
        client,
        crate::routes::table(),
        crate::routes::uploads(),
    ));
    let app_config = WebAppConfig::new().set_value(state);
    let app = test::init_service(
        App::new()
            .with_config(app_config)
            .service(web::resource("/{tail}*").to(crate::dispatch::handle)),
    )
    .await;
    let request = test::TestRequest::get()
        .uri("/api/v1/admin/sandbox/overview")
        .peer_addr("127.0.0.1:5555".parse().expect("peer"))
        .header("authorization", format!("Bearer {}", staff()))
        .to_request();
    let response = test::call_service(&app, request).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value = serde_json::from_slice(&test::read_body(response).await).expect("json");
    assert_eq!(body["code"], "SANDBOX_NODE_UNAVAILABLE");
}

fn multipart(
    boundary: &str,
    fields: &[(&str, &str)],
    file: Option<(&str, &str, &[u8])>,
) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    if let Some((field, filename, content)) = file {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: application/pdf\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(content);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

#[ntex::test]
async fn multipart_upload_forwards_x_upload_headers_and_raw_bytes() {
    let harness = Harness::new(&[]).await;
    let id = "0192f6a0-1111-7111-8111-111111111111";
    let body = multipart(
        "edge",
        &[("label", "bank letter")],
        Some(("file", "evidence.pdf", b"%PDF-1.7\nbody")),
    );
    let response = harness
        .call(
            "POST",
            &format!("/api/v1/admin/disputes/{id}/attachments"),
            Some(&staff()),
            Some("multipart/form-data; boundary=edge"),
            Some(body),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let core = harness.core.requests();
    assert_eq!(
        core[0].path,
        format!("/internal/admin/disputes/{id}/attachments")
    );
    assert_eq!(&core[0].body[..], b"%PDF-1.7\nbody");
    assert_eq!(
        core[0].headers.get("x-upload-content-type"),
        Some("application/pdf")
    );
    assert_eq!(core[0].headers.get("x-upload-size"), Some("13"));
    assert!(core[0].headers.get("x-upload-sha256").is_some());
    assert_eq!(
        core[0].headers.get("x-upload-filename"),
        Some("evidence.pdf")
    );
    let metadata = core[0].headers.get("x-upload-metadata").expect("metadata");
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(metadata)
        .expect("base64");
    let metadata: Value = serde_json::from_slice(&decoded).expect("json");
    assert_eq!(metadata["label"], "bank letter");
}

#[ntex::test]
async fn multipart_upload_rejects_a_mismatched_signature() {
    let harness = Harness::new(&[]).await;
    let id = "0192f6a0-1111-7111-8111-111111111111";
    let body = multipart("edge", &[], Some(("file", "evidence.pdf", b"just text")));
    let response = harness
        .call(
            "POST",
            &format!("/api/v1/admin/disputes/{id}/attachments"),
            Some(&staff()),
            Some("multipart/form-data; boundary=edge"),
            Some(body),
        )
        .await;
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let payload: Value = serde_json::from_slice(&test::read_body(response).await).expect("json");
    assert_eq!(payload["code"], "UPLOAD_SIGNATURE_MISMATCH");
    assert_eq!(harness.core.count(), 0);
}

#[ntex::test]
async fn upload_limiter_and_declared_length_are_enforced() {
    let harness = Harness::new(&[("UPLOAD_RATE_LIMIT_MAX", "1")]).await;
    let id = "0192f6a0-1111-7111-8111-111111111111";
    let body = multipart("edge", &[], Some(("file", "a.pdf", b"%PDF-1.7")));
    let first = harness
        .call(
            "POST",
            &format!("/api/v1/admin/disputes/{id}/attachments"),
            Some(&staff()),
            Some("multipart/form-data; boundary=edge"),
            Some(body.clone()),
        )
        .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let second = harness
        .call(
            "POST",
            &format!("/api/v1/admin/disputes/{id}/attachments"),
            Some(&staff()),
            Some("multipart/form-data; boundary=edge"),
            Some(body),
        )
        .await;
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
    let payload: Value = serde_json::from_slice(&test::read_body(second).await).expect("json");
    assert_eq!(payload["code"], "RATE_LIMITED");
}

#[ntex::test]
async fn cookie_mode_moves_the_token_and_requires_csrf() {
    let harness = Harness::new(&[
        ("SESSION_COOKIE_MODE", "true"),
        ("SESSION_COOKIE_SECURE", "false"),
    ])
    .await;
    let session = staff();
    harness.core.enqueue(200, json!({"token": session}));
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/auth/login",
            None,
            json!({"identifier":"admin@example.com","password":"Password123!"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["sessionCookie"], true);
    assert!(body.get("token").is_none());

    // A cookie-authenticated write without x-pg-csrf is refused.
    let cookie = format!("pg_admin_session={session}");
    let body = serde_json::to_vec(&json!({"status":"FROZEN","reason":"suspicious activity"}))
        .expect("json");
    let response = harness
        .call_headers(
            "POST",
            "/api/v1/admin/wallets/0192f6a0-1111-7111-8111-111111111111/status",
            &[
                ("cookie", cookie.as_str()),
                ("content-type", "application/json"),
            ],
            Some(body.clone()),
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let payload: Value = serde_json::from_slice(&test::read_body(response).await).expect("json");
    assert_eq!(payload["code"], "CSRF_HEADER_REQUIRED");

    let response = harness
        .call_headers(
            "POST",
            "/api/v1/admin/wallets/0192f6a0-1111-7111-8111-111111111111/status",
            &[
                ("cookie", cookie.as_str()),
                ("x-pg-csrf", &pg_edge::session_csrf_token(&session)),
                ("content-type", "application/json"),
            ],
            Some(body),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    let expected = format!("Bearer {session}");
    assert_eq!(
        core.last()
            .and_then(|request| request.headers.get("authorization")),
        Some(expected.as_str())
    );
}

#[ntex::test]
async fn cors_is_only_emitted_for_an_allowed_origin() {
    let harness = Harness::new(&[("CORS_ALLOWED_ORIGINS", "https://admin.example.com")]).await;
    let response = harness
        .call_headers(
            "GET",
            "/health",
            &[("origin", "https://admin.example.com")],
            None,
        )
        .await;
    assert_eq!(
        response
            .headers()
            .get("access-control-allow-origin")
            .and_then(|value| value.to_str().ok()),
        Some("https://admin.example.com")
    );
    let response = harness
        .call_headers(
            "GET",
            "/health",
            &[("origin", "https://evil.example.com")],
            None,
        )
        .await;
    assert!(response
        .headers()
        .get("access-control-allow-origin")
        .is_none());
}

#[ntex::test]
async fn min_lsn_is_validated_before_core() {
    let harness = Harness::new(&[]).await;
    let authorization = format!("Bearer {}", staff());
    let response = harness
        .call_headers(
            "GET",
            "/api/v1/admin/wallets",
            &[
                ("authorization", authorization.as_str()),
                ("x-pg-min-lsn", "not-an-lsn"),
            ],
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_slice(&test::read_body(response).await).expect("json");
    assert_eq!(body["code"], "INVALID_MIN_LSN");
    assert_eq!(harness.core.count(), 0);
}

#[ntex::test]
async fn academy_team_view_is_security_admin_only() {
    let harness = Harness::new(&[]).await;
    let (status, body) = harness
        .json(
            "GET",
            "/api/v1/admin/academy/team",
            Some(&scoped(&["user:read"])),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "ACADEMY_TEAM_FORBIDDEN");
}

#[ntex::test]
async fn relay_status_is_preserved_and_declared_status_wins_otherwise() {
    let harness = Harness::new(&[]).await;
    harness
        .core
        .enqueue(202, json!({"state":"PENDING_APPROVAL"}));
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/wallets/0192f6a0-1111-7111-8111-111111111111/status",
            Some(&staff()),
            json!({"status":"ACTIVE","reason":"restore access for merchant"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/users",
            Some(&staff()),
            json!({"email":"new@example.com","role":"OPERATOR"}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
}

#[ntex::test]
async fn trusted_proxy_headers_are_honoured_only_from_a_trusted_peer() {
    let harness = Harness::new(&[("ADMIN_LAN_CIDRS", "127.0.0.0/8,::1/128,10.0.0.0/8")]).await;
    // 127.0.0.1 is a trusted proxy by default; its x-real-ip is the client address.
    let authorization = format!("Bearer {}", staff());
    let response = harness
        .call_headers(
            "GET",
            "/api/v1/admin/wallets",
            &[
                ("authorization", authorization.as_str()),
                ("x-real-ip", "10.5.6.7"),
            ],
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(core[0].headers.get("x-real-client-ip"), Some("10.5.6.7"));
}

#[ntex::test]
async fn bulk_approval_reject_aggregates_per_subject_results() {
    let harness = Harness::new(&[]).await;
    harness.core.enqueue(200, json!({"state":"REJECTED"}));
    harness
        .core
        .enqueue(409, json!({"code":"CONFLICT","message":"already decided"}));
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/approvals/bulk-reject",
            Some(&staff()),
            json!({"approvalIds":["a1","a2"],"reason":"missing evidence"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["requested"], 2);
    assert_eq!(body["rejected"], 1);
    assert_eq!(body["failed"], 1);
    assert_eq!(body["results"][0]["status"], "REJECTED");
    assert_eq!(body["results"][1]["status"], "FAILED");
    assert_eq!(body["results"][1]["httpStatus"], 409);
}

#[ntex::test]
async fn bulk_user_patch_fans_out_and_reports_202() {
    let harness = Harness::new(&[]).await;
    harness
        .core
        .enqueue(200, json!({"id":"u1","status":"SUSPENDED"}));
    harness.core.enqueue(202, json!({"approvalId":"a1"}));
    let (status, body) = harness
        .json(
            "PATCH",
            "/api/v1/admin/users",
            Some(&staff()),
            json!({"userIds":["u1","u2"],"status":"SUSPENDED","reason":"security review"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body.as_array().map(Vec::len), Some(2));
    let core = harness.core.requests();
    assert_eq!(core.len(), 2);
    let first: Value = serde_json::from_slice(&core[0].body).expect("json");
    assert_eq!(first["id"], "u1");
    assert_eq!(first["status"], "SUSPENDED");
    assert_eq!(first["authoritiesMap"], Value::Null);
    assert_eq!(first["role"], Value::Null);
}

#[ntex::test]
async fn search_is_limited_per_session() {
    let harness = Harness::new(&[]).await;
    for _ in 0..120 {
        let (status, _) = harness
            .json(
                "POST",
                "/api/v1/admin/search",
                Some(&staff()),
                json!({"query":"merchant"}),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/search",
            Some(&staff()),
            json!({"query":"merchant"}),
        )
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], "SEARCH_RATE_LIMITED");
    assert!(body["retryAfterSec"].as_u64().unwrap_or(0) >= 1);
}

#[ntex::test]
async fn report_engine_declared_length_above_24_mb_is_refused() {
    let harness = Harness::new(&[]).await;
    let authorization = format!("Bearer {}", staff());
    let response = harness
        .call_headers(
            "POST",
            "/api/v1/admin/report-engine/specs/verify",
            &[
                ("authorization", authorization.as_str()),
                ("content-type", "application/json"),
                ("content-length", "25165825"),
            ],
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(harness.core.count(), 0);
}

#[ntex::test]
async fn head_is_served_from_the_get_route() {
    let harness = Harness::new(&[]).await;
    let response = harness.call("HEAD", "/health", None, None, None).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[ntex::test]
async fn logout_clears_the_cookie_and_revokes_in_core() {
    let harness = Harness::new(&[]).await;
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/auth/logout",
            Some(&staff()),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["revoked"], true);
    assert!(response_has_cookie(&harness, "POST", "/api/v1/admin/auth/logout").await);
}

async fn response_has_cookie(harness: &Harness, method: &str, uri: &str) -> bool {
    let authorization = format!("Bearer {}", staff());
    let response = harness
        .call_headers(
            method,
            uri,
            &[("authorization", authorization.as_str())],
            Some(b"{}".to_vec()),
        )
        .await;
    response.headers().get("set-cookie").is_some()
}

#[ntex::test]
async fn incident_filters_are_forwarded_to_the_core_compliance_namespace() {
    let harness = Harness::new(&[]).await;
    let token = token(json!({
        "typ":"session","iss":"payment-gateway-core","aud":"payment-gateway-admin",
        "sub":"u-aml","role":"COMPLIANCE","authorities":["aml:read"],
        "exp": 4_102_444_800u64
    }));
    let (status, _) = harness
        .json(
            "GET",
            "/api/v1/admin/aml/incidents?search=INC-1&status=DETECTED&severity=SEV1&page=2&pageSize=50",
            Some(&token),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(core[0].path, "/internal/admin/incidents");
    for expected in [
        ("search", "INC-1"),
        ("status", "DETECTED"),
        ("severity", "SEV1"),
        ("page", "2"),
        ("pageSize", "50"),
    ] {
        assert!(
            core[0]
                .query
                .iter()
                .any(|(key, value)| key == expected.0 && value == expected.1),
            "{expected:?} was not forwarded: {:?}",
            core[0].query
        );
    }
}

#[ntex::test]
async fn unsupported_methods_never_fall_back_to_get() {
    let harness = Harness::new(&[]).await;
    let response = harness
        .call("TRACE", "/api/v1/admin/wallets", Some(&staff()), None, None)
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(harness.core.count(), 0);
}

/// S-OPS-02: the listener is optional, but the process registry always counts responses (that is
/// what the `/metrics` endpoint renders when `METRICS_BIND` is set).
#[ntex::test]
async fn every_response_is_observed_by_the_process_registry() {
    let harness = Harness::new(&[]).await;
    assert_eq!(harness.state.metrics.requests_total(), 0);

    let ok = harness.call("GET", "/health", None, None, None).await;
    assert_eq!(ok.status(), StatusCode::OK);
    let missing = harness
        .call("GET", "/api/v1/admin/nope", Some(&staff()), None, None)
        .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    // A LAN refusal is counted too: it is a real HTTP response of this edge.
    let refused = harness
        .call_peer(
            "GET",
            "/api/v1/admin/wallets",
            None,
            None,
            None,
            "8.8.8.8:1234",
        )
        .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    assert_eq!(harness.state.metrics.requests_total(), 3);
    let rendered = harness.state.metrics.render();
    assert!(
        rendered.contains("pg_admin_edge_http_responses_total{class=\"2xx\"} 1\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("pg_admin_edge_http_responses_total{class=\"4xx\"} 2\n"),
        "{rendered}"
    );
}

/// One request id: the value echoed on the response is the exact value core received (the TS
/// edges re-resolve the header per call, so a request without one could forward a second UUID).
#[ntex::test]
async fn the_forwarded_request_id_is_the_echoed_request_id() {
    let harness = Harness::new(&[]).await;
    let response = harness
        .call("GET", "/api/v1/admin/wallets", Some(&staff()), None, None)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let echoed = header_of(&response, "x-request-id").expect("echoed id");
    assert_eq!(echoed, "req-test-1");
    let core = harness.core.requests();
    assert_eq!(
        core[0].headers.get("x-request-id").map(str::to_owned),
        Some(echoed)
    );
}

/// `cors` answers a preflight only when `origin()` allows it; otherwise it calls `next()` and the
/// protected router's limiter + `requireSession` decide the response (`401` without a session).
#[ntex::test]
async fn options_preflight_is_answered_only_for_an_allowed_origin() {
    let harness = Harness::new(&[("CORS_ALLOWED_ORIGINS", "https://admin.example.com")]).await;
    let response = harness
        .call_headers(
            "OPTIONS",
            "/api/v1/admin/wallets",
            &[
                ("origin", "https://admin.example.com"),
                ("access-control-request-method", "GET"),
                ("access-control-request-headers", "authorization,x-pg-csrf"),
            ],
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        header_of(&response, "access-control-allow-origin").as_deref(),
        Some("https://admin.example.com")
    );
    assert_eq!(
        header_of(&response, "access-control-allow-methods").as_deref(),
        Some("GET,HEAD,PUT,PATCH,POST,DELETE")
    );
    assert_eq!(
        header_of(&response, "access-control-allow-headers").as_deref(),
        Some("authorization,x-pg-csrf")
    );
    assert_eq!(
        header_of(&response, "vary").as_deref(),
        Some("Origin, Access-Control-Request-Headers")
    );
    assert_eq!(
        header_of(&response, "x-request-id").as_deref(),
        Some("req-test-1"),
        "the preflight is a normal response of the pipeline"
    );
    assert_eq!(harness.core.count(), 0);

    // `cors` reflects `Access-Control-Request-Headers` only when the browser sent it.
    let bare = harness
        .call_headers(
            "OPTIONS",
            "/api/v1/admin/wallets",
            &[
                ("origin", "https://admin.example.com"),
                ("access-control-request-method", "GET"),
            ],
            None,
        )
        .await;
    assert_eq!(bare.status(), StatusCode::NO_CONTENT);
    assert!(bare.headers().get("access-control-allow-headers").is_none());
    assert_eq!(
        header_of(&bare, "vary").as_deref(),
        Some("Origin, Access-Control-Request-Headers")
    );

    // `cors` is app-level: an allowed preflight is answered for `/health` too (before routing).
    let health = harness
        .call_headers(
            "OPTIONS",
            "/health",
            &[
                ("origin", "https://admin.example.com"),
                ("access-control-request-method", "GET"),
            ],
            None,
        )
        .await;
    assert_eq!(health.status(), StatusCode::NO_CONTENT);

    let disallowed = harness
        .call_headers(
            "OPTIONS",
            "/api/v1/admin/wallets",
            &[
                ("origin", "https://evil.example.com"),
                ("access-control-request-method", "GET"),
            ],
            None,
        )
        .await;
    // `cors` calls `next()` for a disallowed origin; the protected router then applies its
    // limiter and `requireSession` before any route resolution, so an unauthenticated
    // non-preflight request is `401`, not the 404 of an unknown path.
    assert_eq!(disallowed.status(), StatusCode::UNAUTHORIZED);
    let body: Value = serde_json::from_slice(&test::read_body(disallowed).await).expect("json");
    assert_eq!(body["code"], "AUTH_REQUIRED");
}

/// Express's `router` answers a known-path `OPTIONS` with `200`, a sorted `Allow` list,
/// `text/plain` and `nosniff`; the auth router does it without a session, the protected router
/// after `requireSession` and the mount read guard.
#[ntex::test]
async fn known_path_options_returns_the_sorted_allow_list() {
    let harness = Harness::new(&[]).await;
    let authorization = format!("Bearer {}", scoped(&["merchant:read"]));
    let response = harness
        .call_headers(
            "OPTIONS",
            "/api/v1/admin/wallets",
            &[("authorization", authorization.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header_of(&response, "allow").as_deref(), Some("GET, HEAD"));
    assert_eq!(
        header_of(&response, "content-type").as_deref(),
        Some("text/plain")
    );
    assert_eq!(body_text(response).await, "GET, HEAD");

    // The mount read guard runs before the automatic response.
    let authorization = format!("Bearer {}", scoped(&["user:read"]));
    let refused = harness
        .call_headers(
            "OPTIONS",
            "/api/v1/admin/wallets",
            &[("authorization", authorization.as_str())],
            None,
        )
        .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let body: Value = serde_json::from_slice(&test::read_body(refused).await).expect("json");
    assert_eq!(body["code"], "EDGE_AUTHORITY_DENIED");

    // The auth router has no session requirement and lists only POST.
    let login = harness
        .call_headers("OPTIONS", "/api/v1/admin/auth/login", &[], None)
        .await;
    assert_eq!(login.status(), StatusCode::OK);
    assert_eq!(header_of(&login, "allow").as_deref(), Some("POST"));

    // An unknown path has no layers, so the outer 404 handler answers.
    let authorization = format!("Bearer {}", staff());
    let unknown = harness
        .call_headers(
            "OPTIONS",
            "/api/v1/admin/nope",
            &[("authorization", authorization.as_str())],
            None,
        )
        .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    assert_eq!(harness.core.count(), 0);
}

/// The protected router's `adminLimiter` + `requireSession` run before route resolution, so an
/// unknown path without a session answers `401` (a scan cannot distinguish real paths).
#[ntex::test]
async fn unknown_protected_paths_require_a_session_before_the_404() {
    let harness = Harness::new(&[]).await;
    let anonymous = harness
        .call("GET", "/api/v1/admin/nope", None, None, None)
        .await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let body: Value = serde_json::from_slice(&test::read_body(anonymous).await).expect("json");
    assert_eq!(body["code"], "AUTH_REQUIRED");

    let authenticated = harness
        .call("GET", "/api/v1/admin/nope", Some(&staff()), None, None)
        .await;
    assert_eq!(authenticated.status(), StatusCode::NOT_FOUND);

    // A sub-router that handles nothing calls `next()`, so the protected router still runs for an
    // unknown `/auth/*` path: `401` without a session, `404` with one.
    let auth = harness
        .call("POST", "/api/v1/admin/auth/nope", None, None, None)
        .await;
    assert_eq!(auth.status(), StatusCode::UNAUTHORIZED);
    let auth = harness
        .call(
            "POST",
            "/api/v1/admin/auth/nope",
            Some(&staff()),
            None,
            None,
        )
        .await;
    assert_eq!(auth.status(), StatusCode::NOT_FOUND);
    assert_eq!(harness.core.count(), 0);
}

/// `/health` is `app.get`: GET/HEAD are served, OPTIONS gets the app router's automatic
/// `Allow: GET, HEAD`, and every other method falls through to the 404 handler.
#[ntex::test]
async fn only_get_and_head_serve_health() {
    let harness = Harness::new(&[]).await;
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        let response = harness.call(method, "/health", None, None, None).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method}");
    }
    let options = harness.call("OPTIONS", "/health", None, None, None).await;
    assert_eq!(options.status(), StatusCode::OK);
    assert_eq!(header_of(&options, "allow").as_deref(), Some("GET, HEAD"));
    assert_eq!(body_text(options).await, "GET, HEAD");
    assert_eq!(harness.core.count(), 0);
}

#[ntex::test]
async fn health_accepts_a_trailing_slash_like_express() {
    let harness = Harness::new(&[]).await;
    let response = harness.call("GET", "/health/", None, None, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&test::read_body(response).await).expect("json");
    assert_eq!(body["status"], "ok");
}

/// `joinRequests.ts` builds its own `x-upload-*` set: unlike `forwardUpload`, it sends no
/// `x-upload-filename` and keeps the stored name inside `x-upload-metadata.fileName`.
#[ntex::test]
async fn join_request_kyb_upload_matches_the_ts_header_set() {
    let harness = Harness::new(&[]).await;
    let id = "0192f6a0-1111-7111-8111-111111111111";
    let body = multipart(
        "edge",
        &[("documentType", "PASSPORT")],
        Some(("file", "passport.pdf", b"%PDF-1.7\nbody")),
    );
    let response = harness
        .call(
            "POST",
            &format!("/api/v1/admin/join-requests/{id}/kyb-documents"),
            Some(&staff()),
            Some("multipart/form-data; boundary=edge"),
            Some(body),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let core = harness.core.requests();
    assert_eq!(
        core[0].path,
        format!("/internal/admin/join-requests/{id}/kyb-documents")
    );
    assert_eq!(core[0].headers.get("x-upload-filename"), None);
    assert_eq!(
        core[0].headers.get("x-upload-content-type"),
        Some("application/pdf")
    );
    let metadata = core[0].headers.get("x-upload-metadata").expect("metadata");
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(metadata)
        .expect("base64");
    let metadata: Value = serde_json::from_slice(&decoded).expect("json");
    assert_eq!(metadata["documentType"], "PASSPORT");
    assert_eq!(metadata["fileName"], "passport.pdf");
}

/// The asynchronous system routes relay the core status (`relayStatus: true`): a queued backup
/// policy is `202`, not a hard-coded `200`, and the legal-hold transition keeps its status too.
#[ntex::test]
async fn backup_policy_and_object_storage_legal_hold_relay_the_core_status() {
    let harness = Harness::new(&[]).await;
    harness
        .core
        .enqueue(202, json!({"approvalId":"a-1","state":"PENDING"}));
    let (status, body) = harness
        .json(
            "PUT",
            "/api/v1/admin/system/backups/policy",
            Some(&staff()),
            json!({
                "fullCron": "0 * * * *",
                "deltaCron": "*/5 * * * *",
                "drillCron": "0 3 * * *",
                "fullRetentionDays": 30,
                "walRetentionDays": 7,
                "alertLagSeconds": 3600
            }),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["approvalId"], "a-1");

    harness.core.enqueue(
        202,
        json!({"id":"0192f6a0-1111-7111-8111-111111111111","legalHold":true}),
    );
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/object-storage/objects/0192f6a0-1111-7111-8111-111111111111/legal-hold",
            Some(&staff()),
            json!({"reason":"litigation hold requested by legal"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["legalHold"], true);

    let core = harness.core.requests();
    assert_eq!(core[0].path, "/internal/admin/system/backups/policy");
    assert_eq!(core[0].method, "PUT");
    assert_eq!(
        core[1].path,
        "/internal/admin/object-storage/objects/0192f6a0-1111-7111-8111-111111111111/legal-hold"
    );
    let forwarded: Value = serde_json::from_slice(&core[1].body).expect("json");
    assert_eq!(forwarded["reason"], "litigation hold requested by legal");

    // A storage admin without the dedicated legal-hold authority is refused at the edge.
    let (status, payload) = harness
        .json(
            "POST",
            "/api/v1/admin/object-storage/objects/0192f6a0-1111-7111-8111-111111111111/legal-hold",
            Some(&scoped(&["system:storage:admin"])),
            json!({ "reason": "not authorised for holds" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(payload["code"].as_str().is_some());
    assert_eq!(harness.core.count(), 0);
}

/// S-SEC-13: `POST /api/v1/admin/audit/client-export` exists on the TS edge and is called by the
/// portal whenever a page copies or exports a record. It was missing from the Rust table and from
/// the committed inventory; the guard is the broad staff write list (not only `security:read`)
/// and core answers `201`.
#[ntex::test]
async fn client_export_audit_is_mounted_with_the_broad_staff_write_list() {
    let harness = Harness::new(&[]).await;
    harness.core.enqueue(201, json!({"id":"audit-1"}));
    let body = json!({
        "surface": "SUMMARY_COPY",
        "entityType": "MERCHANT",
        "entityId": "merchant-1",
        "format": "COPY",
        "recordCount": 3,
        "checklist": ["SENSITIVE_DATA_REVIEWED"]
    });
    let (status, payload) = harness
        .json(
            "POST",
            "/api/v1/admin/audit/client-export",
            Some(&scoped(&["merchant:read"])),
            body.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(payload["id"], "audit-1");
    let core = harness.core.requests();
    assert_eq!(core[0].method, "POST");
    assert_eq!(core[0].path, "/internal/admin/audit/client-export");
    assert_eq!(
        serde_json::from_slice::<Value>(&core[0].body).expect("json"),
        body
    );

    // A credential with no listed staff read/write authority is refused at the edge.
    let (status, payload) = harness
        .json(
            "POST",
            "/api/v1/admin/audit/client-export",
            Some(&scoped(&["user:write"])),
            body,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(payload["code"], "EDGE_AUTHORITY_DENIED");
    assert_eq!(harness.core.count(), 0);
}

#[ntex::test]
async fn sandbox_sync_routes_to_live_core_without_sandbox_proxy_hijack() {
    let harness = Harness::new(&[]).await;
    harness
        .core
        .enqueue(200, json!({ "audits": [], "safeTables": ["rails"] }));
    let (status, payload) = harness
        .json(
            "GET",
            "/api/v1/admin/sandbox/sync",
            Some(&scoped(&["ops:read"])),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(payload["safeTables"][0], "rails");
    let core = harness.core.requests();
    assert_eq!(core[0].method, "GET");
    assert_eq!(core[0].path, "/internal/admin/sandbox/sync");
    assert_eq!(core[0].headers.get("x-sandbox-mode"), None);
}

#[ntex::test]
async fn admin_translators_keep_the_documented_forwarded_fields() {
    let harness = Harness::new(&[]).await;
    let approve_id = "11111111-1111-4111-8111-111111111111";

    // User create: the invitation-only profile fields survive the edge.
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/users",
            Some(&staff()),
            json!({
                "email": "new.staff@example.com",
                "role": "OPERATOR",
                "fullName": "New Staff",
                "locale": "ar"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let request = harness.core.requests().pop().expect("user create");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["fullName"], "New Staff");
    assert_eq!(body["locale"], "ar");

    // User patch keeps the reason and optimistic version; profile fields are create-only.
    harness.core.enqueue(
        202,
        json!({ "status": "PENDING_REVIEW", "approvalRequestId": approve_id }),
    );
    let (status, _) = harness
        .json(
            "PATCH",
            &format!("/api/v1/admin/users/{approve_id}"),
            Some(&staff()),
            json!({ "role": "FINANCE", "reason": "role rotation", "baseVersion": 3 }),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let request = harness.core.requests().pop().expect("user patch");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["reason"], "role rotation");
    assert_eq!(body["baseVersion"], 3);
    assert!(body.get("fullName").is_none());

    // Join-request assign/request-info/decide.
    harness.core.enqueue(200, json!({ "id": approve_id }));
    let (status, _) = harness
        .json(
            "POST",
            &format!("/api/v1/admin/join-requests/{approve_id}/assign"),
            Some(&staff()),
            json!({ "assigneeUserId": approve_id, "dueAt": "2026-12-05T10:00:00Z", "note": "please review" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let request = harness.core.requests().pop().expect("assign");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["dueAt"], "2026-12-05T10:00:00Z");
    assert_eq!(body["note"], "please review");

    harness
        .core
        .enqueue(200, json!({ "status": "INFO_REQUESTED" }));
    let (status, _) = harness
        .json(
            "POST",
            &format!("/api/v1/admin/join-requests/{approve_id}/request-info"),
            Some(&staff()),
            json!({ "requestedItems": ["commercialRegistry"], "message": "please provide", "dueAt": "2026-12-06T10:00:00Z" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let request = harness.core.requests().pop().expect("request info");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["dueAt"], "2026-12-06T10:00:00Z");

    harness.core.enqueue(200, json!({ "status": "APPROVED" }));
    let (status, _) = harness
        .json(
            "POST",
            &format!("/api/v1/admin/join-requests/{approve_id}/decide"),
            Some(&staff()),
            json!({
                "decision": "APPROVE",
                "reason": "all documents verified",
                "notes": "complete",
                "checklist": ["EVIDENCE_REVIEWED"],
                "baseVersion": 3,
                "checkerUserId": approve_id
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let request = harness.core.requests().pop().expect("decide");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["baseVersion"], 3);
    assert_eq!(body["checkerUserId"], approve_id);
    assert_eq!(body["checklist"], json!(["EVIDENCE_REVIEWED"]));

    // AML case proposal carries the proposed severity/report.
    harness
        .core
        .enqueue(202, json!({ "approvalRequestId": approve_id }));
    let (status, _) = harness
        .json(
            "POST",
            &format!("/api/v1/admin/aml/cases/{approve_id}/propose"),
            Some(&staff()),
            json!({
                "severity": "HIGH",
                "action": "REPORT",
                "reason": "matches the large-transaction rule",
                "reportingRuleId": approve_id
            }),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let request = harness.core.requests().pop().expect("aml propose");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["severity"], "HIGH");
    assert_eq!(body["reportingRuleId"], approve_id);

    // Rail create keeps the gateway/active/fee-bearer/labels fields.
    harness
        .core
        .enqueue(201, json!({ "id": approve_id, "code": "test" }));
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/rails",
            Some(&staff()),
            json!({
                "code": "test",
                "nameAr": "اختبار",
                "nameEn": "Test",
                "collectionMode": "OTP_PULL",
                "gatewayId": approve_id,
                "active": false,
                "feeBearer": "MERCHANT",
                "labels": { "network": "local" }
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let request = harness.core.requests().pop().expect("rail create");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["active"], false);
    assert_eq!(body["feeBearer"], "MERCHANT");
    assert_eq!(body["labels"]["network"], "local");

    // Route create keeps environment/active/limit currency.
    harness
        .core
        .enqueue(201, json!({ "id": approve_id, "status": "PAUSED" }));
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/routes",
            Some(&staff()),
            json!({
                "railId": approve_id,
                "gatewayId": approve_id,
                "environment": "live",
                "credentialPolicy": "PLATFORM",
                "active": false,
                "limitAmount": "1000",
                "limitCurrency": "LYD"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let request = harness.core.requests().pop().expect("route create");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["environment"], "live");
    assert_eq!(body["active"], false);
    assert_eq!(body["limitCurrency"], "LYD");

    // Approval approve/reject keep the version/checker and the reject commentary.
    harness.core.enqueue(200, json!({ "state": "EXECUTED" }));
    let (status, _) = harness
        .json(
            "POST",
            &format!("/api/v1/admin/approvals/{approve_id}/approve"),
            Some(&staff()),
            json!({
                "reason": "checked",
                "baseVersion": 4,
                "checkerUserId": approve_id,
                "riskAcceptanceNote": "accepted"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let request = harness.core.requests().pop().expect("approve");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["baseVersion"], 4);
    assert_eq!(body["checkerUserId"], approve_id);

    harness.core.enqueue(200, json!({ "state": "REJECTED" }));
    let (status, _) = harness
        .json(
            "POST",
            &format!("/api/v1/admin/approvals/{approve_id}/reject"),
            Some(&staff()),
            json!({
                "reason": "missing evidence",
                "comment": "see attached statement",
                "outcome": "LOST",
                "riskAcceptanceNote": "accepted by risk",
                "baseVersion": 4,
                "checkerUserId": approve_id
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let request = harness.core.requests().pop().expect("reject");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["comment"], "see attached statement");
    assert_eq!(body["outcome"], "LOST");
    assert_eq!(body["riskAcceptanceNote"], "accepted by risk");
    assert_eq!(body["baseVersion"], 4);

    // Commission/velocity creates can request an approval; the edge relays the 202.
    harness.core.enqueue(
        202,
        json!({ "pendingApproval": true, "approvalRequestId": approve_id }),
    );
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/commission-profiles",
            Some(&staff()),
            json!({
                "code": "CARD_STD",
                "name": "Card standard",
                "model": "FLAT",
                "railCode": "card",
                "proposeApproval": true
            }),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let request = harness.core.requests().pop().expect("commission");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["proposeApproval"], true);

    harness.core.enqueue(
        202,
        json!({ "pendingApproval": true, "approvalRequestId": approve_id }),
    );
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/velocity-rules",
            Some(&staff()),
            json!({
                "code": "VEL_IP",
                "name": "IP velocity",
                "scope": "IP",
                "windowSeconds": 60,
                "maxAttempts": 5,
                "action": "BLOCK",
                "proposeApproval": true
            }),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let request = harness.core.requests().pop().expect("velocity");
    let body: Value = serde_json::from_slice(&request.body).expect("json");
    assert_eq!(body["proposeApproval"], true);
}

#[ntex::test]
async fn staff_settlement_fetch_forwards_extra_input_to_the_checkout_route() {
    let harness = Harness::new(&[]).await;
    harness.core.enqueue(
        200,
        json!({
            "attemptId": "11111111-1111-4111-8111-111111111111",
            "reference": "ref-1",
            "status": "AWAITING_CUSTOMER",
            "publicOutputs": { "settlementNote": "bank batch 42" }
        }),
    );
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/checkout/pay/pl_test/logs/11111111-1111-4111-8111-111111111111/settlement-fetch",
            Some(&staff()),
            json!({ "extraInput": { "statementDate": "2026-12-01" } }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["publicOutputs"]["settlementNote"], "bank batch 42");
    let core = harness.core.requests();
    assert_eq!(core.len(), 1);
    assert_eq!(
        core[0].path,
        "/internal/admin/checkout/pay/pl_test/logs/11111111-1111-4111-8111-111111111111/settlement-fetch"
    );
    let sent: Value = serde_json::from_slice(&core[0].body).expect("json");
    assert_eq!(sent["input"]["statementDate"], "2026-12-01");

    // A caller without `finance:read` is refused at the edge.
    let (status, payload) = harness
        .json(
            "POST",
            "/api/v1/admin/checkout/pay/pl_test/logs/11111111-1111-4111-8111-111111111111/settlement-fetch",
            Some(&scoped(&["merchant:read"])),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(payload["code"].as_str().is_some());
    assert_eq!(harness.core.count(), 0);
}

#[ntex::test]
async fn admin_refresh_route_is_unauthenticated_strict_and_passthrough() {
    let harness = Harness::new(&[]).await;

    // No bearer: the opaque refresh token (or a bootstrap session) is the credential, so the edge
    // must forward even without an Authorization header.
    harness.core.enqueue(
        200,
        json!({
            "token": "session-token",
            "expiresInSeconds": 3600,
            "refreshToken": "rt_0190a4c2-7d6a-7d5e-9c1f-3c0f0e2b7a11_abcdefghijklmnopqrstuvwx",
            "refreshTokenExpiresInSeconds": 2592000,
            "refreshTokenRotated": true
        }),
    );
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/auth/refresh",
            None,
            json!({ "allSessions": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["refreshToken"],
        json!("rt_0190a4c2-7d6a-7d5e-9c1f-3c0f0e2b7a11_abcdefghijklmnopqrstuvwx")
    );
    assert_eq!(body["refreshTokenExpiresInSeconds"], json!(2592000));
    let core = harness.core.requests();
    assert_eq!(core.len(), 1);
    assert_eq!(core[0].path, "/internal/admin/auth/refresh");
    assert!(core[0].headers.get("authorization").is_none());

    // A body outside the strict schema is refused before any core call.
    let (status, payload) = harness
        .json(
            "POST",
            "/api/v1/admin/auth/refresh",
            None,
            json!({ "refreshToken": "short", "unknown": true }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(payload["code"].as_str().is_some());
    assert_eq!(harness.core.count(), 0);
}

#[ntex::test]
async fn adjustment_create_reverse_and_approval_withdraw_and_change_password_route_cleanly() {
    let harness = Harness::new(&[]).await;
    harness.core.enqueue(201, json!({ "id": "adj-1" }));
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/adjustments",
            Some(&scoped(&["finance:write"])),
            json!({
                "type": "CHARGEBACK",
                "targetGlAccountId": "11111111-1111-4111-8111-111111111111",
                "amount": "12.5000",
                "reason": "Disputed card charge",
                "externalDisputeRef": "CB-EXT-42",
                "reverseCommission": true
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    harness.core.enqueue(
        201,
        json!({ "id": "adj-rev-1", "approvalRequestId": "apr-rev-1" }),
    );
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/adjustments/11111111-1111-4111-8111-111111111111/reverse",
            Some(&scoped(&["finance:write"])),
            json!({ "reason": "Duplicate manual adjustment" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    harness
        .core
        .enqueue(200, json!({ "withdrawn": true, "state": "REJECTED" }));
    let (status, _) = harness
        .json(
            "POST",
            "/api/v1/admin/approvals/11111111-1111-4111-8111-111111111111/withdraw",
            Some(&staff()),
            json!({ "reason": "Superseded by updated request" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // Unauthenticated change-password must be blocked before core.
    let (status, payload) = harness
        .json(
            "POST",
            "/api/v1/admin/auth/change-password",
            None,
            json!({ "currentPassword": "old-password-1", "newPassword": "new-password-123" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(payload["code"], "AUTH_REQUIRED");

    harness
        .core
        .enqueue(200, json!({ "changed": true, "loginRequired": true }));
    let (status, body) = harness
        .json(
            "POST",
            "/api/v1/admin/auth/change-password",
            Some(&staff()),
            json!({ "currentPassword": "old-password-1", "newPassword": "new-password-123" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["changed"], true);

    let core = harness.core.requests();
    assert_eq!(core.len(), 4);
    assert_eq!(core[0].path, "/internal/admin/adjustments");
    let body0: Value = serde_json::from_slice(&core[0].body).expect("json");
    assert_eq!(body0["externalDisputeRef"], "CB-EXT-42");
    assert_eq!(
        core[1].path,
        "/internal/admin/adjustments/11111111-1111-4111-8111-111111111111/reverse"
    );
    assert_eq!(
        core[2].path,
        "/internal/admin/approvals/11111111-1111-4111-8111-111111111111/withdraw"
    );
    assert_eq!(core[3].path, "/internal/admin/auth/change-password");
}
