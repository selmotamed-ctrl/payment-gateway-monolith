//! Execution-plane namespace resolution (`SANDBOX` vs `LIVE`).
//!
//! Every mutable Fake Rails table carries an `execution_plane` column. Provider HTTP requests pick
//! the namespace from `x-pg-plane` / `x-pg-environment` or an explicit body field, falling back to
//! the configured `FAKE_RAILS_EXECUTION_PLANE` (default `SANDBOX`). Control and portal APIs accept
//! `plane` / `executionPlane` in the query, header or JSON body; an unrecognized explicit plane is
//! rejected with `400 INVALID_EXECUTION_PLANE` instead of guessing.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde_json::Value;

use crate::config::Config;
use crate::error::{ApiError, ApiResult};
use crate::http::IncomingRequest;

pub const PLANE_SANDBOX: &str = "SANDBOX";
pub const PLANE_LIVE: &str = "LIVE";

/// Normalizes a plane string, accepting case-insensitive `SANDBOX`/`LIVE` only.
#[must_use]
pub fn normalize_plane(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_uppercase().as_str() {
        "SANDBOX" => Some(PLANE_SANDBOX),
        "LIVE" => Some(PLANE_LIVE),
        _ => None,
    }
}

/// Lenient provider-request normalization: an unset or unknown value falls back to `fallback`
/// (callers that need strict validation use [`normalize_plane`] directly).
#[must_use]
pub fn plane_from_value(value: &str, fallback: &str) -> String {
    if let Some(plane) = normalize_plane(value) {
        return plane.to_owned();
    }
    let upper = value.trim().to_ascii_uppercase();
    if upper.contains("LIVE") {
        PLANE_LIVE.to_owned()
    } else if upper.contains("SANDBOX") {
        PLANE_SANDBOX.to_owned()
    } else {
        fallback.to_owned()
    }
}

/// Whether a provider request explicitly selected a plane through headers/body (as opposed to
/// falling back to the configured default). Read-only legacy inquiries only fall back when the
/// plane was not explicit.
#[must_use]
pub fn provider_plane_is_explicit(headers: &BTreeMap<String, String>, body: &Value) -> bool {
    for header in ["x-pg-plane", "x-pg-environment", "x-execution-plane"] {
        if header_value(headers, header).is_some() {
            return true;
        }
    }
    body_plane_value(body).is_some()
}

#[must_use]
pub fn default_plane(config: &Config) -> String {
    normalize_plane(&config.execution_plane)
        .unwrap_or(PLANE_SANDBOX)
        .to_owned()
}

fn header_value<'a>(headers: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .or_else(|| {
            headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value)
        })
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty())
}

fn body_plane_value(body: &Value) -> Option<&str> {
    let object = body.as_object()?;
    for key in [
        "execution_plane",
        "executionPlane",
        "plane",
        "planeNamespace",
        "namespace",
        "providerEnvironment",
        "env",
        "environment",
    ] {
        if let Some(value) = object.get(key).and_then(Value::as_str) {
            if normalize_plane(value).is_some() {
                return Some(value);
            }
        }
    }
    None
}

/// Resolves the execution-plane namespace for a provider `/rails/*` or `/providers/*` request.
/// Invalid explicit header/body values are rejected with `400 INVALID_EXECUTION_PLANE`.
pub fn resolve_provider_plane(
    state: &crate::state::AppState,
    headers: &BTreeMap<String, String>,
    body: &Value,
) -> ApiResult<String> {
    for header in ["x-pg-plane", "x-pg-environment", "x-execution-plane"] {
        if let Some(raw) = header_value(headers, header) {
            return normalize_plane(raw).map(str::to_owned).ok_or_else(|| {
                ApiError::new(
                    400,
                    "INVALID_EXECUTION_PLANE",
                    format!("{header} must be SANDBOX or LIVE"),
                )
            });
        }
    }
    if let Some(raw) = body_plane_value(body) {
        return Ok(normalize_plane(raw).unwrap_or(PLANE_SANDBOX).to_owned());
    }
    Ok(default_plane(&state.config))
}

/// Resolves the execution-plane namespace for portal/control HTTP requests.
pub fn resolve_http_plane(
    state: &crate::state::AppState,
    request: &IncomingRequest,
) -> ApiResult<String> {
    for key in ["plane", "executionPlane", "execution_plane", "namespace"] {
        if let Some(raw) = request.query.get(key) {
            return normalize_plane(raw).map(str::to_owned).ok_or_else(|| {
                ApiError::new(
                    400,
                    "INVALID_EXECUTION_PLANE",
                    format!("query parameter {key} must be SANDBOX or LIVE"),
                )
            });
        }
    }
    for header in ["x-pg-plane", "x-pg-environment", "x-execution-plane"] {
        if let Some(raw) = header_value(&request.headers, header) {
            return normalize_plane(raw).map(str::to_owned).ok_or_else(|| {
                ApiError::new(
                    400,
                    "INVALID_EXECUTION_PLANE",
                    format!("{header} must be SANDBOX or LIVE"),
                )
            });
        }
    }
    if !request.body.is_empty() {
        if let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(&request.body) {
            for key in ["executionPlane", "execution_plane", "plane", "namespace"] {
                if let Some(raw) = object.get(key).and_then(Value::as_str) {
                    return normalize_plane(raw).map(str::to_owned).ok_or_else(|| {
                        ApiError::new(
                            400,
                            "INVALID_EXECUTION_PLANE",
                            format!("{key} must be SANDBOX or LIVE"),
                        )
                    });
                }
            }
        }
    }
    Ok(default_plane(&state.config))
}

/// Plane filter for optional `?plane=ALL`-style admin reads. Only valid for non-mutating lists.
pub fn resolve_optional_plane_filter(
    state: &crate::state::AppState,
    request: &IncomingRequest,
) -> ApiResult<Option<String>> {
    if let Some(raw) = request
        .query
        .get("plane")
        .or_else(|| request.query.get("executionPlane"))
    {
        if raw.eq_ignore_ascii_case("ALL") {
            return Ok(None);
        }
        return normalize_plane(raw)
            .map(|plane| Some(plane.to_owned()))
            .ok_or_else(|| {
                ApiError::new(
                    400,
                    "INVALID_EXECUTION_PLANE",
                    "plane must be SANDBOX, LIVE or ALL",
                )
            });
    }
    Ok(Some(default_plane(&state.config)))
}

/// Parses a JSON body's optional plane field (used by bulk seed / create helpers).
pub fn plane_from_body_field(body: &Value) -> Option<&'static str> {
    body_plane_value(body).and_then(normalize_plane)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::state::AppState;

    #[test]
    fn normalizes_plane_names_and_falls_back_to_config() {
        assert_eq!(normalize_plane("sandbox"), Some("SANDBOX"));
        assert_eq!(normalize_plane(" LIVE "), Some("LIVE"));
        assert_eq!(normalize_plane("prod"), None);
        assert_eq!(plane_from_value("live", "SANDBOX"), "LIVE");
        assert_eq!(plane_from_value("unknown", "SANDBOX"), "SANDBOX");
    }

    #[test]
    fn provider_plane_header_and_body_are_validated() {
        let mut config = Config::test_config(":memory:");
        config.execution_plane = "SANDBOX".to_owned();
        let state = AppState::new(config).expect("state");
        let mut headers = BTreeMap::new();
        assert_eq!(
            resolve_provider_plane(&state, &headers, &Value::Null).expect("default"),
            "SANDBOX"
        );
        headers.insert("x-pg-environment".to_owned(), "LIVE".to_owned());
        assert_eq!(
            resolve_provider_plane(&state, &headers, &Value::Null).expect("live"),
            "LIVE"
        );
        headers.insert("x-pg-environment".to_owned(), "MARS".to_owned());
        assert_eq!(
            resolve_provider_plane(&state, &headers, &Value::Null)
                .expect_err("invalid")
                .code,
            "INVALID_EXECUTION_PLANE"
        );
        headers.clear();
        assert_eq!(
            resolve_provider_plane(&state, &headers, &serde_json::json!({"env": "LIVE"}))
                .expect("body"),
            "LIVE"
        );
    }
}
