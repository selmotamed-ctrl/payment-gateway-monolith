//! Sandbox/Live execution-plane boot fence.
//!
//! Port of `core-back/engine/PlaneFenceGuard.ts` (`verifyExecutionPlaneFenceOnBoot`): a process
//! must be wired to the database of its own execution plane before it listens or starts a worker.
//! Pointing `pg-core-sandbox` at `payment_gateway_prod` (or the reverse) would let one plane write
//! the other's wallets and journal lines, so a mismatch must crash-loop the process instead of
//! serving.
//!
//! The database also carries the row-level fence (`system_execution_plane`, v38 migration), but
//! that trigger cannot stop a read or a code path that never writes an `env` row. The boot gate is
//! the first line of defence.
//!
//! The decision is pure ([`check_environment`], [`check_row`]) so it is tested without a database;
//! [`assert_boot_fence`] adds the single-row read.
//!
//! # Wiring
//!
//! `AppState::connect` runs the gate for a production identity posture (`MTLS_REQUIRED=true`).
//! Test/development states built with `CoreConfig::for_tests` (plain HTTP, no client certificates)
//! log the refusal instead of failing so the shared throwaway database can hold both planes' test
//! fixtures, exactly like `core-back/test/setup.ts` disables the database strict flag. A real
//! deployment always has `MTLS_REQUIRED=true` (`DEV-041`: deploy never sets it).

#![forbid(unsafe_code)]

use std::fmt;

use pg_domain_auth::ExecutionPlane;
use sqlx::PgPool;

/// The stable prefix of every refusal (`FATAL_PLANE_FENCE_VIOLATION`).
pub const FATAL_PLANE_FENCE_VIOLATION: &str = "FATAL_PLANE_FENCE_VIOLATION";

/// The single `system_execution_plane` row (`id = 1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaneRow {
    pub plane: ExecutionPlane,
    pub allow_fake_rails: bool,
}

/// Why the process refused to boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaneFenceError {
    /// `FAKE_RAILS_ENABLED=true` on the Live plane without the development escape hatch.
    FakeRailsOnLive,
    /// `system_execution_plane` has no row: the v38 migration did not apply to this database.
    MissingRow,
    /// The process plane and the database plane disagree.
    PlaneMismatch {
        process: ExecutionPlane,
        database: String,
    },
    /// The Live database allows the Fake Rails emulator without the escape hatch.
    DatabaseAllowsFakeRails,
    /// The row could not be read (connection, permission or an unknown plane value).
    Database(String),
}

impl PlaneFenceError {
    /// The exact line the process prints before exiting.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::FakeRailsOnLive => format!(
                "{}: FAKE_RAILS_ENABLED=true is forbidden when \
                 EXECUTION_PLANE=LIVE (the emulator belongs to the SANDBOX plane; set \
                 PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE=true only for a development deployment)",
                FATAL_PLANE_FENCE_VIOLATION
            ),
            Self::MissingRow => format!(
                "{}: system_execution_plane has no id=1 row; the v38 \
                 migration did not apply to this database",
                FATAL_PLANE_FENCE_VIOLATION
            ),
            Self::PlaneMismatch { process, database } => format!(
                "{}: process started with EXECUTION_PLANE={}, but the \
                 connected database has system_execution_plane.plane={database}. Refusing to boot \
                 to prevent Live/Sandbox cross-contamination.",
                FATAL_PLANE_FENCE_VIOLATION,
                process.as_str()
            ),
            Self::DatabaseAllowsFakeRails => format!(
                "{}: system_execution_plane.allow_fake_rails is TRUE on \
                 the LIVE plane (set PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE=true only for a \
                 development deployment)",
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

/// The environment half of the guard (runs before the database is read, like the TS code).
///
/// # Errors
/// [`PlaneFenceError::FakeRailsOnLive`] for the emulator on a Live process.
pub fn check_environment(
    process: ExecutionPlane,
    fake_rails_enabled: bool,
    allow_fake_rails_on_live: bool,
) -> Result<(), PlaneFenceError> {
    if process == ExecutionPlane::Live && fake_rails_enabled && !allow_fake_rails_on_live {
        return Err(PlaneFenceError::FakeRailsOnLive);
    }
    Ok(())
}

/// The database half of the guard.
///
/// # Errors
/// [`PlaneFenceError::PlaneMismatch`] when the row names another plane, and
/// [`PlaneFenceError::DatabaseAllowsFakeRails`] for an emulator-enabled Live database without the
/// development escape hatch.
pub fn check_row(
    process: ExecutionPlane,
    row: PlaneRow,
    allow_fake_rails_on_live: bool,
) -> Result<(), PlaneFenceError> {
    if row.plane != process {
        return Err(PlaneFenceError::PlaneMismatch {
            process,
            database: row.plane.as_str().to_owned(),
        });
    }
    if process == ExecutionPlane::Live && row.allow_fake_rails && !allow_fake_rails_on_live {
        return Err(PlaneFenceError::DatabaseAllowsFakeRails);
    }
    Ok(())
}

/// Read the `system_execution_plane` row.
///
/// # Errors
/// [`PlaneFenceError::MissingRow`] when the table has no row, and [`PlaneFenceError::Database`]
/// when the query fails or the stored plane is not `LIVE`/`SANDBOX`.
pub async fn read_plane_row(pool: &PgPool) -> Result<PlaneRow, PlaneFenceError> {
    let row: Option<(String, bool)> = sqlx::query_as(
        "SELECT plane::text, allow_fake_rails FROM system_execution_plane WHERE id = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|error| PlaneFenceError::Database(error.to_string()))?;
    let Some((plane, allow_fake_rails)) = row else {
        return Err(PlaneFenceError::MissingRow);
    };
    let plane = ExecutionPlane::parse(Some(plane.as_str())).ok_or_else(|| {
        PlaneFenceError::Database(format!("unknown system_execution_plane.plane '{plane}'"))
    })?;
    Ok(PlaneRow {
        plane,
        allow_fake_rails,
    })
}

/// The full boot gate: environment first, then the database row (`verifyExecutionPlaneFenceOnBoot`).
///
/// # Errors
/// Any [`PlaneFenceError`]; the caller must refuse to serve.
pub async fn assert_boot_fence(
    pool: &PgPool,
    process: ExecutionPlane,
) -> Result<(), PlaneFenceError> {
    let fake_rails_enabled = truthy(std::env::var("FAKE_RAILS_ENABLED").ok().as_deref());
    let allow_fake_rails_on_live = truthy(
        std::env::var("PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE")
            .ok()
            .as_deref(),
    );
    check_environment(process, fake_rails_enabled, allow_fake_rails_on_live)?;
    let row = read_plane_row(pool).await?;
    check_row(process, row, allow_fake_rails_on_live)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(plane: ExecutionPlane, allow_fake_rails: bool) -> PlaneRow {
        PlaneRow {
            plane,
            allow_fake_rails,
        }
    }

    #[test]
    fn the_environment_refuses_fake_rails_on_live() {
        let error = check_environment(ExecutionPlane::Live, true, false).expect_err("emulator");
        assert_eq!(error, PlaneFenceError::FakeRailsOnLive);
        assert!(error
            .message()
            .contains("FAKE_RAILS_ENABLED=true is forbidden"));
        assert!(check_environment(ExecutionPlane::Live, true, true).is_ok());
        assert!(check_environment(ExecutionPlane::Live, false, false).is_ok());
        assert!(check_environment(ExecutionPlane::Sandbox, true, false).is_ok());
    }

    #[test]
    fn a_plane_mismatch_names_both_planes() {
        let error = check_row(
            ExecutionPlane::Sandbox,
            row(ExecutionPlane::Live, false),
            false,
        )
        .expect_err("mismatch");
        assert_eq!(
            error.message(),
            "FATAL_PLANE_FENCE_VIOLATION: process started with EXECUTION_PLANE=SANDBOX, but the \
             connected database has system_execution_plane.plane=LIVE. Refusing to boot to prevent \
             Live/Sandbox cross-contamination."
        );
        let error = check_row(
            ExecutionPlane::Live,
            row(ExecutionPlane::Sandbox, true),
            false,
        )
        .expect_err("reverse mismatch");
        assert!(error.message().contains("EXECUTION_PLANE=LIVE"));
        assert!(error.message().contains("plane=SANDBOX"));
    }

    #[test]
    fn a_matching_plane_passes_and_the_fake_rails_row_is_checked() {
        assert!(check_row(
            ExecutionPlane::Live,
            row(ExecutionPlane::Live, false),
            false
        )
        .is_ok());
        assert!(check_row(
            ExecutionPlane::Sandbox,
            row(ExecutionPlane::Sandbox, true),
            false
        )
        .is_ok());
        assert!(check_row(ExecutionPlane::Live, row(ExecutionPlane::Live, true), true).is_ok());
        let error = check_row(ExecutionPlane::Live, row(ExecutionPlane::Live, true), false)
            .expect_err("live emulator");
        assert_eq!(error, PlaneFenceError::DatabaseAllowsFakeRails);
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
