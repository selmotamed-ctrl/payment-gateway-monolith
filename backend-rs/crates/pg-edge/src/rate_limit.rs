//! `express-rate-limit` v8 key and header parity helpers.
//!
//! Port of two things the three TypeScript edges get from `express-rate-limit` 8.7.1:
//!
//! * `ipKeyGenerator` — the default key generator groups IPv6 addresses by `/56` and keeps
//!   IPv4 addresses exact (`node_modules/express-rate-limit/dist/index.mjs`). Without the
//!   grouping one IPv6 client can rotate host addresses inside its own prefix and multiply its
//!   budget by the size of the prefix.
//! * the `standardHeaders: true` header set. `express-rate-limit` normalises `true` to
//!   `"draft-6"` (`dist/index.mjs:763`) and then sets `RateLimit-Policy`,
//!   `RateLimit-Limit`, `RateLimit-Remaining` and `RateLimit-Reset` on every response
//!   (`:934-961`), plus `Retry-After` when the request is refused (`:1009-1016`).
//!
//! A limiter configured with `standardHeaders: false` — the per-account failure limiters, the
//! per-address external ceiling and the inbound per-address ceiling — emits **none** of these,
//! not even `Retry-After`, because `:1011` requires `legacyHeaders || standardHeaders`. Callers
//! must therefore pass `standard = false` instead of emitting a partial set.

#![forbid(unsafe_code)]

use std::net::{IpAddr, Ipv6Addr};

/// The IPv6 prefix length `ipKeyGenerator` groups by.
pub const IPV6_KEY_PREFIX_BITS: u32 = 56;

/// `ipKeyGenerator`: IPv4 addresses are used verbatim; IPv6 addresses are masked to `/56`.
///
/// The masked address is rendered in compressed form without a `/56` suffix, exactly like the
/// `ipKeyGenerator` string the TypeScript edges use as the limiter key.
#[must_use]
pub fn ip_key(raw: &str) -> String {
    match crate::client_ip::parse_ip(raw) {
        Some(IpAddr::V4(address)) => address.to_string(),
        Some(IpAddr::V6(address)) => {
            let mut octets = address.octets();
            // 56 bits = the first seven octets; everything after them is zeroed.
            for octet in octets.iter_mut().skip(7) {
                *octet = 0;
            }
            Ipv6Addr::from(octets).to_string()
        }
        None => raw.to_owned(),
    }
}

/// The `express-rate-limit` draft-6 header set of one limiter decision.
///
/// `reset_seconds` is the `RateLimit-Reset`/`Retry-After` delta in seconds, `window_seconds` the
/// `RateLimit-Policy` window (`w=`). `throttled` selects the `Retry-After` header, which the TS
/// implementation only sets when the request is refused.
///
/// Returns an empty vector for a `standardHeaders: false` limiter.
#[must_use]
pub fn standard_headers(
    standard: bool,
    limit: u64,
    remaining: u64,
    reset_seconds: u64,
    window_seconds: u64,
    throttled: bool,
) -> Vec<(String, String)> {
    if !standard {
        return Vec::new();
    }
    let mut headers = vec![
        (
            "ratelimit-policy".to_owned(),
            format!("{limit};w={window_seconds}"),
        ),
        ("ratelimit-limit".to_owned(), limit.to_string()),
        ("ratelimit-remaining".to_owned(), remaining.to_string()),
        ("ratelimit-reset".to_owned(), reset_seconds.to_string()),
    ];
    if throttled {
        headers.push(("retry-after".to_owned(), reset_seconds.to_string()));
    }
    headers
}

/// `standardHeaders: true` for a limiter that was **not** refused: the four `RateLimit-*` headers
/// without `Retry-After`.
#[must_use]
pub fn allowed_headers(
    limit: u64,
    remaining: u64,
    reset_seconds: u64,
    window_seconds: u64,
) -> Vec<(String, String)> {
    standard_headers(true, limit, remaining, reset_seconds, window_seconds, false)
}

/// `standardHeaders: true` on a `429`.
#[must_use]
pub fn throttled_headers(
    limit: u64,
    remaining: u64,
    reset_seconds: u64,
    window_seconds: u64,
) -> Vec<(String, String)> {
    standard_headers(true, limit, remaining, reset_seconds, window_seconds, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_keys_are_exact() {
        assert_eq!(ip_key("203.0.113.9"), "203.0.113.9");
        assert_eq!(ip_key("::ffff:203.0.113.9"), "203.0.113.9");
        assert_eq!(ip_key(" 198.51.100.4 "), "198.51.100.4");
        assert_eq!(ip_key("not-an-ip"), "not-an-ip");
        assert_eq!(ip_key(""), "");
    }

    #[test]
    fn ipv6_keys_are_grouped_by_56() {
        assert_eq!(
            ip_key("2001:db8:abcd:1234:5678:9abc:def0:1234"),
            "2001:db8:abcd:1200::"
        );
        // Two addresses in the same /56 share one budget.
        assert_eq!(
            ip_key("2001:db8:abcd:1201::1"),
            ip_key("2001:db8:abcd:12ff::9")
        );
        // A different /56 is a different budget.
        assert_ne!(
            ip_key("2001:db8:abcd:1201::1"),
            ip_key("2001:db8:abcd:1301::1")
        );
        // The prefix length itself is still significant: a /48 boundary falls inside byte 6.
        assert_ne!(
            ip_key("2001:db8:abcd:1201::1"),
            ip_key("2001:db8:abcd:ff01::1")
        );
    }

    #[test]
    fn no_suffix_is_added() {
        assert!(!ip_key("2001:db8::1").contains('/'));
        assert_eq!(IPV6_KEY_PREFIX_BITS, 56);
    }

    #[test]
    fn draft6_headers_match_express_rate_limit() {
        // A refused standardHeaders:true limiter.
        let refused = throttled_headers(600, 0, 42, 60);
        assert_eq!(
            refused,
            vec![
                ("ratelimit-policy".to_owned(), "600;w=60".to_owned()),
                ("ratelimit-limit".to_owned(), "600".to_owned()),
                ("ratelimit-remaining".to_owned(), "0".to_owned()),
                ("ratelimit-reset".to_owned(), "42".to_owned()),
                ("retry-after".to_owned(), "42".to_owned()),
            ]
        );
        // An allowed request carries the four RateLimit-* headers and no Retry-After.
        let allowed = allowed_headers(600, 599, 7, 60);
        assert_eq!(allowed.len(), 4);
        assert!(!allowed.iter().any(|(name, _)| name == "retry-after"));
        // standardHeaders: false emits nothing at all, not even Retry-After.
        assert!(standard_headers(false, 10, 0, 3, 900, true).is_empty());
    }

    #[test]
    fn the_policy_window_is_ceil_seconds() {
        assert_eq!(
            standard_headers(true, 20, 19, 59, 900, false)[0].1,
            "20;w=900"
        );
    }
}
