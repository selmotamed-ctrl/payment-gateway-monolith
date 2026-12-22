//! Shared Fake Rails v2 control-plane transport (plain HTTP or internal-CA mTLS).
//!
//! Both core-side control clients — `routes::sandbox::control::ControlClient` (the Sandbox read
//! routes) and `routes::checkout::fake_rails::ControlClient` (the checkout GET routes) — build on
//! [`ControlEndpoint`]:
//!
//! - base URL `FAKE_RAILS_CONTROL_URL`, else `FAKE_RAILS_PUBLIC_BASE_URL`, else
//!   `http://127.0.0.1:4104`; the scheme may be `http` or `https`, the path is `<base>/control/...`;
//! - `x-fake-rails-control-token` when `FAKE_RAILS_CONTROL_TOKEN` is configured;
//! - 10 s timeout, `accept: application/json`, an 8 MiB response cap, plain and chunked bodies;
//! - `FAKE_RAILS_UNAVAILABLE` 502 on transport/TLS/parse errors, the upstream code and status
//!   otherwise, `404` stays `404`, `5xx` becomes `502`.
//!
//! ## TLS contract
//!
//! An `https:` endpoint speaks TLS 1.3 through [`pg_mtls::client_config`]: the emulator's server
//! certificate is verified against the internal CA with its DNS/IP SAN (IP literals are passed as
//! `ServerName::IpAddress`), and the client certificate is presented. All material comes from the
//! process environment; when any path is missing the request fails closed with
//! `502 FAKE_RAILS_UNAVAILABLE` naming the missing variable, before any TCP connection is opened:
//!
//! | Variable | Meaning |
//! | :--- | :--- |
//! | `FAKE_RAILS_CONTROL_CA_PATH` | internal CA PEM that signed the emulator's server certificate |
//! | `FAKE_RAILS_CONTROL_CLIENT_CERT_PATH` | client certificate PEM presented to the emulator |
//! | `FAKE_RAILS_CONTROL_CLIENT_KEY_PATH` | client private key PEM |
//! | `FAKE_RAILS_CONTROL_SERVER_NAME` | optional verification/SNI override; defaults to the URL host |
//!
//! A `http:` endpoint (the co-located default) keeps the plain HTTP/1.1 path and ignores the TLS
//! variables. The control token and certificate material are never logged.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{timeout, Duration};
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::TlsConnector;

use pg_http::ApiError;

/// `FakeRailsControlClient` default (`controlBaseUrl`).
pub(crate) const DEFAULT_BASE_URL: &str = "http://127.0.0.1:4104";
/// The TS client's `AbortController` budget.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// A bounded response buffer; account/tester pages are small.
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

const ENV_CONTROL_CA_PATH: &str = "FAKE_RAILS_CONTROL_CA_PATH";
const ENV_CONTROL_CLIENT_CERT_PATH: &str = "FAKE_RAILS_CONTROL_CLIENT_CERT_PATH";
const ENV_CONTROL_CLIENT_KEY_PATH: &str = "FAKE_RAILS_CONTROL_CLIENT_KEY_PATH";
const ENV_CONTROL_SERVER_NAME: &str = "FAKE_RAILS_CONTROL_SERVER_NAME";

/// TLS material for an `https:` control endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlTlsPaths {
    pub ca_cert: PathBuf,
    pub client_cert: PathBuf,
    pub client_key: PathBuf,
    /// Overrides the verification/SNI name; defaults to the URL host (IP literals are supported).
    pub server_name: Option<String>,
}

impl ControlTlsPaths {
    /// Read the TLS variables. Every missing path is named in the returned message.
    pub fn from_env() -> Result<Self, String> {
        let mut missing = Vec::new();
        let ca_cert = read_path(ENV_CONTROL_CA_PATH, &mut missing);
        let client_cert = read_path(ENV_CONTROL_CLIENT_CERT_PATH, &mut missing);
        let client_key = read_path(ENV_CONTROL_CLIENT_KEY_PATH, &mut missing);
        if !missing.is_empty() {
            return Err(missing_tls_message(&missing));
        }
        let (ca_cert, client_cert, client_key) = match (ca_cert, client_cert, client_key) {
            (Some(ca_cert), Some(client_cert), Some(client_key)) => {
                (ca_cert, client_cert, client_key)
            }
            // Unreachable after the missing-variable check; still fails closed rather than panicking.
            _ => {
                return Err(missing_tls_message(&[
                    ENV_CONTROL_CA_PATH,
                    ENV_CONTROL_CLIENT_CERT_PATH,
                    ENV_CONTROL_CLIENT_KEY_PATH,
                ]));
            }
        };
        let server_name = std::env::var(ENV_CONTROL_SERVER_NAME)
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        Ok(Self {
            ca_cert,
            client_cert,
            client_key,
            server_name,
        })
    }
}

fn read_path(name: &'static str, missing: &mut Vec<&'static str>) -> Option<PathBuf> {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => Some(PathBuf::from(value.trim())),
        _ => {
            missing.push(name);
            None
        }
    }
}

fn missing_tls_message(missing: &[&str]) -> String {
    format!(
        "{} must be configured for an https Fake Rails control URL",
        missing.join(", ")
    )
}

/// One prepared control endpoint: the parsed URL, the optional token and the transport.
///
/// Construction is infallible like the TS client's constructor: an unusable URL or TLS material is
/// carried as `Transport::Unavailable` and reported at request time with `FAKE_RAILS_UNAVAILABLE`.
#[derive(Clone)]
pub struct ControlEndpoint {
    base: String,
    base_path: String,
    scheme: &'static str,
    host: String,
    host_header: String,
    port: u16,
    token: Option<String>,
    transport: Transport,
}

#[derive(Clone)]
enum Transport {
    Http,
    Https {
        connector: TlsConnector,
        server_name: ServerName<'static>,
    },
    /// A missing/invalid URL or TLS configuration; the request fails closed with this reason.
    Unavailable(String),
}

impl Transport {
    fn label(&self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https { .. } => "https",
            Self::Unavailable(_) => "unavailable",
        }
    }
}

impl fmt::Debug for ControlEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never render the control token.
        formatter
            .debug_struct("ControlEndpoint")
            .field("base", &self.base)
            .field("scheme", &self.scheme)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("transport", &self.transport.label())
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

enum TlsSource {
    /// `ControlEndpoint::at`: no TLS material (an `https:` URL then fails at request time).
    None,
    /// `ControlEndpoint::from_env`: read the TLS variables when the URL is `https:`.
    Env,
    /// Explicit material (tests / a future in-process call site).
    Paths(ControlTlsPaths),
}

impl ControlEndpoint {
    /// `new FakeRailsControlClient()`: reads the process environment on every construction, like the
    /// TS module reads `env` lazily.
    pub fn from_env() -> Self {
        let configured = std::env::var("FAKE_RAILS_CONTROL_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                std::env::var("FAKE_RAILS_PUBLIC_BASE_URL")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
            })
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned());
        let token = std::env::var("FAKE_RAILS_CONTROL_TOKEN")
            .ok()
            .filter(|value| !value.is_empty());
        Self::parse(&configured, token, TlsSource::Env)
    }

    /// A client for an explicit endpoint (the transport tests and the co-located HTTP path).
    pub fn at(base: &str, token: Option<String>) -> Self {
        Self::parse(base, token, TlsSource::None)
    }

    /// A client for an explicit endpoint with explicit TLS material (tests never mutate the
    /// process environment).
    pub fn with_tls_paths(base: &str, token: Option<String>, tls: ControlTlsPaths) -> Self {
        Self::parse(base, token, TlsSource::Paths(tls))
    }

    fn parse(base: &str, token: Option<String>, tls_source: TlsSource) -> Self {
        let base = base.trim().trim_end_matches('/').to_owned();
        let parsed = url::Url::parse(&base).ok().filter(|parsed| {
            matches!(parsed.scheme(), "http" | "https")
                && parsed.host_str().is_some()
                && parsed.port_or_known_default().is_some()
        });
        let Some(parsed) = parsed else {
            // An unusable endpoint fails at request time with FAKE_RAILS_UNAVAILABLE, exactly like
            // an unreachable emulator.
            let reason = format!("unsupported control URL '{base}'");
            return Self {
                base,
                base_path: String::new(),
                scheme: "http",
                host: String::new(),
                host_header: String::new(),
                port: 0,
                token,
                transport: Transport::Unavailable(reason),
            };
        };
        let scheme = if parsed.scheme() == "https" {
            "https"
        } else {
            "http"
        };
        let host = parsed.host_str().unwrap_or_default().to_owned();
        let port = parsed
            .port_or_known_default()
            .unwrap_or(if scheme == "https" { 443 } else { 80 });
        let default_port = (scheme == "http" && port == 80) || (scheme == "https" && port == 443);
        let host_header = if default_port {
            host.clone()
        } else {
            format!("{host}:{port}")
        };
        // `Url::host_str` renders an IPv6 literal in brackets; the connector and the default TLS
        // server name want the bare address.
        let connect_host = host
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .unwrap_or(&host)
            .to_owned();
        let base_path = parsed.path().trim_end_matches('/').to_owned();
        let transport = if scheme == "https" {
            match tls_source {
                TlsSource::None => Transport::Unavailable(missing_tls_message(&[
                    ENV_CONTROL_CA_PATH,
                    ENV_CONTROL_CLIENT_CERT_PATH,
                    ENV_CONTROL_CLIENT_KEY_PATH,
                ])),
                TlsSource::Env => match ControlTlsPaths::from_env() {
                    Ok(paths) => build_tls_transport(&paths, &connect_host),
                    Err(reason) => Transport::Unavailable(reason),
                },
                TlsSource::Paths(paths) => build_tls_transport(&paths, &connect_host),
            }
        } else {
            Transport::Http
        };
        Self {
            base,
            base_path,
            scheme,
            host: connect_host,
            host_header,
            port,
            token,
            transport,
        }
    }

    /// The parsed scheme (`http` or `https`).
    #[cfg(test)]
    fn scheme(&self) -> &'static str {
        self.scheme
    }

    /// The connect host (an IPv6 literal is unbracketed).
    #[cfg(test)]
    fn host(&self) -> &str {
        &self.host
    }

    /// The parsed connect port.
    #[cfg(test)]
    fn port(&self) -> u16 {
        self.port
    }

    /// The request target `<base path>/control<path>`.
    fn target(&self, path: &str) -> String {
        format!("{}/control{path}", self.base_path)
    }

    /// `GET <base>/control<path>`; the caller has already built and encoded the query string.
    pub async fn get_json(&self, path: &str) -> Result<Value, ApiError> {
        self.request_json("GET", path, None).await
    }

    /// One control-plane request (`GET`, `POST`, `PUT`, `PATCH`) returning the JSON payload with
    /// the TS error mapping.
    pub async fn request_json(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, ApiError> {
        self.request_json_with_plane(method, path, body, None).await
    }

    /// One control-plane request carrying the explicit target execution plane
    /// (`x-pg-plane: LIVE|SANDBOX`). Used by provider bootstrap and namespace-scoped calls so
    /// Fake Rails never falls back to its configured default plane.
    pub async fn request_json_with_plane(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        plane: Option<&str>,
    ) -> Result<Value, ApiError> {
        let body_text = body.map(Value::to_string);
        let (status, body) = self
            .send(method, path, body_text.as_deref().map(str::as_bytes), plane)
            .await?;
        let payload: Value = if String::from_utf8_lossy(&body).trim().is_empty() {
            Value::Object(serde_json::Map::new())
        } else {
            serde_json::from_slice(&body).map_err(|_| {
                ApiError::new(
                    502,
                    "FAKE_RAILS_UNAVAILABLE",
                    "The Fake Rails emulator is unreachable: invalid JSON body",
                )
            })?
        };
        if (200..300).contains(&status) {
            return Ok(payload);
        }
        let code = payload
            .get("code")
            .and_then(Value::as_str)
            .or_else(|| payload.get("error").and_then(Value::as_str))
            .unwrap_or("FAKE_RAILS_CONTROL_ERROR")
            .to_owned();
        let message = payload
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Fake Rails answered {status}"));
        let mapped = if status == 404 {
            404
        } else if status >= 500 {
            502
        } else {
            status
        };
        Err(ApiError::new(mapped, code, message))
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<&[u8]>,
        plane: Option<&str>,
    ) -> Result<(u16, Vec<u8>), ApiError> {
        if self.host.is_empty() || self.port == 0 {
            return Err(unavailable(&format!(
                "unsupported control URL '{}'",
                self.base
            )));
        }
        let target = self.target(path);
        let request = self.request_bytes(method, &target, body, plane);
        // The `Unavailable` arm never opens a socket: missing TLS material fails closed before the
        // connection attempt, not as a handshake error.
        let attempt = async {
            match &self.transport {
                Transport::Unavailable(reason) => Err(unavailable(reason)),
                Transport::Http => {
                    let mut stream = TcpStream::connect((self.host.as_str(), self.port))
                        .await
                        .map_err(transport_error)?;
                    exchange(&mut stream, &request).await
                }
                Transport::Https {
                    connector,
                    server_name,
                } => {
                    let stream = TcpStream::connect((self.host.as_str(), self.port))
                        .await
                        .map_err(transport_error)?;
                    let mut stream = connector
                        .connect(server_name.clone(), stream)
                        .await
                        .map_err(transport_error)?;
                    exchange(&mut stream, &request).await
                }
            }
        };
        timeout(REQUEST_TIMEOUT, attempt)
            .await
            .map_err(|_| unavailable("request timed out"))?
    }

    fn request_bytes(
        &self,
        method: &str,
        target: &str,
        body: Option<&[u8]>,
        plane: Option<&str>,
    ) -> Vec<u8> {
        let headers: Vec<(&str, &str)> = plane
            .map(|value| vec![("x-pg-plane", value)])
            .unwrap_or_default();
        build_request_with_headers(
            method,
            target,
            &self.host_header,
            self.token.as_deref(),
            body,
            &headers,
        )
    }
}

fn build_tls_transport(paths: &ControlTlsPaths, host: &str) -> Transport {
    let configured_name = paths.server_name.as_deref().unwrap_or(host).trim();
    let name = configured_name
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(configured_name);
    let server_name = match ServerName::try_from(name.to_owned()) {
        Ok(server_name) => server_name,
        Err(_) => {
            return Transport::Unavailable(format!(
                "invalid Fake Rails control server name '{name}' (set {} to a DNS name or IP address)",
                ENV_CONTROL_SERVER_NAME
            ));
        }
    };
    match pg_mtls::client_config(&pg_mtls::ClientTlsPaths {
        ca_cert: paths.ca_cert.clone(),
        client_cert: paths.client_cert.clone(),
        client_key: paths.client_key.clone(),
    }) {
        Ok(tls) => Transport::Https {
            connector: TlsConnector::from(tls.config),
            // Verify the emulator's certificate against the internal CA and its SAN; an IP
            // literal is checked as `ServerName::IpAddress` by `ServerName::try_from`.
            server_name,
        },
        Err(error) => Transport::Unavailable(format!(
            "cannot load the Fake Rails control TLS material: {error}"
        )),
    }
}

fn unavailable(reason: &str) -> ApiError {
    ApiError::new(
        502,
        "FAKE_RAILS_UNAVAILABLE",
        format!("The Fake Rails emulator is unreachable: {reason}"),
    )
}

fn transport_error(error: std::io::Error) -> ApiError {
    ApiError::new(
        502,
        "FAKE_RAILS_UNAVAILABLE",
        format!("The Fake Rails emulator is unreachable: {error}"),
    )
}

async fn exchange<S>(stream: &mut S, request: &[u8]) -> Result<(u16, Vec<u8>), ApiError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    stream.write_all(request).await.map_err(transport_error)?;
    stream.flush().await.map_err(transport_error)?;
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 16 * 1024];
    loop {
        let read = stream.read(&mut chunk).await.map_err(transport_error)?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_RESPONSE_BYTES {
            return Err(ApiError::new(
                502,
                "FAKE_RAILS_UNAVAILABLE",
                "The Fake Rails emulator answered more than the 8 MiB response cap",
            ));
        }
    }
    parse_response(&buffer)
}

/// One HTTP/1.1 control request. Pure so the framing (content length, token sanitising) is
/// unit-tested; the same bytes are used by every typed client.
#[cfg(test)]
pub(crate) fn build_request(
    method: &str,
    target: &str,
    host_header: &str,
    token: Option<&str>,
    body: Option<&[u8]>,
) -> Vec<u8> {
    build_request_with_headers(method, target, host_header, token, body, &[])
}

/// Builds the HTTP/1.1 framing with extra sanitised headers (used for `x-pg-plane`).
pub(crate) fn build_request_with_headers(
    method: &str,
    target: &str,
    host_header: &str,
    token: Option<&str>,
    body: Option<&[u8]>,
    headers: &[(&str, &str)],
) -> Vec<u8> {
    let mut head = format!(
        "{method} {target} HTTP/1.1\r\nHost: {host_header}\r\naccept: application/json\r\n\
         connection: close\r\n"
    );
    for (name, value) in headers {
        let name: String = name
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || *character == '-')
            .collect();
        let value: String = value
            .chars()
            .filter(|character| !matches!(character, '\r' | '\n'))
            .collect();
        if !name.is_empty() && !value.is_empty() {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if let Some(body) = body {
        head.push_str("content-type: application/json\r\n");
        head.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    if let Some(token) = token {
        // A header value cannot contain CR/LF; the token comes from configuration.
        let sanitized: String = token
            .chars()
            .filter(|character| !matches!(character, '\r' | '\n'))
            .collect();
        head.push_str(&format!("x-fake-rails-control-token: {sanitized}\r\n"));
    }
    head.push_str("\r\n");
    let mut request = head.into_bytes();
    if let Some(body) = body {
        request.extend_from_slice(body);
    }
    request
}

pub(crate) fn parse_response(raw: &[u8]) -> Result<(u16, Vec<u8>), ApiError> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| unavailable("malformed HTTP response"))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| unavailable("malformed status line"))?;
    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let body = &raw[split + 4..];
    let chunked = headers
        .get("transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
    let body = if chunked {
        decode_chunked(body)?
    } else {
        body.to_vec()
    };
    Ok((status, body))
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, ApiError> {
    let mut decoded = Vec::new();
    while let Some(line_end) = body.windows(2).position(|window| window == b"\r\n") {
        let size_text = String::from_utf8_lossy(&body[..line_end]);
        let size = usize::from_str_radix(size_text.trim(), 16).unwrap_or(0);
        body = &body[line_end + 2..];
        if size == 0 {
            break;
        }
        if body.len() < size {
            return Err(unavailable("truncated chunked response"));
        }
        decoded.extend_from_slice(&body[..size]);
        body = &body[(size + 2).min(body.len())..];
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use rcgen::{
        BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose,
        IsCa, Issuer, KeyPair, KeyUsagePurpose,
    };
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;
    use tokio_rustls::rustls;
    use tokio_rustls::TlsAcceptor;

    use pg_mtls::{ServerTlsPaths, ServerTrust};

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(future)
    }

    fn distinguished_name(common_name: &str) -> DistinguishedName {
        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, common_name);
        name
    }

    fn write_leaf(
        dir: &Path,
        ca_params: &CertificateParams,
        ca_key: &KeyPair,
        name: &str,
        sans: Vec<String>,
        usages: &[ExtendedKeyUsagePurpose],
    ) -> (PathBuf, PathBuf) {
        let mut params = CertificateParams::new(sans).expect("leaf params");
        params.distinguished_name = distinguished_name(name);
        params.extended_key_usages = usages.to_vec();
        let key = KeyPair::generate().expect("leaf key");
        let issuer = Issuer::from_params(ca_params, ca_key);
        let certificate = params.signed_by(&key, &issuer).expect("leaf certificate");
        let cert_path = dir.join(format!("{name}.crt"));
        let key_path = dir.join(format!("{name}.key"));
        std::fs::write(&cert_path, certificate.pem()).expect("write certificate");
        std::fs::write(&key_path, key.serialize_pem()).expect("write key");
        (cert_path, key_path)
    }

    struct TestPki {
        _dir: tempfile::TempDir,
        ca: PathBuf,
        server_cert: PathBuf,
        server_key: PathBuf,
        client_cert: PathBuf,
        client_key: PathBuf,
    }

    /// One internal CA, a server certificate with the `127.0.0.1` IP SAN and a client certificate,
    /// mirroring the deployed `pgctl pki` layout.
    fn test_pki() -> TestPki {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).expect("ca params");
        ca_params.distinguished_name = distinguished_name("Fake Rails control test CA");
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let ca_key = KeyPair::generate().expect("ca key");
        let ca_cert = ca_params.self_signed(&ca_key).expect("ca certificate");
        let ca = dir.path().join("ca.pem");
        std::fs::write(&ca, ca_cert.pem()).expect("write ca");
        let (server_cert, server_key) = write_leaf(
            dir.path(),
            &ca_params,
            &ca_key,
            "fake-rails",
            vec!["127.0.0.1".to_owned()],
            &[ExtendedKeyUsagePurpose::ServerAuth],
        );
        let (client_cert, client_key) = write_leaf(
            dir.path(),
            &ca_params,
            &ca_key,
            "fake-rails-control-client",
            Vec::new(),
            &[ExtendedKeyUsagePurpose::ClientAuth],
        );
        TestPki {
            _dir: dir,
            ca,
            server_cert,
            server_key,
            client_cert,
            client_key,
        }
    }

    async fn read_http_request<S>(stream: &mut S) -> String
    where
        S: AsyncRead + Unpin,
    {
        let mut request = Vec::new();
        let mut chunk = [0_u8; 1024];
        loop {
            let read = stream.read(&mut chunk).await.expect("read request");
            if read == 0 {
                break;
            }
            request.extend_from_slice(&chunk[..read]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        String::from_utf8_lossy(&request).into_owned()
    }

    #[test]
    fn an_https_base_keeps_the_scheme_host_port_and_control_target() {
        let endpoint = ControlEndpoint::at("https://127.0.0.1:8445", None);
        assert_eq!(endpoint.scheme(), "https");
        assert_eq!(endpoint.host(), "127.0.0.1");
        assert_eq!(endpoint.port(), 8445);
        assert_eq!(endpoint.target("/scenarios"), "/control/scenarios");
        assert_eq!(
            endpoint.target("/accounts?limit=1"),
            "/control/accounts?limit=1"
        );
    }

    #[test]
    fn an_https_base_with_a_path_keeps_the_control_prefix() {
        let endpoint = ControlEndpoint::at("https://127.0.0.1:8445/prefix/", None);
        assert_eq!(
            endpoint.target("/clearing/pools"),
            "/prefix/control/clearing/pools"
        );
    }

    #[test]
    fn an_unsupported_control_url_fails_at_request_time() {
        let endpoint = ControlEndpoint::at("ftp://127.0.0.1:8000", None);
        let error = block_on(endpoint.get_json("/scenarios")).expect_err("unsupported URL");
        assert_eq!(error.status, 502);
        assert_eq!(error.code, "FAKE_RAILS_UNAVAILABLE");
        assert!(error.message.contains("unsupported control URL"));
    }

    #[test]
    fn an_https_endpoint_completes_a_tls13_mtls_control_request() {
        let pki = test_pki();
        let server_tls = pg_mtls::server_config(&ServerTlsPaths {
            ca_cert: pki.ca.clone(),
            server_cert: pki.server_cert.clone(),
            server_key: pki.server_key.clone(),
        })
        .expect("server tls");
        let acceptor = TlsAcceptor::from(server_tls.config);
        let tls_paths = ControlTlsPaths {
            ca_cert: pki.ca.clone(),
            client_cert: pki.client_cert.clone(),
            client_key: pki.client_key.clone(),
            server_name: None,
        };
        let trust = ServerTrust::from_paths(&pki.ca, &[], pg_mtls::CrlPolicy::default())
            .expect("server trust");

        let scenario = async move {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
            let address = listener.local_addr().expect("address");
            let server = tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.expect("first connection");
                let mut stream = acceptor
                    .accept(tcp)
                    .await
                    .expect("client certificate accepted");
                let request = read_http_request(&mut stream).await;

                let body = br#"{"rails":[{"code":"edfali"}],"scenarios":[{"id":"default"}]}"#;
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                stream
                    .write_all(head.as_bytes())
                    .await
                    .expect("response head");
                stream.write_all(body).await.expect("response body");
                stream.flush().await.expect("response flush");
                let _ = stream.shutdown().await;

                // Negative control: a client that presents no certificate must fail the TLS 1.3
                // handshake on the server side.
                let (tcp, _) = listener.accept().await.expect("second connection");
                assert!(
                    acceptor.accept(tcp).await.is_err(),
                    "the server accepted a control client without a certificate"
                );
                request
            });

            let endpoint = ControlEndpoint::with_tls_paths(
                &format!("https://127.0.0.1:{}", address.port()),
                Some("test-token".to_owned()),
                tls_paths,
            );
            let payload = endpoint.get_json("/scenarios").await.expect("control read");
            assert_eq!(payload["rails"][0]["code"], "edfali");
            assert_eq!(payload["scenarios"][0]["id"], "default");

            // The same CA without a client certificate: the request must not return control data.
            let verifier: Arc<dyn rustls::client::danger::ServerCertVerifier> = Arc::new(trust);
            let config =
                rustls::ClientConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
                    .dangerous()
                    .with_custom_certificate_verifier(verifier)
                    .with_no_client_auth();
            let connector = TlsConnector::from(Arc::new(config));
            let server_name = ServerName::try_from("127.0.0.1").expect("server name");
            let negative = async {
                let tcp = TcpStream::connect(address).await?;
                let mut stream = connector.connect(server_name, tcp).await?;
                stream
                    .write_all(
                        b"GET /control/scenarios HTTP/1.1\r\nHost: 127.0.0.1\r\n\
                          connection: close\r\n\r\n",
                    )
                    .await?;
                stream.flush().await?;
                let mut buffer = [0_u8; 256];
                stream.read(&mut buffer).await
            };
            match timeout(Duration::from_secs(5), negative).await {
                Err(_) => panic!("the no-certificate control hung"),
                Ok(Ok(0)) => {}
                Ok(Ok(read)) => {
                    panic!("server answered a client without a certificate ({read} bytes)")
                }
                Ok(Err(_)) => {}
            }

            let request = server.await.expect("server task");
            assert!(
                request.starts_with("GET /control/scenarios HTTP/1.1\r\n"),
                "unexpected request line: {request}"
            );
            assert!(
                request
                    .lines()
                    .any(|line| line.eq_ignore_ascii_case("x-fake-rails-control-token: test-token")),
                "the control token header is missing: {request}"
            );
        };
        block_on(async move {
            timeout(Duration::from_secs(20), scenario)
                .await
                .expect("the mTLS control test must finish within 20 s");
        });
    }
}
