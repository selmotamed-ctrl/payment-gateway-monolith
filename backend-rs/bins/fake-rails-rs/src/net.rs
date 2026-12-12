//! Client address handling: the CIDR allowlist and Express-compatible `trust proxy` resolution.
//!
//! TS: `lib/security/index.ts` (`buildCidrMatcher`) and Express/proxy-addr (`request.ip`).
//!
//! Two addresses are kept distinct on purpose:
//!
//! * the **peer** is the real TCP peer and decides `FAKE_RAILS_ALLOWED_CIDRS`; no forwarded header
//!   can widen or narrow it (the TS `peerAllowlist` uses `socket.remoteAddress` for the same
//!   reason);
//! * the **client** is the peer unless the peer is a configured trusted proxy, in which case the
//!   left-most untrusted hop of `X-Forwarded-For` is used by the login limiter (and is available
//!   to any audit record), exactly like Express `req.ip` with `app.set("trust proxy", …)`. An
//!   untrusted peer always yields itself, so a spoofed header cannot become the limiter key.

#![forbid(unsafe_code)]

use std::net::{IpAddr, Ipv4Addr};

use ipnet::IpNet;

/// Parse one CIDR entry; a bare address becomes `/32` or `/128` like `buildCidrMatcher`.
#[must_use]
pub fn parse_cidr(raw: &str) -> Option<IpNet> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.contains('/') {
        return raw.parse::<IpNet>().ok();
    }
    let address = parse_ip(raw)?;
    let prefix = if address.is_ipv4() { 32 } else { 128 };
    IpNet::new(address, prefix).ok()
}

/// Parse a single address: trim, strip one `::ffff:` mapping and brackets.
#[must_use]
pub fn parse_ip(raw: &str) -> Option<IpAddr> {
    let mut value = raw.trim();
    if value.starts_with('[') && value.ends_with(']') {
        value = &value[1..value.len() - 1];
    }
    if let Some(mapped) = value.strip_prefix("::ffff:") {
        if let Ok(address) = mapped.parse::<Ipv4Addr>() {
            return Some(IpAddr::V4(address));
        }
    }
    let address = value.parse::<IpAddr>().ok()?;
    // `::ffff:1.2.3.4` names the IPv4 address 1.2.3.4 for every consumer (limits, allowlists).
    Some(match address {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        IpAddr::V4(_) => address,
    })
}

/// Collapse an IPv4-mapped IPv6 peer (`::ffff:127.0.0.1`) to the IPv4 address it names.
///
/// A dual-stack listener reports IPv4 peers in the mapped form, and `ipnet` matches families
/// exactly; without this a loopback peer would not be recognised as a trusted proxy.
#[must_use]
pub fn normalize_peer(peer: IpAddr) -> IpAddr {
    match peer {
        IpAddr::V6(address) => address.to_ipv4_mapped().map_or(peer, IpAddr::V4),
        IpAddr::V4(_) => peer,
    }
}

// ---------------------------------------------------------------------------------------------
// CIDR allowlist
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct CidrAllowlist {
    networks: Vec<IpNet>,
}

impl CidrAllowlist {
    #[must_use]
    pub fn parse(cidrs: &str) -> Self {
        let networks = cidrs.split(',').filter_map(parse_cidr).collect();
        Self { networks }
    }

    #[must_use]
    pub fn allows(&self, address: IpAddr) -> bool {
        let normalized = normalize_peer(address);
        if normalized.is_loopback() {
            // TS: `::1` is allowed when either loopback form is listed.
            if self
                .networks
                .iter()
                .any(|network| network.contains(&IpAddr::from([127, 0, 0, 1])))
            {
                return true;
            }
        }
        self.networks
            .iter()
            .any(|network| network.contains(&normalized))
    }
}

// ---------------------------------------------------------------------------------------------
// Trusted proxies
// ---------------------------------------------------------------------------------------------

/// A parsed Express `trust proxy` value (`FAKE_RAILS_TRUST_PROXY`).
///
/// `proxy-addr`/Express semantics: `false` trusts nobody, a number trusts that many hops counted
/// from the socket, and a list trusts the matching addresses (the named ranges `loopback`,
/// `linklocal` and `uniquelocal`, or IPv4/IPv6 CIDRs and bare addresses).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustProxy {
    None,
    Hops(usize),
    Ranges(Vec<IpNet>),
}

impl TrustProxy {
    /// Parses the configuration value. An unsupported value is an error so a typo cannot silently
    /// disable or widen the trusted set at runtime.
    pub fn parse(value: &str) -> Result<Self, String> {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("false") {
            return Ok(Self::None);
        }
        if trimmed.chars().all(|ch| ch.is_ascii_digit()) {
            let hops = trimmed
                .parse::<usize>()
                .map_err(|_| "must be a non-negative hop count".to_owned())?;
            return Ok(Self::Hops(hops));
        }
        let mut ranges = Vec::new();
        for entry in trimmed.split(',') {
            let entry = entry.trim();
            if entry.is_empty() {
                continue;
            }
            match entry.to_ascii_lowercase().as_str() {
                "loopback" => {
                    ranges.push(net("127.0.0.0/8")?);
                    ranges.push(net("::1/128")?);
                }
                "linklocal" => {
                    ranges.push(net("169.254.0.0/16")?);
                    ranges.push(net("fe80::/10")?);
                }
                "uniquelocal" => {
                    ranges.push(net("10.0.0.0/8")?);
                    ranges.push(net("172.16.0.0/12")?);
                    ranges.push(net("192.168.0.0/16")?);
                    ranges.push(net("fc00::/7")?);
                }
                _ => ranges.push(
                    parse_cidr(entry)
                        .ok_or_else(|| format!("contains an invalid subnet '{entry}'"))?,
                ),
            }
        }
        if ranges.is_empty() {
            return Err("must be 'false', a hop count, or a CIDR/keyword list".to_owned());
        }
        Ok(Self::Ranges(ranges))
    }

    /// Whether the hop at `index` (0 = the real peer, then `X-Forwarded-For` from right to left)
    /// is a trusted proxy.
    #[must_use]
    pub fn is_trusted(&self, address: IpAddr, index: usize) -> bool {
        match self {
            Self::None => false,
            Self::Hops(limit) => index < *limit,
            Self::Ranges(networks) => {
                let address = normalize_peer(address);
                networks.iter().any(|network| network.contains(&address))
            }
        }
    }

    /// Express `req.ip`: the left-most untrusted hop of `X-Forwarded-For`, or the peer when the
    /// peer is untrusted or the header is absent/invalid. An invalid header is ignored as a whole
    /// (never partially trusted), so a spoofed value can only ever be observed from a trusted peer.
    #[must_use]
    pub fn client_ip(&self, peer: IpAddr, forwarded_for: Option<&str>) -> IpAddr {
        let peer = normalize_peer(peer);
        if matches!(self, Self::None) {
            return peer;
        }
        let Some(header) = forwarded_for else {
            return peer;
        };
        let Some(forwarded) = parse_forwarded_chain(header) else {
            return peer;
        };
        // Chain order: peer, then the header right-to-left (closest proxy first).
        let mut chain = Vec::with_capacity(forwarded.len() + 1);
        chain.push(peer);
        chain.extend(forwarded.into_iter().rev());
        let mut client = peer;
        for (index, address) in chain.into_iter().enumerate() {
            client = address;
            if !self.is_trusted(address, index) {
                break;
            }
        }
        client
    }
}

fn net(cidr: &str) -> Result<IpNet, String> {
    cidr.parse::<IpNet>()
        .map_err(|_| format!("the built-in subnet '{cidr}' is invalid"))
}

/// Parses every comma-separated entry of `X-Forwarded-For`. All entries must be valid addresses;
/// otherwise the header is ignored (falling back to the peer), which is stricter than Express but
/// keeps a malformed or spoofed value from becoming a limiter key.
fn parse_forwarded_chain(value: &str) -> Option<Vec<IpAddr>> {
    let mut addresses = Vec::new();
    for entry in value.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            return None;
        }
        addresses.push(parse_ip(entry)?);
    }
    if addresses.is_empty() {
        None
    } else {
        Some(addresses)
    }
}

/// TS `parseTrustProxy`, kept as a string helper for configuration diagnostics. The runtime uses
/// [`TrustProxy::parse`].
#[must_use]
pub fn parse_trust_proxy(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed == "false" || trimmed.is_empty() {
        "false".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(value: &str) -> IpAddr {
        parse_ip(value).expect("valid ip")
    }

    fn trust(value: &str) -> TrustProxy {
        TrustProxy::parse(value).expect("valid trust proxy")
    }

    #[test]
    fn allowlist_supports_the_ts_matcher_including_bare_addresses() {
        let allowed = CidrAllowlist::parse("127.0.0.1/32,10.0.0.0/8,10.1.2.3,2001:db8::/32");
        assert!(allowed.allows(ip("127.0.0.1")));
        assert!(allowed.allows(ip("::ffff:10.1.2.3")));
        assert!(allowed.allows(ip("10.1.2.3")));
        assert!(allowed.allows(ip("2001:db8::9")));
        assert!(allowed.allows(ip("::1")));
        assert!(!allowed.allows(ip("203.0.113.9")));
        assert!(allowed.allows(ip("10.1.2.4")));
        assert!(!allowed.allows(ip("2001:db9::9")));
    }

    #[test]
    fn trust_proxy_values_follow_express_semantics() {
        assert_eq!(TrustProxy::parse("false"), Ok(TrustProxy::None));
        assert_eq!(TrustProxy::parse(""), Ok(TrustProxy::None));
        assert_eq!(TrustProxy::parse("2"), Ok(TrustProxy::Hops(2)));
        assert!(matches!(trust("loopback"), TrustProxy::Ranges(ranges) if ranges.len() == 2));
        let named = trust("linklocal, uniquelocal");
        assert!(
            matches!(&named, TrustProxy::Ranges(ranges) if ranges.len() == 6),
            "unexpected: {named:?}"
        );
        let cidrs = trust("127.0.0.0/8, 10.1.2.3");
        assert!(matches!(cidrs, TrustProxy::Ranges(ranges) if ranges.len() == 2));
        assert!(TrustProxy::parse("not-a-proxy").is_err());
        assert!(TrustProxy::parse("loopback,").is_ok());
        assert_eq!(parse_trust_proxy("loopback"), "loopback");
        assert_eq!(parse_trust_proxy("false"), "false");
    }

    #[test]
    fn untrusted_peers_ignore_forwarded_headers_ipv4_and_ipv6() {
        let loopback = trust("loopback");
        assert_eq!(
            loopback.client_ip(ip("203.0.113.50"), Some("10.0.0.1")),
            ip("203.0.113.50")
        );
        assert_eq!(
            loopback.client_ip(ip("2001:db8::50"), Some("10.0.0.1, ::1")),
            ip("2001:db8::50")
        );
        // Even a forwarded address that is itself a trusted proxy never moves the answer.
        assert_eq!(
            loopback.client_ip(ip("198.51.100.7"), Some("127.0.0.1")),
            ip("198.51.100.7")
        );
    }

    #[test]
    fn trusted_peers_use_the_left_most_untrusted_hop_ipv4_and_ipv6() {
        let loopback = trust("loopback");
        assert_eq!(
            loopback.client_ip(ip("127.0.0.1"), Some("203.0.113.9")),
            ip("203.0.113.9")
        );
        assert_eq!(
            loopback.client_ip(ip("::1"), Some("2001:db8::9")),
            ip("2001:db8::9")
        );
        // The right-most forwarded hop (the nearest proxy) is trusted; the next one is not.
        assert_eq!(
            loopback.client_ip(ip("127.0.0.1"), Some("198.51.100.4, 127.0.0.2")),
            ip("198.51.100.4")
        );
        // Every hop trusted: the left-most forwarded address is the client.
        assert_eq!(
            loopback.client_ip(ip("127.0.0.1"), Some("127.0.0.2, ::1")),
            ip("127.0.0.2")
        );
        // A dual-stack listener reports the loopback peer as ::ffff:127.0.0.1.
        assert_eq!(
            loopback.client_ip(ip("::ffff:127.0.0.1"), Some("203.0.113.9")),
            ip("203.0.113.9")
        );
    }

    #[test]
    fn hop_counts_count_from_the_socket() {
        let one = trust("1");
        assert_eq!(
            one.client_ip(ip("127.0.0.1"), Some("198.51.100.4, 203.0.113.9")),
            ip("203.0.113.9")
        );
        let two = trust("2");
        assert_eq!(
            two.client_ip(ip("127.0.0.1"), Some("198.51.100.4, 203.0.113.9")),
            ip("198.51.100.4")
        );
        let none = trust("false");
        assert_eq!(
            none.client_ip(ip("127.0.0.1"), Some("203.0.113.9")),
            ip("127.0.0.1")
        );
    }

    #[test]
    fn cidr_lists_and_invalid_headers() {
        let lan = trust("127.0.0.0/8, 10.0.0.0/8, 2001:db8::/32");
        assert_eq!(
            lan.client_ip(ip("10.0.0.2"), Some("10.0.0.3, 198.51.100.7")),
            ip("198.51.100.7")
        );
        assert_eq!(
            lan.client_ip(ip("2001:db8::2"), Some("2001:db8::3, 2001:db9::7")),
            ip("2001:db9::7")
        );
        // A malformed header is ignored entirely and the peer wins.
        assert_eq!(
            lan.client_ip(ip("127.0.0.1"), Some("not-an-ip")),
            ip("127.0.0.1")
        );
        assert_eq!(
            lan.client_ip(ip("127.0.0.1"), Some("203.0.113.9,")),
            ip("127.0.0.1")
        );
        assert_eq!(lan.client_ip(ip("127.0.0.1"), None), ip("127.0.0.1"));
    }

    #[test]
    fn the_allowlist_peer_and_the_limiter_client_are_distinct() {
        let loopback = trust("loopback");
        let allowed = CidrAllowlist::parse("10.0.0.0/8,127.0.0.0/8");
        // The allowlist input is the real peer; a forwarded value never changes it.
        let peer = ip("203.0.113.50");
        let client = loopback.client_ip(peer, Some("10.1.2.3"));
        assert_eq!(client, peer);
        assert!(!allowed.allows(peer));
        assert!(allowed.allows(ip("10.1.2.3")));
        // A trusted proxy's forwarded value is the limiter identity.
        assert_eq!(
            loopback.client_ip(ip("127.0.0.1"), Some("203.0.113.9")),
            ip("203.0.113.9")
        );
    }

    #[test]
    fn mapped_and_bracketed_addresses_normalise() {
        assert_eq!(parse_ip("::ffff:192.0.2.5"), Some(ip("192.0.2.5")));
        assert_eq!(parse_ip("[::1]"), Some(ip("::1")));
        assert_eq!(parse_ip(" [2001:db8::5] "), Some(ip("2001:db8::5")));
        assert_eq!(parse_ip("nope"), None);
        assert_eq!(
            normalize_peer(ip("::ffff:198.51.100.1")),
            ip("198.51.100.1")
        );
        assert_eq!(normalize_peer(ip("::1")), ip("::1"));
    }

    #[test]
    fn cidr_parsing_defaults_and_rejects() {
        assert_eq!(parse_cidr("10.0.0.0/8"), Some(ipnet("10.0.0.0/8")));
        assert_eq!(parse_cidr("10.1.2.3"), Some(ipnet("10.1.2.3/32")));
        assert_eq!(parse_cidr("fd00::1"), Some(ipnet("fd00::1/128")));
        assert_eq!(parse_cidr("10.0.0.0/33"), None);
        assert_eq!(parse_cidr("not a cidr"), None);
        assert_eq!(parse_cidr("  "), None);
    }

    fn ipnet(value: &str) -> IpNet {
        value.parse().expect("cidr")
    }
}
