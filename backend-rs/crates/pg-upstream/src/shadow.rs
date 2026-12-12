//! Coexistence route table and shadow-mode mirroring.
//!
//! Port of `design/14-rust-port/08_verification_benchmarks_and_cutover.md` §6.2 and the
//! `pg-upstream` task (P2-T01: "chapter 2 §10 in full + route table + shadow mode + sandbox
//! pools"). During coexistence each edge holds two core pools (`ts` and `rs`); this module decides
//! which one serves a request, whether the request is *mirrored* to the Rust core in shadow mode,
//! and how the two answers are compared.
//!
//! Rules, verbatim from §6.2:
//!
//! * patterns use the inventory syntax (`/internal/merchant/links/:id`) and are matched after path
//!   normalisation; the first match wins and an unmatched path uses `default`;
//! * `shadow` is **GET/HEAD only**: TS serves, the Rust answer is mirrored asynchronously with
//!   `x-pg-shadow: 1`, both responses are normalised and a difference is appended to
//!   `SHADOW_DIFF_PATH` (bounded JSONL) plus a counter;
//! * reads may declare `fallback: ts` (the default for GET/HEAD); **writes never fall back** — a
//!   write route with a TS fallback is refused at load time, and an unavailable Rust pool answers
//!   `503` instead of executing twice.
//!
//! The table is validated when it is loaded, so a misconfiguration fails before a request is
//! served instead of shadowing a write or silently retrying one. The document is the JSON subset
//! of YAML 1.2 (which is what `pgctl route-table` renders); reading hand-written YAML needs a YAML
//! dependency that is not in the workspace manifest, so that remains a recorded gap.
//!
//! Everything here is I/O-free except [`ShadowDiffSink`], which appends at most
//! [`DEFAULT_SHADOW_DIFF_MAX_BYTES`] and then stops writing.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::attempt::AttemptLoop;
use crate::pool::UpstreamPool;
use crate::retry::{CoreMethod, RetryOptions};

/// Header a mirrored request carries so the Rust core can suppress side effects (access logs).
pub const SHADOW_HEADER: &str = "x-pg-shadow";
/// The only accepted value of [`SHADOW_HEADER`].
pub const SHADOW_HEADER_VALUE: &str = "1";

/// A mirror is exactly one attempt: it is never retried, replayed or failed over.
pub const SHADOW_MAX_ATTEMPTS: u32 = 1;

/// The only route-table version this crate understands.
pub const ROUTE_TABLE_VERSION: u32 = 1;

/// Default cap of the diff log (`SHADOW_DIFF_PATH`).
pub const DEFAULT_SHADOW_DIFF_MAX_BYTES: u64 = 8 * 1024 * 1024;

/// A diff record lists at most this many field differences before it is marked truncated.
pub const MAX_DIFF_FIELDS: usize = 16;

/// Longest body preview written to the diff log.
pub const PREVIEW_CHARS: usize = 200;

/// A text body larger than this is compared by length plus its head (documented limit).
pub const TEXT_BODY_LIMIT: usize = 256 * 1024;

/// Bytes of a binary body kept for the comparison (length + head, documented limit).
pub const BINARY_HEAD_BYTES: usize = 64;

/// Which core pool a route uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RouteTarget {
    /// The TypeScript core.
    #[default]
    Ts,
    /// The Rust core.
    Rs,
    /// TS serves, the Rust answer is mirrored and diffed (GET/HEAD only).
    Shadow,
}

impl RouteTarget {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ts => "ts",
            Self::Rs => "rs",
            Self::Shadow => "shadow",
        }
    }
}

/// What an `rs` route does when no Rust node is selectable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fallback {
    /// Fail closed (`503 CORE_UNAVAILABLE`). The only option for a write.
    None,
    /// Serve from the TS pool. Reads only.
    Ts,
}

/// `fallback: ts` is the default for a read, `none` for a write.
#[must_use]
pub const fn default_fallback(method: CoreMethod) -> Fallback {
    if is_read_method(method) {
        Fallback::Ts
    } else {
        Fallback::None
    }
}

/// GET and HEAD are the only methods shadow mode may mirror.
#[must_use]
pub const fn is_read_method(method: CoreMethod) -> bool {
    matches!(method, CoreMethod::Get | CoreMethod::Head)
}

/// One `match:` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteMatch {
    /// Uppercase HTTP method; absent matches every method (and is refused for `shadow`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Inventory-syntax pattern (`:param`, `*`, `**`).
    pub pattern: String,
}

impl RouteMatch {
    #[must_use]
    pub fn matches(&self, method: CoreMethod, path: &str) -> bool {
        if let Some(raw) = self.method.as_deref() {
            match CoreMethod::parse(raw) {
                Some(expected) if expected == method => {}
                _ => return false,
            }
        }
        pattern_matches(&self.pattern, &normalize_path(path))
    }
}

/// One entry of `routes:`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowRoute {
    #[serde(rename = "match")]
    pub matcher: RouteMatch,
    pub target: RouteTarget,
    /// Percentage of matching reads that are mirrored. Defaults to `100`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_percent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<Fallback>,
}

impl ShadowRoute {
    /// `shadow_percent` clamped to `1..=100` (0 is refused at load time).
    #[must_use]
    pub fn percent(&self) -> u8 {
        self.shadow_percent.unwrap_or(100).clamp(1, 100)
    }
}

/// One pool declaration: the environment variable names, never the URLs themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolSpec {
    pub urls_env: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox_urls_env: Option<String>,
}

impl PoolSpec {
    #[must_use]
    pub fn new(urls_env: impl Into<String>, sandbox_urls_env: Option<&str>) -> Self {
        Self {
            urls_env: urls_env.into(),
            sandbox_urls_env: sandbox_urls_env.map(str::to_owned),
        }
    }
}

/// The two pools of the coexistence topology.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutePools {
    #[serde(default = "default_ts_pool")]
    pub ts: PoolSpec,
    #[serde(default = "default_rs_pool")]
    pub rs: PoolSpec,
}

fn default_ts_pool() -> PoolSpec {
    PoolSpec::new("CORE_BACK_URLS", Some("SANDBOX_CORE_BACK_URLS"))
}

fn default_rs_pool() -> PoolSpec {
    PoolSpec::new("CORE_RS_BACK_URLS", Some("SANDBOX_CORE_RS_BACK_URLS"))
}

impl Default for RoutePools {
    fn default() -> Self {
        Self {
            ts: default_ts_pool(),
            rs: default_rs_pool(),
        }
    }
}

/// The coexistence route table (§6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteTable {
    pub version: u32,
    #[serde(default)]
    pub default: RouteTarget,
    #[serde(default)]
    pub pools: RoutePools,
    #[serde(default)]
    pub routes: Vec<ShadowRoute>,
}

/// A table that cannot be served safely.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RouteTableError {
    #[error("the route table is not valid JSON: {0}")]
    InvalidJson(String),
    #[error("the route table could not be read: {0}")]
    Unreadable(String),
    #[error("route table version {0} is not supported; only version 1 is accepted")]
    UnsupportedVersion(u32),
    #[error("`default` must be `ts` or `rs`, not `shadow`")]
    ShadowDefault,
    #[error("route method `{0}` is not an HTTP method")]
    InvalidMethod(String),
    #[error("route pattern `{0}` must be rooted")]
    InvalidPattern(String),
    #[error("a `shadow` route must name GET or HEAD, not `{method}` (`{pattern}`)")]
    ShadowRequiresReadMethod { method: String, pattern: String },
    #[error("a `shadow` route cannot fall back to TS (`{0}`)")]
    ShadowFallback(String),
    #[error("`shadow_percent` must be 1..=100 (`{0}`)")]
    InvalidShadowPercent(String),
    #[error("a write route cannot fall back to TS; it must fail closed (`{0}`)")]
    WriteFallback(String),
}

impl RouteTable {
    /// Parse and validate a table.
    pub fn from_json(raw: &str) -> Result<Self, RouteTableError> {
        let table: Self = match serde_json::from_str(raw) {
            Ok(table) => table,
            Err(error) => return Err(RouteTableError::InvalidJson(error.to_string())),
        };
        table.validate()?;
        Ok(table)
    }

    /// Read and validate a table from disk.
    pub fn load(path: &Path) -> Result<Self, RouteTableError> {
        let raw = std::fs::read_to_string(path)
            .map_err(|error| RouteTableError::Unreadable(error.to_string()))?;
        Self::from_json(&raw)
    }

    /// Refuse a table that could shadow or double-execute a write.
    pub fn validate(&self) -> Result<(), RouteTableError> {
        if self.version != ROUTE_TABLE_VERSION {
            return Err(RouteTableError::UnsupportedVersion(self.version));
        }
        if self.default == RouteTarget::Shadow {
            return Err(RouteTableError::ShadowDefault);
        }
        for route in &self.routes {
            if !route.matcher.pattern.starts_with('/') {
                return Err(RouteTableError::InvalidPattern(
                    route.matcher.pattern.clone(),
                ));
            }
            let method = match route.matcher.method.as_deref() {
                Some(raw) => Some(
                    CoreMethod::parse(raw)
                        .ok_or_else(|| RouteTableError::InvalidMethod(raw.to_owned()))?,
                ),
                None => None,
            };
            let read_only = matches!(method, Some(CoreMethod::Get | CoreMethod::Head));
            match route.target {
                RouteTarget::Shadow => {
                    if !read_only {
                        return Err(RouteTableError::ShadowRequiresReadMethod {
                            method: route
                                .matcher
                                .method
                                .clone()
                                .unwrap_or_else(|| "*".to_owned()),
                            pattern: route.matcher.pattern.clone(),
                        });
                    }
                    if route.fallback == Some(Fallback::Ts) {
                        return Err(RouteTableError::ShadowFallback(
                            route.matcher.pattern.clone(),
                        ));
                    }
                    if route.shadow_percent == Some(0) {
                        return Err(RouteTableError::InvalidShadowPercent(
                            route.matcher.pattern.clone(),
                        ));
                    }
                }
                RouteTarget::Rs => {
                    // A write must never fall back: the TS core would execute it a second time.
                    if route.fallback == Some(Fallback::Ts) && !read_only {
                        return Err(RouteTableError::WriteFallback(
                            route.matcher.pattern.clone(),
                        ));
                    }
                }
                RouteTarget::Ts => {}
            }
        }
        Ok(())
    }

    /// Decide how one request is served.
    ///
    /// First match wins; an unmatched path uses `default`. A `shadow` route is always served by
    /// TS and only mirrored when the method is GET/HEAD and the request is sampled.
    #[must_use]
    pub fn resolve(&self, method: CoreMethod, path: &str) -> RouteDecision {
        let normalized = normalize_path(path);
        let decision = self
            .routes
            .iter()
            .find(|route| route.matcher.matches(method, &normalized))
            .map_or_else(
                || (self.default, false, default_fallback(method)),
                |route| match route.target {
                    RouteTarget::Shadow => {
                        let mirror = is_read_method(method)
                            && shadow_sample(route.percent(), &sampling_key(method, &normalized));
                        (RouteTarget::Ts, mirror, Fallback::None)
                    }
                    RouteTarget::Rs => (
                        RouteTarget::Rs,
                        false,
                        route.fallback.unwrap_or_else(|| default_fallback(method)),
                    ),
                    RouteTarget::Ts => (RouteTarget::Ts, false, Fallback::None),
                },
            );
        RouteDecision {
            target: decision.0,
            mirror: decision.1,
            fallback: decision.2,
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.routes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }
}

/// What the executor must do for one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteDecision {
    /// The pool that serves the client response.
    pub target: RouteTarget,
    /// Mirror the same request to the `rs` pool with [`SHADOW_HEADER`] (never used as the answer).
    pub mirror: bool,
    /// What to do when the serving pool has no selectable node.
    pub fallback: Fallback,
}

impl RouteDecision {
    /// Whether an unavailable pool may be served by TS instead.
    ///
    /// Only an `rs` route with `fallback: ts` (a read) may fail over; a write always fails closed.
    #[must_use]
    pub fn may_fallback_to_ts(&self, target_available: bool) -> bool {
        !target_available && self.target == RouteTarget::Rs && self.fallback == Fallback::Ts
    }
}

/// Collapse duplicate slashes and drop a trailing slash, as the matcher expects.
#[must_use]
pub fn normalize_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut previous_slash = false;
    for character in path.chars() {
        if character == '/' {
            if previous_slash {
                continue;
            }
            previous_slash = true;
        } else {
            previous_slash = false;
        }
        out.push(character);
    }
    if out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

/// Inventory-syntax matching: `:param` and `*` match one segment, `**` matches zero or more.
#[must_use]
pub fn pattern_matches(pattern: &str, path: &str) -> bool {
    let pattern = segments(pattern);
    let path = segments(path);
    let (mut pattern_index, mut path_index) = (0_usize, 0_usize);
    let (mut star, mut mark) = (None::<usize>, 0_usize);
    while path_index < path.len() {
        if pattern_index < pattern.len() && is_single_wildcard(pattern[pattern_index]) {
            pattern_index += 1;
            path_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == "**" {
            star = Some(pattern_index);
            mark = path_index;
            pattern_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == path[path_index] {
            pattern_index += 1;
            path_index += 1;
        } else if let Some(star_index) = star {
            pattern_index = star_index + 1;
            mark += 1;
            path_index = mark;
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == "**" {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

fn segments(value: &str) -> Vec<&str> {
    value
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect()
}

fn is_single_wildcard(token: &str) -> bool {
    token == "*" || token.starts_with(':')
}

/// Deterministic per-request sampling.
///
/// `100` mirrors everything and `0` mirrors nothing; otherwise the request key is hashed with
/// FNV-1a so the same request is sampled the same way on every node and in tests.
#[must_use]
pub fn shadow_sample(percent: u8, key: &str) -> bool {
    if percent >= 100 {
        return true;
    }
    if percent == 0 {
        return false;
    }
    fnv1a64(key.as_bytes()) % 100 < u64::from(percent)
}

fn sampling_key(method: CoreMethod, path: &str) -> String {
    format!("{} {path}", method.as_str())
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The `x-pg-shadow: 1` header a mirrored request must carry.
#[must_use]
pub const fn shadow_headers() -> [(&'static str, &'static str); 1] {
    [(SHADOW_HEADER, SHADOW_HEADER_VALUE)]
}

/// Retry options of a mirror: one attempt, no opt-in replay, no fallback.
#[must_use]
pub const fn shadow_call_options() -> RetryOptions {
    RetryOptions {
        retry_idempotent: Some(false),
        retry_if_unavailable: false,
        max_attempts: Some(SHADOW_MAX_ATTEMPTS),
    }
}

/// The attempt loop a mirror must use.
///
/// Returns `None` for a method shadow mode may not mirror (anything but GET/HEAD), so a write
/// cannot be mirrored by mistake even if the caller skipped [`RouteDecision::mirror`].
#[must_use]
pub fn shadow_attempt_loop<'a>(
    pool: &'a UpstreamPool,
    method: CoreMethod,
) -> Option<AttemptLoop<'a>> {
    if !is_read_method(method) {
        return None;
    }
    Some(AttemptLoop::new(pool, method, None, shadow_call_options()))
}

// ---------------------------------------------------------------------------------------------
// Response normalisation and diffing
// ---------------------------------------------------------------------------------------------

/// A response reduced to its semantic contract (`tools/parity/normalize.ts` rule table).
#[derive(Debug, Clone, PartialEq)]
pub struct NormalisedResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: NormalisedBody,
}

/// The body half of a normalised response.
#[derive(Debug, Clone, PartialEq)]
pub enum NormalisedBody {
    Empty,
    /// Parsed JSON with sorted keys, placeholders and volatile keys removed.
    Json(Value),
    /// Exact UTF-8 text up to [`TEXT_BODY_LIMIT`].
    Text(String),
    /// Text above the limit: compared by length and head only.
    LargeText {
        len: usize,
        head: String,
    },
    /// Non-UTF-8 bytes: compared by length and the first [`BINARY_HEAD_BYTES`] only.
    Binary {
        len: usize,
        head: String,
    },
}

impl NormalisedBody {
    #[must_use]
    pub fn preview(&self) -> String {
        let rendered = match self {
            Self::Empty => "<empty>".to_owned(),
            Self::Json(value) => {
                serde_json::to_string(value).unwrap_or_else(|_| "<json>".to_owned())
            }
            Self::Text(text) => text.clone(),
            Self::LargeText { len, head } => format!("<large-text len={len}> {head}"),
            Self::Binary { len, head } => format!("<binary len={len}> {head}"),
        };
        truncate(&rendered, PREVIEW_CHARS)
    }
}

/// Normalise a response so two cores can be compared.
#[must_use]
pub fn normalise_response(
    status: u16,
    headers: &http::HeaderMap,
    body: &[u8],
) -> NormalisedResponse {
    let mut names = BTreeSet::new();
    for name in headers.keys() {
        names.insert(name.as_str().to_owned());
    }
    let mut kept = BTreeMap::new();
    for name in names {
        if !keep_header(&name) {
            continue;
        }
        let values: Vec<&str> = headers
            .get_all(name.as_str())
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect();
        if values.is_empty() {
            continue;
        }
        let joined = values.join("\n");
        let value = if name.starts_with("ratelimit") {
            replace_numbers(&joined)
        } else {
            joined
        };
        kept.insert(name, value);
    }
    NormalisedResponse {
        status,
        headers: kept,
        body: normalise_body(body),
    }
}

/// Headers that are part of the contract. Everything else (clock, connection, per-core stamps) is
/// dropped so it cannot produce a diff.
fn keep_header(name: &str) -> bool {
    const DROPPED: [&str; 12] = [
        "date",
        "etag",
        "age",
        "server",
        "connection",
        "keep-alive",
        "transfer-encoding",
        "content-length",
        "x-request-id",
        "x-trace-id",
        "x-pg-request-id",
        "x-pg-trace-id",
    ];
    const KEPT: [&str; 7] = [
        "content-type",
        "content-disposition",
        "cache-control",
        "x-content-sha256",
        "retry-after",
        "location",
        "set-cookie",
    ];
    // `x-pg-served-by` names the core that answered, so it always differs during shadow mode.
    if DROPPED.contains(&name) || name == "x-pg-served-by" {
        return false;
    }
    KEPT.contains(&name) || name.starts_with("x-pg-") || name.starts_with("ratelimit")
}

fn replace_numbers(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_number = false;
    for character in value.chars() {
        if character.is_ascii_digit() {
            if !in_number {
                out.push_str("<n>");
                in_number = true;
            }
        } else {
            in_number = false;
            out.push(character);
        }
    }
    out
}

#[must_use]
pub fn normalise_body(body: &[u8]) -> NormalisedBody {
    if body.is_empty() {
        return NormalisedBody::Empty;
    }
    if let Ok(text) = std::str::from_utf8(body) {
        let trimmed = text.trim_start();
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            if let Ok(value) = serde_json::from_str::<Value>(text) {
                return NormalisedBody::Json(normalise_json(value));
            }
        }
        if body.len() <= TEXT_BODY_LIMIT {
            return NormalisedBody::Text(text.to_owned());
        }
        return NormalisedBody::LargeText {
            len: body.len(),
            head: truncate(text, PREVIEW_CHARS),
        };
    }
    NormalisedBody::Binary {
        len: body.len(),
        head: hex_head(body),
    }
}

fn hex_head(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(BINARY_HEAD_BYTES * 2);
    for byte in bytes.iter().take(BINARY_HEAD_BYTES) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn normalise_json(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            let mut sorted = Map::new();
            for (key, item) in entries {
                if is_volatile_key(&key) {
                    continue;
                }
                let item = normalise_json(item);
                let item = if is_set_key(&key) {
                    sorted_set(item)
                } else {
                    item
                };
                sorted.insert(key, item);
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(normalise_json).collect()),
        Value::String(text) => Value::String(normalise_string_value(&text)),
        other => other,
    }
}

fn is_volatile_key(key: &str) -> bool {
    const VOLATILE: [&str; 19] = [
        "requestid",
        "request_id",
        "traceid",
        "trace_id",
        "spanid",
        "span_id",
        "release",
        "commit",
        "build",
        "uptime",
        "generatedat",
        "createdat",
        "updatedat",
        "deletedat",
        "issuedat",
        "expiresat",
        "servertime",
        "nonce",
        "webhook-id",
    ];
    VOLATILE.contains(&key.to_ascii_lowercase().as_str())
}

fn is_set_key(key: &str) -> bool {
    const SETS: [&str; 5] = ["authorities", "scopes", "permissions", "roles", "tags"];
    SETS.contains(&key.to_ascii_lowercase().as_str())
}

fn sorted_set(value: Value) -> Value {
    let items = match value {
        Value::Array(items) => items,
        other => return other,
    };
    let mut keyed: Vec<(String, Value)> = items
        .into_iter()
        .map(|item| {
            let key = serde_json::to_string(&item).unwrap_or_default();
            (key, item)
        })
        .collect();
    keyed.sort_by(|left, right| left.0.cmp(&right.0));
    Value::Array(keyed.into_iter().map(|(_, item)| item).collect())
}

fn normalise_string_value(value: &str) -> String {
    if looks_like_uuid(value) {
        "<uuid>".to_owned()
    } else if looks_like_timestamp(value) {
        "<timestamp>".to_owned()
    } else if looks_like_lsn(value) {
        "<lsn>".to_owned()
    } else if looks_like_jwt(value) {
        "<jwt>".to_owned()
    } else {
        value.to_owned()
    }
}

fn truncate(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut out: String = value.chars().take(limit).collect();
    out.push('…');
    out
}

fn looks_like_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        match index {
            8 | 13 | 18 | 23 => {
                if *byte != b'-' {
                    return false;
                }
            }
            _ => {
                if !byte.is_ascii_hexdigit() {
                    return false;
                }
            }
        }
    }
    true
}

fn looks_like_timestamp(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 20 {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| {
        bytes
            .get(range)
            .is_some_and(|slice| slice.iter().all(u8::is_ascii_digit))
    };
    bytes[4] == b'-'
        && bytes[7] == b'-'
        && (bytes[10] == b'T' || bytes[10] == b' ')
        && bytes[13] == b':'
        && bytes[16] == b':'
        && digits(0..4)
        && digits(5..7)
        && digits(8..10)
        && digits(11..13)
        && digits(14..16)
        && digits(17..19)
}

fn looks_like_lsn(value: &str) -> bool {
    let Some((high, low)) = value.split_once('/') else {
        return false;
    };
    let part = |text: &str| {
        !text.is_empty() && text.len() <= 16 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
    };
    part(high) && part(low)
}

fn looks_like_jwt(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    if parts.len() != 3 {
        return false;
    }
    if !parts[0].starts_with("ey") || parts.iter().any(|part| part.len() < 4) {
        return false;
    }
    parts.iter().all(|part| {
        part.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    })
}

/// One field difference inside a shadow record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiffField {
    Status {
        ts: u16,
        rs: u16,
    },
    Header {
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        ts: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rs: Option<String>,
    },
    Body {
        ts: String,
        rs: String,
    },
}

/// A comparison of the TS and mirrored Rust answers for one request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShadowDiff {
    /// Milliseconds since the Unix epoch (the crate has no calendar dependency).
    #[serde(rename = "atMs")]
    pub at_ms: i64,
    pub method: String,
    pub path: String,
    #[serde(rename = "tsStatus")]
    pub ts_status: u16,
    #[serde(rename = "rsStatus")]
    pub rs_status: u16,
    pub differences: Vec<DiffField>,
    /// More differences existed than [`MAX_DIFF_FIELDS`].
    #[serde(default, skip_serializing_if = "is_false")]
    pub truncated: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl ShadowDiff {
    /// `None` when the two normalised responses agree.
    #[must_use]
    pub fn between(
        method: CoreMethod,
        path: &str,
        at_ms: i64,
        ts: &NormalisedResponse,
        rs: &NormalisedResponse,
    ) -> Option<Self> {
        if ts == rs {
            return None;
        }
        let mut differences = Vec::new();
        let mut truncated = false;
        let mut push = |field: DiffField| {
            if differences.len() < MAX_DIFF_FIELDS {
                differences.push(field);
            } else {
                truncated = true;
            }
        };

        if ts.status != rs.status {
            push(DiffField::Status {
                ts: ts.status,
                rs: rs.status,
            });
        }

        let mut names: BTreeSet<&String> = BTreeSet::new();
        names.extend(ts.headers.keys());
        names.extend(rs.headers.keys());
        for name in names {
            let left = ts.headers.get(name);
            let right = rs.headers.get(name);
            if left == right {
                continue;
            }
            push(DiffField::Header {
                name: name.clone(),
                ts: left.map(|value| truncate(value, PREVIEW_CHARS)),
                rs: right.map(|value| truncate(value, PREVIEW_CHARS)),
            });
        }

        if ts.body != rs.body {
            push(DiffField::Body {
                ts: ts.body.preview(),
                rs: rs.body.preview(),
            });
        }

        Some(Self {
            at_ms,
            method: method.as_str().to_owned(),
            path: normalize_path(path),
            ts_status: ts.status,
            rs_status: rs.status,
            differences,
            truncated,
        })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.differences.is_empty()
    }
}

/// Bounded append-only JSONL writer for [`ShadowDiff`] records.
///
/// Once the byte budget is exhausted the sink stops writing and counts the suppressed records, so
/// a long shadow window cannot fill the disk. Every failure is counted, never panicked on.
#[derive(Debug, Clone)]
pub struct ShadowDiffSink {
    path: PathBuf,
    max_bytes: u64,
    written_bytes: u64,
    records: u64,
    dropped: u64,
    errors: u64,
    full: bool,
}

impl ShadowDiffSink {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>, max_bytes: u64) -> Self {
        Self {
            path: path.into(),
            max_bytes,
            written_bytes: 0,
            records: 0,
            dropped: 0,
            errors: 0,
            full: false,
        }
    }

    #[must_use]
    pub fn with_default_budget(path: impl Into<PathBuf>) -> Self {
        Self::new(path, DEFAULT_SHADOW_DIFF_MAX_BYTES)
    }

    /// Append one record. Returns `true` when it was written.
    pub fn record(&mut self, diff: &ShadowDiff) -> bool {
        if self.full {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        let Ok(mut line) = serde_json::to_string(diff) else {
            self.errors = self.errors.saturating_add(1);
            return false;
        };
        line.push('\n');
        let length = line.len() as u64;
        if self.written_bytes.saturating_add(length) > self.max_bytes {
            self.full = true;
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            Ok(mut file) => {
                use std::io::Write as _;
                if file.write_all(line.as_bytes()).is_err() {
                    self.errors = self.errors.saturating_add(1);
                    return false;
                }
                self.written_bytes = self.written_bytes.saturating_add(length);
                self.records = self.records.saturating_add(1);
                true
            }
            Err(_) => {
                self.errors = self.errors.saturating_add(1);
                false
            }
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn written_bytes(&self) -> u64 {
        self.written_bytes
    }

    #[must_use]
    pub fn records(&self) -> u64 {
        self.records
    }

    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    #[must_use]
    pub fn errors(&self) -> u64 {
        self.errors
    }

    #[must_use]
    pub fn is_full(&self) -> bool {
        self.full
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    const TABLE: &str = r#"
    {
      "version": 1,
      "default": "ts",
      "pools": {
        "ts": { "urls_env": "CORE_BACK_URLS", "sandbox_urls_env": "SANDBOX_CORE_BACK_URLS" },
        "rs": { "urls_env": "CORE_RS_BACK_URLS", "sandbox_urls_env": "SANDBOX_CORE_RS_BACK_URLS" }
      },
      "routes": [
        { "match": { "method": "GET", "pattern": "/internal/merchant/payments" }, "target": "rs" },
        { "match": { "method": "GET", "pattern": "/internal/merchant/links/:id" },
          "target": "shadow", "shadow_percent": 100 },
        { "match": { "method": "POST", "pattern": "/internal/checkout/pay/:linkKey/confirm" },
          "target": "rs", "fallback": "none" }
      ]
    }
    "#;

    fn table() -> RouteTable {
        RouteTable::from_json(TABLE).expect("table")
    }

    fn headers(pairs: &[(&str, &str)]) -> http::HeaderMap {
        let mut map = http::HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                http::HeaderName::from_bytes(name.as_bytes()).expect("name"),
                http::HeaderValue::from_str(value).expect("value"),
            );
        }
        map
    }

    #[test]
    fn documented_table_loads_and_names_the_pools() {
        let table = table();
        assert_eq!(table.version, 1);
        assert_eq!(table.default, RouteTarget::Ts);
        assert_eq!(table.len(), 3);
        assert_eq!(table.pools.ts.urls_env, "CORE_BACK_URLS");
        assert_eq!(table.pools.rs.urls_env, "CORE_RS_BACK_URLS");
        assert_eq!(
            table.pools.rs.sandbox_urls_env.as_deref(),
            Some("SANDBOX_CORE_RS_BACK_URLS")
        );
    }

    #[test]
    fn first_match_wins_and_unmatched_uses_the_default() {
        let table = table();
        let read = table.resolve(CoreMethod::Get, "/internal/merchant/payments");
        assert_eq!(read.target, RouteTarget::Rs);
        assert!(!read.mirror);
        assert_eq!(read.fallback, Fallback::Ts);

        let write = table.resolve(CoreMethod::Post, "/internal/checkout/pay/pl_1/confirm");
        assert_eq!(write.target, RouteTarget::Rs);
        assert_eq!(write.fallback, Fallback::None);
        assert!(!write.may_fallback_to_ts(false));

        let unmatched = table.resolve(CoreMethod::Get, "/internal/admin/merchants");
        assert_eq!(unmatched.target, RouteTarget::Ts);

        // A write that matches nothing also defaults to TS (no shadow, no mirror).
        let unmatched_write = table.resolve(CoreMethod::Delete, "/internal/admin/users/1");
        assert_eq!(unmatched_write.target, RouteTarget::Ts);
        assert!(!unmatched_write.mirror);
    }

    #[test]
    fn parameterised_patterns_match_one_segment() {
        let table = table();
        let shadow = table.resolve(CoreMethod::Get, "/internal/merchant/links/5f1c2d3e");
        assert_eq!(shadow.target, RouteTarget::Ts, "shadow is served by TS");
        assert!(shadow.mirror);
        assert_eq!(shadow.fallback, Fallback::None);

        // Two segments after `links` do not match `:id`.
        let deeper = table.resolve(CoreMethod::Get, "/internal/merchant/links/5f1c/x");
        assert_eq!(deeper.target, RouteTarget::Ts);
        assert!(!deeper.mirror);
    }

    #[test]
    fn a_shadow_route_never_mirrors_a_write() {
        let table = RouteTable::from_json(
            r#"{"version":1,"default":"ts","routes":[
                {"match":{"pattern":"/internal/merchant/payments"},"target":"shadow"}
            ]}"#,
        )
        .expect_err("a shadow route without a read method is refused");
        assert!(matches!(
            table,
            RouteTableError::ShadowRequiresReadMethod { .. }
        ));
    }

    #[test]
    fn a_write_route_cannot_fall_back_to_ts() {
        let error = RouteTable::from_json(
            r#"{"version":1,"default":"ts","routes":[
                {"match":{"method":"POST","pattern":"/internal/merchant/refunds"},"target":"rs","fallback":"ts"}
            ]}"#,
        )
        .expect_err("write fallback");
        assert!(matches!(error, RouteTableError::WriteFallback(_)));

        // The same fallback is fine for a read.
        let read = RouteTable::from_json(
            r#"{"version":1,"default":"ts","routes":[
                {"match":{"method":"GET","pattern":"/internal/merchant/refunds"},"target":"rs","fallback":"ts"}
            ]}"#,
        )
        .expect("read fallback");
        assert!(read
            .resolve(CoreMethod::Get, "/internal/merchant/refunds")
            .may_fallback_to_ts(false));
    }

    #[test]
    fn invalid_tables_are_refused() {
        for (document, expected) in [
            (r#"{"version":2,"default":"ts"}"#, "version"),
            (r#"{"version":1,"default":"shadow"}"#, "default"),
            (
                r#"{"version":1,"default":"ts","routes":[{"match":{"method":"FETCH","pattern":"/x"},"target":"rs"}]}"#,
                "method",
            ),
            (
                r#"{"version":1,"default":"ts","routes":[{"match":{"pattern":"relative"},"target":"rs"}]}"#,
                "rooted",
            ),
            (
                r#"{"version":1,"default":"ts","routes":[{"match":{"method":"GET","pattern":"/x"},"target":"shadow","fallback":"ts"}]}"#,
                "shadow",
            ),
            (
                r#"{"version":1,"default":"ts","routes":[{"match":{"method":"GET","pattern":"/x"},"target":"shadow","shadow_percent":0}]}"#,
                "shadow_percent",
            ),
            (
                r#"{"version":1,"default":"ts","routes":[{"match":{"method":"GET","pattern":"/x"},"target":"rs","unknown":1}]}"#,
                "JSON",
            ),
        ] {
            let error = RouteTable::from_json(document).expect_err(document);
            assert!(error.to_string().contains(expected), "{document}: {error}");
        }
    }

    #[test]
    fn path_normalisation_collapses_slashes_and_trailing_slash() {
        assert_eq!(normalize_path("/a//b///c/"), "/a/b/c");
        assert_eq!(normalize_path("/"), "/");
        assert_eq!(normalize_path(""), "");
        assert!(pattern_matches(
            "/internal/admin/merchants",
            &normalize_path("/internal//admin/merchants/")
        ));
    }

    #[test]
    fn wildcard_patterns() {
        assert!(pattern_matches("/a/:id/c", "/a/1/c"));
        assert!(!pattern_matches("/a/:id/c", "/a/1/2/c"));
        assert!(pattern_matches("/a/*/c", "/a/anything/c"));
        assert!(pattern_matches("/a/**", "/a/b/c/d"));
        assert!(pattern_matches("/a/**/d", "/a/d"));
        assert!(pattern_matches("/a/**/d", "/a/b/c/d"));
        assert!(!pattern_matches("/a/**/d", "/a/b/c"));
        assert!(pattern_matches("/a/b", "/a/b"));
        assert!(!pattern_matches("/a/b", "/a/b/c"));
        assert!(!pattern_matches("/a/b", "/a/c"));
    }

    #[test]
    fn sampling_is_deterministic_and_monotonic() {
        assert!(shadow_sample(100, "GET /x"));
        assert!(!shadow_sample(0, "GET /x"));
        assert_eq!(
            shadow_sample(37, "GET /internal/merchant/payments"),
            shadow_sample(37, "GET /internal/merchant/payments")
        );
        // A partial sample is always a subset of a larger one for the same key.
        for index in 0..500 {
            let key = format!("GET /r/{index}");
            let ten = shadow_sample(10, &key);
            let fifty = shadow_sample(50, &key);
            if ten {
                assert!(fifty, "{key}");
            }
            assert!(!shadow_sample(0, &key), "{key}");
            assert!(shadow_sample(100, &key), "{key}");
        }
    }

    #[test]
    fn a_mirror_is_one_attempt_and_only_for_reads() {
        let pool = UpstreamPool::with_defaults(vec!["https://rs".to_owned()]);
        let options = shadow_call_options();
        assert_eq!(options.max_attempts, Some(SHADOW_MAX_ATTEMPTS));
        assert_eq!(options.retry_idempotent, Some(false));
        assert!(!options.retry_if_unavailable);

        let mut mirror = shadow_attempt_loop(&pool, CoreMethod::Get).expect("read mirror");
        assert_eq!(mirror.max_attempts(), 1);
        // A 503 is returned as-is: the mirror is never replayed on another node.
        mirror.next_node(0).expect("node");
        assert_eq!(
            mirror.record_response(503, 0),
            crate::attempt::AttemptDecision::Accept
        );
        assert!(mirror.next_node(0).is_none());

        assert!(shadow_attempt_loop(&pool, CoreMethod::Post).is_none());
        assert!(shadow_attempt_loop(&pool, CoreMethod::Delete).is_none());
        assert_eq!(shadow_headers(), [("x-pg-shadow", "1")]);
    }

    #[test]
    fn headers_are_filtered_and_rate_limits_are_placeholder() {
        let map = headers(&[
            ("content-type", "application/json"),
            ("date", "Sat, 29 Nov 2026 10:00:00 GMT"),
            ("etag", "W/\"abc\""),
            ("content-length", "12"),
            ("x-request-id", "req-1"),
            ("x-pg-served-by", "core-1"),
            ("x-pg-min-lsn", "0/16B6C50"),
            ("ratelimit-remaining", "42"),
            ("x-internal-hint", "ignore me"),
        ]);
        let normalised = normalise_response(200, &map, b"{}");
        assert_eq!(
            normalised.headers.get("content-type").map(String::as_str),
            Some("application/json")
        );
        assert_eq!(
            normalised.headers.get("x-pg-min-lsn").map(String::as_str),
            Some("0/16B6C50")
        );
        assert_eq!(
            normalised
                .headers
                .get("ratelimit-remaining")
                .map(String::as_str),
            Some("<n>")
        );
        for dropped in [
            "date",
            "etag",
            "content-length",
            "x-request-id",
            "x-pg-served-by",
            "x-internal-hint",
        ] {
            assert!(!normalised.headers.contains_key(dropped), "{dropped}");
        }
    }

    #[test]
    fn json_bodies_are_canonicalised() {
        let left = b"{\"b\":1,\"a\":{\"y\":2,\"x\":1},\"requestId\":\"one\"}";
        let right = b"{\"a\":{\"x\":1,\"y\":2},\"b\":1,\"requestId\":\"two\"}";
        let left = normalise_body(left);
        let right = normalise_body(right);
        assert_eq!(left, right, "key order and volatile keys are normalised");

        // Placeholders make generated values equal.
        let uuid_a = br#"{"id":"018f0000-0000-7000-8000-000000000001"}"#;
        let uuid_b = br#"{"id":"018f1111-1111-7111-8111-111111111111"}"#;
        assert_eq!(normalise_body(uuid_a), normalise_body(uuid_b));
        let stamp_a = br#"{"at":"2026-11-29T10:00:00.123Z"}"#;
        let stamp_b = br#"{"at":"2026-11-29T11:30:04Z"}"#;
        assert_eq!(normalise_body(stamp_a), normalise_body(stamp_b));

        // Set-like arrays are sorted.
        let roles_a = br#"{"roles":["b","a"]}"#;
        let roles_b = br#"{"roles":["a","b"]}"#;
        assert_eq!(normalise_body(roles_a), normalise_body(roles_b));

        // A real difference is preserved.
        assert_ne!(normalise_body(br#"{"a":1}"#), normalise_body(br#"{"a":2}"#));
    }

    #[test]
    fn text_and_binary_bodies_are_compared_without_unbounded_memory() {
        assert_eq!(normalise_body(b"a,b\n1,2\n"), normalise_body(b"a,b\n1,2\n"));
        assert_ne!(normalise_body(b"a,b\n1,2\n"), normalise_body(b"a,b\n2,1\n"));
        assert!(matches!(
            normalise_body(&[0xff, 0xfe, 0x00]),
            NormalisedBody::Binary { len: 3, .. }
        ));
    }

    #[test]
    fn a_diff_lists_the_differences_and_none_when_equal() {
        let map = headers(&[("content-type", "application/json")]);
        let ts = normalise_response(200, &map, br#"{"ok":true}"#);
        let rs = normalise_response(200, &map, br#"{"ok":true}"#);
        assert_eq!(
            ShadowDiff::between(CoreMethod::Get, "/x", 1, &ts, &rs),
            None
        );

        let rs = normalise_response(500, &map, br#"{"ok":false}"#);
        let diff = ShadowDiff::between(CoreMethod::Get, "/x", 1, &ts, &rs).expect("diff");
        assert_eq!(diff.ts_status, 200);
        assert_eq!(diff.rs_status, 500);
        assert!(diff
            .differences
            .contains(&DiffField::Status { ts: 200, rs: 500 }));
        assert!(diff
            .differences
            .iter()
            .any(|field| matches!(field, DiffField::Body { .. })));
        let json = serde_json::to_value(&diff).expect("serialises");
        assert_eq!(json["atMs"], 1);
        assert_eq!(json["method"], "GET");
        assert_eq!(json["tsStatus"], 200);
    }

    #[test]
    fn the_diff_sink_is_bounded_and_never_panics() {
        let path = std::env::temp_dir().join(format!(
            "pg-shadow-diff-{}-{}.jsonl",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_file(&path);

        let map = headers(&[]);
        let ts = normalise_response(200, &map, b"{\"a\":1}");
        let rs = normalise_response(200, &map, b"{\"a\":2}");
        let diff = ShadowDiff::between(CoreMethod::Get, "/x", 1, &ts, &rs).expect("diff");

        let mut sink = ShadowDiffSink::new(&path, 260);
        assert!(sink.record(&diff));
        assert_eq!(sink.records(), 1);
        assert!(sink.written_bytes() > 0);
        // Fill the budget, then the sink stops writing and counts the suppressed records.
        for _ in 0..8 {
            sink.record(&diff);
        }
        assert!(sink.is_full(), "budget was not reached");
        assert!(sink.dropped() >= 1);
        let written = std::fs::read_to_string(&path).expect("log");
        assert!(written.ends_with('\n'));
        assert!(written.len() as u64 <= 260);
        for line in written.lines() {
            let value: serde_json::Value = serde_json::from_str(line).expect("jsonl");
            assert_eq!(value["method"], "GET");
        }

        // A missing directory is an error count, not a panic.
        let mut broken = ShadowDiffSink::new(path.join("nested/missing/diff.jsonl"), 1024);
        assert!(!broken.record(&diff));
        assert_eq!(broken.errors(), 1);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_table_round_trips_through_json() {
        let table = table();
        let rendered = serde_json::to_string(&table).expect("serialises");
        let parsed = RouteTable::from_json(&rendered).expect("parses");
        assert_eq!(parsed, table);
        assert!(json!({"version": 1}).is_object());
    }
}
