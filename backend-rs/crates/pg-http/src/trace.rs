//! W3C Trace Context (`traceparent`) propagation and OTLP trace span helpers (E-OPS-01).
//!
//! Format: `00-<32 lowercase hex trace_id>-<16 lowercase hex span_id>-<2 lowercase hex flags>`.
//! Invalid or all-zero trace/span identifiers are rejected and replaced with fresh random IDs.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const TRACEPARENT_HEADER: &str = "traceparent";
pub const TRACESTATE_HEADER: &str = "tracestate";
pub const TRACE_ID_HEADER: &str = "x-trace-id";

/// Validated W3C Trace Context tuple (`00-<trace_id>-<span_id>-<flags>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceContext {
    pub version: u8,
    pub trace_id: String,
    pub span_id: String,
    pub trace_flags: u8,
    pub sampled: bool,
}

impl TraceContext {
    /// Generate a fresh root trace context using CSPRNG-backed UUID v4 entropy.
    #[must_use]
    pub fn generate(sampled: bool) -> Self {
        let trace_bytes = *Uuid::new_v4().as_bytes();
        let span_uuid = Uuid::new_v4();
        let span_bytes = &span_uuid.as_bytes()[..8];
        Self {
            version: 0,
            trace_id: hex_encode(&trace_bytes),
            span_id: hex_encode(span_bytes),
            trace_flags: if sampled { 0x01 } else { 0x00 },
            sampled,
        }
    }

    /// Parse a W3C `traceparent` header (`00-<32hex>-<16hex>-<2hex>`).
    #[must_use]
    pub fn parse_traceparent(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let parts: Vec<&str> = trimmed.split('-').collect();
        if parts.len() != 4 {
            return None;
        }
        let version = parse_hex_u8(parts[0])?;
        if version == 0xff {
            return None;
        }
        let trace_id = parts[1];
        let span_id = parts[2];
        let flags = parse_hex_u8(parts[3])?;

        if trace_id.len() != 32 || !is_lower_hex(trace_id) || trace_id.bytes().all(|b| b == b'0') {
            return None;
        }
        if span_id.len() != 16 || !is_lower_hex(span_id) || span_id.bytes().all(|b| b == b'0') {
            return None;
        }

        Some(Self {
            version,
            trace_id: trace_id.to_owned(),
            span_id: span_id.to_owned(),
            trace_flags: flags,
            sampled: (flags & 0x01) != 0,
        })
    }

    /// Extract incoming valid `traceparent` and derive a child span; otherwise mint a fresh trace.
    #[must_use]
    pub fn from_incoming_or_new(raw_traceparent: Option<&str>) -> Self {
        match raw_traceparent.and_then(Self::parse_traceparent) {
            Some(parent) => parent.child_span(),
            None => Self::generate(true),
        }
    }

    /// Derive a downstream child span keeping the same `trace_id` and sampling flag.
    #[must_use]
    pub fn child_span(&self) -> Self {
        let span_uuid = Uuid::new_v4();
        let span_bytes = &span_uuid.as_bytes()[..8];
        Self {
            version: 0,
            trace_id: self.trace_id.clone(),
            span_id: hex_encode(span_bytes),
            trace_flags: self.trace_flags,
            sampled: self.sampled,
        }
    }

    /// Serialize in W3C `traceparent` header format.
    #[must_use]
    pub fn to_header_value(&self) -> String {
        format!(
            "{:02x}-{}-{}-{:02x}",
            self.version, self.trace_id, self.span_id, self.trace_flags
        )
    }

    /// Produce an OTLP-compatible structured log/span metadata object for JSON exporters.
    #[must_use]
    pub fn otlp_fields(
        &self,
        service: &str,
        operation: &str,
        request_id: &str,
        duration_ms: u64,
        status_code: u16,
    ) -> serde_json::Value {
        serde_json::json!({
            "trace_id": self.trace_id,
            "span_id": self.span_id,
            "trace_flags": format!("{:02x}", self.trace_flags),
            "sampled": self.sampled,
            "service": service,
            "operation": operation,
            "request_id": request_id,
            "duration_ms": duration_ms,
            "http.status_code": status_code,
        })
    }
}

fn parse_hex_u8(s: &str) -> Option<u8> {
    if s.len() != 2 || !is_lower_hex(s) {
        return None;
    }
    u8::from_str_radix(s, 16).ok()
}

fn is_lower_hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_and_parses_valid_traceparent() {
        let ctx = TraceContext::generate(true);
        let header = ctx.to_header_value();
        let parsed = TraceContext::parse_traceparent(&header).expect("valid traceparent");
        assert_eq!(parsed, ctx);
        assert!(parsed.sampled);
        assert_eq!(parsed.trace_id.len(), 32);
        assert_eq!(parsed.span_id.len(), 16);
    }

    #[test]
    fn child_span_preserves_trace_id_and_rotates_span_id() {
        let incoming = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        let child = TraceContext::from_incoming_or_new(Some(incoming));
        assert_eq!(child.trace_id, "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_ne!(child.span_id, "00f067aa0ba902b7");
        assert!(child.sampled);
    }

    #[test]
    fn rejects_all_zero_and_malformed_traceparents() {
        assert!(TraceContext::parse_traceparent(
            "00-00000000000000000000000000000000-00f067aa0ba902b7-01"
        )
        .is_none());
        assert!(TraceContext::parse_traceparent(
            "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01"
        )
        .is_none());
        assert!(TraceContext::parse_traceparent(
            "ff-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"
        )
        .is_none());
        let fallback = TraceContext::from_incoming_or_new(Some("garbage"));
        assert_eq!(fallback.trace_id.len(), 32);
    }
}
