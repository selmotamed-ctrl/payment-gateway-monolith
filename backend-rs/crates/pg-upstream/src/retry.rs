//! Method and status classification for the two retry phases.
//!
//! Port of `{admin,merchant,checkout}-back/lib/coreInternalClient.ts:19-35` and `:461-494`:
//! `REPLAY_SAFE_METHODS`, `IDEMPOTENT_METHODS`, `isUnavailableStatus`, `mayReplayAfterSend`,
//! `retryAttemptsFor` and `normalizeMaxAttempts`.
//!
//! There are two independent decisions:
//!
//! * a **connect-phase** failure sent nothing, so `GET/HEAD/PUT/DELETE/OPTIONS` are always retried;
//! * a **replay after send** can duplicate an effect, so it is limited to read-only methods or
//!   an explicit caller opt-in (`retry_idempotent: Some(true)` or `retry_if_unavailable: true`).
//!   A `PUT`/`DELETE` is never replayed after send even though HTTP calls them idempotent: core's
//!   `PUT` routes create a new version per call. An `Idempotency-Key` alone neither widens the
//!   attempt budget ([`RetryPolicy::attempts_for_request`]) nor authorises replay after send: core
//!   has no replay store (GAP-034), so the key only makes an opt-in replay recognisable on the
//!   other side.

#![forbid(unsafe_code)]

use crate::headers::valid_idempotency_key;

/// The methods the edge forwards to core.
///
/// Port of `CoreHttpMethod` (`coreInternalClient.ts:37`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CoreMethod {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
    Options,
}

impl CoreMethod {
    #[must_use]
    pub const fn all() -> [Self; 7] {
        [
            Self::Get,
            Self::Head,
            Self::Post,
            Self::Put,
            Self::Patch,
            Self::Delete,
            Self::Options,
        ]
    }

    /// Parse an HTTP method case-insensitively; unknown methods are rejected.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            value if value.eq_ignore_ascii_case("GET") => Self::Get,
            value if value.eq_ignore_ascii_case("HEAD") => Self::Head,
            value if value.eq_ignore_ascii_case("POST") => Self::Post,
            value if value.eq_ignore_ascii_case("PUT") => Self::Put,
            value if value.eq_ignore_ascii_case("PATCH") => Self::Patch,
            value if value.eq_ignore_ascii_case("DELETE") => Self::Delete,
            value if value.eq_ignore_ascii_case("OPTIONS") => Self::Options,
            _ => return None,
        })
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Options => "OPTIONS",
        }
    }

    /// `REPLAY_SAFE_METHODS`: a response may be requested again from another node.
    #[must_use]
    pub const fn is_replay_safe(self) -> bool {
        matches!(self, Self::Get | Self::Head | Self::Options)
    }

    /// `IDEMPOTENT_METHODS`: a connect-phase failure may be retried on the next node.
    #[must_use]
    pub const fn is_connect_retryable(self) -> bool {
        matches!(
            self,
            Self::Get | Self::Head | Self::Put | Self::Delete | Self::Options
        )
    }
}

/// Per-call overrides accepted by `CoreCallOptions`.
///
/// Port of `retryIdempotent`, `retryIfUnavailable` and `maxAttempts`
/// (`coreInternalClient.ts:48-51`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RetryOptions {
    /// `None` keeps the method default (`IDEMPOTENT_METHODS`).
    pub retry_idempotent: Option<bool>,
    /// Explicit opt-in used by callers whose request is safe by construction.
    pub retry_if_unavailable: bool,
    /// `None` keeps `RetryPolicy::DEFAULT_MAX_ATTEMPTS`.
    pub max_attempts: Option<u32>,
}

/// `DEFAULT_MAX_ATTEMPTS` and the attempt-count rules.
///
/// Port of `retryAttemptsFor` (`coreInternalClient.ts:485-494`) and `normalizeMaxAttempts`
/// (`:456-459`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Attempts per logical call, at least one.
    pub max_attempts: u32,
}

impl RetryPolicy {
    /// TS `DEFAULT_MAX_ATTEMPTS`.
    pub const DEFAULT_MAX_ATTEMPTS: u32 = 2;

    #[must_use]
    pub fn new(max_attempts: u32) -> Self {
        Self {
            max_attempts: max_attempts.max(1),
        }
    }

    /// How many attempts one logical call may make.
    ///
    /// TS enables retries when `retryIdempotent ?? IDEMPOTENT_METHODS.has(method)`, or when
    /// `retryIfUnavailable` is set.
    #[must_use]
    pub fn attempts_for(self, method: CoreMethod, options: RetryOptions) -> u32 {
        let retry_enabled = options
            .retry_idempotent
            .unwrap_or_else(|| method.is_connect_retryable());
        if !retry_enabled && !options.retry_if_unavailable {
            return 1;
        }
        options.max_attempts.unwrap_or(self.max_attempts).max(1)
    }

    /// `mayReplayAfterSend`: a request that already reached the wire may be replayed.
    ///
    /// An `Idempotency-Key` alone does not authorise replay after send because core has no
    /// persistent replay store (GAP-034) and `PUT` routes create a new version per call; a
    /// mutating request requires explicit caller opt-in.
    #[must_use]
    pub fn may_replay_after_send(
        method: CoreMethod,
        _has_idempotency_key: bool,
        options: RetryOptions,
    ) -> bool {
        method.is_replay_safe()
            || options.retry_idempotent == Some(true)
            || options.retry_if_unavailable
    }

    /// Whether an `Idempotency-Key` may justify replaying a mutation.
    ///
    /// Only a key the edge actually forwards counts. `headers::build_core_headers` drops a key
    /// that does not match [`crate::headers::valid_idempotency_key`] (8–128 characters of
    /// `[A-Za-z0-9._:-]`), so treating any `Some(_)` as a dedupe guarantee would let a `POST` be
    /// replayed onto another node with no key on the wire and duplicate the effect.
    #[must_use]
    pub fn replay_key_present(idempotency_key: Option<&str>) -> bool {
        idempotency_key.is_some_and(valid_idempotency_key)
    }

    /// Attempt budget for one logical request.
    ///
    /// TS parity (`checkout-back/lib/coreInternalClient.ts:485-494`): the budget is decided by the
    /// method and the caller's opt-in only. An `Idempotency-Key` does **not** widen it, because
    /// core has no replay store (GAP-034): a retried mutation (a backup trigger, a drill, a
    /// refund) can start a duplicate job, and the key cannot deduplicate it. A caller that knows
    /// its request is safe sets `retry_idempotent: Some(true)` (or `retry_if_unavailable`), which
    /// [`Self::attempts_for`] already honours.
    #[must_use]
    pub fn attempts_for_request(
        self,
        method: CoreMethod,
        _idempotency_key: Option<&str>,
        options: RetryOptions,
    ) -> u32 {
        // The key is still forwarded (`build_core_headers`) so core can recognise an opt-in
        // replay, but it never widens the budget by itself.
        self.attempts_for(method, options)
    }

    /// `isUnavailableStatus`: 502/503/504 are the only statuses worth trying on another node.
    ///
    /// Core's own 502/503/504 answers prove the node is reachable and must never eject it; they
    /// only justify a replay when the request is replay-safe.
    #[must_use]
    pub const fn retryable_status(status: u16) -> bool {
        matches!(status, 502..=504)
    }

    /// Classify a complete HTTP response for replay.
    ///
    /// Mirrors the `request()` loop: after any HTTP response the node is healthy; the response is
    /// retried only when it is 502/503/504 and the request may be replayed after send.
    #[must_use]
    pub fn retryable(
        method: CoreMethod,
        status: u16,
        idempotency_key: Option<&str>,
        options: RetryOptions,
    ) -> bool {
        if !Self::retryable_status(status) {
            return false;
        }
        Self::may_replay_after_send(method, Self::replay_key_present(idempotency_key), options)
    }
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: Self::DEFAULT_MAX_ATTEMPTS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn methods_parse_case_insensitively_and_round_trip() {
        for method in CoreMethod::all() {
            assert_eq!(CoreMethod::parse(method.as_str()), Some(method));
            assert_eq!(
                CoreMethod::parse(&method.as_str().to_ascii_lowercase()),
                Some(method)
            );
        }
        assert_eq!(CoreMethod::parse("TRACE"), None);
        assert_eq!(CoreMethod::parse(""), None);
    }

    #[test]
    fn replay_and_connect_sets_match_the_ts_constants() {
        for method in CoreMethod::all() {
            let replay_safe = matches!(
                method,
                CoreMethod::Get | CoreMethod::Head | CoreMethod::Options
            );
            let connect_retryable = matches!(
                method,
                CoreMethod::Get
                    | CoreMethod::Head
                    | CoreMethod::Put
                    | CoreMethod::Delete
                    | CoreMethod::Options
            );
            assert_eq!(method.is_replay_safe(), replay_safe, "{method:?}");
            assert_eq!(
                method.is_connect_retryable(),
                connect_retryable,
                "{method:?}"
            );
        }
        assert!(!CoreMethod::Patch.is_connect_retryable());
        assert!(!CoreMethod::Post.is_connect_retryable());
    }

    #[test]
    fn attempt_counts_follow_retry_attempts_for() {
        let policy = RetryPolicy::default();
        let defaults = RetryOptions::default();

        assert_eq!(policy.attempts_for(CoreMethod::Get, defaults), 2);
        assert_eq!(policy.attempts_for(CoreMethod::Head, defaults), 2);
        assert_eq!(policy.attempts_for(CoreMethod::Put, defaults), 2);
        assert_eq!(policy.attempts_for(CoreMethod::Delete, defaults), 2);
        assert_eq!(policy.attempts_for(CoreMethod::Options, defaults), 2);
        assert_eq!(policy.attempts_for(CoreMethod::Post, defaults), 1);
        assert_eq!(policy.attempts_for(CoreMethod::Patch, defaults), 1);

        let opted_in = RetryOptions {
            retry_if_unavailable: true,
            ..RetryOptions::default()
        };
        assert_eq!(policy.attempts_for(CoreMethod::Post, opted_in), 2);

        let idempotent = RetryOptions {
            retry_idempotent: Some(true),
            max_attempts: Some(4),
            ..RetryOptions::default()
        };
        assert_eq!(policy.attempts_for(CoreMethod::Post, idempotent), 4);

        let disabled = RetryOptions {
            retry_idempotent: Some(false),
            ..RetryOptions::default()
        };
        assert_eq!(policy.attempts_for(CoreMethod::Get, disabled), 1);
        assert_eq!(RetryPolicy::new(0).max_attempts, 1);
    }

    #[test]
    fn replay_after_send_is_limited_to_safe_requests() {
        let defaults = RetryOptions::default();
        assert!(RetryPolicy::may_replay_after_send(
            CoreMethod::Get,
            false,
            defaults
        ));
        assert!(RetryPolicy::may_replay_after_send(
            CoreMethod::Options,
            false,
            defaults
        ));
        assert!(!RetryPolicy::may_replay_after_send(
            CoreMethod::Post,
            false,
            defaults
        ));
        assert!(!RetryPolicy::may_replay_after_send(
            CoreMethod::Put,
            false,
            defaults
        ));
        assert!(!RetryPolicy::may_replay_after_send(
            CoreMethod::Delete,
            false,
            defaults
        ));
        assert!(!RetryPolicy::may_replay_after_send(
            CoreMethod::Post,
            true,
            defaults
        ));
        assert!(!RetryPolicy::may_replay_after_send(
            CoreMethod::Put,
            true,
            defaults
        ));
        assert!(!RetryPolicy::may_replay_after_send(
            CoreMethod::Delete,
            true,
            defaults
        ));
        let opt_in = RetryOptions {
            retry_idempotent: Some(true),
            ..RetryOptions::default()
        };
        assert!(RetryPolicy::may_replay_after_send(
            CoreMethod::Patch,
            false,
            opt_in
        ));
    }

    #[test]
    fn only_502_503_504_are_retryable_statuses() {
        for status in [200, 400, 401, 404, 409, 422, 429, 500] {
            assert!(!RetryPolicy::retryable_status(status), "{status}");
        }
        for status in [502, 503, 504] {
            assert!(RetryPolicy::retryable_status(status), "{status}");
        }
    }

    #[test]
    fn retryable_combines_status_and_replay_rules() {
        let defaults = RetryOptions::default();
        assert!(RetryPolicy::retryable(CoreMethod::Get, 503, None, defaults));
        assert!(!RetryPolicy::retryable(
            CoreMethod::Get,
            500,
            None,
            defaults
        ));
        assert!(!RetryPolicy::retryable(
            CoreMethod::Post,
            503,
            None,
            defaults
        ));
        assert!(!RetryPolicy::retryable(
            CoreMethod::Post,
            503,
            Some("order-123456"),
            defaults
        ));
        assert!(!RetryPolicy::retryable(
            CoreMethod::Put,
            503,
            Some("order-123456"),
            defaults
        ));
        assert!(!RetryPolicy::retryable(
            CoreMethod::Delete,
            503,
            Some("order-123456"),
            defaults
        ));
        let opted_in = RetryOptions {
            retry_idempotent: Some(true),
            ..RetryOptions::default()
        };
        assert!(RetryPolicy::retryable(
            CoreMethod::Put,
            503,
            Some("order-123456"),
            opted_in
        ));
        // A key the edge would strip must not authorise a replay.
        assert!(!RetryPolicy::retryable(
            CoreMethod::Post,
            503,
            Some("short"),
            defaults
        ));
        assert!(!RetryPolicy::retryable(
            CoreMethod::Post,
            503,
            Some("id with space"),
            defaults
        ));
        assert!(!RetryPolicy::retryable(
            CoreMethod::Post,
            200,
            Some("order-123456"),
            defaults
        ));
    }

    #[test]
    fn an_idempotency_key_never_widens_the_default_budget() {
        let policy = RetryPolicy::default();
        let defaults = RetryOptions::default();
        // TS `retryAttemptsFor`: the method decides, the key does not. Core has no replay store
        // (GAP-034), so a retried mutation can start a duplicate job.
        assert_eq!(policy.attempts_for(CoreMethod::Post, defaults), 1);
        assert_eq!(
            policy.attempts_for_request(CoreMethod::Post, None, defaults),
            1
        );
        assert_eq!(
            policy.attempts_for_request(CoreMethod::Post, Some("order-12345678"), defaults),
            1
        );
        assert_eq!(
            policy.attempts_for_request(
                CoreMethod::Patch,
                Some("018f0000-0000-7000-8000-000000000001"),
                defaults
            ),
            1
        );

        // A caller that explicitly opts in gets the configured budget.
        let opt_in = RetryOptions {
            retry_idempotent: Some(true),
            max_attempts: Some(3),
            ..RetryOptions::default()
        };
        assert_eq!(
            policy.attempts_for_request(CoreMethod::Post, Some("order-12345678"), opt_in),
            3
        );
        let unavailable = RetryOptions {
            retry_if_unavailable: true,
            ..RetryOptions::default()
        };
        assert_eq!(
            policy.attempts_for_request(CoreMethod::Post, Some("order-12345678"), unavailable),
            2
        );
        let disabled = RetryOptions {
            retry_idempotent: Some(false),
            ..RetryOptions::default()
        };
        assert_eq!(
            policy.attempts_for_request(CoreMethod::Get, Some("order-12345678"), disabled),
            1
        );
        // Reads keep the standard budget.
        assert_eq!(
            policy.attempts_for_request(CoreMethod::Get, None, defaults),
            2
        );

        // `replay_key_present` only checks whether a key is forwardable; it does not authorise
        // replay without explicit opt-in until core implements a replay store (GAP-034).
        assert!(RetryPolicy::replay_key_present(Some("order-12345678")));
        assert!(RetryPolicy::replay_key_present(Some(
            "018f0000-0000-7000-8000-000000000001"
        )));
        assert!(!RetryPolicy::replay_key_present(Some("short")));
        assert!(!RetryPolicy::replay_key_present(Some("has space")));
        assert!(!RetryPolicy::replay_key_present(None));
    }
}
