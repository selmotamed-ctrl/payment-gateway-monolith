//! Production HTTP transports for the lifecycle workers.
//!
//! The workers build the exact payload, signature and pinned target; this module only writes the
//! bytes. `reqwest` with rustls is used so no OpenSSL is required. The merchant-webhook sender
//! keeps the host name in the URL and pins the resolved address with `ClientBuilder::resolve`, so
//! TLS SNI/certificate validation still sees the real host while DNS cannot be rebound.

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use pg_workers::lifecycle_workers::{
    EmailMessage, LegacyWebhookRequest, LegacyWebhookSender, PinnedWebhookRequest,
    PinnedWebhookResult, PinnedWebhookSender, SmsRequest, SmsSender, TransportFailure,
};
use reqwest::header::{HeaderName, HeaderValue};
use reqwest::Client;

fn client() -> Result<Client, TransportFailure> {
    pg_mtls::install_crypto_provider();
    Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| TransportFailure::new(format!("HTTP client: {error}")))
}

fn apply_headers(
    mut request: reqwest::RequestBuilder,
    headers: &[(&'static str, String)],
) -> reqwest::RequestBuilder {
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) {
            request = request.header(name, value);
        }
    }
    request
}

/// `CommunicationTransport.sendSms` HTTP write.
pub struct HttpSmsSender {
    client: Client,
}

impl HttpSmsSender {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            client: client().map_err(|error| error.message)?,
        })
    }
}

#[async_trait]
impl SmsSender for HttpSmsSender {
    async fn send(&self, request: &SmsRequest) -> Result<Option<String>, TransportFailure> {
        let response = apply_headers(
            self.client
                .post(&request.url)
                .timeout(Duration::from_millis(request.timeout_ms.max(1))),
            &request.headers(),
        )
        .body(request.body.clone())
        .send()
        .await
        .map_err(|error| TransportFailure::new(format!("SMS webhook: {error}")))?;
        let status = response.status();
        if status.is_success() {
            return Ok(None);
        }
        let message = format!("SMS webhook answered {status}");
        if status.as_u16() == 408 || status.as_u16() == 429 || status.is_server_error() {
            return Err(TransportFailure::new(message));
        }
        Err(TransportFailure::permanent(message))
    }
}

/// `NotificationTransport` legacy webhook write.
pub struct HttpLegacyWebhookSender {
    client: Client,
}

impl HttpLegacyWebhookSender {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            client: client().map_err(|error| error.message)?,
        })
    }
}

#[async_trait]
impl LegacyWebhookSender for HttpLegacyWebhookSender {
    async fn send(
        &self,
        request: &LegacyWebhookRequest,
    ) -> Result<Option<String>, TransportFailure> {
        let response = apply_headers(
            self.client
                .post(&request.url)
                .timeout(Duration::from_millis(request.timeout_ms.max(1))),
            &request.headers(),
        )
        .body(request.body.clone())
        .send()
        .await
        .map_err(|error| TransportFailure::new(format!("notification webhook: {error}")))?;
        let status = response.status();
        if status.is_success() {
            return Ok(None);
        }
        let message = format!("notification webhook answered {status}");
        if status.as_u16() == 408 || status.as_u16() == 429 || status.is_server_error() {
            return Err(TransportFailure::new(message));
        }
        Err(TransportFailure::permanent(message))
    }
}

/// The pinned, SSRF-guarded merchant-webhook write.
pub struct HttpPinnedWebhookSender;

impl HttpPinnedWebhookSender {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Default for HttpPinnedWebhookSender {
    fn default() -> Self {
        Self
    }
}

#[async_trait]
impl PinnedWebhookSender for HttpPinnedWebhookSender {
    async fn post(&self, request: &PinnedWebhookRequest) -> Result<PinnedWebhookResult, String> {
        let started = Instant::now();
        let url = reqwest::Url::parse(&request.url)
            .map_err(|error| format!("webhook URL is invalid: {error}"))?;
        let host = url
            .host_str()
            .ok_or_else(|| "webhook URL has no host".to_owned())?
            .to_owned();
        pg_mtls::install_crypto_provider();
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_millis(request.timeout_ms.max(1)))
            .timeout(Duration::from_millis(
                request.deadline_ms.max(request.timeout_ms).max(1),
            ))
            .redirect(reqwest::redirect::Policy::none());
        let Some(target) = &request.target else {
            return Err("webhook target is missing; refusing an unpinned connection".to_owned());
        };
        let address = target.address.parse::<SocketAddr>().map_err(|_| {
            "webhook target address is not a socket address; refusing an unpinned connection"
                .to_owned()
        })?;
        // Pin every connection for this host to the validated address; the Host header and TLS
        // server name still come from the URL.
        builder = builder.resolve(&host, address);
        if !target.secure && request.allow_insecure {
            // The URL already carries http://; no TLS override is needed.
        }
        let client = builder
            .build()
            .map_err(|error| format!("webhook client: {error}"))?;
        let mut http = client.post(url);
        for (name, value) in &request.headers {
            if let (Ok(name), Ok(value)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(value),
            ) {
                http = http.header(name, value);
            }
        }
        let response = http
            .body(request.body.clone())
            .send()
            .await
            .map_err(|error| format!("webhook POST failed: {error}"))?;
        let status = response.status().as_u16();
        let latency_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        Ok(PinnedWebhookResult { status, latency_ms })
    }
}

/// SMTP is implemented inside `pg-workers` (`SmtpEmailSender`); this helper keeps the binary's
/// `EmailSender` injection explicit for tests.
pub type _EmailMessage = EmailMessage;
