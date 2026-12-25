//! Production HTTP transports for the lifecycle workers.
//!
//! The workers build the exact payload, signature and pinned target; this module only writes the
//! bytes. `reqwest` with rustls is used so no OpenSSL is required. The merchant-webhook sender
//! keeps the host name in the URL and pins the resolved address with `ClientBuilder::resolve`, so
//! TLS SNI/certificate validation still sees the real host while DNS cannot be rebound.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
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

const MAX_CACHED_WEBHOOK_CLIENTS: usize = 256;
const WEBHOOK_CLIENT_CACHE_TTL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PinnedClientKey {
    host: String,
    address: SocketAddr,
    secure: bool,
    connect_timeout_ms: u64,
}

/// The pinned, SSRF-guarded merchant-webhook write with a bounded per-pin client cache.
///
/// Connections are reused only for an identical `(host, pinned_address, secure, connect_timeout)`
/// tuple, so TLS SNI and DNS pinning stay strictly isolated while avoiding rebuilding rustls and
/// hyper pools on every POST.
pub struct HttpPinnedWebhookSender {
    clients: Mutex<HashMap<PinnedClientKey, (Instant, Client)>>,
}

impl HttpPinnedWebhookSender {
    #[must_use]
    pub fn new() -> Self {
        Self {
            clients: Mutex::new(HashMap::new()),
        }
    }

    fn client_for(&self, key: &PinnedClientKey) -> Result<Client, String> {
        let now = Instant::now();
        {
            let mut cache = self
                .clients
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((created_at, client)) = cache.get(key) {
                if now.saturating_duration_since(*created_at) < WEBHOOK_CLIENT_CACHE_TTL {
                    return Ok(client.clone());
                }
                cache.remove(key);
            }
        }
        pg_mtls::install_crypto_provider();
        let client = Client::builder()
            .connect_timeout(Duration::from_millis(key.connect_timeout_ms))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .https_only(key.secure)
            .pool_idle_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(16)
            // Pin every connection for this host to the validated address; the Host header and TLS
            // server name still come from the URL.
            .resolve(&key.host, key.address)
            .build()
            .map_err(|error| format!("webhook client: {error}"))?;
        let mut cache = self
            .clients
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() >= MAX_CACHED_WEBHOOK_CLIENTS {
            cache.retain(|_, (created_at, _)| {
                now.saturating_duration_since(*created_at) < WEBHOOK_CLIENT_CACHE_TTL
            });
            if cache.len() >= MAX_CACHED_WEBHOOK_CLIENTS {
                if let Some(oldest_key) = cache
                    .iter()
                    .min_by_key(|(_, (created_at, _))| *created_at)
                    .map(|(k, _)| k.clone())
                {
                    cache.remove(&oldest_key);
                }
            }
        }
        cache.insert(key.clone(), (now, client.clone()));
        Ok(client)
    }

    #[cfg(test)]
    fn cached_client_count(&self) -> usize {
        self.clients
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }
}

impl Default for HttpPinnedWebhookSender {
    fn default() -> Self {
        Self::new()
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
        let Some(target) = &request.target else {
            return Err("webhook target is missing; refusing an unpinned connection".to_owned());
        };
        let address = target.address.parse::<SocketAddr>().map_err(|_| {
            "webhook target address is not a socket address; refusing an unpinned connection"
                .to_owned()
        })?;
        if !target.secure && !request.allow_insecure {
            return Err("insecure webhook target refused".to_owned());
        }
        let key = PinnedClientKey {
            host,
            address,
            secure: target.secure,
            connect_timeout_ms: request.timeout_ms.max(1),
        };
        let client = self.client_for(&key)?;
        let deadline = Duration::from_millis(request.deadline_ms.max(request.timeout_ms).max(1));
        let mut http = client.post(url).timeout(deadline);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webhook_client_cache_reuses_matching_pin_and_isolates_distinct_pins() {
        let sender = HttpPinnedWebhookSender::new();
        let key_a = PinnedClientKey {
            host: "hooks.merchant.test".to_owned(),
            address: "203.0.113.10:443".parse().expect("addr"),
            secure: true,
            connect_timeout_ms: 5_000,
        };
        let key_b = PinnedClientKey {
            address: "203.0.113.11:443".parse().expect("addr"),
            ..key_a.clone()
        };
        let key_http = PinnedClientKey {
            secure: false,
            ..key_a.clone()
        };

        let _ = sender.client_for(&key_a).expect("first");
        assert_eq!(sender.cached_client_count(), 1);
        let _ = sender.client_for(&key_a).expect("reused");
        assert_eq!(sender.cached_client_count(), 1);

        let _ = sender.client_for(&key_b).expect("distinct ip");
        assert_eq!(sender.cached_client_count(), 2);

        let _ = sender.client_for(&key_http).expect("distinct tls mode");
        assert_eq!(sender.cached_client_count(), 3);
    }
}
