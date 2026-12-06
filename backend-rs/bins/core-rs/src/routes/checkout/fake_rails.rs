//! Minimal Fake Rails v2 control-plane client for the Sandbox checkout GET routes.
//!
//! Port of `core-back/engine/rails/FakeRailsControlClient.ts` restricted to the five reads the
//! checkout GET routes use (`listAccounts`, `getAccount`, `accountMovements`, `accountHolds`,
//! `checkoutHelper`):
//!
//! - base URL `FAKE_RAILS_CONTROL_URL`, else `FAKE_RAILS_PUBLIC_BASE_URL`, else
//!   `http://127.0.0.1:4104`; path `<base>/control/...`;
//! - `x-fake-rails-control-token` when `FAKE_RAILS_CONTROL_TOKEN` is configured;
//! - 10 s timeout, `accepted: application/json`, errors mapped exactly like the TS client
//!   (`FAKE_RAILS_UNAVAILABLE` 502 on transport/parse errors, the upstream status otherwise,
//!   `404` stays `404`, `5xx` becomes `502`).
//!
//! The transport is shared with the Sandbox read client in
//! [`crate::routes::fake_rails_control`]: `http:` keeps the plain HTTP/1.1 path used by a
//! co-located emulator, and `https:` uses TLS 1.3 with internal-CA server verification plus a
//! client certificate. TLS material comes from `FAKE_RAILS_CONTROL_CA_PATH`,
//! `FAKE_RAILS_CONTROL_CLIENT_CERT_PATH`, `FAKE_RAILS_CONTROL_CLIENT_KEY_PATH` and the optional
//! `FAKE_RAILS_CONTROL_SERVER_NAME` override; a missing variable fails the request closed with
//! `502 FAKE_RAILS_UNAVAILABLE` before any connection is attempted (see that module's docs).
//! The token is never logged.

#![forbid(unsafe_code)]

use serde_json::Value;

use pg_http::ApiError;

use crate::routes::fake_rails_control::ControlEndpoint;

#[cfg(test)]
use crate::routes::fake_rails_control::parse_response;

/// The configured control-plane client.
#[derive(Debug, Clone)]
pub(super) struct ControlClient {
    endpoint: ControlEndpoint,
}

impl ControlClient {
    /// `new FakeRailsControlClient()` — reads the process environment on every construction, like
    /// the TS module reads `env` lazily.
    pub(super) fn from_env() -> Self {
        Self {
            endpoint: ControlEndpoint::from_env(),
        }
    }

    /// `listAccounts({merchantId, railCode})`.
    pub(super) async fn list_accounts(
        &self,
        merchant_id: Option<&str>,
        rail_code: Option<&str>,
    ) -> Result<Vec<Value>, ApiError> {
        let mut query = Vec::new();
        if let Some(merchant_id) = merchant_id.filter(|value| !value.is_empty()) {
            query.push(format!("merchantId={}", encode_component(merchant_id)));
        }
        if let Some(rail_code) = rail_code.filter(|value| !value.is_empty()) {
            query.push(format!("railCode={}", encode_component(rail_code)));
        }
        let suffix = if query.is_empty() {
            String::new()
        } else {
            format!("?{}", query.join("&"))
        };
        let payload = self.request(&format!("/accounts{suffix}")).await?;
        Ok(payload
            .get("accounts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    /// `getAccount(accountId)`: `None` for an unknown account (the route answers its own 404).
    pub(super) async fn get_account(&self, account_id: &str) -> Result<Option<Value>, ApiError> {
        match self
            .request(&format!("/accounts/{}", encode_component(account_id)))
            .await
        {
            Ok(payload) => Ok(payload.get("account").cloned()),
            Err(error) if error.status == 404 => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// `accountMovements(accountId, limit)`.
    pub(super) async fn account_movements(
        &self,
        account_id: &str,
        limit: &str,
    ) -> Result<Vec<Value>, ApiError> {
        let payload = self
            .request(&format!(
                "/accounts/{}/movements?limit={}",
                encode_component(account_id),
                encode_component(limit)
            ))
            .await?;
        Ok(payload
            .get("movements")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    /// `accountHolds(accountId, limit)`.
    pub(super) async fn account_holds(
        &self,
        account_id: &str,
        limit: &str,
    ) -> Result<Vec<Value>, ApiError> {
        let payload = self
            .request(&format!(
                "/accounts/{}/holds?limit={}",
                encode_component(account_id),
                encode_component(limit)
            ))
            .await?;
        Ok(payload
            .get("holds")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    /// `checkoutHelper(reference)`.
    pub(super) async fn checkout_helper(&self, reference: &str) -> Result<Value, ApiError> {
        self.request(&format!("/checkout-helper/{}", encode_component(reference)))
            .await
    }

    async fn request(&self, path: &str) -> Result<Value, ApiError> {
        self.endpoint.get_json(path).await
    }
}

/// `encodeURIComponent` (unreserved marks kept, everything else `%XX`).
fn encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if keep {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_encoding_matches_encode_uri_component() {
        assert_eq!(encode_component("018f-abc_1.2~"), "018f-abc_1.2~");
        assert_eq!(encode_component("a b/c"), "a%20b%2Fc");
        assert_eq!(encode_component("é"), "%C3%A9");
    }

    #[test]
    fn plain_and_chunked_responses_parse() {
        let response =
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}";
        let (status, body) = parse_response(response).expect("plain");
        assert_eq!(status, 200);
        assert_eq!(body, b"{}");

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n";
        let (status, body) = parse_response(chunked).expect("chunked");
        assert_eq!(status, 200);
        assert_eq!(body, b"{}");
    }

    #[test]
    fn error_statuses_are_mapped_like_the_ts_client() {
        let (status, _) =
            parse_response(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                .expect("status");
        assert_eq!(status, 503);
    }
}
