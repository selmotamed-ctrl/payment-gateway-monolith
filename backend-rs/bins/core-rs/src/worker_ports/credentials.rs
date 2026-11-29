//! Credential verification adapters for the two workers that re-prove a gateway credential set.
//!
//! Port of `CredentialCheckService` (`core-back/engine/runtime/platform.ts:458-773`), restricted to
//! the `PROBE` path the Rust worker tier needs:
//!
//! | Consumer | TypeScript |
//! | :--- | :--- |
//! | `ExpiryNoticeWorker` re-verification (`CredentialVerifier`, AUTO-26) | `credentialCheck.verify(id)` — persists `status` / `last_verified_at` |
//! | `RouteHealthProbeService` half-open probe (`CredentialCheckPort`) | `credentialCheck.verify(id, { gatewayVersionId, persist: false })` — **read-only** |
//!
//! One probe:
//!
//! 1. loads `credential_sets` (`gateway_id`, `env`, `status`);
//! 2. resolves the pinned version (or `gateways.active_version_id`, then the newest `LIVE` one) and
//!    refuses a version that belongs to another gateway (`loadConsumerConfig`'s ownership check);
//! 3. binds the existing [`PgEgressAdapter`] to a synthetic attempt (`credential-check:<id>`, like
//!    the TS `attempt` literal), so the auth recipe, the Vault-decrypted `entries_ciphertext`
//!    values, `allowed_hosts`, the mTLS material, the token cache and the egress policy are exactly
//!    the ones a real payment of that gateway version uses;
//! 4. reads the matching `gateway_environments` row and probes `base_urls.api ?? base_urls.checkout
//!    ?? first`;
//! 5. sends one authenticated `GET` through the bound consumer with `READ_ONLY` + `NEVER` retry
//!    semantics (`BoundEgress::send` reports a gateway HTTP answer as a response, so a 401/403 or a
//!    5xx is classified, never thrown);
//! 6. classifies `401`/`403` as `FAILING` (rejected), any other non-2xx as `FAILING`, a 2xx as
//!    `VERIFIED`, and a transport/policy failure as `FAILING` with its message and optional status.
//!
//! # Deviations (Track P)
//!
//! - The TS `verify` first asks `flowProvider.getCredentialCheckSteps`; a version that defines the
//!   `CREDENTIAL_CHECK` phase runs those declarative steps (`method: "FLOW"`). The flow executor is
//!   not reachable from the worker crate, so this adapter always probes and reports
//!   `method: "PROBE"` — the same deviation the merchant credential-verify route records.
//!   `pg-workers` maps any method other than `FLOW` to the route probe's `BASE_URL` method, so the
//!   route-health surface keeps its TS values.
//! - `CredentialCheckService.ensureVerified` (verify on first use) stays on the engine side; the
//!   worker tier only re-verifies existing sets.
//!
//! Secrets never enter a log line: [`CredentialCheckService`] has a redacting `Debug`, reasons come
//! from fixed templates or a `pg-flow-engine` error that carries no credential value, and
//! `GatewayCredentials` is already redacted.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, NaiveDateTime, Utc};
use pg_flow_engine::adapters::PgEgressAdapter;
use pg_flow_engine::ports::{Attempt, Environment};
use pg_flow_engine::{
    EgressError, EgressPort, EgressRequest, HttpMethod, RetryPolicy, SideEffect,
};
use pg_workers::lifecycle_workers::{
    CredentialVerdict as CredentialVerifierVerdict, CredentialVerifier,
};
use pg_workers::platform_workers::{
    CredentialCheckPort, CredentialVerdict as RouteProbeVerdict,
};
use pg_workers::runtime::WorkerError;
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

/// `CredentialCheckResult.status` when the gateway accepted the credentials.
pub const STATUS_VERIFIED: &str = "VERIFIED";
/// `CredentialCheckResult.status` when the gateway rejected them.
pub const STATUS_FAILING: &str = "FAILING";
/// `CredentialCheckResult.method` for the authenticated probe.
pub const METHOD_PROBE: &str = "PROBE";

/// The probe accepted the credentials (`runProbeCheck` success reason).
pub const REASON_VERIFIED: &str = "The gateway accepted the credentials";
/// The gateway has no configuration version to verify against.
pub const REASON_NO_VERSION: &str =
    "The gateway has no configuration version to verify the credentials against";
/// The version's environment row has no usable base URL.
pub const REASON_NO_BASE_URL: &str = "The gateway environment has no base URL to probe";

/// The verified persist (`record`: `status` plus `lastVerifiedAt`).
const PERSIST_VERIFIED_SQL: &str =
    "UPDATE credential_sets SET status = $2::\"CredentialStatus\", last_verified_at = $3, \
     updated_at = $3 WHERE id = $1";
/// The failing persist (`record`: `status` only; `lastVerifiedAt` keeps its previous value).
const PERSIST_FAILING_SQL: &str =
    "UPDATE credential_sets SET status = $2::\"CredentialStatus\", updated_at = $3 WHERE id = $1";

/// Why the check could not run at all (as opposed to a negative verdict).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CredentialCheckError {
    /// `CREDENTIAL_SET_NOT_FOUND`: the row was deleted between the worker's query and the check.
    #[error("The credential set '{0}' does not exist")]
    NotFound(Uuid),
    #[error("{0}")]
    Database(String),
}

fn database(error: sqlx::Error) -> CredentialCheckError {
    CredentialCheckError::Database(error.to_string())
}

/// The `credential_sets` columns the check needs (the TS `findUnique` projection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialSetIdentity {
    pub credential_set_id: Uuid,
    pub gateway_id: Uuid,
    /// `env` as the `GatewayEnvironmentType` enum text (`LIVE` / `SANDBOX`).
    pub env: String,
    /// `status` as text; the check does not depend on it, the caller may report it.
    pub status: String,
}

impl CredentialSetIdentity {
    #[must_use]
    pub fn from_columns(
        credential_set_id: Uuid,
        gateway_id: Uuid,
        env: impl Into<String>,
        status: impl Into<String>,
    ) -> Self {
        Self {
            credential_set_id,
            gateway_id,
            env: env.into(),
            status: status.into(),
        }
    }

    fn from_row(row: &sqlx::postgres::PgRow) -> Result<Self, CredentialCheckError> {
        let credential_set_id: Uuid = row.try_get("id").map_err(database)?;
        let gateway_id: Uuid = row.try_get("gateway_id").map_err(database)?;
        let env: String = row.try_get("env").map_err(database)?;
        let status: String = row.try_get("status").map_err(database)?;
        Ok(Self::from_columns(
            credential_set_id,
            gateway_id,
            env,
            status,
        ))
    }
}

/// One credential-check verdict (`CredentialCheckResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialCheck {
    pub credential_set_id: Uuid,
    pub gateway_id: Uuid,
    /// The pinned version, or the requested one when the check could not resolve it.
    pub gateway_version_id: Option<Uuid>,
    pub env: String,
    /// [`STATUS_VERIFIED`] or [`STATUS_FAILING`].
    pub status: &'static str,
    /// Always [`METHOD_PROBE`] until the flow branch is ported.
    pub method: &'static str,
    pub reason: Option<String>,
    pub http_status: Option<u16>,
    pub checked_at: DateTime<Utc>,
}

impl CredentialCheck {
    /// The verdict of a probe (or of a probe that could not be built).
    #[must_use]
    pub fn from_probe(
        identity: &CredentialSetIdentity,
        gateway_version_id: Option<Uuid>,
        probe: CredentialProbe,
        checked_at: DateTime<Utc>,
    ) -> Self {
        match probe {
            CredentialProbe::Verified { http_status } => Self {
                credential_set_id: identity.credential_set_id,
                gateway_id: identity.gateway_id,
                gateway_version_id,
                env: identity.env.clone(),
                status: STATUS_VERIFIED,
                method: METHOD_PROBE,
                reason: Some(REASON_VERIFIED.to_owned()),
                http_status: Some(http_status),
                checked_at,
            },
            CredentialProbe::Failing {
                http_status,
                reason,
            } => Self {
                credential_set_id: identity.credential_set_id,
                gateway_id: identity.gateway_id,
                gateway_version_id,
                env: identity.env.clone(),
                status: STATUS_FAILING,
                method: METHOD_PROBE,
                reason: Some(reason),
                http_status,
                checked_at,
            },
        }
    }

    /// A `FAILING` verdict that never reached the gateway.
    #[must_use]
    pub fn failing(
        identity: &CredentialSetIdentity,
        gateway_version_id: Option<Uuid>,
        reason: impl Into<String>,
        checked_at: DateTime<Utc>,
    ) -> Self {
        Self::from_probe(
            identity,
            gateway_version_id,
            CredentialProbe::Failing {
                http_status: None,
                reason: reason.into(),
            },
            checked_at,
        )
    }

    #[must_use]
    pub fn is_verified(&self) -> bool {
        self.status == STATUS_VERIFIED
    }
}

/// The reduced outbound result, before the verdict is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialProbe {
    /// The gateway answered with a 2xx status.
    Verified { http_status: u16 },
    /// The gateway rejected the credentials, answered with another non-2xx status, or the request
    /// never produced an answer.
    Failing {
        http_status: Option<u16>,
        reason: String,
    },
}

impl CredentialProbe {
    /// `runProbeCheck`'s status table.
    #[must_use]
    pub fn from_status(status: u16) -> Self {
        if (200..300).contains(&status) {
            return Self::Verified {
                http_status: status,
            };
        }
        let reason = if status == 401 || status == 403 {
            format!("The gateway rejected the credentials with HTTP {status}")
        } else {
            format!("The gateway answered with HTTP {status}")
        };
        Self::Failing {
            http_status: Some(status),
            reason,
        }
    }

    /// `runProbeCheck`'s catch block: a failure that never produced an HTTP answer keeps its status
    /// when the executor attached one (redirect, oversized body, invalid JSON) and is always
    /// `FAILING` — an executor error is never a verification.
    #[must_use]
    pub fn from_executor_error(error: &EgressError) -> Self {
        Self::Failing {
            http_status: error.status,
            reason: error.message.clone(),
        }
    }

    #[must_use]
    pub fn is_verified(&self) -> bool {
        matches!(self, Self::Verified { .. })
    }
}

/// `baseUrls.api ?? baseUrls.checkout ?? Object.values(baseUrls)[0]`.
#[must_use]
pub fn base_url_of(base_urls: &Value) -> Option<String> {
    let map = base_urls.as_object()?;
    for key in ["api", "checkout"] {
        if let Some(url) = map.get(key).and_then(Value::as_str) {
            if !url.is_empty() {
                return Some(url.to_owned());
            }
        }
    }
    map.values()
        .find_map(|value| value.as_str().filter(|value| !value.is_empty()))
        .map(str::to_owned)
}

/// The synthetic attempt of `CredentialCheckService.verify` (`id: credential-check:<id>`,
/// `reference: CREDENTIAL-CHECK:<id>`, zero amount). It only carries the context
/// [`PgEgressAdapter::bind`] reads; the probe never persists it.
pub fn synthetic_attempt(
    identity: &CredentialSetIdentity,
    gateway_version_id: Uuid,
) -> Result<Attempt, String> {
    let env = Environment::parse(&identity.env).ok_or_else(|| {
        format!(
            "The credential set has an unknown environment '{}'",
            identity.env
        )
    })?;
    let mut attempt = Attempt::new(
        format!("credential-check:{}", identity.credential_set_id),
        format!("CREDENTIAL-CHECK:{}", identity.credential_set_id),
        Decimal::ZERO,
        "LYD",
    );
    attempt.gateway_id = Some(identity.gateway_id.to_string());
    attempt.gateway_version_id = Some(gateway_version_id.to_string());
    attempt.credential_set_id = Some(identity.credential_set_id.to_string());
    attempt.env = env;
    Ok(attempt)
}

/// `CredentialCheckService` over the process egress adapter and Vault.
///
/// One instance serves both workers: [`CredentialVerifier`] (persisting) and
/// [`CredentialCheckPort`] (read-only). Construct it once in the worker runtime from
/// `state.checkout.egress`, so the probe shares the payment path's policy, token cache and
/// credential decryption.
pub struct CredentialCheckService {
    pool: PgPool,
    egress: Arc<PgEgressAdapter>,
}

impl std::fmt::Debug for CredentialCheckService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CredentialCheckService")
            .finish_non_exhaustive()
    }
}

impl CredentialCheckService {
    /// Builds the service from the process egress adapter (`CheckoutPorts::egress`).
    #[must_use]
    pub fn new(pool: PgPool, egress: Arc<PgEgressAdapter>) -> Self {
        Self { pool, egress }
    }

    /// `CredentialCheckService.verify`: probe the set and optionally record the verdict.
    ///
    /// `persist` is the TS `options.persist !== false`: the expiry worker records the verdict on
    /// `credential_sets`, the route-health probe does not.
    ///
    /// # Errors
    /// A missing credential set or a database failure. A gateway rejection is `Ok(FAILING)`.
    pub async fn check(
        &self,
        credential_set_id: Uuid,
        gateway_version_id: Option<Uuid>,
        persist: bool,
    ) -> Result<CredentialCheck, CredentialCheckError> {
        let row = sqlx::query(
            "SELECT id, gateway_id, env::text AS env, status::text AS status \
               FROM credential_sets WHERE id = $1",
        )
        .bind(credential_set_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(database)?;
        let Some(row) = row else {
            return Err(CredentialCheckError::NotFound(credential_set_id));
        };
        let identity = CredentialSetIdentity::from_row(&row)?;
        let checked_at = Utc::now();

        let Some((version_id, version_gateway)) = self
            .resolve_gateway_version(identity.gateway_id, gateway_version_id)
            .await?
        else {
            let check = CredentialCheck::failing(
                &identity,
                gateway_version_id,
                REASON_NO_VERSION,
                checked_at,
            );
            return self.finish(check, persist).await;
        };

        // `loadConsumerConfig`: a credential set may only drive its own gateway's version.
        if version_gateway != identity.gateway_id {
            let check = CredentialCheck::failing(
                &identity,
                Some(version_id),
                format!(
                    "Credential set '{}' does not belong to gateway '{version_gateway}'",
                    identity.credential_set_id
                ),
                checked_at,
            );
            return self.finish(check, persist).await;
        }

        let probe = self.probe_credential_set(&identity, version_id).await?;
        let check = CredentialCheck::from_probe(&identity, Some(version_id), probe, checked_at);
        self.finish(check, persist).await
    }

    /// The consumer build, the environment lookup and the authenticated `GET`.
    ///
    /// A build/probe problem is a `FAILING` verdict (the TS `runProbeCheck` catch); only a database
    /// failure is an error, because TS leaves the environment query outside its try.
    async fn probe_credential_set(
        &self,
        identity: &CredentialSetIdentity,
        version_id: Uuid,
    ) -> Result<CredentialProbe, CredentialCheckError> {
        let attempt = match synthetic_attempt(identity, version_id) {
            Ok(attempt) => attempt,
            Err(reason) => {
                return Ok(CredentialProbe::Failing {
                    http_status: None,
                    reason,
                });
            }
        };
        // `consumerRegistry.getConsumer`: the pinned auth recipe, decrypted entries, allowed hosts,
        // mTLS identity, token cache and egress policy of the real payment path.
        let bound = match self.egress.bind(&attempt).await {
            Ok(bound) => bound,
            Err(error) => {
                return Ok(CredentialProbe::Failing {
                    http_status: None,
                    // `loadConsumerConfig`'s thrown `Error.message`, without the engine code.
                    reason: error.message,
                });
            }
        };
        let Some(base_url) = self.environment_base_url(version_id, &identity.env).await? else {
            return Ok(CredentialProbe::Failing {
                http_status: None,
                reason: REASON_NO_BASE_URL.to_owned(),
            });
        };
        let request = EgressRequest {
            method: HttpMethod::Get,
            url: base_url,
            headers: BTreeMap::new(),
            body: None,
            // `0` keeps `BoundEgress`'s timeout, which is `gateway_settings.timeout_ms` (15 s
            // default) — the TS `request.timeoutMs ?? config.timeoutMs ?? 15000`.
            timeout_ms: 0,
            side_effect: SideEffect::ReadOnly,
            retry_policy: RetryPolicy::Never,
            point_of_no_return: false,
        };
        Ok(match bound.send(request).await {
            Ok(response) => CredentialProbe::from_status(response.status),
            Err(error) => CredentialProbe::from_executor_error(&error),
        })
    }

    /// `db.gatewayEnvironment.findFirst({ gatewayVersionId, env })` and its base URL. There is no
    /// fallback to another environment, exactly like TS.
    async fn environment_base_url(
        &self,
        version_id: Uuid,
        env: &str,
    ) -> Result<Option<String>, CredentialCheckError> {
        let row = sqlx::query(
            "SELECT base_urls FROM gateway_environments \
              WHERE gateway_version_id = $1 AND env::text = $2 \
              ORDER BY created_at ASC, id ASC LIMIT 1",
        )
        .bind(version_id)
        .bind(env)
        .fetch_optional(&self.pool)
        .await
        .map_err(database)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let base_urls: Option<Value> = row.try_get("base_urls").map_err(database)?;
        Ok(base_urls.as_ref().and_then(base_url_of))
    }

    /// `resolveGatewayVersion`: the pinned id, else `activeVersionId`, else the newest `LIVE` one.
    /// Returns the version and the gateway the row itself belongs to.
    async fn resolve_gateway_version(
        &self,
        gateway_id: Uuid,
        pinned: Option<Uuid>,
    ) -> Result<Option<(Uuid, Uuid)>, CredentialCheckError> {
        if let Some(pinned) = pinned {
            let owner: Option<Uuid> = sqlx::query_scalar::<_, Uuid>(
                "SELECT gateway_id FROM gateway_versions WHERE id = $1",
            )
            .bind(pinned)
            .fetch_optional(&self.pool)
            .await
            .map_err(database)?;
            return Ok(owner.map(|owner| (pinned, owner)));
        }
        let active: Option<Option<Uuid>> = sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT active_version_id FROM gateways WHERE id = $1",
        )
        .bind(gateway_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(database)?;
        if let Some(active) = active.flatten() {
            let owner: Option<Uuid> = sqlx::query_scalar::<_, Uuid>(
                "SELECT gateway_id FROM gateway_versions WHERE id = $1",
            )
            .bind(active)
            .fetch_optional(&self.pool)
            .await
            .map_err(database)?;
            if let Some(owner) = owner {
                return Ok(Some((active, owner)));
            }
        }
        let live: Option<Uuid> = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM gateway_versions WHERE gateway_id = $1 AND state = 'LIVE' \
              ORDER BY version_number DESC LIMIT 1",
        )
        .bind(gateway_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(database)?;
        Ok(live.map(|version| (version, gateway_id)))
    }

    /// `recordResult` + `record`: `VERIFIED` also stamps `last_verified_at`.
    async fn finish(
        &self,
        check: CredentialCheck,
        persist: bool,
    ) -> Result<CredentialCheck, CredentialCheckError> {
        if persist {
            self.persist(&check).await?;
        }
        Ok(check)
    }

    async fn persist(&self, check: &CredentialCheck) -> Result<(), CredentialCheckError> {
        let now: NaiveDateTime = check.checked_at.naive_utc();
        let sql = if check.status == STATUS_VERIFIED {
            PERSIST_VERIFIED_SQL
        } else {
            PERSIST_FAILING_SQL
        };
        sqlx::query(sql)
            .bind(check.credential_set_id)
            .bind(check.status)
            .bind(now)
            .execute(&self.pool)
            .await
            .map_err(database)?;
        Ok(())
    }
}

/// `CredentialVerifier::verify` mapping (`CredentialVerdict` of the expiry worker).
#[must_use]
pub fn verifier_verdict(check: &CredentialCheck) -> CredentialVerifierVerdict {
    match &check.reason {
        Some(reason) => CredentialVerifierVerdict::new(check.status).with_reason(reason.clone()),
        None => CredentialVerifierVerdict::new(check.status),
    }
}

/// `CredentialCheckPort::verify` mapping (`CredentialVerdict` of the route-health probe).
#[must_use]
pub fn route_probe_verdict(check: &CredentialCheck) -> RouteProbeVerdict {
    RouteProbeVerdict {
        status: check.status.to_owned(),
        method: check.method.to_owned(),
        reason: check.reason.clone(),
        http_status: check.http_status.map(i32::from),
    }
}

/// AUTO-26: the scheduled re-verification persists the verdict on `credential_sets`.
#[async_trait::async_trait]
impl CredentialVerifier for CredentialCheckService {
    async fn verify(
        &self,
        credential_set_id: Uuid,
    ) -> Result<CredentialVerifierVerdict, WorkerError> {
        let check = self
            .check(credential_set_id, None, true)
            .await
            .map_err(|error| WorkerError::Failed(format!("credential check: {error}")))?;
        Ok(verifier_verdict(&check))
    }
}

/// The route-health half-open probe is read-only: it must never record a verdict
/// (`persist: false`).
#[async_trait::async_trait]
impl CredentialCheckPort for CredentialCheckService {
    async fn verify(
        &self,
        credential_set_id: Uuid,
        gateway_version_id: Option<Uuid>,
    ) -> Result<RouteProbeVerdict, String> {
        let check = self
            .check(credential_set_id, gateway_version_id, false)
            .await
            .map_err(|error| error.to_string())?;
        Ok(route_probe_verdict(&check))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn identity() -> CredentialSetIdentity {
        CredentialSetIdentity::from_columns(Uuid::nil(), Uuid::nil(), "LIVE", "UNTESTED")
    }

    fn lazy_pool() -> PgPool {
        sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgresql://user@127.0.0.1:1/unreachable")
            .expect("lazy pool")
    }

    #[test]
    fn a_2xx_answer_verifies_the_credential_set() {
        assert_eq!(
            CredentialProbe::from_status(200),
            CredentialProbe::Verified { http_status: 200 }
        );
        assert_eq!(
            CredentialProbe::from_status(204),
            CredentialProbe::Verified { http_status: 204 }
        );
    }

    #[test]
    fn a_401_or_403_is_a_rejection_with_the_http_status() {
        for status in [401_u16, 403] {
            assert_eq!(
                CredentialProbe::from_status(status),
                CredentialProbe::Failing {
                    http_status: Some(status),
                    reason: format!("The gateway rejected the credentials with HTTP {status}"),
                }
            );
        }
    }

    #[test]
    fn a_5xx_is_failing_with_the_http_status() {
        let probe = CredentialProbe::from_status(503);
        assert_eq!(
            probe,
            CredentialProbe::Failing {
                http_status: Some(503),
                reason: "The gateway answered with HTTP 503".to_owned(),
            }
        );
        assert!(!probe.is_verified());
    }

    #[test]
    fn any_other_non_2xx_is_failing() {
        assert_eq!(
            CredentialProbe::from_status(404),
            CredentialProbe::Failing {
                http_status: Some(404),
                reason: "The gateway answered with HTTP 404".to_owned(),
            }
        );
    }

    #[test]
    fn an_executor_error_keeps_its_status_and_message_and_is_never_verified() {
        let error = EgressError {
            message: "Gateway request timed out".to_owned(),
            status: None,
            retryable: true,
            money_uncertain: false,
        };
        assert_eq!(
            CredentialProbe::from_executor_error(&error),
            CredentialProbe::Failing {
                http_status: None,
                reason: "Gateway request timed out".to_owned(),
            }
        );
        // Even an executor error that carries a 2xx status is a failure, like the TS catch.
        let oversized = EgressError {
            message: "Gateway response exceeds 2097152 bytes".to_owned(),
            status: Some(200),
            retryable: false,
            money_uncertain: false,
        };
        let probe = CredentialProbe::from_executor_error(&oversized);
        assert!(!probe.is_verified());
        assert_eq!(
            probe,
            CredentialProbe::Failing {
                http_status: Some(200),
                reason: "Gateway response exceeds 2097152 bytes".to_owned(),
            }
        );
    }

    #[test]
    fn a_verdict_maps_to_both_worker_traits() {
        let verified = CredentialCheck::from_probe(
            &identity(),
            Some(Uuid::nil()),
            CredentialProbe::Verified { http_status: 201 },
            Utc::now(),
        );
        assert!(verified.is_verified());
        let verifier = verifier_verdict(&verified);
        assert_eq!(verifier.status, "VERIFIED");
        assert_eq!(verifier.reason.as_deref(), Some(REASON_VERIFIED));
        let route = route_probe_verdict(&verified);
        assert_eq!(route.status, "VERIFIED");
        assert_eq!(route.method, "PROBE");
        assert_eq!(route.http_status, Some(201));

        let failing = CredentialCheck::from_probe(
            &identity(),
            None,
            CredentialProbe::from_status(403),
            Utc::now(),
        );
        let verifier = verifier_verdict(&failing);
        assert_eq!(verifier.status, "FAILING");
        assert_eq!(
            verifier.reason.as_deref(),
            Some("The gateway rejected the credentials with HTTP 403")
        );
        assert_eq!(route_probe_verdict(&failing).http_status, Some(403));
    }

    #[test]
    fn the_no_version_verdict_is_failing_with_the_ts_reason() {
        let check = CredentialCheck::failing(&identity(), None, REASON_NO_VERSION, Utc::now());
        assert_eq!(check.status, "FAILING");
        assert_eq!(check.reason.as_deref(), Some(REASON_NO_VERSION));
        assert_eq!(check.http_status, None);
        assert_eq!(check.method, "PROBE");
    }

    #[test]
    fn base_urls_prefer_api_then_checkout_then_the_first_value() {
        assert_eq!(
            base_url_of(&json!({"legacy": "https://legacy", "checkout": "https://checkout"})),
            Some("https://checkout".to_owned())
        );
        assert_eq!(
            base_url_of(&json!({"api": "https://api", "checkout": "https://checkout"})),
            Some("https://api".to_owned())
        );
        assert_eq!(
            base_url_of(&json!({"first": "https://first", "second": "https://second"})),
            Some("https://first".to_owned())
        );
        assert_eq!(base_url_of(&json!({"api": ""})), None);
        assert_eq!(base_url_of(&Value::Null), None);
    }

    #[test]
    fn the_synthetic_attempt_carries_the_probe_context_only() {
        let id = Uuid::parse_str("018f0000-0000-7000-8000-000000000001").expect("uuid");
        let gateway = Uuid::parse_str("018f0000-0000-7000-8000-000000000002").expect("uuid");
        let version = Uuid::parse_str("018f0000-0000-7000-8000-000000000003").expect("uuid");
        let identity = CredentialSetIdentity::from_columns(id, gateway, "SANDBOX", "VERIFIED");
        let attempt = synthetic_attempt(&identity, version).expect("attempt");
        let gateway_text = gateway.to_string();
        let version_text = version.to_string();
        let id_text = id.to_string();
        assert_eq!(attempt.id, format!("credential-check:{id}"));
        assert_eq!(attempt.reference, format!("CREDENTIAL-CHECK:{id}"));
        assert_eq!(attempt.gateway_id.as_deref(), Some(gateway_text.as_str()));
        assert_eq!(
            attempt.gateway_version_id.as_deref(),
            Some(version_text.as_str())
        );
        assert_eq!(attempt.credential_set_id.as_deref(), Some(id_text.as_str()));
        assert_eq!(attempt.env, Environment::Sandbox);
        assert!(attempt.requested_amount.is_zero());
        assert!(attempt.total_charged_amount.is_zero());
        assert_eq!(attempt.currency, "LYD");
    }

    #[test]
    fn an_unknown_environment_is_a_failing_reason_not_a_panic() {
        let identity = CredentialSetIdentity::from_columns(
            Uuid::nil(),
            Uuid::nil(),
            "STAGING",
            "VERIFIED",
        );
        let error = synthetic_attempt(&identity, Uuid::nil()).expect_err("unknown env");
        assert!(error.contains("STAGING"), "{error}");
    }

    #[test]
    fn the_row_projection_keeps_the_three_checked_columns() {
        let id = Uuid::parse_str("018f0000-0000-7000-8000-000000000001").expect("uuid");
        let gateway = Uuid::parse_str("018f0000-0000-7000-8000-000000000002").expect("uuid");
        let identity = CredentialSetIdentity::from_columns(id, gateway, "SANDBOX", "VERIFIED");
        assert_eq!(identity.credential_set_id, id);
        assert_eq!(identity.gateway_id, gateway);
        assert_eq!(identity.env, "SANDBOX");
        assert_eq!(identity.status, "VERIFIED");
    }

    #[test]
    fn the_persist_statements_match_the_record_semantics() {
        assert!(PERSIST_VERIFIED_SQL.contains("last_verified_at = $3"));
        assert!(PERSIST_VERIFIED_SQL.contains("status = $2::\"CredentialStatus\""));
        assert!(!PERSIST_FAILING_SQL.contains("last_verified_at"));
        assert!(PERSIST_FAILING_SQL.contains("status = $2::\"CredentialStatus\""));
        assert!(PERSIST_FAILING_SQL.contains("updated_at = $3"));
    }

    #[test]
    fn a_missing_credential_set_is_a_typed_error() {
        let error = CredentialCheckError::NotFound(Uuid::nil());
        assert_eq!(
            error.to_string(),
            "The credential set '00000000-0000-0000-0000-000000000000' does not exist"
        );
    }

    #[test]
    fn the_service_debug_never_prints_the_vault_or_the_consumer() {
        let egress = Arc::new(PgEgressAdapter::new(
            lazy_pool(),
            Arc::new(pg_flow_engine::adapters::PgVaultAdapter::from_process_env()),
            pg_flow_engine::adapters::EgressAdapterConfig::default(),
        ));
        let service = CredentialCheckService::new(lazy_pool(), egress);
        let rendered = format!("{service:?}");
        assert!(rendered.contains("CredentialCheckService"), "{rendered}");
        assert!(!rendered.contains("KMS"), "{rendered}");
        assert!(!rendered.contains("apiKey"), "{rendered}");
    }
}
