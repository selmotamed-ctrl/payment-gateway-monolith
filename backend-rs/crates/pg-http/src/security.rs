//! Edge security headers (chapter 2 §2).
//!
//! `security_headers()` is the admin/merchant set (CORP `same-origin`). Checkout intentionally
//! uses `cross-origin` for payer resources, as its TS `lib/security/index.ts` does, so its server
//! keeps its own table. `Cache-Control: no-store` unless the handler set one.

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecurityHeaders;

/// The six headers every edge response carries.
#[must_use]
pub fn security_headers() -> [(&'static str, &'static str); 6] {
    [
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
        ("content-security-policy", "frame-ancestors 'none'"),
        ("cross-origin-resource-policy", "same-origin"),
        ("cache-control", "no-store"),
    ]
}

/// Restrictive `Permissions-Policy` header shared by edges and Nginx templates (E-SEC-10).
pub const STRICT_PERMISSIONS_POLICY: &str =
    "accelerometer=(), camera=(), geolocation=(), gyroscope=(), magnetometer=(), microphone=(), payment=(), usb=()";

/// Extended security headers including HSTS and `Permissions-Policy` for HTTPS edges (E-SEC-10).
#[must_use]
pub fn strict_security_headers(preload_hsts: bool) -> [(&'static str, &'static str); 8] {
    let hsts = if preload_hsts {
        "max-age=63072000; includeSubDomains; preload"
    } else {
        "max-age=63072000; includeSubDomains"
    };
    [
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
        (
            "content-security-policy",
            "default-src 'self'; script-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'",
        ),
        ("cross-origin-resource-policy", "same-origin"),
        ("cache-control", "no-store"),
        ("strict-transport-security", hsts),
        ("permissions-policy", STRICT_PERMISSIONS_POLICY),
    ]
}

/// Apply strict E-SEC-10 headers to a header map when not already present.
pub fn apply_strict_security_headers(headers: &mut http::HeaderMap, preload_hsts: bool) {
    use http::header::HeaderName;
    for (name, value) in strict_security_headers(preload_hsts) {
        let Ok(name) = HeaderName::from_bytes(name.as_bytes()) else {
            continue;
        };
        if !headers.contains_key(&name) {
            if let Ok(value) = http::HeaderValue::from_str(value) {
                headers.insert(name, value);
            }
        }
    }
}

/// Apply to a header map, only when the handler has not already set a value.
pub fn apply_security_headers(headers: &mut http::HeaderMap) {
    use http::header::HeaderName;
    for (name, value) in security_headers() {
        let Ok(name) = HeaderName::from_bytes(name.as_bytes()) else {
            continue;
        };
        if !headers.contains_key(&name) {
            if let Ok(value) = http::HeaderValue::from_str(value) {
                headers.insert(name, value);
            }
        }
    }
}

/// `x-powered-by` must never appear.
#[must_use]
pub fn is_forbidden_technology_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("x-powered-by")
}

/// CORS is enabled only when `CORS_ALLOWED_ORIGINS` is set, never with credentials.
#[derive(Debug, Clone, Default)]
pub struct CorsPolicy {
    allowed_origins: Vec<String>,
}

impl CorsPolicy {
    #[must_use]
    pub fn from_csv(raw: Option<&str>) -> Self {
        // `allowedOrigins()` in the TS edges trims and strips trailing slashes before matching.
        Self {
            allowed_origins: raw
                .map(|value| {
                    value
                        .split(',')
                        .map(str::trim)
                        .map(|origin| origin.trim_end_matches('/'))
                        .filter(|origin| !origin.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    #[must_use]
    pub fn is_enabled(&self) -> bool {
        !self.allowed_origins.is_empty()
    }

    /// `None` means "do not emit CORS headers". Matching is exact, like
    /// `allowedOrigins().includes(origin)` in the edges: a configured `*` is only returned when
    /// the request `Origin` is literally `*`, never as a wildcard.
    #[must_use]
    pub fn allow_origin(&self, origin: Option<&str>) -> Option<String> {
        let origin = origin?;
        self.allowed_origins
            .iter()
            .any(|entry| entry == origin)
            .then(|| origin.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_headers() {
        assert_eq!(security_headers().len(), 6);
        assert_eq!(security_headers()[0].1, "nosniff");
    }

    #[test]
    fn cors_requires_configured_origin() {
        let policy = CorsPolicy::from_csv(Some("https://a.example"));
        assert_eq!(
            policy.allow_origin(Some("https://a.example")),
            Some("https://a.example".to_owned())
        );
        assert_eq!(policy.allow_origin(Some("https://b.example")), None);
        assert!(!CorsPolicy::default().is_enabled());
    }

    #[test]
    fn trailing_slashes_are_stripped_like_the_ts_edges() {
        let policy = CorsPolicy::from_csv(Some(" https://a.example/ , https://b.example/// "));
        assert_eq!(
            policy.allow_origin(Some("https://a.example")),
            Some("https://a.example".to_owned())
        );
        assert_eq!(
            policy.allow_origin(Some("https://b.example")),
            Some("https://b.example".to_owned())
        );
    }

    #[test]
    fn a_configured_star_is_not_a_wildcard() {
        // TS compares the Origin against the list with `includes`; `*` never matches a real Origin.
        let policy = CorsPolicy::from_csv(Some("*"));
        assert_eq!(policy.allow_origin(Some("https://evil.example")), None);
        assert_eq!(policy.allow_origin(Some("*")), Some("*".to_owned()));
    }
}
