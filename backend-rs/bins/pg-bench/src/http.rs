//! Small HTTP client for the load generator and fixture API calls.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use reqwest::Method;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct HttpOutcome {
    pub status: u16,
    pub body: Value,
    pub latency_ms: f64,
}

impl HttpOutcome {
    #[must_use]
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    #[must_use]
    pub fn code(&self) -> Option<&str> {
        self.body.get("code").and_then(Value::as_str)
    }

    /// The product edge may wrap a body in `{ "data": ... }`; flatten it for scenario parsing.
    #[must_use]
    pub fn data(&self) -> &Value {
        self.body.get("data").unwrap_or(&self.body)
    }
}

#[derive(Debug, Clone)]
pub struct BenchHttp {
    client: reqwest::Client,
}

impl BenchHttp {
    pub fn new(insecure_tls: bool) -> Result<Self> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(false)
            .danger_accept_invalid_certs(insecure_tls)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(128)
            .tcp_nodelay(true)
            .user_agent("pg-bench/0.1")
            .build()
            .context("cannot build the benchmark HTTP client")?;
        Ok(Self { client })
    }

    pub async fn get(&self, url: &str, headers: &[(String, String)]) -> Result<HttpOutcome> {
        self.request(Method::GET, url, headers, None, Duration::from_secs(30))
            .await
    }

    pub async fn post_json(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &Value,
    ) -> Result<HttpOutcome> {
        self.request(
            Method::POST,
            url,
            headers,
            Some(body),
            Duration::from_secs(30),
        )
        .await
    }

    pub async fn request(
        &self,
        method: Method,
        url: &str,
        headers: &[(String, String)],
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<HttpOutcome> {
        let started = Instant::now();
        let mut request = self
            .client
            .request(method, url)
            .timeout(timeout)
            .header("accept", "application/json");
        for (name, value) in headers {
            request = request.header(name, value);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request
            .send()
            .await
            .with_context(|| format!("request to {url} failed"))?;
        let status = response.status().as_u16();
        let text = response
            .text()
            .await
            .with_context(|| format!("reading response from {url} failed"))?;
        let body = serde_json::from_str(&text).unwrap_or_else(|_| Value::String(text.clone()));
        Ok(HttpOutcome {
            status,
            body,
            latency_ms: started.elapsed().as_secs_f64() * 1_000.0,
        })
    }
}
