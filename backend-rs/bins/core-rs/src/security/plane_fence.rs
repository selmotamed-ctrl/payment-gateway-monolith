//! Sandbox/Live execution-plane boot fence and provider-policy boot validation.
//!
//! A process must be wired to the database of its own execution plane and the installed provider
//! integrations must satisfy the deployment × plane × provider-source policy before it listens or
//! starts a worker. Since schema 51 the fence and provider policy triggers are unconditional;
//! `system_execution_plane` is owner-maintained and cannot be changed by the runtime app role.
//!
//! Testing-server Live emulator/official-sandbox integrations are accepted only when the process
//! holds a valid non-production Ed25519 attestation (`CoreConfig::testing_server_attested`). The
//! ordinary environment escape-hatch (`PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE`) is intentionally
//! gone: production cannot activate testing-server behavior through app config alone.

#![forbid(unsafe_code)]

use std::fmt;

use pg_domain_auth::ExecutionPlane;
use pg_provider_policy::{
    validate_provider_classification, DeploymentEnvironment,
    ExecutionPlane as ProviderExecutionPlane, PolicyContext, ProviderEnvironment, ProviderSource,
};
use sqlx::PgPool;

/// The stable prefix of every refusal (`FATAL_PLANE_FENCE_VIOLATION`).
pub const FATAL_PLANE_FENCE_VIOLATION: &str = "FATAL_PLANE_FENCE_VIOLATION";

/// The single `system_execution_plane` row (`id = 1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaneRow {
    pub plane: ExecutionPlane,
    pub allow_fake_rails: bool,
    pub allow_official_sandbox_on_live: bool,
}

/// Why the process refused to boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaneFenceError {
    /// `system_execution_plane` has no row: the v38/v51 migration did not apply.
    MissingRow,
    /// The process plane and the database plane disagree.
    PlaneMismatch {
        process: ExecutionPlane,
        database: String,
    },
    /// The Live database allows emulated Fake Rails without a valid non-production testing-server
    /// attestation.
    DatabaseAllowsFakeRails,
    /// The Live database allows official sandbox providers without the explicit testing policy.
    DatabaseAllowsOfficialSandbox,
    /// A stored provider integration violates the deployment × plane × provider policy.
    ProviderPolicyViolation { detail: String },
    /// The row could not be read (connection, permission or an unknown plane value).
    Database(String),
}

impl PlaneFenceError {
    /// The exact line the process prints before exiting.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::PlaneMismatch { process, database } => format!(
                "{}: process started with EXECUTION_PLANE={}, but the \
                 connected database has system_execution_plane.plane={database}. Refusing to boot \
                 to prevent Live/Sandbox cross-contamination.",
                FATAL_PLANE_FENCE_VIOLATION,
                process.as_str()
            ),
            Self::MissingRow => format!(
                "{}: system_execution_plane has no id=1 row; the v38/v51 \
                 migration did not apply to this database",
                FATAL_PLANE_FENCE_VIOLATION
            ),
            Self::DatabaseAllowsFakeRails => format!(
                "{}: system_execution_plane.allow_fake_rails is TRUE on the LIVE plane without a valid non-production testing-server attestation (TESTING_SERVER_ATTESTATION)",
                FATAL_PLANE_FENCE_VIOLATION
            ),
            Self::DatabaseAllowsOfficialSandbox => format!(
                "{}: system_execution_plane.allow_official_sandbox_on_live is TRUE on the LIVE plane without the explicit attested testing-server policy",
                FATAL_PLANE_FENCE_VIOLATION
            ),
            Self::ProviderPolicyViolation { detail } => format!(
                "{}: provider policy violation in the connected database: {detail}",
                FATAL_PLANE_FENCE_VIOLATION
            ),
            Self::Database(error) => format!(
                "{}: system_execution_plane could not be read: {error}",
                FATAL_PLANE_FENCE_VIOLATION
            ),
        }
    }
}

impl fmt::Display for PlaneFenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for PlaneFenceError {}

/// The truthiness rule of the TypeScript guard: only `true` (any case, trimmed) enables a flag.
#[must_use]
pub fn truthy(value: Option<&str>) -> bool {
    value
        .map(str::trim)
        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

/// Build the policy context for boot from explicit config/environment values.
#[must_use]
pub fn policy_context(
    execution_plane: ExecutionPlane,
    deployment_environment: DeploymentEnvironment,
    testing_server_attested: bool,
    allow_official_sandbox_on_live: bool,
) -> PolicyContext {
    PolicyContext {
        deployment_environment,
        testing_server_attested: testing_server_attested && !deployment_environment.is_production(),
        allow_official_sandbox_on_live: allow_official_sandbox_on_live
            && testing_server_attested
            && !deployment_environment.is_production(),
        execution_plane: match execution_plane {
            ExecutionPlane::Live => ProviderExecutionPlane::Live,
            ExecutionPlane::Sandbox => ProviderExecutionPlane::Sandbox,
        },
    }
}

/// The database half of the guard: verifies the row plane and the stored testing-server flags
/// against the policy context.
/// # Errors
/// Any [`PlaneFenceError`]; the caller must refuse to serve.
pub fn check_row_with_policy(
    process: ExecutionPlane,
    row: PlaneRow,
    context: &PolicyContext,
) -> Result<(), PlaneFenceError> {
    if row.plane != process {
        return Err(PlaneFenceError::PlaneMismatch {
            process,
            database: row.plane.as_str().to_owned(),
        });
    }
    if process == ExecutionPlane::Live {
        if row.allow_fake_rails
            && validate_provider_classification(
                context,
                ProviderSource::EmulatedFakeRails,
                ProviderEnvironment::Emulator,
            )
            .is_err()
        {
            return Err(PlaneFenceError::DatabaseAllowsFakeRails);
        }
        if row.allow_official_sandbox_on_live
            && validate_provider_classification(
                context,
                ProviderSource::OfficialProvider,
                ProviderEnvironment::Sandbox,
            )
            .is_err()
        {
            return Err(PlaneFenceError::DatabaseAllowsOfficialSandbox);
        }
    }
    Ok(())
}

/// Read the `system_execution_plane` row.
///
/// # Errors
/// [`PlaneFenceError::MissingRow`] when the table has no row, and [`PlaneFenceError::Database`]
/// when the query fails or the stored plane is not `LIVE`/`SANDBOX`.
pub async fn read_plane_row(pool: &PgPool) -> Result<PlaneRow, PlaneFenceError> {
    let row: Option<(String, bool, bool)> = sqlx::query_as(
        "SELECT plane::text, allow_fake_rails, allow_official_sandbox_on_live \
           FROM system_execution_plane WHERE id = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|error| PlaneFenceError::Database(error.to_string()))?;
    let Some((plane, allow_fake_rails, allow_official_sandbox_on_live)) = row else {
        return Err(PlaneFenceError::MissingRow);
    };
    let plane = ExecutionPlane::parse(Some(plane.as_str())).ok_or_else(|| {
        PlaneFenceError::Database(format!("unknown system_execution_plane.plane '{plane}'"))
    })?;
    Ok(PlaneRow {
        plane,
        allow_fake_rails,
        allow_official_sandbox_on_live,
    })
}

/// Validate installed gateway classifications against the policy. This is defense in depth at
/// boot: API/DB triggers reject new violations, but a mis-provisioned database must not serve.
async fn assert_provider_rows_allowed(
    pool: &PgPool,
    context: &PolicyContext,
) -> Result<(), PlaneFenceError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT provider_source::text, provider_environment::text FROM gateways",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| PlaneFenceError::Database(error.to_string()))?;
    for (source, environment) in rows {
        let source = ProviderSource::parse(&source).ok_or_else(|| {
            PlaneFenceError::ProviderPolicyViolation {
                detail: format!("unknown provider_source '{source}'"),
            }
        })?;
        let environment = ProviderEnvironment::parse(&environment).ok_or_else(|| {
            PlaneFenceError::ProviderPolicyViolation {
                detail: format!("unknown provider_environment '{environment}'"),
            }
        })?;
        validate_provider_classification(context, source, environment).map_err(|denial| {
            PlaneFenceError::ProviderPolicyViolation {
                detail: denial.message,
            }
        })?;
    }
    Ok(())
}

/// The full boot gate with an explicit policy context: plane first, then provider rows.
///
/// # Errors
/// Any [`PlaneFenceError`]; the caller must refuse to serve.
pub async fn assert_boot_fence_with_context(
    pool: &PgPool,
    process: ExecutionPlane,
    context: &PolicyContext,
) -> Result<(), PlaneFenceError> {
    let row = read_plane_row(pool).await?;
    check_row_with_policy(process, row, context)?;
    assert_provider_rows_allowed(pool, context).await
}

/// Convenience boot gate using the default local development/testing context from the process
/// environment. Production callers must use [`assert_boot_fence_with_context`] with the config's
/// verified `deployment_environment` and `testing_server_attested` values.
///
/// # Errors
/// Any [`PlaneFenceError`]; the caller must refuse to serve.
pub async fn assert_boot_fence(
    pool: &PgPool,
    process: ExecutionPlane,
) -> Result<(), PlaneFenceError> {
    let deployment = std::env::var("DEPLOYMENT_ENV")
        .ok()
        .and_then(|value| DeploymentEnvironment::parse(&value))
        .unwrap_or(DeploymentEnvironment::Development);
    let context = policy_context(process, deployment, false, false);
    assert_boot_fence_with_context(pool, process, &context).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(plane: ExecutionPlane, allow_fake_rails: bool) -> PlaneRow {
        PlaneRow {
            plane,
            allow_fake_rails,
            allow_official_sandbox_on_live: false,
        }
    }

    fn context(plane: ExecutionPlane, environment: DeploymentEnvironment) -> PolicyContext {
        policy_context(plane, environment, false, false)
    }

    #[test]
    fn production_live_refuses_any_fake_rails_flag() {
        let ctx = context(ExecutionPlane::Live, DeploymentEnvironment::Production);
        let error =
            check_row_with_policy(ExecutionPlane::Live, row(ExecutionPlane::Live, true), &ctx)
                .expect_err("live emulator");
        assert_eq!(error, PlaneFenceError::DatabaseAllowsFakeRails);
        assert!(check_row_with_policy(
            ExecutionPlane::Sandbox,
            row(ExecutionPlane::Sandbox, true),
            &ctx
        )
        .is_ok());
    }

    #[test]
    fn plane_mismatch_names_both_planes() {
        let ctx = context(ExecutionPlane::Sandbox, DeploymentEnvironment::Production);
        let error = check_row_with_policy(
            ExecutionPlane::Sandbox,
            row(ExecutionPlane::Live, false),
            &ctx,
        )
        .expect_err("mismatch");
        assert!(error.message().contains("EXECUTION_PLANE=SANDBOX"));
        assert!(error.message().contains("plane=LIVE"));
        let error = check_row_with_policy(
            ExecutionPlane::Live,
            row(ExecutionPlane::Sandbox, true),
            &context(ExecutionPlane::Live, DeploymentEnvironment::Production),
        )
        .expect_err("reverse mismatch");
        assert!(error.message().contains("EXECUTION_PLANE=LIVE"));
        assert!(error.message().contains("plane=SANDBOX"));
    }

    #[test]
    fn testing_server_attestation_allows_emulator_on_live_only_when_non_production() {
        let testing = policy_context(
            ExecutionPlane::Live,
            DeploymentEnvironment::Test,
            true,
            false,
        );
        assert!(check_row_with_policy(
            ExecutionPlane::Live,
            row(ExecutionPlane::Live, true),
            &testing
        )
        .is_ok());
        let production_claimed = policy_context(
            ExecutionPlane::Live,
            DeploymentEnvironment::Production,
            true,
            true,
        );
        assert!(check_row_with_policy(
            ExecutionPlane::Live,
            row(ExecutionPlane::Live, true),
            &production_claimed
        )
        .is_err());
        let mut official = row(ExecutionPlane::Live, false);
        official.allow_official_sandbox_on_live = true;
        assert!(check_row_with_policy(ExecutionPlane::Live, official, &testing).is_err());
        let testing_official = policy_context(
            ExecutionPlane::Live,
            DeploymentEnvironment::Test,
            true,
            true,
        );
        assert!(check_row_with_policy(ExecutionPlane::Live, official, &testing_official).is_ok());
    }

    #[test]
    fn a_missing_row_fails_closed() {
        let error = PlaneFenceError::MissingRow;
        assert!(error.message().contains("no id=1 row"));
        assert!(error.message().starts_with(FATAL_PLANE_FENCE_VIOLATION));
    }

    #[test]
    fn flags_follow_the_typescript_truthiness_rule() {
        for value in [Some("true"), Some("TRUE"), Some(" true ")] {
            assert!(truthy(value), "{value:?} must be true");
        }
        for value in [None, Some(""), Some("1"), Some("yes"), Some("false")] {
            assert!(!truthy(value), "{value:?} must be false");
        }
    }
}
