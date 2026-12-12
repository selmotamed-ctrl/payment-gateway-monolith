//! PII normalization and HMAC-SHA256 blind indexing (E-DB-03).
//!
//! Normalizes emails (trimmed lowercase), phone numbers (E.164 including Libyan `09x`/`02x` ->
//! `+218` rules), card aliases, and canonical IP addresses before computing deterministic 32-byte
//! HMAC-SHA256 blind indexes (`<field>_bidx`) with a dedicated blind-index key.

#![forbid(unsafe_code)]

use std::net::IpAddr;

use crate::digest::hmac_sha256;

/// Normalization domain separator for blind index computation (`E-DB-03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PiiFieldKind {
    Email,
    Phone,
    CardAlias,
    IpAddress,
    TaxId,
    RegistrationNo,
    Name,
}

impl PiiFieldKind {
    #[must_use]
    pub const fn domain_tag(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Phone => "phone",
            Self::CardAlias => "card_alias",
            Self::IpAddress => "ip_address",
            Self::TaxId => "tax_id",
            Self::RegistrationNo => "registration_no",
            Self::Name => "name",
        }
    }
}

/// Normalize an email address (trimmed ASCII/Unicode lowercase).
#[must_use]
pub fn normalize_email(raw: &str) -> String {
    raw.trim().to_lowercase()
}

/// Normalize a phone number to E.164 with Libyan national defaults (`+218`) matching portal input
/// conventions (`09xxxxxxxx` -> `+2189xxxxxxxx`, `00218...` -> `+218...`).
#[must_use]
pub fn normalize_phone_e164(raw: &str) -> String {
    let digits: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '+')
        .collect();
    let stripped = digits.trim();
    if let Some(rest) = stripped.strip_prefix("00") {
        return format!("+{rest}");
    }
    if stripped.starts_with('+') {
        return stripped.to_owned();
    }
    if let Some(local) = stripped.strip_prefix('0') {
        if local.len() == 9 && local.starts_with('9') {
            return format!("+218{local}");
        }
        return format!("+218{local}");
    }
    if stripped.starts_with("218") && stripped.len() >= 11 {
        return format!("+{stripped}");
    }
    if stripped.len() == 9 && stripped.starts_with('9') {
        return format!("+218{stripped}");
    }
    format!("+{stripped}")
}

/// Normalize a card alias as trimmed issuer string.
#[must_use]
pub fn normalize_card_alias(raw: &str) -> String {
    raw.trim().to_owned()
}

/// Normalize an IP address to its RFC canonical textual form (`::ffff:1.2.3.4` unmapped when v4).
#[must_use]
pub fn normalize_ip_canonical(raw: &str) -> String {
    match raw.trim().parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => v6.to_string(),
        },
        Ok(IpAddr::V4(v4)) => v4.to_string(),
        Err(_) => raw.trim().to_ascii_lowercase(),
    }
}

/// Normalize any supported PII value according to [`PiiFieldKind`].
#[must_use]
pub fn normalize_pii(kind: PiiFieldKind, raw: &str) -> String {
    match kind {
        PiiFieldKind::Email => normalize_email(raw),
        PiiFieldKind::Phone => normalize_phone_e164(raw),
        PiiFieldKind::CardAlias => normalize_card_alias(raw),
        PiiFieldKind::IpAddress => normalize_ip_canonical(raw),
        PiiFieldKind::TaxId | PiiFieldKind::RegistrationNo => raw.trim().to_ascii_uppercase(),
        PiiFieldKind::Name => raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
    }
}

/// Compute a 32-byte `HMAC-SHA256` blind index (`<field>_bidx`) over `(field_tag || '\0' || normalized)`.
#[must_use]
pub fn blind_index(blind_key: &[u8], kind: PiiFieldKind, raw: &str) -> [u8; 32] {
    let normalized = normalize_pii(kind, raw);
    let mut msg = Vec::with_capacity(kind.domain_tag().len() + 1 + normalized.len());
    msg.extend_from_slice(kind.domain_tag().as_bytes());
    msg.push(0x00);
    msg.extend_from_slice(normalized.as_bytes());
    let mac = hmac_sha256(blind_key, &msg);
    let mut out = [0_u8; 32];
    let take = mac.len().min(32);
    out[..take].copy_from_slice(&mac[..take]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_libyan_phones_and_emails() {
        assert_eq!(normalize_phone_e164("091-234 5678"), "+218912345678");
        assert_eq!(normalize_phone_e164("00218 91 2345678"), "+218912345678");
        assert_eq!(normalize_phone_e164("+218912345678"), "+218912345678");
        assert_eq!(normalize_email("  Admin@PG.Dev "), "admin@pg.dev");
        assert_eq!(normalize_ip_canonical("::ffff:10.0.0.5"), "10.0.0.5");
    }

    #[test]
    fn blind_index_matches_across_equivalent_formats_and_separates_fields() {
        let key = b"blind-index-dedicated-32byte-key";
        let a = blind_index(key, PiiFieldKind::Phone, "0912345678");
        let b = blind_index(key, PiiFieldKind::Phone, "+218 91 234 5678");
        assert_eq!(a, b);
        let c = blind_index(key, PiiFieldKind::TaxId, "+218912345678");
        assert_ne!(a, c);
    }
}
